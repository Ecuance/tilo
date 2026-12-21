// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Client de synchronisation contre un serveur mTLS simulé (sans PostgreSQL) : envoi ordonné,
//! accusé signé vérifié, accusé falsifié refusé, 409, erreurs typées, coupure et reprise, refus
//! mTLS (MS § 7.1-7.3, ADR 0001).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "commun_sync/mod.rs"]
mod commun;

use std::sync::Arc;
use std::time::Duration;

use commun::*;
use rustls::crypto::aws_lc_rs;
use tilo_fiscal::accuse::ErreurAccuse;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_sync::{ClientSync, ErreurSync, FileEnvoi, FileMemoire};

const POSTE: &str = "P-E01-P03";

fn file_et_poste(n: usize) -> (FileMemoire, Poste) {
    let mut poste = Poste::nouveau(POSTE, Empreinte512::depuis_octets([7; 64]));
    let file = FileMemoire::nouvelle(poste.source.clone());
    poste.vendre(&file, n);
    (file, poste)
}

#[tokio::test]
async fn synchronisation_ordonnee_accuses_verifies_et_idempotence() {
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let etat = simule(cles);
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(e, pki.config_serveur(), routeur_simule(etat.clone()));
    let (file, _) = file_et_poste(7);
    let client = client(&pki, POSTE, addr, trousseau);

    let bilan = client.synchroniser(&file).await.unwrap();
    assert_eq!(
        (bilan.lots, bilan.seq_de, bilan.seq_a),
        (3, Some(1), Some(7))
    );
    assert_eq!(file.dernier_acquitte().unwrap(), 7);
    let accuses = file.accuses().unwrap();
    let plages: Vec<_> = accuses
        .iter()
        .map(|(_, a)| (a.de_seq.get(), a.a_seq.get()))
        .collect();
    assert_eq!(plages, [(1, 3), (4, 6), (7, 7)]);
    assert!(accuses.iter().all(|(e, _)| e.signatures.len() == 2));
    assert_eq!(etat.lock().unwrap().tete, 7);

    // Rien à envoyer : aucune requête.
    let avant = etat.lock().unwrap().requetes;
    assert_eq!(client.synchroniser(&file).await.unwrap().lots, 0);
    assert_eq!(etat.lock().unwrap().requetes, avant);
}

#[tokio::test]
async fn accuse_falsifie_refuse_et_non_enregistre() {
    for mode in [Mode::Imposteur, Mode::TeteAlteree] {
        let pki = Pki::nouvelle();
        let cles = ClesServeur::nouvelles();
        let trousseau = cles.trousseau();
        let etat = simule(cles);
        etat.lock().unwrap().mode = mode;
        let (e, addr) = ecouteur().await;
        let _srv = demarrer(e, pki.config_serveur(), routeur_simule(etat.clone()));
        let (file, _) = file_et_poste(2);
        let erreur = client(&pki, POSTE, addr, trousseau)
            .synchroniser(&file)
            .await
            .unwrap_err();
        match (mode, &erreur) {
            (Mode::Imposteur, ErreurSync::AccuseInvalide(ErreurAccuse::CleNonAutorisee { .. }))
            | (Mode::TeteAlteree, ErreurSync::AccuseInvalide(ErreurAccuse::Incoherent(_))) => {}
            _ => panic!("{mode:?} : {erreur:?}"),
        }
        assert_eq!(file.dernier_acquitte().unwrap(), 0, "{mode:?}");
        assert!(file.accuses().unwrap().is_empty(), "{mode:?}");
    }
}

#[tokio::test]
async fn trou_cote_serveur_renvoi_depuis_l_attendu() {
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let (file, mut poste) = file_et_poste(7);
    let (e, addr) = ecouteur().await;
    let srv = demarrer(e, pki.config_serveur(), routeur_simule(simule(cles)));
    client(&pki, POSTE, addr, trousseau)
        .synchroniser(&file)
        .await
        .unwrap();
    srv.abort();

    // Serveur « restauré » sans la chaîne du poste : 409 attendu 1, renvoi depuis 1.
    let restaure = simule(ClesServeur {
        id: SourceId::nouveau(SERVEUR).unwrap(),
        pq: SignataireMlDsa87::generer().unwrap(),
        cl: SignataireEcdsaP384::generer().unwrap(),
    });
    let trousseau_restaure = restaure.lock().unwrap().cles.trousseau();
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(e, pki.config_serveur(), routeur_simule(restaure.clone()));
    poste.vendre(&file, 2);
    let bilan = client(&pki, POSTE, addr, trousseau_restaure)
        .synchroniser(&file)
        .await
        .unwrap();
    assert_eq!(bilan.renvois, 1);
    assert_eq!(bilan.seq_a, Some(9));
    assert_eq!(restaure.lock().unwrap().tete, 9);
    assert_eq!(file.dernier_acquitte().unwrap(), 9);
}

#[tokio::test]
async fn refus_du_serveur_erreurs_typees() {
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let etat = simule(cles);
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(e, pki.config_serveur(), routeur_simule(etat.clone()));
    let (file, _) = file_et_poste(2);
    let client = client(&pki, POSTE, addr, trousseau);
    for (statut, attendu) in [
        (422, "LotRefuse"),
        (423, "SourceBloquee"),
        (404, "SourceInconnue"),
    ] {
        etat.lock().unwrap().mode = Mode::Statut(statut);
        let erreur = client.synchroniser(&file).await.unwrap_err();
        let ok = match &erreur {
            ErreurSync::LotRefuse { .. } => attendu == "LotRefuse",
            ErreurSync::SourceBloquee => attendu == "SourceBloquee",
            ErreurSync::SourceInconnue => attendu == "SourceInconnue",
            _ => false,
        };
        assert!(ok, "{statut} : {erreur:?}");
    }
    assert_eq!(file.dernier_acquitte().unwrap(), 0);
}

#[tokio::test]
async fn coupure_reseau_et_reprise_avec_backoff() {
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let etat = simule(cles);
    let (file, mut poste) = file_et_poste(4);

    // Panne passagère (503) : nouvelles tentatives puis succès.
    etat.lock().unwrap().pannes = 3;
    let (e, addr) = ecouteur().await;
    let srv = demarrer(e, pki.config_serveur(), routeur_simule(etat.clone()));
    let client = Arc::new(client(&pki, POSTE, addr, trousseau));
    let bilan = client.synchroniser(&file).await.unwrap();
    assert_eq!(bilan.tentatives_reprises, 3);
    assert_eq!(file.dernier_acquitte().unwrap(), 4);

    // Coupure : le serveur s'arrête (connexions coupées), les ventes continuent hors ligne.
    srv.abort();
    let _ = srv.await;
    poste.vendre(&file, 5);
    let file = Arc::new(file);
    let tache = {
        let (client, file) = (client.clone(), file.clone());
        tokio::spawn(async move { client.synchroniser(file.as_ref()).await })
    };
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        !tache.is_finished(),
        "le client attend le retour du serveur"
    );
    // Retour du serveur sur la même adresse, même état.
    let e = tokio::net::TcpListener::bind(addr).await.unwrap();
    let _srv = demarrer(e, pki.config_serveur(), routeur_simule(etat.clone()));
    let bilan = tache.await.unwrap().unwrap();
    // Selon la pile TCP (Windows réessaie le SYN), la reprise se fait par nouvelle tentative ou
    // par une connexion qui aboutit au retour du serveur : dans les deux cas, sans perte ni doublon.
    assert_eq!(bilan.lots, 2, "{bilan:?}");
    assert_eq!((bilan.seq_de, bilan.seq_a), (Some(5), Some(9)));
    assert_eq!(file.dernier_acquitte().unwrap(), 9);
    assert_eq!(etat.lock().unwrap().tete, 9);
}

/// Client dont la poignée de main doit échouer : aucune requête n'atteint l'application.
async fn refuse_en_tls(tls: rustls::ClientConfig, pki_serveur: &Pki) {
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let etat = simule(cles);
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(
        e,
        pki_serveur.config_serveur(),
        routeur_simule(etat.clone()),
    );
    let mut config = config_sync(addr, trousseau);
    config.tentatives_max = 2;
    let (file, _) = file_et_poste(1);
    let erreur = ClientSync::nouveau(config, tls)
        .unwrap()
        .synchroniser(&file)
        .await
        .unwrap_err();
    assert!(matches!(erreur, ErreurSync::Reseau { .. }), "{erreur:?}");
    assert_eq!(etat.lock().unwrap().requetes, 0);
    assert_eq!(file.dernier_acquitte().unwrap(), 0);
}

#[tokio::test]
async fn mtls_refuse_sans_certificat_ou_hors_politique() {
    let pki = Pki::nouvelle();
    let fournisseur = tilo_tls::fournisseur();

    // Sans certificat client.
    let sans_cert = rustls::ClientConfig::builder_with_provider(fournisseur.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(pki.ca_serveur.racines())
        .with_no_client_auth();
    refuse_en_tls(sans_cert, &pki).await;

    // Certificat d'une autorité inconnue du serveur.
    let autre_ca = Autorite::nouvelle("CA pirate");
    let (chaine, cle) = autre_ca.emettre(POSTE, Vec::new());
    let pirate = tilo_tls::config_client(pki.ca_serveur.racines(), chaine, cle).unwrap();
    refuse_en_tls(pirate, &pki).await;

    // Certificat ECDSA P-256 de la bonne autorité (ADR 0001 : P-256 interdit).
    let (chaine, cle) = pki.ca_postes.emettre_p256(POSTE);
    let p256 = rustls::ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(pki.ca_serveur.racines())
        .with_client_auth_cert(chaine, cle)
        .unwrap();
    refuse_en_tls(p256, &pki).await;

    // Client limité à X25519MLKEM768 (interdit par l'ADR 0001) : aucun groupe commun.
    let mut faible = aws_lc_rs::default_provider();
    faible.kx_groups = vec![aws_lc_rs::kx_group::X25519MLKEM768];
    let (chaine, cle) = pki.ca_postes.emettre(POSTE, Vec::new());
    let x25519 = rustls::ClientConfig::builder_with_provider(Arc::new(faible))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(pki.ca_serveur.racines())
        .with_client_auth_cert(chaine, cle)
        .unwrap();
    refuse_en_tls(x25519, &pki).await;
}

#[tokio::test]
async fn serveur_reel_refuse_le_certificat_d_une_autre_source() {
    // Routeur réel de tilo-serveur ; la base n'est jamais contactée (pool paresseux) : le refus
    // d'identité a lieu avant tout accès.
    let pki = Pki::nouvelle();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://personne@127.0.0.1:1/aucune")
        .unwrap();
    let depot = tilo_store_pg::DepotPg::depuis_pool(
        pool,
        tilo_fiscal::politique::RegistrePolitiques::par_defaut(),
    );
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let serveur = tilo_store_pg::ChaineServeur::nouvelle(
        cles.id.clone(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        cles.pq,
        cles.cl,
        version(),
    )
    .unwrap();
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: Arc::new(depot),
        serveur: Arc::new(serveur),
        exiger_mtls: true,
    });
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(e, pki.config_serveur(), routeur);
    let (file, _) = file_et_poste(2);
    // Certificat valide, mais de la source P-E01-P04, pour un lot de P-E01-P03.
    let erreur = client(&pki, "P-E01-P04", addr, trousseau)
        .synchroniser(&file)
        .await
        .unwrap_err();
    assert!(
        matches!(erreur, ErreurSync::IdentiteRefusee(_)),
        "{erreur:?}"
    );
    assert_eq!(file.dernier_acquitte().unwrap(), 0);
}
