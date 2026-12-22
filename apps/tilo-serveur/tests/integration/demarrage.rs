// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Démarrage du serveur : configuration refusée avant toute écriture, base contrôlée (INA § 3.2
//! règle 3, § 3.8 ; I-INA-02, I-INA-04).

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::process::Command;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tilo_serveur::EtatServeur;
use tilo_serveur::demarrage::{Ouverture, appliquer, controler};
use tilo_store_pg::demarrage::AnomalieDemarrage;
use tower::ServiceExt as _;

use crate::web::{Banc, MATIN, h};

/// Sortie d'erreur du serveur lancé avec ces seules variables. La base citée n'existe pas : le
/// refus doit venir avant toute connexion.
fn refus(arguments: &[&str], variables: &[(&str, &str)]) -> String {
    let sortie = Command::new(env!("CARGO_BIN_EXE_tilo-serveur"))
        .args(arguments)
        .env_clear()
        .env("TILO_DATABASE_URL", "postgres://personne@127.0.0.1:1/rien")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    assert!(!sortie.status.success());
    let mut texte = String::from_utf8(sortie.stdout).unwrap();
    texte.push_str(&String::from_utf8(sortie.stderr).unwrap());
    texte
}

#[test]
fn configuration_refusee_avant_la_base() {
    let texte = refus(&[], &[("TILO_SANS_TLS", "1")]);
    assert!(
        texte.contains("TILO_SANS_TLS=1 refusé en production"),
        "{texte}"
    );
    let texte = refus(&[], &[("TILO_MIGRER", "1")]);
    assert!(
        texte.contains("TILO_MIGRER=1 refusé en production"),
        "{texte}"
    );
    let texte = refus(&[], &[("TILO_ENVIRONNEMENT", "recette")]);
    assert!(texte.contains("production ou developpement"), "{texte}");
    let texte = refus(&["migrer"], &[]);
    assert!(
        texte.contains("TILO_MIGRATION_DATABASE_URL manquante"),
        "{texte}"
    );
}

/// Connecté en superutilisateur : refusé en production avec une trace au JET, toléré en
/// développement sans rien inscrire.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn role_trop_puissant_refuse_en_production() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let jets = async || {
        b.depot
            .tete(b.srv.source_id())
            .await
            .unwrap()
            .unwrap()
            .dernier_seq
    };
    let avant = jets().await;
    let ouverture = controler(&b.depot, &b.srv, false, h(MATIN)).await;
    assert_eq!(ouverture, Ok(Ouverture::Complete));
    assert_eq!(jets().await, avant);
    for _ in 0..2 {
        let motif = controler(&b.depot, &b.srv, true, h(MATIN))
            .await
            .unwrap_err();
        assert!(motif.contains("superutilisateur"), "{motif}");
    }
    assert_eq!(
        jets().await,
        avant + 1,
        "redémarrage en boucle : une seule trace"
    );
}

/// Protection tombée : service en lecture seule, consultations servies, écritures refusées en 503.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn protection_tombee_lecture_seule() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let mut rapport = b.depot.controler_demarrage().await.unwrap();
    rapport.anomalies = vec![AnomalieDemarrage::Trigger {
        table: "fiscal.signature".to_owned(),
        motif: "essai".to_owned(),
    }];
    let ouverture = appliquer(&b.depot, &b.srv, &rapport, true, h(MATIN)).await;
    assert_eq!(ouverture, Ok(Ouverture::LectureSeule));
    let app = tilo_serveur::lecture_seule(tilo_serveur::routeur(EtatServeur {
        depot: b.depot.clone(),
        serveur: b.srv.clone(),
        exiger_mtls: false,
    }));
    let referentiel = format!(
        "/v1/etablissements/E01/referentiel/jeux/{}/versions",
        "0".repeat(128)
    );
    for (methode, uri, attendu) in [
        ("GET", "/sante", Some(StatusCode::OK)),
        ("POST", "/v1/sources/P-E01-P01/lots", None),
        ("POST", "/v1/etablissements/E01/bons-preparation", None),
        ("GET", "/v1/web/SHOP1/carte", None),
        (
            "POST",
            &referentiel,
            Some(StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ),
    ] {
        let r = Request::builder()
            .method(methode)
            .uri(uri)
            .body(Body::empty())
            .unwrap();
        let statut = app.clone().oneshot(r).await.unwrap().status();
        match attendu {
            Some(s) => assert_eq!(statut, s, "{uri}"),
            None => assert_eq!(statut, StatusCode::SERVICE_UNAVAILABLE, "{uri}"),
        }
    }
}

/// Un catalogue n'est pas un secret : ses droits habituels (`0644`) sont admis, et un fichier
/// invalide est refusé avant toute écriture en base.
#[test]
fn catalogue_lisible_par_tous_admis() {
    use std::os::unix::fs::PermissionsExt as _;
    let fichier = std::env::temp_dir().join(format!("tilo-catalogue-{}.json", std::process::id()));
    let importer = |contenu: &str| {
        std::fs::write(&fichier, contenu).unwrap();
        std::fs::set_permissions(&fichier, std::fs::Permissions::from_mode(0o644)).unwrap();
        let sortie = Command::new(env!("CARGO_BIN_EXE_tilo-catalogue"))
            .args(["importer", fichier.to_str().unwrap(), "--auteur", "u1"])
            .env_clear()
            .output()
            .unwrap();
        String::from_utf8(sortie.stderr).unwrap()
    };
    let invalide = importer("pas du JSON");
    let valide = importer(tilo_referentiel::exemple::CATALOGUE_TEST_JSON);
    std::fs::remove_file(&fichier).unwrap();
    assert!(invalide.contains(".json"), "{invalide}");
    // Fichier admis : l'erreur suivante est la configuration absente.
    assert!(valide.contains("TILO_SERVEUR_SOURCE manquante"), "{valide}");
}
