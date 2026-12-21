// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! État des archives fiscales (F-FIS-08, AR § 11) : enregistrements `ARCHIVE` de la chaîne
//! `SRV-A` et événements JET de la procédure d'archivage (demande, dépôt, vérification, échec,
//! rétention, ré-horodatage). Lecture seule ; droit `LECTURE_FISCALE` exigé. Aucune archive n'est
//! produite ni purgée d'ici (outil `tilo-archivage`).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, LIMITE_MAX, Selection};

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit};
use crate::services::consultation::{self, FiltreJet};
use crate::services::registre::Registre;

/// Nombre maximal d'événements d'archivage affichés.
const MAX_EVENEMENTS: usize = 200;

/// Page des archives.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let depot = registre.depot();
    let archives = depot
        .lister_canons("ARCHIVE", &Selection::default(), LIMITE_MAX, 0)
        .await?;
    let filtre = FiltreJet {
        codes: consultation::codes_archivage(),
        gravite: None,
    };
    let jet: Vec<_> = depot
        .lister_canons("JET", &Selection::default(), LIMITE_BALAYAGE, 0)
        .await?
        .into_iter()
        .filter(|l| consultation::ligne_jet(l, &filtre).is_some())
        .collect();
    let vues = consultation::archives(&archives, &jet);
    let evenements: Vec<consultation::VueLigneJet> = jet
        .iter()
        .filter_map(|l| consultation::ligne_jet(l, &filtre))
        .take(MAX_EVENEMENTS)
        .collect();
    Ok(inertia::render(
        "Archives/Index",
        props! { archives => vues, evenements },
    ))
}
