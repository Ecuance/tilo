//! Clôtures Z, M et A synchronisés sur le serveur : consultation **en lecture seule** (aucune route de
//! modification ni de suppression, LEG-INALT-01). L'empreinte de chaque enregistrement est
//! recalculée à la relecture.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::handlers::{PAR_PAGE, Pagination};
use crate::services::registre::Registre;
use crate::services::vues;

/// Type d'enregistrement consulté.
const TYPE: &str = "CLOTURE";

/// Liste paginée.
pub async fn index(
    registre: Inject<Registre>,
    Query(pagination): Query<Pagination>,
) -> laravel::Result<Page> {
    let source = pagination.source.as_deref().filter(|s| !s.is_empty());
    let depot = registre.depot();
    let lignes = depot
        .lister_enregistrements(TYPE, source, PAR_PAGE, pagination.decalage())
        .await?;
    let total = depot.compter_enregistrements(TYPE, source).await?;
    let elements: Vec<vues::VueResume> = lignes.iter().map(vues::resume).collect();
    Ok(inertia::render(
        "Clotures/Index",
        props! { elements, total, page => pagination.page, par_page => PAR_PAGE, source => source },
    ))
}

/// Détail d'un enregistrement.
pub async fn show(
    registre: Inject<Registre>,
    Params((source, seq)): Params<(String, u64)>,
) -> laravel::Result<Page> {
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
