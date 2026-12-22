// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tableau de bord : CA par journée et par taux, calculé en Rust (`services::tableau`).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::consultation::JOURS_AGREGES_MAX;

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit};
use crate::services::registre::{Registre, maintenant};
use crate::services::{consultation, tableau};

/// Période affichée (par défaut : les 30 derniers jours).
#[laravel::query]
pub struct Periode {
    /// Premier jour (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernier jour (`AAAA-MM-JJ`).
    pub au: Option<String>,
}

/// Tableau de bord. Une période trop longue est refusée : elle ferait relire tous les tickets.
pub async fn show(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(periode): Query<Periode>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let (du, au) = tableau::bornes(
        consultation::date(periode.du.as_deref()),
        consultation::date(periode.au.as_deref()),
        maintenant()?,
    )?;
    let (vue, refus) = match registre.depot().agreger_tickets(du, au).await {
        Ok(a) => (Some(tableau::vue(&a)?), None),
        Err(ErreurDepot::PeriodeRefusee(jours)) => (
            None,
            Some(format!(
                "Période de {jours} jours : {JOURS_AGREGES_MAX} au plus. Pour une durée plus \
                 longue, voir les clôtures mensuelles et d'exercice."
            )),
        ),
        Err(e) => return Err(e.into()),
    };
    Ok(inertia::render(
        "Tableau",
        props! { du => du.en_texte(), au => au.en_texte(), tableau => vue, refus },
    ))
}
