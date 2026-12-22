// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Pages et actions du site. Les montants arrivent calculés par le serveur ; ils partent vers le
//! navigateur déjà formatés.

pub mod carte;
pub mod commande;
pub mod paiement;
pub mod panier;
pub mod retrait;
pub mod suivi;
pub mod textes;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tilo_api_types::commandes_table::LigneCommandeTableDto;
use tilo_api_types::web::{CommandeSuivieDto, DemandePanierDto, PanierCalculeDto, codes};

use crate::affichage;
use crate::api::{ApiVente, ErreurApi};
use crate::session::Achat;

/// Message affiché en haut de la page suivante.
fn annoncer(message: impl Into<String>) -> laravel::Result<()> {
    inertia::flash("message", message.into())
}

/// Page affichée quand le serveur ne peut pas répondre : 503, message clair, panier conservé.
fn indisponible(erreur: &ErreurApi) -> Page {
    tracer(erreur);
    inertia::render("Indisponible", props! { message => erreur.message() })
        .with_status(StatusCode::SERVICE_UNAVAILABLE)
}

/// Trace technique d'un échec (jamais de secret ni de coordonnées dans [`ErreurApi`]).
fn tracer(erreur: &ErreurApi) {
    match erreur.code() {
        None => tracing::error!(%erreur, "serveur Tilo injoignable"),
        Some(_) => tracing::warn!(%erreur, "demande refusée par le serveur"),
    }
}

fn lignes(lignes: &[LigneCommandeTableDto]) -> Vec<Value> {
    lignes
        .iter()
        .map(|l| {
            json!({
                "code": l.code_article,
                "libelle": l.libelle,
                "quantite": affichage::quantite(l.quantite_milli),
                "prix": affichage::montant(l.pu_ttc),
                "total": affichage::montant(l.total_ttc),
                // Une promotion au total de la ligne ne se lit pas dans le prix unitaire.
                "promotion": l.total_ttc < l.pu_ttc.saturating_mul(l.quantite_milli) / 1000,
            })
        })
        .collect()
}

fn vue_panier(p: &PanierCalculeDto) -> Value {
    json!({
        "lignes": lignes(&p.lignes),
        "nombre": affichage::quantite(p.lignes.iter().map(|l| l.quantite_milli).sum()),
        "total": affichage::montant(p.total_ttc),
        "tva": affichage::montant(p.total_tva),
        "jeu_hash": p.jeu_hash,
        "total_affiche": p.total_ttc,
        "mention": p.mention,
    })
}

/// Total refusé à l'envoi et total d'aujourd'hui, à montrer avant une nouvelle confirmation.
fn vue_changement(achat: &Achat, p: &PanierCalculeDto) -> Option<Value> {
    let ancien = achat.total_refuse.filter(|t| *t != p.total_ttc)?;
    Some(json!({
        "ancien": affichage::montant(ancien),
        "nouveau": affichage::montant(p.total_ttc),
    }))
}

fn vue_creneau(c: &CommandeSuivieDto) -> String {
    affichage::creneau(&c.creneau.debut, &c.creneau.fin)
}

/// Panier calculé par le serveur, et avis au client. `None` : panier vide. Un article sorti de la
/// carte est ôté de l'achat, et l'avis le dit : à charge de l'appelant de garder l'achat.
async fn calculer(
    api: &dyn ApiVente,
    achat: &mut Achat,
) -> Result<(Option<PanierCalculeDto>, Option<String>), ErreurApi> {
    if achat.lignes.is_empty() {
        return Ok((None, None));
    }
    let demande = |a: &Achat| DemandePanierDto {
        lignes: a.lignes.clone(),
    };
    let refus = match api.panier(demande(achat)).await {
        Ok(p) => return Ok((Some(p), None)),
        Err(e) if e.code() == Some(codes::SAISIE) => e,
        Err(e) => return Err(e),
    };
    let carte = api.carte_a_jour().await?.carte;
    let avant = achat.lignes.len();
    achat
        .lignes
        .retain(|l| carte.articles.iter().any(|a| a.code == l.code_article));
    let avis = match avant - achat.lignes.len() {
        0 => return Err(refus),
        1 => "Un article n'est plus proposé : il a été retiré de votre panier.".to_owned(),
        n => format!("{n} articles ne sont plus proposés : ils ont été retirés de votre panier."),
    };
    if achat.lignes.is_empty() {
        return Ok((None, Some(avis)));
    }
    Ok((Some(api.panier(demande(achat)).await?), Some(avis)))
}
