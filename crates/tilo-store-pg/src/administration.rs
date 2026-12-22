// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! JET d'administration de la chaîne serveur (INA § 6.4.2, § 6.4.6) pour les actions faites
//! **hors du catalogue** par les outils d'administration (back-office, serveur MCP) : ouverture
//! et fermeture d'une session, connexion refusée, gestion des comptes et des rôles. L'événement est scellé et
//! doublement signé dans la chaîne `SRV-<etab>` comme tout JET serveur (TECH-JET-01), en ajout
//! seul ; seuls les codes de [`CODES_ADMINISTRATION`] sont acceptés, avec les détails exigés
//! par le catalogue (contrôlés au scellement). L'opérateur (compte et origine, par exemple
//! `MCP:<identifiant>`) est porté par le champ `operateur` de l'événement.

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::jet::{CodeJet, RefOperateur};
use tilo_fiscal::temps::Horodatage;

use crate::{ChaineServeur, DepotPg, ErreurDepot};

/// Codes JET qu'un outil d'administration peut inscrire directement.
pub const CODES_ADMINISTRATION: [CodeJet; 6] = [
    CodeJet::Connexion,
    CodeJet::Deconnexion,
    CodeJet::EchecConnexion,
    CodeJet::CompteVerrouille,
    CodeJet::SecretUtilisateurModifie,
    CodeJet::ParamModifie,
];

impl DepotPg {
    /// Inscrit un événement JET d'administration dans la chaîne serveur (transaction propre,
    /// verrou de tête), avec son opérateur. Refuse un code hors de [`CODES_ADMINISTRATION`].
    pub async fn journaliser_administration(
        &self,
        serveur: &ChaineServeur,
        code: CodeJet,
        operateur: Option<RefOperateur>,
        details: Vec<(&str, ValeurCanonique)>,
        maintenant: Horodatage,
    ) -> Result<EnregistrementScelle, ErreurDepot> {
        if !CODES_ADMINISTRATION.contains(&code) {
            return Err(ErreurDepot::Scellement(format!(
                "code JET {} non autorisé pour l'administration",
                code.nom()
            )));
        }
        let mut evenement = serveur.evenement(code, maintenant, details)?;
        evenement.operateur = operateur;
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        tx.commit().await?;
        tracing::info!(code = code.nom(), "JET d'administration inscrit");
        Ok(enr)
    }
}
