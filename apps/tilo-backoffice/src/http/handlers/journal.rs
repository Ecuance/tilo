// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Journal des événements techniques (JET) synchronisé sur le serveur : consultation **en
//! lecture seule** et **filtrable** (F-FIS-04 : source, journées, code du catalogue, gravité ;
//! LEG-ARCH-05, TECH-ACCES-01). Aucune route de modification ni de suppression (LEG-INALT-01).
//! Droit `LECTURE_FISCALE` exigé. Le filtrage sur le contenu est fait en Rust sur le canon
//! décodé ; l'empreinte est recalculée au détail.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_fiscal::jet::CodeJet;

use crate::http::handlers::{PAR_PAGE, Pagination, exiger_droit, non_vide};
use crate::models::{Compte, Droit};
use crate::services::consultation::{self, FiltreJet};
use crate::services::registre::Registre;
use crate::services::vues;

/// Type d'enregistrement consulté.
const TYPE: &str = "JET";

/// Gravités du catalogue.
const GRAVITES: [&str; 3] = ["INFO", "ALERTE", "CRITIQUE"];

/// Liste paginée et filtrée.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(pagination): Query<Pagination>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let code = non_vide(pagination.code.as_deref());
    let filtre = FiltreJet {
        // Code inconnu du catalogue : aucun événement ne peut y correspondre (liste vide).
        codes: match code {
            None => Vec::new(),
            Some(c) => match CodeJet::depuis_nom(c) {
                Some(c) => vec![c],
                None => {
                    return Ok(rendu(&pagination, Vec::new(), 0, false));
                }
            },
        },
        gravite: non_vide(pagination.gravite.as_deref())
            .filter(|g| GRAVITES.contains(g))
            .map(str::to_owned),
    };
    let liste = consultation::page(
        registre.depot(),
        TYPE,
        &pagination.selection(),
        filtre.actif(),
        pagination.bornes(),
        |l| consultation::ligne_jet(l, &filtre),
    )
    .await?;
    Ok(rendu(
        &pagination,
        liste.elements,
        liste.total,
        liste.tronque,
    ))
}

fn rendu(
    pagination: &Pagination,
    elements: Vec<consultation::VueLigneJet>,
    total: u64,
    tronque: bool,
) -> Page {
    inertia::render(
        "Journal/Index",
        props! {
            elements,
            total,
            tronque,
            page => pagination.page,
            par_page => PAR_PAGE,
            source => pagination.source(),
            filtres => pagination.filtres(),
            codes => consultation::codes_jet(),
            gravites => GRAVITES,
        },
    )
}

/// Détail d'un enregistrement.
pub async fn show(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params((source, seq)): Params<(String, u64)>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let Some(enr) = registre.depot().lire_enregistrement(&source, seq).await? else {
        return Err(laravel::abort(404));
    };
    if enr.en_tete.type_enr.as_str() != TYPE {
        return Err(laravel::abort(404));
    }
    let detail = vues::jet(&enr).map_err(|e| laravel::Error::new(500, ErreurLecture(e)))?;
    let enregistrement = vues::enregistrement(&enr);
    Ok(inertia::render(
        "Journal/Show",
        props! { detail, enregistrement },
    ))
}

/// Canon illisible (intégrité à vérifier).
#[derive(Debug, thiserror::Error)]
#[error("enregistrement illisible : {0}")]
pub struct ErreurLecture(String);
