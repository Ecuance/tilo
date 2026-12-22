// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Panier : quantités gardées dans la session, montants calculés par le serveur.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use super::{annoncer, calculer, indisponible, vue_changement, vue_panier};
use crate::api::ApiVente;
use crate::session::Achat;

/// Geste du client sur une ligne.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Enum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Action {
    /// Une pièce de plus.
    Ajouter,
    /// Une pièce de moins.
    Retirer,
    /// Toute la ligne.
    Supprimer,
}

/// Page d'où part le geste.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Enum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Retour {
    /// Carte.
    Carte,
    /// Panier.
    Panier,
}

/// Geste sur le panier.
#[laravel::input]
#[validate(anyone)]
pub struct Geste {
    #[validate(required, max_length(64))]
    article: String,
    action: Action,
    retour: Retour,
}

/// `GET /panier`
pub async fn show(api: Inject<dyn ApiVente>, session: Session) -> Page {
    let mut achat = Achat::lire(&session);
    let (panier, avis) = match calculer(&*api, &mut achat).await {
        Ok(p) => p,
        Err(e) => return indisponible(&e),
    };
    achat.garder(&session);
    inertia::render(
        "Panier",
        props! {
            changement => panier.as_ref().and_then(|p| vue_changement(&achat, p)),
            panier => panier.as_ref().map(vue_panier),
            avis => avis,
        },
    )
}

/// `POST /panier`
pub async fn store(session: Session, Valid(geste): Valid<Geste>) -> laravel::Result<Redirect> {
    let mut achat = Achat::lire(&session);
    let admis = match geste.action {
        Action::Ajouter => achat.ajouter(&geste.article, 1),
        Action::Retirer => achat.ajouter(&geste.article, -1),
        Action::Supprimer => {
            achat.retirer(&geste.article);
            true
        }
    };
    if !admis {
        annoncer(
            "Ce panier est complet : 99 pièces par article et 60 articles différents au plus.",
        )?;
    }
    // Le client a changé son panier : l'ancien total ne se compare plus à rien.
    achat.total_refuse = None;
    achat.garder(&session);
    Ok(Redirect::to(match geste.retour {
        Retour::Carte => "/",
        Retour::Panier => "/panier",
    }))
}
