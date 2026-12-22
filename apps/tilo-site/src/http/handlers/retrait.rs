// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Créneau de retrait (F-WEB-03) : seuls les créneaux que le serveur propose peuvent être choisis.

use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};
use tilo_api_types::web::codes;

use super::{annoncer, indisponible, tracer};
use crate::affichage;
use crate::api::{ApiVente, ErreurApi};
use crate::session::Achat;

/// Jours proposés, aujourd'hui compris.
const JOURS: i64 = 7;

/// Jour demandé.
#[laravel::query]
pub struct Choix {
    jour: Option<String>,
}

/// Créneau choisi.
#[laravel::input]
#[validate(anyone)]
pub struct CreneauChoisi {
    #[validate(required, max_length(10))]
    jour: String,
    #[validate(required, max_length(40))]
    debut: String,
}

/// Prochains jours, à l'heure de Paris.
fn jours() -> Vec<Date> {
    let Some(aujourd_hui) = affichage::date_locale(laravel::now().timestamp()) else {
        return Vec::new();
    };
    (0..JOURS)
        .filter_map(|n| aujourd_hui.checked_add(n.days()).ok())
        .collect()
}

/// `GET /retrait`
pub async fn show(
    api: Inject<dyn ApiVente>,
    session: Session,
    Query(choix): Query<Choix>,
) -> Response {
    let achat = Achat::lire(&session);
    if achat.lignes.is_empty() {
        return Redirect::to("/panier").into_response();
    }
    let jours = jours();
    let demande = jours
        .iter()
        .copied()
        .find(|j| choix.jour.as_deref() == Some(j.to_string().as_str()));
    // Sans choix du client : le premier jour qui a un créneau.
    let essais = demande.map_or_else(|| jours.clone(), |j| vec![j]);
    let mut trouve = None;
    for j in essais {
        match api.creneaux(j.to_string()).await {
            Ok(c) => {
                let vide = c.creneaux.is_empty();
                if trouve.is_none() || !vide {
                    trouve = Some((j, c.creneaux));
                }
                if !vide {
                    break;
                }
            }
            Err(e) => return indisponible(&e).into_response(),
        }
    }
    let (jour, creneaux) = match trouve {
        Some((j, c)) => (Some(j), c),
        None => (None, Vec::new()),
    };
    let choisi = achat.creneau.map(|c| c.debut);
    let creneaux: Vec<Value> = creneaux
        .iter()
        .map(|c| {
            json!({
                "debut": c.debut,
                "libelle": affichage::heures(&c.debut, &c.fin),
                "choisi": choisi.as_deref() == Some(c.debut.as_str()),
            })
        })
        .collect();
    let jours: Vec<Value> = jours
        .iter()
        .map(|j| {
            json!({
                "valeur": j.to_string(),
                "libelle": affichage::jour(*j),
                "choisi": Some(*j) == jour,
            })
        })
        .collect();
    inertia::render(
        "Retrait",
        props! { jour => jour.map(|j| j.to_string()), jours => jours, creneaux => creneaux },
    )
    .into_response()
}

/// `POST /retrait`
pub async fn store(
    api: Inject<dyn ApiVente>,
    session: Session,
    Valid(choix): Valid<CreneauChoisi>,
) -> laravel::Result<Redirect> {
    let Some(jour) = jours()
        .into_iter()
        .map(|j| j.to_string())
        .find(|j| *j == choix.jour)
    else {
        annoncer("Ce jour n'est plus proposé : choisissez un autre créneau.")?;
        return Ok(Redirect::to("/retrait"));
    };
    let retour = format!("/retrait?jour={jour}");
    let creneaux = match api.creneaux(jour).await {
        Ok(c) => c.creneaux,
        Err(e) => {
            tracer(&e);
            annoncer(e.message())?;
            return Ok(Redirect::to(retour));
        }
    };
    let Some(creneau) = creneaux.into_iter().find(|c| c.debut == choix.debut) else {
        annoncer(
            ErreurApi::Refus {
                code: codes::CRENEAU_INDISPONIBLE.to_owned(),
                motif: String::new(),
            }
            .message(),
        )?;
        return Ok(Redirect::to(retour));
    };
    let mut achat = Achat::lire(&session);
    achat.creneau = Some(creneau);
    achat.garder(&session);
    Ok(Redirect::to("/coordonnees"))
}
