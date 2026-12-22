// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Accès au registre fiscal du serveur par `tilo-store-pg` (service du conteneur, un pool par
//! application). Lectures : SELECT seulement. Écritures : uniquement `importer_catalogue` et
//! `publier_catalogue`, qui inscrivent eux-mêmes le JET signé dans la même transaction
//! (LEG-INALT-01, TECH-JET-01). Aucun SQL fiscal n'est écrit dans le back-office.

use std::path::Path;

use laravel::errors::Status;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg, ErreurDepot};
use tilo_tls::fichiers::lire_secret;

use crate::config::tilo::TiloConfig;

/// Erreurs d'accès au registre.
#[derive(Debug, thiserror::Error, Status)]
pub enum ErreurRegistre {
    /// `TILO_DATABASE_URL` absente.
    #[error("registre fiscal non configuré (TILO_DATABASE_URL)")]
    #[status(503)]
    NonConfigure,
    /// Chaîne serveur (clés de signature) absente ou illisible : import et publication refusés.
    #[error("chaîne serveur non configurée : {0}")]
    #[status(503)]
    ServeurNonConfigure(String),
    /// Erreur du dépôt (refus fiscal compris).
    #[error(transparent)]
    Depot(#[from] ErreurDepot),
    /// Horloge système illisible.
    #[error("horloge système : {0}")]
    Horloge(String),
}

/// Registre fiscal (lecture) et chaîne serveur (import et publication du catalogue).
pub struct Registre {
    depot: DepotPg,
    serveur: Result<ChaineServeur, String>,
}

impl Registre {
    /// Ouvre le pool du registre et charge la chaîne serveur si elle est configurée.
    pub async fn depuis_config(config: &TiloConfig) -> laravel::Result<Self> {
        let url = config
            .database_url
            .as_deref()
            .filter(|u| !u.is_empty())
            .ok_or(ErreurRegistre::NonConfigure)?;
        let depot = DepotPg::connecter(url)
            .await
            .map_err(ErreurRegistre::from)?;
        Ok(Registre {
            depot,
            serveur: chaine_serveur(config),
        })
    }

    /// Dépôt (lecture).
    #[must_use]
    pub fn depot(&self) -> &DepotPg {
        &self.depot
    }

    /// Chaîne serveur, ou la raison de son absence.
    pub fn serveur(&self) -> Result<&ChaineServeur, ErreurRegistre> {
        self.serveur
            .as_ref()
            .map_err(|e| ErreurRegistre::ServeurNonConfigure(e.clone()))
    }

    /// Établissement de la chaîne serveur (`SRV-<etab>`), s'il est connu.
    #[must_use]
    pub fn etablissement(&self) -> Option<String> {
        let serveur = self.serveur.as_ref().ok()?;
        serveur
            .source_id()
            .as_str()
            .strip_prefix("SRV-")
            .filter(|e| *e != "A")
            .map(str::to_owned)
    }

    /// Établissements connus : celui de la chaîne serveur, puis les établissements créés.
    pub async fn etablissements(&self) -> Result<Vec<String>, ErreurRegistre> {
        let mut codes: Vec<String> = self.etablissement().into_iter().collect();
        for e in self.depot.etablissements().await? {
            if !codes.contains(&e.fiche.code) {
                codes.push(e.fiche.code);
            }
        }
        Ok(codes)
    }
}

/// Instant présent (horloge système, millisecondes) pour les écritures fiscales.
pub fn maintenant() -> Result<Horodatage, ErreurRegistre> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| ErreurRegistre::Horloge(e.to_string()))?
        .as_millis();
    let ms = i64::try_from(ms).map_err(|e| ErreurRegistre::Horloge(e.to_string()))?;
    Horodatage::depuis_ms_unix(ms).map_err(|e| ErreurRegistre::Horloge(e.to_string()))
}

/// Construit la chaîne serveur comme `tilo-catalogue` ; la version logicielle inscrite au JET
/// est la version de livraison `<semver>+<empreinte du périmètre fiscal>`, commune à tous les
/// binaires serveur (CLAUDE.md règle 10, TECH-VERS-01, D-STO-18).
fn chaine_serveur(config: &TiloConfig) -> Result<ChaineServeur, String> {
    let requis = |v: &Option<String>, nom: &str| {
        v.clone()
            .filter(|s| !s.is_empty())
            .ok_or(format!("{nom} manquante"))
    };
    let source = SourceId::nouveau(&requis(&config.serveur_source, "TILO_SERVEUR_SOURCE")?)
        .map_err(|e| e.to_string())?;
    let siren = Siren::nouveau(&requis(&config.siren, "TILO_SIREN")?).map_err(|e| e.to_string())?;
    let lire = |chemin: &str| {
        lire_secret(Path::new(chemin)).map_err(|e| format!("lecture de {chemin} : {e}"))
    };
    let pq =
        SignataireMlDsa87::depuis_pkcs8(&lire(&requis(&config.cle_mldsa87, "TILO_CLE_MLDSA87")?)?)
            .map_err(|e| e.to_string())?;
    let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&requis(
        &config.cle_ecdsa_p384,
        "TILO_CLE_ECDSA_P384",
    )?)?)
    .map_err(|e| e.to_string())?;
    let version = tilo_version::version_livraison().map_err(|e| e.to_string())?;
    ChaineServeur::nouvelle(source, &config.serveur_libelle, siren, pq, cl, version)
        .map_err(|e| e.to_string())
}
