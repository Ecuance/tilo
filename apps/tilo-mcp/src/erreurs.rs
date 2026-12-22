// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs des outils : rendues à l'agent comme résultat d'outil en erreur (`isError`), avec
//! un code stable et un message en français, sans secret ni URL.

use serde_json::json;

/// Erreur d'un outil.
#[derive(Debug, thiserror::Error)]
pub enum ErreurOutil {
    /// Droit manquant (mêmes droits que le back-office, REF § 9.1) ou politique MCP.
    #[error("{0}")]
    Refus(String),
    /// Validation par l'agent refusée : politique `HUMAIN` en vigueur (D-MCP-02).
    #[error("{0}")]
    PolitiqueHumain(String),
    /// Confirmation explicite exigée (`confirmer = true`).
    #[error("{0}")]
    Confirmation(String),
    /// Saisie refusée (règle métier, format).
    #[error("{0}")]
    Saisie(String),
    /// Objet inconnu.
    #[error("{0}")]
    Introuvable(String),
    /// Service non configuré (registre, chaîne serveur, archivage).
    #[error("{0}")]
    Indisponible(String),
    /// Erreur technique.
    #[error("{0}")]
    Technique(String),
}

impl ErreurOutil {
    /// Code stable.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            ErreurOutil::Refus(_) => "REFUS",
            ErreurOutil::PolitiqueHumain(_) => "POLITIQUE_HUMAIN",
            ErreurOutil::Confirmation(_) => "CONFIRMATION_REQUISE",
            ErreurOutil::Saisie(_) => "SAISIE_INVALIDE",
            ErreurOutil::Introuvable(_) => "INTROUVABLE",
            ErreurOutil::Indisponible(_) => "INDISPONIBLE",
            ErreurOutil::Technique(_) => "ERREUR_TECHNIQUE",
        }
    }

    /// Corps structuré rendu à l'agent.
    #[must_use]
    pub fn en_json(&self) -> serde_json::Value {
        match self {
            ErreurOutil::PolitiqueHumain(_) => json!({
                "erreur": self.code(),
                "message": self.to_string(),
                "politique": "HUMAIN",
                "activation": {
                    "variable": crate::config::VAR_POLITIQUE,
                    "valeur": "AGENT_MANDATE",
                    "effet": "au redémarrage du serveur MCP, changement inscrit au JET (PARAM_MODIFIE)",
                    "decision": "D-MCP-02",
                },
                "alternative": "décision humaine au back-office (/catalogue/propositions), une fois par lot",
            }),
            _ => json!({ "erreur": self.code(), "message": self.to_string() }),
        }
    }
}

impl From<laravel::Error> for ErreurOutil {
    fn from(e: laravel::Error) -> Self {
        let message = e.to_string();
        if message.contains("non configur") {
            ErreurOutil::Indisponible(message)
        } else {
            ErreurOutil::Technique(message)
        }
    }
}

impl From<tilo_store_pg::ErreurDepot> for ErreurOutil {
    fn from(e: tilo_store_pg::ErreurDepot) -> Self {
        match e {
            tilo_store_pg::ErreurDepot::Referentiel(m)
            | tilo_store_pg::ErreurDepot::Export(m)
            | tilo_store_pg::ErreurDepot::Archive(m)
            | tilo_store_pg::ErreurDepot::Facturation(m) => ErreurOutil::Saisie(m),
            // Refus à corriger par l'appelant, pas une panne.
            e @ (tilo_store_pg::ErreurDepot::VersionPerimee { .. }
            | tilo_store_pg::ErreurDepot::PropositionDecidee { .. }
            | tilo_store_pg::ErreurDepot::PeriodeRefusee(_)) => ErreurOutil::Saisie(e.to_string()),
            autre => ErreurOutil::Technique(autre.to_string()),
        }
    }
}

impl From<app::services::registre::ErreurRegistre> for ErreurOutil {
    fn from(e: app::services::registre::ErreurRegistre) -> Self {
        use app::services::registre::ErreurRegistre;
        match e {
            ErreurRegistre::NonConfigure | ErreurRegistre::ServeurNonConfigure(_) => {
                ErreurOutil::Indisponible(e.to_string())
            }
            ErreurRegistre::Depot(d) => d.into(),
            ErreurRegistre::Horloge(m) => ErreurOutil::Technique(m),
        }
    }
}

impl From<app::services::cuisine::ErreurCuisine> for ErreurOutil {
    fn from(e: app::services::cuisine::ErreurCuisine) -> Self {
        use app::services::cuisine::ErreurCuisine;
        match e {
            ErreurCuisine::Saisie(m) => ErreurOutil::Saisie(m),
            ErreurCuisine::Registre(r) => r.into(),
        }
    }
}

impl From<app::services::site_web::ErreurSite> for ErreurOutil {
    fn from(e: app::services::site_web::ErreurSite) -> Self {
        use app::services::site_web::ErreurSite;
        match e {
            ErreurSite::Registre(r) => r.into(),
            autre => ErreurOutil::Saisie(autre.to_string()),
        }
    }
}

impl From<app::services::edition::ErreurSaisie> for ErreurOutil {
    fn from(e: app::services::edition::ErreurSaisie) -> Self {
        ErreurOutil::Saisie(e.0)
    }
}

impl From<app::services::jetons::ErreurJeton> for ErreurOutil {
    fn from(e: app::services::jetons::ErreurJeton) -> Self {
        use app::services::jetons::ErreurJeton;
        match e {
            ErreurJeton::Refuse => ErreurOutil::Refus(e.to_string()),
            autre => ErreurOutil::Technique(autre.to_string()),
        }
    }
}
