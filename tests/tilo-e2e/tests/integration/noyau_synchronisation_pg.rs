// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bout en bout : ventes hors ligne (serveur injoignable : la vente n'est jamais bloquée, JET
//! `HORS_LIGNE`), puis reprise réseau avec un `tilo-serveur` réel sur PostgreSQL en mTLS :
//! la tâche de fond envoie l'outbox, vérifie chaque accusé signé, l'enregistre en ajout seul,
//! journalise `EN_LIGNE` ; la tête du serveur rejoint celle du poste. Ignoré sans
//! TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use commun::*;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P384_SHA384,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::JeuSignataires;
use tilo_store_local::{FileEnvoi as _, OptionsOuverture, StoreLocal};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

const SERVEUR: &str = "SRV-E01";

struct Autorite {
    params: CertificateParams,
    cle: KeyPair,
    der: CertificateDer<'static>,
}

fn params(sans: Vec<String>, cn: &str) -> CertificateParams {
    let mut p = CertificateParams::new(sans).unwrap();
    p.distinguished_name.push(DnType::CommonName, cn);
    p.key_identifier_method = KeyIdMethod::Sha512;
    p
}

impl Autorite {
    fn nouvelle(nom: &str) -> Self {
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let mut p = params(Vec::new(), nom);
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let der = p.self_signed(&cle).unwrap().der().clone();
        Autorite {
            params: p,
            cle,
            der,
        }
    }

    fn racines(&self) -> RootCertStore {
        let mut r = RootCertStore::empty();
        r.add(self.der.clone()).unwrap();
        r
    }

    fn emettre(
        &self,
        cn: &str,
        sans: Vec<String>,
    ) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let issuer = Issuer::from_params(&self.params, &self.cle);
        let cert = params(sans, cn).signed_by(&cle, &issuer).unwrap();
        (
            vec![cert.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cle.serialize_der())),
        )
    }
}

async fn base_neuve() -> Option<(DepotPg, String)> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_poste_noyau_{}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url_test = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url_test).await.unwrap();
    depot.migrer().await.unwrap();
    Some((depot, url_test))
}

/// Attend une condition sur l'état du poste (la tâche de fond travaille en parallèle).
async fn attendre(
    p: &tilo_poste_noyau::PosteNoyau,
    quoi: &str,
    cond: impl Fn(&tilo_poste_noyau::ipc::EtatPoste) -> bool,
) {
    let debut = Instant::now();
    loop {
        let e = p.etat().unwrap();
        if cond(&e) {
            return;
        }
        assert!(
            debut.elapsed() < Duration::from_secs(60),
            "délai dépassé ({quoi}) : {e:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// TECH-STO-06 : ventes hors ligne, puis synchronisation complète et sans trou.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ventes_hors_ligne_puis_reprise_et_synchronisation_pg() {
    let Some((depot, url_test)) = base_neuve().await else {
        return;
    };
    let b = Banc::nouveau();
    let source = SourceId::nouveau(POSTE).unwrap();

    // Serveur : chaîne propre (accusés), enrôlement du poste avec ses clés publiques.
    let (pq_srv, cl_srv) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let id_srv = SourceId::nouveau(SERVEUR).unwrap();
    let mut trousseau = Trousseau::new();
    trousseau
        .ajouter(CleVerification::depuis_signataire(
            &pq_srv,
            Some(id_srv.clone()),
        ))
        .unwrap();
    trousseau
        .ajouter(CleVerification::depuis_signataire(
            &cl_srv,
            Some(id_srv.clone()),
        ))
        .unwrap();
    let serveur = ChaineServeur::nouvelle(
        id_srv.clone(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        pq_srv,
        cl_srv,
        version("0.1.0"),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: source.clone(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: b.signataires.pq().spki_der().to_vec(),
            spki_cl: b.signataires.cl().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();

    // PKI mTLS ; adresse réservée puis libérée : le serveur est d'abord injoignable.
    let ca_serveur = Autorite::nouvelle("Tilo CA serveur (test)");
    let ca_postes = Autorite::nouvelle("Tilo CA postes (test)");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = ecouteur.local_addr().unwrap();
    drop(ecouteur);
    let (chaine_poste, cle_poste) = ca_postes.emettre(POSTE, Vec::new());
    let tls = tilo_tls::config_client(ca_serveur.racines(), chaine_poste, cle_poste).unwrap();
    let mut config = ConfigSync::nouvelle(&format!("https://{addr}"), id_srv, trousseau);
    config.taille_lot = 3;
    config.tentatives_max = 1;
    config.delai_initial = Duration::from_millis(20);
    config.delai_max = Duration::from_millis(100);
    config.delai_requete = Duration::from_secs(10);
    let client = ClientSync::nouveau(config.clone(), tls.clone()).unwrap();
    let client_apres_z = ClientSync::nouveau(config, tls).unwrap();

    let p = b.demarrer();
    let tache = p.demarrer_synchronisation(client, Duration::from_millis(100));

    // Ventes hors ligne : jamais bloquées.
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    for _ in 0..4 {
        p.ajouter_ligne("CAFE", 2000).unwrap();
        let t = p.valider(&[cb(500)]).unwrap();
        assert!(t.hors_ligne);
    }
    attendre(&p, "passage hors ligne", |e| {
        !e.en_ligne && e.derniere_erreur_sync.is_some()
    })
    .await;
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.valider(&[esp(500)]).unwrap();
    assert!(p.etat().unwrap().en_attente_sync > 5);

    // Reprise : le serveur réel écoute sur l'adresse attendue.
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: Arc::new(depot),
        serveur: Arc::new(serveur),
        exiger_mtls: true,
    });
    let (chaine_srv, cle_srv) = ca_serveur.emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
    let config_srv =
        Arc::new(tilo_tls::config_serveur(chaine_srv, cle_srv, ca_postes.racines()).unwrap());
    let ecouteur = tokio::net::TcpListener::bind(addr).await.unwrap();
    let depot_test = DepotPg::connecter(&url_test).await.unwrap();
    let _srv = tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, config_srv, routeur, std::future::pending())
            .await
            .unwrap();
    });
    tache.declencher();
    attendre(&p, "synchronisation complète", |e| {
        e.en_ligne && e.en_attente_sync == 0 && e.derniere_erreur_sync.is_none()
    })
    .await;
    // Vente après la reprise : en ligne, synchronisée à son tour.
    p.ajouter_ligne("CAFE", 1000).unwrap();
    assert!(!p.valider(&[cb(250)]).unwrap().hors_ligne);
    tache.declencher();
    attendre(&p, "nouvelle vente synchronisée", |e| {
        e.en_attente_sync == 0
    })
    .await;

    // L'accusé est visible (en_attente_sync = 0) un instant avant que la tâche consigne le bilan
    // de son cycle : l'arrêt attend la fin de ce cycle, sans quoi le Z pourrait passer avant.
    tache.arreter().await;
    // Z : il est précédé du SYNC_OK des acquittements en attente (D-INA-09).
    p.cloture_z(None).unwrap();
    let tache = p.demarrer_synchronisation(client_apres_z, Duration::from_millis(100));
    attendre(&p, "Z synchronisé", |e| e.en_attente_sync == 0).await;
    let etat = p.etat().unwrap();
    let tete = depot_test.tete(&source).await.unwrap().unwrap();
    assert_eq!(tete.dernier_seq, etat.reel.tete.seq);
    assert!(!tete.bloquee);
    tache.arreter().await;
    p.arreter().unwrap();
    drop(p);

    // Poste : accusés en ajout seul, JET de transition, journal conforme.
    let store = StoreLocal::ouvrir(
        &b.chemin(POSTE),
        tilo_fiscal::domaine::Mode::Reel,
        OptionsOuverture::default(),
    )
    .unwrap();
    assert_eq!(
        store
            .dernier_acquitte(&source)
            .unwrap()
            .map(|(s, _)| s.get()),
        Some(etat.reel.tete.seq)
    );
    drop(store);
    let enrs = b.relire(POSTE);
    let codes = codes_jet(&enrs);
    assert!(codes.iter().any(|c| c == "HORS_LIGNE"), "{codes:?}");
    assert!(codes.iter().any(|c| c == "EN_LIGNE"), "{codes:?}");
    // SYNC_OK agrégé : un au premier acquittement (puis au plus un par heure), un avant le Z ;
    // aucun pour les cycles vides ni pour l'acquittement du SYNC_OK lui-même.
    let sync_ok: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| *c == "SYNC_OK")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(sync_ok.len(), 2, "{codes:?}");
    let z = codes.iter().position(|c| c == "CLOTURE_EFFECTUEE").unwrap();
    assert!(sync_ok[1] < z, "{codes:?}");
    let premier = jets(&enrs)
        .into_iter()
        .find(|e| e.code.nom() == "SYNC_OK")
        .unwrap();
    for cle in ["lots", "seq_de", "seq_a", "dernier_ack"] {
        assert!(premier.details.contains_key(cle), "{cle}");
    }
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}
