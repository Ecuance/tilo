// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contexte d'un appel d'outil : identité relue à chaque appel (révocation, désactivation et
//! changement de rôle pris en compte immédiatement), politique MCP et services du back-office.

use std::sync::Arc;

use app::models::Droit;
use app::services::jetons::Identite;
use app::services::registre::Registre;
use laravel::prelude::Inject;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::jet::RefOperateur;

use crate::archivage::Archivage;
use crate::config::{Autorisation, ConfigMcp};
use crate::erreurs::ErreurOutil;

/// Origine inscrite au JET et dans les journaux techniques pour toute action de l'agent.
pub const ORIGINE: &str = "MCP";

/// Contexte d'un appel.
#[derive(Clone)]
pub struct Contexte {
    /// Compte et jeton authentifiés.
    pub identite: Identite,
    /// Politique du serveur MCP.
    pub config: Arc<ConfigMcp>,
    /// Production d'archives.
    pub archivage: Arc<dyn Archivage>,
}

impl Contexte {
    /// Refuse un droit manquant (compte ou rôle plafond du jeton).
    pub fn exiger(&self, droit: Droit) -> Result<(), ErreurOutil> {
        if self.identite.a_droit(droit) {
            Ok(())
        } else {
            tracing::info!(
                compte = %self.identite.compte.identifiant,
                droit = droit.code(),
                "outil MCP refusé : droit manquant"
            );
            Err(ErreurOutil::Refus(format!(
                "droit {} manquant (compte {}, rôle plafond du jeton {})",
                droit.code(),
                self.identite.compte.role,
                self.identite.jeton.role
            )))
        }
    }

    /// Droits du back-office pour l'édition du catalogue (`exiger_gestionnaire` : gestion du
    /// catalogue et validation des paramètres fiscaux).
    pub fn exiger_gestionnaire(&self) -> Result<(), ErreurOutil> {
        self.exiger(Droit::CatalogueGerer)?;
        self.exiger(Droit::ParamFiscalValider)
    }

    /// Refuse une capacité que l'exploitant n'a pas autorisée.
    pub fn exiger_autorisation(
        &self,
        autorisation: Autorisation,
        variable: &str,
    ) -> Result<(), ErreurOutil> {
        if autorisation == Autorisation::Autorisee {
            Ok(())
        } else {
            Err(ErreurOutil::Refus(format!(
                "capacité désactivée pour l'agent ({variable} ≠ AUTORISEE) : à faire par un \
                 humain au back-office"
            )))
        }
    }

    /// Auteur inscrit au JET : `MCP:<identifiant>`.
    #[must_use]
    pub fn auteur(&self) -> String {
        format!("{ORIGINE}:{}", self.identite.compte.identifiant)
    }

    /// Auteur structuré inscrit dans la chaîne fiscale (LEG-INALT-02) : compte de service, son
    /// rôle, origine `MCP:<identifiant>`, sans second facteur (jeton de service non interactif,
    /// D-MCP-01).
    pub fn auteur_action(&self) -> Result<AuteurAction, ErreurOutil> {
        let compte = &self.identite.compte;
        AuteurAction::nouveau(
            &compte.identifiant,
            &compte.role,
            OrigineAction::Mcp(compte.identifiant.clone()),
            false,
        )
        .map_err(|e| ErreurOutil::Refus(format!("auteur MCP invalide : {e}")))
    }

    /// Opérateur des événements JET d'administration.
    #[must_use]
    pub fn operateur(&self) -> RefOperateur {
        RefOperateur {
            id: self.identite.compte.identifiant.clone(),
            nom_affiche: self.auteur(),
        }
    }
}

/// Registre fiscal du back-office (service singleton de l'application).
pub async fn registre() -> Result<Inject<Registre>, ErreurOutil> {
    laravel::resolve::<Registre>()
        .await
        .map_err(ErreurOutil::from)
}

/// Exige une confirmation explicite pour une action irréversible (publication, archivage).
pub fn exiger_confirmation(confirmer: Option<bool>, action: &str) -> Result<(), ErreurOutil> {
    if confirmer == Some(true) {
        Ok(())
    } else {
        Err(ErreurOutil::Confirmation(format!(
            "{action} : action irréversible (ajout seul), relancer avec confirmer = true après \
             relecture"
        )))
    }
}
