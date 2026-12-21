// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! État de synchronisation des postes et des chaînes (F-ADM-07, F-SYN-04, F-BO-04) et rapport
//! « trous et anomalies » (F-BO-07 : chaque anomalie renvoie à son événement JET). Lecture
//! seule ; droit `LECTURE_FISCALE` exigé. Le statut est un indicateur (registre monotone, ADR
//! 0002) : la preuve reste la chaîne.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, Selection};

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit};
use crate::services::consultation::{self, CODES_ANOMALIES, FiltreJet, VueSource};
use crate::services::registre::{Registre, maintenant};

/// Seuil de retard par défaut (heures sans réception).
pub const SEUIL_HEURES_DEFAUT: u32 = 24;

/// Nombre maximal d'anomalies affichées.
const MAX_ANOMALIES: usize = 100;

/// Seuil de retard demandé.
#[laravel::query]
pub struct Seuil {
    /// Heures sans réception au-delà desquelles un poste est « en retard ».
    #[default = 24]
    #[validate(min_value(1), max_value(8760))]
    pub seuil_heures: u32,
}

/// Page de synchronisation.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(seuil): Query<Seuil>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let depot = registre.depot();
    let maintenant_ms = maintenant()?.ms_unix();
    let sources: Vec<VueSource> = depot
        .etats_sources()
        .await?
        .iter()
        .map(|e| consultation::source(e, maintenant_ms, i64::from(seuil.seuil_heures)))
        .collect();
    let filtre = FiltreJet {
        codes: CODES_ANOMALIES.to_vec(),
        gravite: None,
    };
    let anomalies: Vec<consultation::VueLigneJet> = depot
        .lister_canons("JET", &Selection::default(), LIMITE_BALAYAGE, 0)
        .await?
        .iter()
        .filter_map(|l| consultation::ligne_jet(l, &filtre))
        .take(MAX_ANOMALIES)
        .collect();
    let en_retard = sources
        .iter()
        .filter(|s| s.statut == "EN_RETARD" || s.statut == "BLOQUEE")
        .count();
    Ok(inertia::render(
        "Synchronisation/Index",
        props! { sources, anomalies, en_retard, seuil_heures => seuil.seuil_heures },
    ))
}
