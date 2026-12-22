// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Refus du serveur vus du poste (F-SYN-02) : un lot trop gros est réduit puis passe, un refus
//! définitif suspend l'envoi sans bloquer la vente et reste visible de l'opérateur jusqu'à sa
//! relance ; le dernier accusé est copié hors de la base (TECH-NUM-01). Serveur simulé en mTLS,
//! sans PostgreSQL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "../../../crates/tilo-poste-noyau/tests/commun/mod.rs"]
mod commun;
mod commun_sync;

use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use commun::{Banc, POSTE, cb, codes_jet, fond};
use commun_sync::{ClesServeur, EtatSimule, Mode, Pki, client, ecouteur, routeur_simule, simule};
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_poste_noyau::ipc::EtatPoste;
use tilo_poste_noyau::{CatalogueReferentiel, PosteNoyau, TacheSync};
use tilo_referentiel::ParametresVente;

async fn attendre(p: &PosteNoyau, quoi: &str, cond: impl Fn(&EtatPoste) -> bool) {
    let debut = Instant::now();
    while !cond(&p.etat().unwrap()) {
        assert!(
            debut.elapsed() < Duration::from_secs(30),
            "délai dépassé ({quoi}) : {:?}",
            p.etat().unwrap()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Poste avec quelques ventes, synchronisé toutes les 50 ms avec un serveur simulé qui refuse
/// (413) les corps de plus de `limite` octets.
async fn poste_et_serveur(
    b: &Banc,
    mode: Mode,
    limite: usize,
) -> (PosteNoyau, TacheSync, EtatSimule) {
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    for _ in 0..6 {
        vendre(&p);
    }
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let etat = simule(cles);
    etat.lock().unwrap().mode = mode;
    let (ec, addr) = ecouteur().await;
    let routeur = routeur_simule(etat.clone()).layer(DefaultBodyLimit::max(limite));
    drop(commun_sync::demarrer(ec, pki.config_serveur(), routeur));
    let c = client(&pki, POSTE, addr, trousseau);
    let t = p.demarrer_synchronisation(c, Duration::from_millis(50));
    (p, t, etat)
}

fn vendre(p: &PosteNoyau) {
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lot_trop_gros_reduit_jusqu_a_passer() {
    let b = Banc::nouveau();
    // Un enregistrement (signatures comprises) pèse une dizaine de Ko : deux ou trois par lot.
    let (p, t, _) = poste_et_serveur(&b, Mode::Normal, 40_000).await;
    attendre(&p, "synchronisation par petits lots", |e| {
        e.en_ligne && e.en_attente_sync == 0
    })
    .await;
    assert!(p.etat().unwrap().sync_suspendue.is_none());
    t.arreter().await;
    let accuse = std::fs::read(b.dir.path().join(format!("dernier-accuse-{POSTE}.json"))).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&accuse).unwrap();
    assert!(v["seq"].as_u64().unwrap() >= 8, "{v}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enregistrement_seul_trop_gros_ne_boucle_pas() {
    let b = Banc::nouveau();
    let (p, t, _) = poste_et_serveur(&b, Mode::Normal, 1_000).await;
    attendre(&p, "suspension", |e| e.sync_suspendue.is_some()).await;
    vendre(&p);
    t.arreter().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refus_definitif_suspend_l_envoi_sans_bloquer_la_vente() {
    let b = Banc::nouveau();
    let (p, t, serveur) = poste_et_serveur(&b, Mode::Statut(422), usize::MAX).await;
    attendre(&p, "suspension", |e| e.sync_suspendue.is_some()).await;
    let n = serveur.lock().unwrap().requetes;
    // Dix périodes, et des ventes qui demandent chacune une synchronisation : aucun renvoi.
    for _ in 0..10 {
        vendre(&p);
        t.declencher();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(serveur.lock().unwrap().requetes, n);
    // Cause levée côté serveur, relance par l'opérateur.
    serveur.lock().unwrap().mode = Mode::Normal;
    t.relancer();
    attendre(&p, "reprise", |e| {
        e.sync_suspendue.is_none() && e.en_attente_sync == 0
    })
    .await;
    t.arreter().await;
    p.arreter().unwrap();
    drop(p);
    let codes = codes_jet(&b.relire(POSTE));
    assert_eq!(codes.iter().filter(|c| *c == "SYNC_ECHEC").count(), 1);
}

/// Poste bloqué (423) ou non enrôlé (403) sur les routes d'établissement, serveur trop ancien
/// (422 `NON_PRIS_EN_CHARGE`) : message clair, vente toujours possible.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refus_des_routes_d_etablissement_affiches_sans_bloquer_la_vente() {
    for (statut, attendu) in [(423, "poste bloqué"), (403, "non reconnu")] {
        let b = Banc::nouveau();
        let p = b.demarrer();
        p.connecter("OP-1", "1234").unwrap();
        p.ouvrir_session(fond()).unwrap();
        let pki = Pki::nouvelle();
        let trousseau = ClesServeur::nouvelles().trousseau();
        let (ec, addr) = ecouteur().await;
        let statut = StatusCode::from_u16(statut).unwrap();
        let routeur = Router::new().fallback(move || async move { (statut, "refus") });
        drop(commun_sync::demarrer(ec, pki.config_serveur(), routeur));
        let c = client(&pki, POSTE, addr, trousseau);
        let catalogue = CatalogueReferentiel::nouveau(ParametresVente {
            etablissement: "E01".to_owned(),
            territoire: TerritoireTva::Metropole,
            regime_defaut: RegimeConsommation::SurPlace,
            canal: Canal::Caisse,
        });
        p.synchroniser_referentiel(&c, &catalogue)
            .await
            .unwrap_err();
        let e = p.etat().unwrap().erreur_referentiel.unwrap();
        assert!(e.contains(attendu), "{e}");
        p.synchroniser_commandes_table(&c).await.unwrap_err();
        let e = p.commandes_table().unwrap().erreur.unwrap();
        assert!(e.contains(attendu), "{e}");
        vendre(&p);
    }
}
