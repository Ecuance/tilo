// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tickets synchronisés sur le serveur : consultation **en lecture seule** (F-BO-01 ; aucune
//! route de modification ni de suppression, LEG-INALT-01), filtrée par source et par journée
//! commerciale. Droit `LECTURE_FISCALE` exigé. L'empreinte est recalculée à la relecture du
//! détail.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::handlers::{PAR_PAGE, Pagination, exiger_droit};
use crate::models::{Compte, Droit};
use crate::services::consultation;
use crate::services::registre::Registre;
use crate::services::vues;

/// Type d'enregistrement consulté.
const TYPE: &str = "TICKET";

/// Liste paginée.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(pagination): Query<Pagination>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let liste = consultation::page(
        registre.depot(),
        TYPE,
        &pagination.selection(),
        false,
        pagination.bornes(),
        |l| Some(consultation::ligne_ticket(l)),
    )
    .await?;
    Ok(inertia::render(
        "Tickets/Index",
        props! {
            elements => liste.elements,
            total => liste.total,
            page => pagination.page,
            par_page => PAR_PAGE,
            source => pagination.source(),
            filtres => pagination.filtres(),
        },
    ))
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
    let detail = vues::ticket(&enr).map_err(|e| laravel::Error::new(500, ErreurLecture(e)))?;
    let enregistrement = vues::enregistrement(&enr);
    Ok(inertia::render(
        "Tickets/Show",
        props! { detail, enregistrement },
    ))
}

/// Canon illisible (intégrité à vérifier).
#[derive(Debug, thiserror::Error)]
#[error("enregistrement illisible : {0}")]
pub struct ErreurLecture(String);
