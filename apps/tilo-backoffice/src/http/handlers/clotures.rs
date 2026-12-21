// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clôtures Z, M et d'exercice synchronisées sur le serveur, et derniers **grands totaux
//! perpétuels** : consultation **en lecture seule** (F-BO-03, LEG-CLOT-04 ; aucune route de
//! modification ni de suppression, LEG-INALT-01). Droit `LECTURE_FISCALE` exigé. Les totaux sont
//! lus dans les clôtures signées, jamais recalculés ; l'empreinte est recalculée au détail.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, Selection};

use crate::http::handlers::{PAR_PAGE, Pagination, exiger_droit, non_vide};
use crate::models::{Compte, Droit};
use crate::services::consultation;
use crate::services::registre::Registre;
use crate::services::vues;

/// Type d'enregistrement consulté.
const TYPE: &str = "CLOTURE";

/// Liste paginée (filtre de niveau `J`, `M`, `A` appliqué en Rust sur le canon).
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(pagination): Query<Pagination>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let niveau = non_vide(pagination.niveau.as_deref()).filter(|n| ["J", "M", "A"].contains(n));
    let depot = registre.depot();
    let liste = consultation::page(
        depot,
        TYPE,
        &pagination.selection(),
        niveau.is_some(),
        pagination.bornes(),
        |l| consultation::ligne_cloture(l, niveau),
    )
    .await?;
    // Derniers grands totaux perpétuels (toutes périodes, source filtrée le cas échéant).
    let recentes = depot
        .lister_canons(
            TYPE,
            &Selection {
                source: pagination.source(),
                ..Selection::default()
            },
            LIMITE_BALAYAGE,
            0,
        )
        .await?;
    let perpetuels = consultation::perpetuels(&recentes);
    Ok(inertia::render(
        "Clotures/Index",
        props! {
            elements => liste.elements,
            total => liste.total,
            tronque => liste.tronque,
            page => pagination.page,
            par_page => PAR_PAGE,
            source => pagination.source(),
            filtres => pagination.filtres(),
            perpetuels,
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
    let detail = vues::cloture(&enr).map_err(|e| laravel::Error::new(500, ErreurLecture(e)))?;
    let enregistrement = vues::enregistrement(&enr);
    Ok(inertia::render(
        "Clotures/Show",
        props! { detail, enregistrement },
    ))
}

/// Canon illisible (intégrité à vérifier).
#[derive(Debug, thiserror::Error)]
#[error("enregistrement illisible : {0}")]
pub struct ErreurLecture(String);
