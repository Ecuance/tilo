// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commandes du site remises par les postes (F-WEB-03, D-FON-03 b), par l'API.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tilo_api_types::web::{EtatCommandeDto, FileRetraitsDto, IssueSimuleeDto};
use tilo_fiscal::hachage::sha512;

use crate::web::Banc;

const FILE: &str = "/v1/etablissements/E01/commandes-retrait";
const P1: &str = "P-E01-P01";
const P2: &str = "P-E01-P02";

async fn agir(b: &Banc, poste: &str, id: &str, action: &Value) -> (StatusCode, Value) {
    b.appel(
        Some(poste),
        Method::POST,
        &format!("{FILE}/{id}/actions"),
        &[],
        serde_json::to_vec(action).unwrap(),
    )
    .await
}

fn encaisser(poste: &str, n: u64) -> Value {
    json!({"action": "ENCAISSER", "ticket": {
        "source_id": poste, "seq": n, "numero": format!("{}-{n:08}", &poste[2..]),
        "hash": sha512(&n.to_be_bytes()).en_hex(),
    }})
}

async fn file(b: &Banc, poste: &str) -> FileRetraitsDto {
    let (s, v) = b
        .appel(Some(poste), Method::GET, FILE, &[], Vec::new())
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    serde_json::from_value(v).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_a_retirer_visible_au_poste() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.enroler_poste(P1).await;
    let c = b.commander("AU_RETRAIT").await;
    b.commander("EN_LIGNE").await; // non payée : absente de la file
    let f = file(&b, P1).await;
    assert_eq!(f.commandes.len(), 1);
    let r = &f.commandes[0];
    assert_eq!(r.commande_id, c.commande.commande_id);
    assert_eq!(r.etat, EtatCommandeDto::PayeeARetirer);
    assert_eq!(r.total_ttc, c.commande.total_ttc);
    assert_eq!(r.nom.as_deref(), Some("Camille Durand"));
    assert_eq!(r.reservee_par, None);
    // Poste non enrôlé, d'un autre établissement, ou en formation : refusés.
    for id in [P2, "P-E02-P01", "F-E01-P01"] {
        let (s, _) = b.appel(Some(id), Method::GET, FILE, &[], Vec::new()).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{id}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_deja_payee_non_encaissable() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.enroler_poste(P1).await;
    let c = b.commander("EN_LIGNE").await;
    let id = &c.commande.commande_id;
    let t = &c.paiement.as_ref().unwrap().transaction_id;
    b.prestataire.decider(t, IssueSimuleeDto::Accepter, None);
    b.passer().await;
    for action in [json!({"action": "RESERVER"}), encaisser(P1, 3)] {
        let (s, v) = agir(&b, P1, id, &action).await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
    }
    let vendue = b.en_base(id).await.ticket;
    // Elle se remet, sans second ticket.
    let (s, v) = agir(&b, P1, id, &json!({"action": "REMETTRE"})).await;
    assert_eq!((s, &v["etat"]), (StatusCode::OK, &json!("RETIREE")));
    assert_eq!(b.en_base(id).await.ticket, vendue);
    assert!(file(&b, P1).await.commandes.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn double_encaissement_refuse() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.enroler_poste(P1).await;
    b.enroler_poste(P2).await;
    let c = b.commander("AU_RETRAIT").await;
    let id = &c.commande.commande_id;
    let reserver = json!({"action": "RESERVER"});
    assert_eq!(agir(&b, P1, id, &reserver).await.0, StatusCode::OK);
    assert_eq!(agir(&b, P2, id, &reserver).await.0, StatusCode::CONFLICT);
    assert_eq!(
        file(&b, P2).await.commandes[0].reservee_par.as_deref(),
        Some(P1)
    );
    // Un poste ne cite que ses propres tickets.
    let (s, _) = agir(&b, P1, id, &encaisser(P2, 3)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    for _ in 0..2 {
        let (s, v) = agir(&b, P1, id, &encaisser(P1, 3)).await;
        assert_eq!((s, &v["etat"]), (StatusCode::OK, &json!("RETIREE")));
    }
    let (s, v) = agir(&b, P2, id, &encaisser(P2, 8)).await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::CONFLICT, &json!("DOUBLE_ENCAISSEMENT"))
    );
    assert_eq!(b.en_base(id).await.ticket.unwrap().source_id, P1);
    assert_eq!(b.depot.alertes_web("SHOP1").await.unwrap().len(), 1);
}
