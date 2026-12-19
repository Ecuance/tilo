//! Outil d'archivage fiscal Tilo (CLAUDE.md règle 7 ; archivage.md § 11, § 10, § 14).
//!
//! ```text
//! tilo-archivage produire --debut 2027-01-01 --fin 2027-12-31 --sortie <répertoire>
//!                         --raison-sociale <texte> [--operateur <id>] [--tsa-certificat <sha512>]...
//! tilo-archivage verifier <archive.zip> [--ancre <fichier>] [--tsa-certificat <sha512>]... [--json]
//! tilo-archivage deposer <archive.zip> [--tsa-certificat <sha512>]...
//! ```
//!
//! Variables d'environnement :
//! - `TILO_DATABASE_URL` (produire, deposer) : registre PostgreSQL ;
//! - `TILO_SIREN`, `TILO_ARCHIVE_CLE_MLDSA87`, `TILO_ARCHIVE_CLE_ECDSA_P384` : chaîne `SRV-A`
//!   (clés PKCS#8 DER ; PROVISOIRE : fichiers, HSM à venir) ;
//! - `TILO_ARCHIVE_TSA_URL` (produire) : autorité d'horodatage RFC 3161 ;
//! - `TILO_S3_POINT_ACCES`, `TILO_S3_SEAU`, `TILO_S3_PREFIXE` (facultatif), `TILO_S3_REGION`,
//!   `TILO_S3_CLE_ACCES`, `TILO_S3_SECRET` (deposer) : stockage WORM S3 Object Lock ;
//! - `TILO_ARCHIVE_MARGE_ANNEES` (défaut 1) : marge ajoutée aux 10 ans de rétention.
//!
//! `verifier` délègue à `tilo-verify` et rend ses codes de sortie (0 conforme, 1 intégrité,
//! 2 incomplet, 3 avertissements, 4 format non pris en charge, 64 usage, 70 erreur interne).
//! Aucune sous-commande ne supprime, ne purge ni ne réécrit quoi que ce soit.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tilo_archivage::production::{ParametresArchive, deposer_archive, produire_archive};
use tilo_archivage::retention::MARGE_DEFAUT_ANNEES;
use tilo_archivage::s3::{ClientS3, ConfigS3, IdentifiantsS3};
use tilo_archivage::tsa::ClientTsa;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tilo_verify::archive::{OptionsArchive, verifier_fichier_archive};

#[derive(Parser)]
#[command(
    name = "tilo-archivage",
    about = "Archivage fiscal d'exercice Tilo (production, vérification, dépôt WORM)"
)]
struct Cli {
    #[command(subcommand)]
    commande: Commande,
}

#[derive(Subcommand)]
enum Commande {
    /// Produit, vérifie et inscrit l'archive d'un exercice terminé.
    Produire {
        /// Début de l'exercice (AAAA-MM-JJ).
        #[arg(long)]
        debut: String,
        /// Fin de l'exercice (AAAA-MM-JJ).
        #[arg(long)]
        fin: String,
        /// Répertoire de sortie (aucun fichier n'y est écrasé).
        #[arg(long)]
        sortie: PathBuf,
        /// Raison sociale de l'assujetti.
        #[arg(long)]
        raison_sociale: String,
        /// Opérateur à l'origine de la demande.
        #[arg(long)]
        operateur: Option<String>,
        /// Code de destination prévue (ex. `S3_COMPLIANCE`), répétable.
        #[arg(long, default_value = "S3_COMPLIANCE")]
        destination: Vec<String>,
        /// SHA-512 (hexadécimal) d'un certificat de TSA reconnu, répétable.
        #[arg(long)]
        tsa_certificat: Vec<String>,
    },
    /// Vérifie une archive (délégué à tilo-verify).
    Verifier {
        /// Fichier ZIP.
        zip: PathBuf,
        /// Ancre de confiance externe (`TILO-VERIFY-ANCRE/1`).
        #[arg(long)]
        ancre: Option<PathBuf>,
        /// SHA-512 d'un certificat de TSA reconnu, répétable.
        #[arg(long)]
        tsa_certificat: Vec<String>,
        /// Rapport JSON.
        #[arg(long)]
        json: bool,
    },
    /// Dépose une archive et ses compagnons sur le stockage WORM puis les relit.
    Deposer {
        /// Fichier ZIP (compagnons `.sha512`, `.sig`, `.tsr` à côté).
        zip: PathBuf,
        /// Ancre de confiance externe.
        #[arg(long)]
        ancre: Option<PathBuf>,
        /// SHA-512 d'un certificat de TSA reconnu, répétable.
        #[arg(long)]
        tsa_certificat: Vec<String>,
    },
}

fn variable(nom: &str) -> Result<String, String> {
    std::env::var(nom).map_err(|_| format!("{nom} manquante"))
}

fn lire(chemin: &str) -> Result<Vec<u8>, String> {
    std::fs::read(chemin).map_err(|e| format!("lecture de {chemin} : {e}"))
}

fn maintenant() -> Result<Horodatage, String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(ms).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn certificats(hex: &[String]) -> Result<BTreeSet<Empreinte512>, String> {
    hex.iter()
        .map(|h| Empreinte512::depuis_hex(h).map_err(|e| format!("--tsa-certificat : {e}")))
        .collect()
}

fn chaine_srv_a() -> Result<ChaineServeur, String> {
    let siren = Siren::nouveau(&variable("TILO_SIREN")?).map_err(|e| e.to_string())?;
    let pq = SignataireMlDsa87::depuis_pkcs8(&lire(&variable("TILO_ARCHIVE_CLE_MLDSA87")?)?)
        .map_err(|e| e.to_string())?;
    let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&variable("TILO_ARCHIVE_CLE_ECDSA_P384")?)?)
        .map_err(|e| e.to_string())?;
    // Règle 10 : version `<semver>+<SHA-512 du binaire>` dans chaque événement.
    let binaire = std::env::current_exe().map_err(|e| e.to_string())?;
    let empreinte = sha512(&lire(&binaire.to_string_lossy())?);
    let version = VersionLogicielle::nouvelle(&format!(
        "{}+{}",
        env!("CARGO_PKG_VERSION"),
        empreinte.en_hex()
    ))
    .map_err(|e| e.to_string())?;
    let source = SourceId::nouveau("SRV-A").map_err(|e| e.to_string())?;
    ChaineServeur::nouvelle(source, "Archivage", siren, pq, cl, version).map_err(|e| e.to_string())
}

async fn registre() -> Result<(DepotPg, ChaineServeur), String> {
    let depot = DepotPg::connecter(&variable("TILO_DATABASE_URL")?)
        .await
        .map_err(|e| e.to_string())?;
    let serveur = chaine_srv_a()?;
    depot
        .enroler_serveur(&serveur)
        .await
        .map_err(|e| e.to_string())?;
    Ok((depot, serveur))
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())
}

async fn executer(cli: Cli) -> Result<u8, String> {
    match cli.commande {
        Commande::Produire {
            debut,
            fin,
            sortie,
            raison_sociale,
            operateur,
            destination,
            tsa_certificat,
        } => {
            let exercice = (
                DateMetier::depuis_texte(&debut).map_err(|e| format!("--debut : {e}"))?,
                DateMetier::depuis_texte(&fin).map_err(|e| format!("--fin : {e}"))?,
            );
            let marge = match std::env::var("TILO_ARCHIVE_MARGE_ANNEES") {
                Ok(m) => m
                    .parse::<u16>()
                    .map_err(|e| format!("TILO_ARCHIVE_MARGE_ANNEES : {e}"))?,
                Err(_) => MARGE_DEFAUT_ANNEES,
            };
            let (depot, serveur) = registre().await?;
            let tsa = ClientTsa::nouveau(&variable("TILO_ARCHIVE_TSA_URL")?, http()?);
            let p = ParametresArchive {
                exercice,
                raison_sociale,
                etablissements: Vec::new(),
                operateur,
                declencheur: "MANUEL".to_owned(),
                marge_retention_annees: marge,
                justification: None,
                destinations: destination,
                tsa_certificats: certificats(&tsa_certificat)?,
                sortie,
            };
            let a = produire_archive(&depot, &serveur, &tsa, &p, maintenant()?)
                .await
                .map_err(|e| e.to_string())?;
            println!(
                "{} produite ({} octets, SHA-512 {}), inscrite dans SRV-A seq {}, rétention jusqu'au {}",
                a.chemin.display(),
                a.taille,
                a.zip_sha512.en_hex(),
                a.enregistrement.en_tete.seq,
                a.retain_until.en_texte()
            );
            Ok(0)
        }
        Commande::Verifier {
            zip,
            ancre,
            tsa_certificat,
            json,
        } => {
            let options = OptionsArchive {
                ancre,
                tsa_certificats: certificats(&tsa_certificat)?,
                sans_compagnons: false,
            };
            match verifier_fichier_archive(&zip, &options) {
                Ok(r) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?
                        );
                    } else {
                        print!("{}", r.en_texte());
                    }
                    Ok(r.code_sortie)
                }
                Err(e) => {
                    eprintln!("{e}");
                    Ok(e.code_sortie())
                }
            }
        }
        Commande::Deposer {
            zip,
            ancre,
            tsa_certificat,
        } => {
            let (depot, serveur) = registre().await?;
            let config = ConfigS3 {
                point_acces: variable("TILO_S3_POINT_ACCES")?,
                seau: variable("TILO_S3_SEAU")?,
                prefixe: std::env::var("TILO_S3_PREFIXE").unwrap_or_default(),
                identifiants: IdentifiantsS3 {
                    cle_acces: variable("TILO_S3_CLE_ACCES")?,
                    secret: variable("TILO_S3_SECRET")?,
                    region: variable("TILO_S3_REGION")?,
                },
            };
            let s3 = ClientS3::nouveau(config, http()?).map_err(|e| e.to_string())?;
            let options = OptionsArchive {
                ancre,
                tsa_certificats: certificats(&tsa_certificat)?,
                sans_compagnons: false,
            };
            let d = deposer_archive(&depot, &serveur, &s3, &zip, &options, maintenant()?)
                .await
                .map_err(|e| e.to_string())?;
            println!(
                "{} déposée en COMPLIANCE jusqu'au {} : {}",
                d.nom,
                d.retain_until.en_texte(),
                d.destinations.join(", ")
            );
            Ok(0)
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match executer(Cli::parse()).await {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("erreur : {e}");
            ExitCode::from(70)
        }
    }
}
