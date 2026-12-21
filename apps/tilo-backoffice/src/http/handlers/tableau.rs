// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tableau de bord : CA par journée et par taux, calculé en Rust (`services::tableau`).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit};
use crate::services::registre::{Registre, maintenant};
use crate::services::tableau;

/// Période affichée (par défaut : les 30 derniers jours).
#[laravel::query]
pub struct Periode {
    /// Premier jour (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernier jour (`AAAA-MM-JJ`).
    pub au: Option<String>,
}

/// Durée de la période par défaut, en millisecondes (30 jours).
const TRENTE_JOURS_MS: i64 = 30 * 24 * 3600 * 1000;

/// Tableau de bord.
pub async fn show(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(periode): Query<Periode>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let (du, au) = bornes(&periode)?;
    let canons = registre.depot().canons_tickets(du, au).await?;
    let vue = tableau::calculer(&canons)?;
    Ok(inertia::render(
        "Tableau",
        props! { du => du.en_texte(), au => au.en_texte(), tableau => vue },
    ))
}

fn bornes(periode: &Periode) -> laravel::Result<(DateMetier, DateMetier)> {
    let maintenant = maintenant()?;
    let au = match periode.au.as_deref().map(DateMetier::depuis_texte) {
        Some(Ok(d)) => d,
        _ => date_de(maintenant)?,
    };
    let du = match periode.du.as_deref().map(DateMetier::depuis_texte) {
        Some(Ok(d)) => d,
        _ => date_de(Horodatage::depuis_ms_unix(
            maintenant.ms_unix().saturating_sub(TRENTE_JOURS_MS),
        )?)?,
    };
    Ok(if du <= au { (du, au) } else { (au, du) })
}

fn date_de(h: Horodatage) -> laravel::Result<DateMetier> {
    let texte = h.en_rfc3339();
    Ok(DateMetier::depuis_texte(
        texte.get(..10).unwrap_or_default(),
    )?)
}
