// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Carte (F-WEB-01) : prix à emporter du canal en ligne, sans article alcoolisé.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{calculer, indisponible, vue_panier};
use crate::affichage::{montant, quantite};
use crate::api::ApiVente;
use crate::session::Achat;

/// `GET /`
pub async fn show(api: Inject<dyn ApiVente>, session: Session) -> Page {
    let c = match api.carte().await {
        Ok(c) => c,
        Err(e) => return indisponible(&e),
    };
    let mut achat = Achat::lire(&session);
    let (panier, avis) = match calculer(&*api, &mut achat).await {
        Ok(p) => p,
        Err(e) => return indisponible(&e),
    };
    achat.garder(&session);
    let categories: Vec<Value> = c
        .carte
        .categories
        .iter()
        .filter_map(|cat| {
            let articles: Vec<Value> = c
                .carte
                .articles
                .iter()
                .filter(|a| a.categorie == cat.code)
                .map(|a| {
                    let q = achat.quantite(&a.code);
                    json!({
                        "code": a.code,
                        "libelle": a.libelle,
                        "prix": montant(a.pu_ttc),
                        "prix_barre": a.prix_barre.map(montant),
                        "prix_par_quantite": a
                            .prix_par_quantite
                            .iter()
                            .map(|p| {
                                format!("{} pour {}", quantite(p.quantite_min_milli), montant(p.total_ttc))
                            })
                            .collect::<Vec<_>>(),
                        "quantite": (q > 0).then(|| quantite(q)),
                    })
                })
                .collect();
            (!articles.is_empty())
                .then(|| json!({ "code": cat.code, "libelle": cat.libelle, "articles": articles }))
        })
        .collect();
    inertia::render(
        "Carte",
        props! {
            libelle => c.libelle,
            categories => categories,
            mention_allergenes => c.carte.mention_allergenes,
            panier => panier.as_ref().map(vue_panier),
            avis => avis,
        },
    )
}
