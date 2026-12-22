// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Textes obligatoires, accessibles avant l'achat (LEG-CAT-17 pour les allergènes).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use tilo_api_types::web::TextesSiteDto;

use super::indisponible;
use crate::api::ApiVente;

async fn page(
    api: &dyn ApiVente,
    titre: &'static str,
    texte: impl FnOnce(TextesSiteDto) -> String,
) -> Page {
    match api.carte().await {
        Ok(c) => inertia::render("Texte", props! { titre => titre, texte => texte(c.textes) }),
        Err(e) => indisponible(&e),
    }
}

/// `GET /mentions-legales`
pub async fn mentions(api: Inject<dyn ApiVente>) -> Page {
    page(&*api, "Mentions légales", |t| t.mentions_legales).await
}

/// `GET /conditions-de-vente`
pub async fn conditions(api: Inject<dyn ApiVente>) -> Page {
    page(&*api, "Conditions de vente", |t| t.conditions_vente).await
}

/// `GET /allergenes`
pub async fn allergenes(api: Inject<dyn ApiVente>) -> Page {
    page(&*api, "Allergènes", |t| t.information_allergenes).await
}
