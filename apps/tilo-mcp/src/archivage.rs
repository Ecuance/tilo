// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Production d'une archive d'exercice, derrière une interface : l'implémentation réelle
//! (`tilo-archivage` : TSA RFC 3161, clés de la chaîne `SRV-A`, vérification par `tilo-verify`
//! avant inscription) n'est compilée qu'avec la fonctionnalité `archivage`. Sans elle, ou sans
//! configuration, l'outil répond « non disponible ».

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::Serialize;

/// Demande d'archive d'exercice.
#[derive(Clone, Debug)]
pub struct DemandeArchive {
    /// Premier jour de l'exercice (`AAAA-MM-JJ`).
    pub debut: String,
    /// Dernier jour de l'exercice.
    pub fin: String,
    /// Raison sociale de l'assujetti.
    pub raison_sociale: String,
    /// Opérateur (`MCP:<identifiant>`).
    pub operateur: String,
}

/// Archive produite et inscrite.
#[derive(Clone, Debug, Serialize)]
pub struct ArchiveProduiteMcp {
    /// Nom du ZIP.
    pub nom: String,
    /// Chemin du ZIP.
    pub chemin: PathBuf,
    /// SHA-512 du ZIP.
    pub zip_sha512: String,
    /// Taille.
    pub taille: u64,
    /// Fin de rétention.
    pub retain_until: String,
    /// Position de l'enregistrement `ARCHIVE` dans `SRV-A`.
    pub seq: u64,
    /// Verdict de `tilo-verify` avant inscription.
    pub verdict: String,
}

/// Résultat asynchrone d'une production.
pub type Production<'a> =
    Pin<Box<dyn Future<Output = Result<ArchiveProduiteMcp, String>> + Send + 'a>>;

/// Ancrage externe produit (F-FIS-15).
#[derive(Clone, Debug, Serialize)]
pub struct AncrageProduitMcp {
    /// Document `TILO-ANCRAGE/1` écrit.
    pub chemin: PathBuf,
    /// Jeton RFC 3161 écrit à côté (`.tsr`).
    pub chemin_jeton: PathBuf,
    /// SHA-512 du document (empreinte horodatée).
    pub empreinte: String,
    /// Date du jeton d'horodatage.
    pub date_tsa: String,
    /// Nombre de chaînes ancrées.
    pub sources: usize,
    /// Objets déposés dans le seau WORM (vide si aucun stockage n'est configuré).
    pub depots: Vec<String>,
}

/// Résultat asynchrone d'un ancrage.
pub type ProductionAncrage<'a> =
    Pin<Box<dyn Future<Output = Result<AncrageProduitMcp, String>> + Send + 'a>>;

/// Producteur d'archives.
pub trait Archivage: Send + Sync {
    /// Produit, vérifie, écrit et inscrit l'archive de l'exercice demandé.
    fn produire(&self, demande: DemandeArchive) -> Production<'_>;

    /// Ancre les têtes de chaîne du registre (F-FIS-15) : document horodaté RFC 3161, écrit
    /// puis déposé en WORM si un stockage est configuré.
    fn ancrer(&self) -> ProductionAncrage<'_> {
        Box::pin(async { Err("ancrage externe non disponible dans ce binaire".to_owned()) })
    }
}

/// Archivage non disponible (fonctionnalité `archivage` absente ou non configurée).
#[derive(Clone, Debug)]
pub struct ArchivageIndisponible(pub String);

impl Archivage for ArchivageIndisponible {
    fn produire(&self, _demande: DemandeArchive) -> Production<'_> {
        let motif = self.0.clone();
        Box::pin(async move { Err(motif) })
    }

    fn ancrer(&self) -> ProductionAncrage<'_> {
        let motif = self.0.clone();
        Box::pin(async move { Err(motif) })
    }
}

/// Producteur par défaut du binaire.
#[must_use]
pub fn par_defaut() -> std::sync::Arc<dyn Archivage> {
    #[cfg(feature = "archivage")]
    {
        std::sync::Arc::new(reel::ArchivageTilo)
    }
    #[cfg(not(feature = "archivage"))]
    {
        std::sync::Arc::new(ArchivageIndisponible(
            "production d'archive non disponible dans ce binaire (fonctionnalité `archivage`) : \
             utiliser l'outil tilo-archivage"
                .to_owned(),
        ))
    }
}

#[cfg(feature = "archivage")]
mod reel {
    //! Implémentation par `tilo-archivage` (mêmes variables que l'outil `tilo-archivage` :
    //! `TILO_DATABASE_URL`, `TILO_SIREN`, `TILO_ARCHIVE_CLE_MLDSA87`,
    //! `TILO_ARCHIVE_CLE_ECDSA_P384`, `TILO_ARCHIVE_TSA_URL`, `TILO_ARCHIVE_SORTIE`,
    //! `TILO_ARCHIVE_TSA_CERTIFICATS` (SHA-512 hexadécimaux séparés par des virgules)).

    use std::collections::BTreeSet;

    use tilo_archivage::production::{ParametresArchive, produire_archive};
    use tilo_archivage::retention::MARGE_DEFAUT_ANNEES;
    use tilo_archivage::tsa::ClientTsa;
    use tilo_fiscal::hachage::Empreinte512;
    use tilo_fiscal::numerotation::{Siren, SourceId};
    use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
    use tilo_fiscal::temps::DateMetier;
    use tilo_store_pg::{ChaineServeur, DepotPg};

    use super::{
        AncrageProduitMcp, Archivage, ArchiveProduiteMcp, DemandeArchive, Production,
        ProductionAncrage,
    };

    /// Producteur réel.
    pub struct ArchivageTilo;

    fn variable(nom: &str) -> Result<String, String> {
        std::env::var(nom)
            .ok()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("{nom} manquante : archivage non configuré"))
    }

    fn lire(chemin: &str) -> Result<Vec<u8>, String> {
        tilo_tls::fichiers::lire_secret(std::path::Path::new(chemin))
            .map_err(|e| format!("lecture de {chemin} : {e}"))
    }

    fn chaine_srv_a() -> Result<ChaineServeur, String> {
        let siren = Siren::nouveau(&variable("TILO_SIREN")?).map_err(|e| e.to_string())?;
        let pq = SignataireMlDsa87::depuis_pkcs8(&lire(&variable("TILO_ARCHIVE_CLE_MLDSA87")?)?)
            .map_err(|e| e.to_string())?;
        let cl =
            SignataireEcdsaP384::depuis_pkcs8(&lire(&variable("TILO_ARCHIVE_CLE_ECDSA_P384")?)?)
                .map_err(|e| e.to_string())?;
        // Version de livraison des chaînes serveur (CLAUDE.md règle 10, D-STO-18).
        let version = tilo_version::version_livraison().map_err(|e| e.to_string())?;
        let source = SourceId::nouveau("SRV-A").map_err(|e| e.to_string())?;
        ChaineServeur::nouvelle(source, "Archivage", siren, pq, cl, version)
            .map_err(|e| e.to_string())
    }

    impl Archivage for ArchivageTilo {
        fn produire(&self, demande: DemandeArchive) -> Production<'_> {
            Box::pin(async move {
                let exercice = (
                    DateMetier::depuis_texte(&demande.debut).map_err(|e| e.to_string())?,
                    DateMetier::depuis_texte(&demande.fin).map_err(|e| e.to_string())?,
                );
                let serveur = chaine_srv_a()?;
                let depot = DepotPg::connecter(&variable("TILO_DATABASE_URL")?)
                    .await
                    .map_err(|e| e.to_string())?;
                depot
                    .enroler_serveur(&serveur)
                    .await
                    .map_err(|e| e.to_string())?;
                let http = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(std::time::Duration::from_secs(120))
                    .build()
                    .map_err(|e| e.to_string())?;
                let tsa = ClientTsa::nouveau(&variable("TILO_ARCHIVE_TSA_URL")?, http);
                let tsa_certificats: BTreeSet<Empreinte512> =
                    std::env::var("TILO_ARCHIVE_TSA_CERTIFICATS")
                        .unwrap_or_default()
                        .split(',')
                        .map(str::trim)
                        .filter(|h| !h.is_empty())
                        .map(|h| Empreinte512::depuis_hex(h).map_err(|e| e.to_string()))
                        .collect::<Result<_, _>>()?;
                let p = ParametresArchive {
                    exercice,
                    raison_sociale: demande.raison_sociale,
                    etablissements: Vec::new(),
                    operateur: Some(demande.operateur),
                    declencheur: "MANUEL".to_owned(),
                    marge_retention_annees: MARGE_DEFAUT_ANNEES,
                    justification: None,
                    destinations: vec!["LOCAL".to_owned()],
                    tsa_certificats,
                    derogation_tsa: None,
                    derogation_sources: None,
                    sortie: variable("TILO_ARCHIVE_SORTIE")?.into(),
                    binaires: Vec::new(),
                };
                let maintenant =
                    app::services::registre::maintenant().map_err(|e| e.to_string())?;
                let a = produire_archive(&depot, &serveur, &tsa, &p, maintenant)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(ArchiveProduiteMcp {
                    nom: a.nom,
                    chemin: a.chemin,
                    zip_sha512: a.zip_sha512.en_hex(),
                    taille: a.taille,
                    retain_until: a.retain_until.en_texte(),
                    seq: a.enregistrement.en_tete.seq.get(),
                    verdict: format!("{:?}", a.rapport.verdict),
                })
            })
        }

        fn ancrer(&self) -> ProductionAncrage<'_> {
            Box::pin(async move {
                use tilo_archivage::ancrage::{ancrer_registre, deposer_ancrage};
                use tilo_archivage::retention::{ANNEES_CONSERVATION, ajouter_annees};
                use tilo_archivage::s3::{ClientS3, ConfigS3, IdentifiantsS3};

                let depot = DepotPg::connecter(&variable("TILO_DATABASE_URL")?)
                    .await
                    .map_err(|e| e.to_string())?;
                let http = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(std::time::Duration::from_secs(120))
                    .build()
                    .map_err(|e| e.to_string())?;
                let tsa = ClientTsa::nouveau(&variable("TILO_ARCHIVE_TSA_URL")?, http.clone());
                let sortie =
                    std::path::PathBuf::from(variable("TILO_ARCHIVE_SORTIE")?).join("ancrages");
                let maintenant =
                    app::services::registre::maintenant().map_err(|e| e.to_string())?;
                let p = ancrer_registre(&depot, &tsa, &sortie, maintenant)
                    .await
                    .map_err(|e| e.to_string())?;
                // Dépôt WORM si le seau est configuré (mêmes variables que tilo-archivage).
                let mut depots = Vec::new();
                if std::env::var("TILO_S3_SEAU").is_ok_and(|s| !s.is_empty()) {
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
                    let s3 = ClientS3::nouveau(config, http).map_err(|e| e.to_string())?;
                    let jour = maintenant.en_rfc3339();
                    let jour = DateMetier::depuis_texte(jour.get(..10).unwrap_or_default())
                        .map_err(|e| e.to_string())?;
                    // Conservation : 10 ans plus un an de marge (règle 6).
                    let fin =
                        ajouter_annees(jour, ANNEES_CONSERVATION + 1).map_err(|e| e.to_string())?;
                    for r in deposer_ancrage(&s3, &p, fin, maintenant)
                        .await
                        .map_err(|e| e.to_string())?
                    {
                        depots.push(r.cle);
                    }
                }
                Ok(AncrageProduitMcp {
                    sources: p.ancrage.tetes().len(),
                    empreinte: p.empreinte.en_hex(),
                    date_tsa: p.date_tsa,
                    chemin: p.chemin,
                    chemin_jeton: p.chemin_jeton,
                    depots,
                })
            })
        }
    }
}
