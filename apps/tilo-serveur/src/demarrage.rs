// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle de la base avant d'ouvrir le service (INA § 3.2 règle 3, § 3.8 ; I-INA-02, I-INA-04).
//!
//! En production, une anomalie est inscrite au JET de la chaîne serveur (`ANOMALIE_INTEGRITE`),
//! puis le démarrage est refusé (configuration, rôle trop puissant) ou le service s'ouvre en
//! **lecture seule** (schéma, trigger, droit, registre). En développement, elle est seulement
//! annoncée dans le journal : la base jetable d'une démonstration n'a pas à être protégée.

use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::demarrage::{RapportDemarrage, SuiteDemarrage};
use tilo_store_pg::{ChaineServeur, DepotPg};

/// Service à ouvrir après le contrôle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ouverture {
    /// Toutes les routes.
    Complete,
    /// Consultations seulement ([`crate::lecture_seule`]) : n'écrire dans aucune chaîne.
    LectureSeule,
}

/// Contrôle la base, puis applique la suite. À appeler avant toute écriture du démarrage.
pub async fn controler(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    production: bool,
    maintenant: Horodatage,
) -> Result<Ouverture, String> {
    match depot.controler_demarrage().await {
        Ok(r) => appliquer(depot, serveur, &r, production, maintenant).await,
        Err(e) if production => Err(format!(
            "contrôle de la base impossible (migrations passées ? voir `tilo-serveur migrer`) : {e}"
        )),
        Err(e) => {
            tracing::warn!(erreur = %e, "contrôle de la base impossible : refusé en production");
            Ok(Ouverture::Complete)
        }
    }
}

/// Suite d'un rapport de contrôle.
pub async fn appliquer(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    rapport: &RapportDemarrage,
    production: bool,
    maintenant: Horodatage,
) -> Result<Ouverture, String> {
    let Some(suite) = rapport.suite() else {
        return Ok(Ouverture::Complete);
    };
    if !production {
        for a in &rapport.anomalies {
            tracing::warn!(anomalie = %a, "base non conforme : tolérée en développement seulement");
        }
        return Ok(Ouverture::Complete);
    }
    for a in &rapport.anomalies {
        tracing::error!(anomalie = %a, nature = a.nature(), "base non conforme");
    }
    if let Err(e) = depot
        .inscrire_anomalies_demarrage(serveur, rapport, maintenant)
        .await
    {
        tracing::error!(erreur = %e, "anomalie non inscrite au JET");
    }
    match suite {
        SuiteDemarrage::RefuserDemarrage => {
            let motifs: Vec<String> = rapport.anomalies.iter().map(ToString::to_string).collect();
            Err(format!("base non conforme : {}", motifs.join(" ; ")))
        }
        SuiteDemarrage::BloquerEcritures => {
            tracing::error!("service ouvert en lecture seule jusqu'à intervention");
            Ok(Ouverture::LectureSeule)
        }
    }
}
