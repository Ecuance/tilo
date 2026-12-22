// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outil d'administration du catalogue maître (schema-catalogue-prix § 8) : import d'un fichier
//! de catalogue JSON (versions datées, en ajout seul) puis publication d'un jeu signé pour les
//! postes de l'établissement du serveur.
//!
//! ```text
//! tilo-catalogue exemple                      # écrit le catalogue de test sur la sortie standard
//! tilo-catalogue importer <fichier.json> --auteur <id> [--role ADMIN] [--validateur <id>]...
//! tilo-catalogue publier --auteur <id> [--role ADMIN] [--perimetre POSTE] [--version-min <semver>]
//! ```
//!
//! Variables d'environnement (mêmes que `tilo-serveur`) : `TILO_DATABASE_URL`,
//! `TILO_SERVEUR_SOURCE` (ex. `SRV-E01`), `TILO_SIREN`, `TILO_SERVEUR_LIBELLE`,
//! `TILO_CLE_MLDSA87`, `TILO_CLE_ECDSA_P384`. Chaque version importée est inscrite au JET du
//! serveur (`PARAM_MODIFIE` ou `PARAM_FISCAL_MODIFIE`, double validation pour les classes, taux
//! et règles de TVA), chaque publication par `REFERENTIEL_PUBLIE` doublement signé
//! (LEG-INALT-01, TECH-JET-01). L'auteur est inscrit au JET avec son rôle et l'origine `CLI`
//! (sans second facteur : accès d'exploitation au serveur, LEG-INALT-02).

use std::process::ExitCode;

use clap::{Arg, ArgAction, Command};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_store_pg::{ChaineServeur, DepotPg};

fn commande() -> Command {
    Command::new("tilo-catalogue")
        .about("Import et publication du catalogue maître Tilo")
        .subcommand_required(true)
        .subcommand(Command::new("exemple").about("Écrit le catalogue de test (JSON)"))
        .subcommand(
            Command::new("importer")
                .about("Importe un fichier de catalogue (versions en ajout seul)")
                .arg(Arg::new("fichier").required(true))
                .arg(Arg::new("auteur").long("auteur").required(true))
                .arg(Arg::new("role").long("role").default_value("ADMIN"))
                .arg(
                    Arg::new("validateur")
                        .long("validateur")
                        .action(ArgAction::Append),
                ),
        )
        .subcommand(
            Command::new("publier")
                .about("Publie le jeu courant pour les postes de l'établissement")
                .arg(Arg::new("auteur").long("auteur").required(true))
                .arg(Arg::new("role").long("role").default_value("ADMIN"))
                .arg(
                    Arg::new("perimetre")
                        .long("perimetre")
                        .default_value("POSTE"),
                )
                .arg(Arg::new("version-min").long("version-min")),
        )
}

#[tokio::main]
async fn main() -> ExitCode {
    match executer(commande().get_matches()).await {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("erreur : {e}");
            ExitCode::FAILURE
        }
    }
}

fn variable(nom: &str) -> Result<String, String> {
    std::env::var(nom).map_err(|_| format!("{nom} manquante"))
}

/// Catalogue à importer : un fichier ordinaire, pas un secret.
fn lire_catalogue(chemin: &str) -> Result<Vec<VersionScellee>, String> {
    let octets = std::fs::read(chemin).map_err(|e| format!("lecture de {chemin} : {e}"))?;
    FichierCatalogue::depuis_json(&octets)
        .and_then(|f| f.versions_scellees())
        .map_err(|e| format!("{chemin} : {e}"))
}

/// Clé privée : refusée si d'autres comptes peuvent la lire.
fn lire(chemin: &str) -> Result<Vec<u8>, String> {
    tilo_tls::fichiers::lire_secret(chemin.as_ref())
        .map_err(|e| format!("lecture de {chemin} : {e}"))
}

fn maintenant() -> Result<Horodatage, String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(ms).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn chaine_serveur() -> Result<ChaineServeur, String> {
    let source = SourceId::nouveau(&variable("TILO_SERVEUR_SOURCE")?).map_err(|e| e.to_string())?;
    let siren = Siren::nouveau(&variable("TILO_SIREN")?).map_err(|e| e.to_string())?;
    let libelle =
        std::env::var("TILO_SERVEUR_LIBELLE").unwrap_or_else(|_| "Serveur Tilo".to_owned());
    let pq = SignataireMlDsa87::depuis_pkcs8(&lire(&variable("TILO_CLE_MLDSA87")?)?)
        .map_err(|e| e.to_string())?;
    let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&variable("TILO_CLE_ECDSA_P384")?)?)
        .map_err(|e| e.to_string())?;
    // Règle 10 : version de livraison des chaînes serveur (D-STO-18).
    let version = tilo_version::version_livraison().map_err(|e| e.to_string())?;
    ChaineServeur::nouvelle(source, &libelle, siren, pq, cl, version).map_err(|e| e.to_string())
}

/// Auteur des écritures de l'outil : `--auteur`, `--role`, origine `CLI` (LEG-INALT-02).
fn auteur_cli(args: &clap::ArgMatches) -> Result<AuteurAction, String> {
    let compte = args
        .get_one::<String>("auteur")
        .ok_or_else(|| "--auteur attendu".to_owned())?;
    let role = args
        .get_one::<String>("role")
        .ok_or_else(|| "--role attendu".to_owned())?;
    AuteurAction::nouveau(compte, role, OrigineAction::Cli, false).map_err(|e| e.to_string())
}

async fn executer(arguments: clap::ArgMatches) -> Result<String, String> {
    let (nom, args) = arguments
        .subcommand()
        .ok_or_else(|| "sous-commande attendue".to_owned())?;
    if nom == "exemple" {
        return Ok(CATALOGUE_TEST_JSON.trim_end().to_owned());
    }
    // Fichier, clés, puis base : une erreur de saisie ne laisse aucune écriture.
    let versions = match args.try_get_one::<String>("fichier") {
        Ok(Some(chemin)) => lire_catalogue(chemin)?,
        _ => Vec::new(),
    };
    let serveur = chaine_serveur()?;
    let depot = DepotPg::connecter(&variable("TILO_DATABASE_URL")?)
        .await
        .map_err(|e| e.to_string())?;
    depot
        .enroler_serveur(&serveur)
        .await
        .map_err(|e| e.to_string())?;
    match nom {
        "importer" => {
            let auteur = auteur_cli(args)?;
            let validateurs: Vec<String> = args
                .get_many::<String>("validateur")
                .map(|v| v.cloned().collect())
                .unwrap_or_default();
            let bilan = depot
                .importer_catalogue(&serveur, &versions, &auteur, &validateurs, maintenant()?)
                .await
                .map_err(|e| e.to_string())?;
            Ok(format!(
                "{} version(s) importée(s), {} déjà présente(s)",
                bilan.inserees, bilan.deja_presentes
            ))
        }
        "publier" => {
            let perimetre = args
                .get_one::<String>("perimetre")
                .ok_or_else(|| "--perimetre attendu".to_owned())?;
            let version_min = args.get_one::<String>("version-min").map(String::as_str);
            let auteur = auteur_cli(args)?;
            let p = depot
                .publier_catalogue(&serveur, perimetre, maintenant()?, version_min, &auteur)
                .await
                .map_err(|e| e.to_string())?;
            Ok(format!(
                "jeu {} ({} versions) {}",
                p.jeu_hash.en_hex(),
                p.nb_versions,
                if p.nouvelle {
                    "publié"
                } else {
                    "déjà publié, inchangé"
                }
            ))
        }
        autre => Err(format!("sous-commande inconnue : {autre}")),
    }
}
