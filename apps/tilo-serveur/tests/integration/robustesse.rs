// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vente en ligne face aux pannes, aux renvois et aux échéances (F-WEB-01 à F-WEB-04, F-SEC-08).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tilo_api_types::web::{CommandeCreeeDto, EtatCommandeDto, IssueSimuleeDto};
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::paiement::PaiementTentativeCanonV1;
use tilo_store_pg::suivi_web::NatureAlerte;
use tower::ServiceExt as _;

use crate::web::{Banc, SHOP1, h, transaction};

/// Phases scellées d'une transaction, avec leur motif.
async fn phases(b: &Banc, transaction_id: &str) -> Vec<(String, Option<String>)> {
    let source = SourceId::nouveau(SHOP1).unwrap();
    let mut e = b.depot.ecrire_source(&source).await.unwrap();
    let mut tout = Vec::new();
    loop {
        let page = e.lire_apres(tout.len() as u64).await.unwrap();
        if page.is_empty() {
            break;
        }
        tout.extend(page);
    }
    tout.iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::PAIEMENT_TENTATIVE)
        .map(|e| PaiementTentativeCanonV1::depuis_enregistrement(e).unwrap())
        .filter(|t| t.transaction_id == transaction_id)
        .map(|t| (t.phase.code().to_owned(), t.motif))
        .collect()
}

async fn natures(b: &Banc) -> Vec<(NatureAlerte, String)> {
    let alertes = b.depot.alertes_web("SHOP1").await.unwrap();
    alertes
        .into_iter()
        .map(|a| (a.nature, a.reference))
        .collect()
}

/// Exercice suivant non réglé : la commande est enregistrée, aucune page de paiement ne s'ouvre.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aucun_paiement_sans_exercice_regle() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    // Payée le dernier jour de l'exercice, connue le lendemain : vente impossible, alerte levée.
    b.a("2027-12-31T22:50:00.000Z");
    let c = b.commander("EN_LIGNE").await;
    let t = transaction(&c);
    b.prestataire.decider(t, IssueSimuleeDto::Accepter, None);
    b.a("2028-01-03T10:00:00.000Z");
    for _ in 0..2 {
        b.passer().await;
    }
    let scelle: Vec<_> = phases(&b, t).await.into_iter().map(|(p, _)| p).collect();
    assert_eq!(scelle, ["INITIEE", "ACCEPTEE"]);
    assert_eq!(
        natures(&b).await,
        [(NatureAlerte::PaiementSansIssue, t.to_owned())]
    );
    assert_eq!(
        b.suivre(&c).await.etat,
        EtatCommandeDto::EnPaiement,
        "payée : n'expire pas"
    );
    let tentatives = b.scelles("PAIEMENT_TENTATIVE").await;
    let (s, v) = b
        .envoyer("/v1/web/SHOP1/commandes", &b.demande("EN_LIGNE").await)
        .await;
    assert_eq!(
        (s, &v["paiement"]),
        (StatusCode::CREATED, &Value::Null),
        "{v}"
    );
    assert_eq!(b.scelles("PAIEMENT_TENTATIVE").await, tentatives);
}

/// Serveur arrêté huit jours avec un paiement accepté et un autre ouvert : la vente est honorée.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paiement_accepte_honore_apres_huit_jours() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let x = b.commander("EN_LIGNE").await;
    let _ouverte = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&x), IssueSimuleeDto::Accepter, None);
    b.a("2027-01-12T10:30:00.000Z");
    for _ in 0..3 {
        b.passer().await;
    }
    assert_eq!(b.suivre(&x).await.etat, EtatCommandeDto::Payee);
    assert_eq!(b.scelles("TICKET").await, 1);
}

/// Une issue inconnue n'est abandonnée qu'après une vraie relecture, et avec une alerte.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_inconnue_signalee_apres_relecture_seulement() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let payee = b.commander("EN_LIGNE").await;
    let muette = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&payee), IssueSimuleeDto::Accepter, None);
    b.prestataire.panne(true);
    for jour in ["2027-01-05T10:00:00.000Z", "2027-01-12T10:00:00.000Z"] {
        b.a(jour);
        b.passer().await;
    }
    assert_eq!(
        natures(&b).await,
        [],
        "prestataire injoignable : rien n'a été relu"
    );
    b.prestataire.panne(false);
    for _ in 0..3 {
        b.passer().await;
    }
    assert_eq!(b.suivre(&payee).await.etat, EtatCommandeDto::Payee);
    let alertes = natures(&b).await;
    assert!(
        alertes.contains(&(
            NatureAlerte::PaiementSansIssue,
            transaction(&muette).to_owned()
        )),
        "{alertes:?}"
    );
}

/// Panne du prestataire : une commande peut-être payée garde son créneau, une heure au plus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creneau_tenu_pendant_une_panne_une_heure_au_plus() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    b.prestataire.panne(true);
    for (instant, etat) in [
        ("2027-01-04T10:20:00.000Z", EtatCommandeDto::EnPaiement),
        ("2027-01-04T10:59:00.000Z", EtatCommandeDto::EnPaiement),
        ("2027-01-04T11:00:01.000Z", EtatCommandeDto::Expiree),
    ] {
        b.a(instant);
        b.passer().await;
        assert_eq!(b.suivre(&c).await.etat, etat, "{instant}");
    }
}

/// Renvoyer la commande n'ouvre pas plus de cinq paiements.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renvoi_soumis_a_la_limite_de_paiements() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let demande = b.demande("EN_LIGNE").await;
    let mut ouverts = Vec::new();
    for _ in 0..8 {
        let (_, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
        let Some(t) = v["paiement"]["transaction_id"].as_str() else {
            continue;
        };
        b.prestataire.decider(t, IssueSimuleeDto::Refuser, None);
        b.passer().await;
        ouverts.push(t.to_owned());
    }
    assert_eq!(ouverts.len(), 5, "{ouverts:?}");
}

/// Renvoi après un paiement accepté mais pas encore notifié : la vente est conclue, rien d'autre
/// ne s'ouvre.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renvoi_d_une_commande_payee_la_montre_payee() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let demande = b.demande("EN_LIGNE").await;
    let (_, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    let c: CommandeCreeeDto = serde_json::from_value(v).unwrap();
    b.prestataire
        .decider(transaction(&c), IssueSimuleeDto::Accepter, None);
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    assert_eq!((s, &v["paiement"]), (StatusCode::OK, &Value::Null), "{v}");
    assert_eq!(v["commande"]["etat"], "PAYEE");
}

/// Autre montant accepté : la veille se clôt dès minuit et la chaîne dit pourquoi (TECH-PAI-01).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn montant_different_ne_retient_pas_la_cloture() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    let t = transaction(&c);
    b.prestataire
        .decider(t, IssueSimuleeDto::Accepter, Some(c.commande.total_ttc - 1));
    b.passer().await;
    b.a("2027-01-04T23:00:30.000Z");
    b.passer().await;
    assert_eq!(b.scelles("CLOTURE").await, 1);
    let (_, v) = b
        .envoyer("/v1/web/SHOP1/commandes", &b.demande("EN_LIGNE").await)
        .await;
    assert!(v["paiement"]["transaction_id"].is_string(), "{v}");
    let scelle = phases(&b, t).await;
    let (phase, motif) = scelle.last().unwrap();
    assert_eq!((scelle.len(), phase.as_str()), (2, "INCONNUE"));
    let motif = motif.as_deref().unwrap();
    assert!(motif.contains("autre montant"), "{motif}");
}

/// SB-01 : le total montré au client est comparé, jamais facturé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn total_affiche_different_refuse() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let mut d = b.demande("AU_RETRAIT").await;
    let (_, panier) = b.envoyer("/v1/web/SHOP1/panier", &d).await;
    let total = panier["total_ttc"].as_i64().unwrap();
    d["total_affiche"] = json!(total - 1);
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &d).await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::CONFLICT, &json!("CARTE_CHANGEE"))
    );
    d["total_affiche"] = json!(total);
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &d).await;
    assert_eq!(
        (s, &v["commande"]["total_ttc"]),
        (StatusCode::CREATED, &json!(total))
    );
}

/// SB-12 : une saisie refusée ne compte pas comme une commande du visiteur.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn saisies_refusees_non_comptees() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    for faute in 0..8 {
        let mut d = b.demande("AU_RETRAIT").await;
        d["origine"] = json!("visiteur-1");
        match faute % 3 {
            0 => d["telephone"] = json!("abc"),
            1 => d["jeu_hash"] = json!("0".repeat(128)),
            _ => d["creneau_debut"] = json!("2027-01-04T10:07:00.000Z"),
        }
        let (s, _) = b.envoyer("/v1/web/SHOP1/commandes", &d).await;
        assert!(
            [StatusCode::CONFLICT, StatusCode::UNPROCESSABLE_ENTITY].contains(&s),
            "{faute} : {s}"
        );
    }
    let mut d = b.demande("AU_RETRAIT").await;
    d["origine"] = json!("visiteur-1");
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &d).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

/// Verrou de la chaîne gardé trop longtemps : 503, à réessayer, jamais une erreur interne.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chaine_occupee_a_reessayer() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&c), IssueSimuleeDto::Accepter, None);
    b.passer().await;
    let source = SourceId::nouveau(SHOP1).unwrap();
    let verrou = b.depot.ecrire_source(&source).await.unwrap();
    let (s, v) = b.avec_secret(Method::POST, &c, "/ticket").await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::SERVICE_UNAVAILABLE, &json!("OCCUPE"))
    );
    // Le suivi, lui, n'attend pas la chaîne.
    assert!(b.suivre(&c).await.ticket_disponible);
    drop(verrou);
    let (s, _) = b.avec_secret(Method::POST, &c, "/ticket").await;
    assert_eq!(s, StatusCode::OK);
}

/// Corps trop volumineux ou interrompu d'un site : refusé avant tout traitement (F-SEC-08).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn corps_des_sites_borne() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let r = Request::post("/v1/web/SHOP1/panier")
        .body(Body::from(vec![b' '; 65 * 1024]))
        .unwrap();
    let rep = b.app.clone().oneshot(r).await.unwrap();
    assert_eq!(rep.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let corps = rep.into_body().collect().await.unwrap().to_bytes();
    let v: Value = serde_json::from_slice(&corps).unwrap();
    assert_eq!(v["code"], "REQUETE");
    assert_eq!(b.maintenant(), h(crate::web::MATIN));
}
