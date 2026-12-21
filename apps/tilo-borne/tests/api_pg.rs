// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! API de la borne de table (F-RES-12) sur une base PostgreSQL réelle : authentification par
//! jeton, carte et panier calculés par Rust, commande recalculée côté serveur (TECH-RES-03),
//! suivi, demandes, transitions d'état en avant seulement, révocation (JET `PARAM_MODIFIE`).
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tilo_api_types::commandes_table::{ChangementEtatDto, EtatCommandeTable};
use tilo_borne::{ConfigBorne, EtatBorne, HorlogeFixe, routeur};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::exemple::{CATALOGUE_TEST_JSON, catalogue_test};
use tilo_referentiel::import::FichierCatalogue;
use tilo_store_pg::borne::DemandeBorne;
use tilo_store_pg::{ChaineServeur, DepotPg};
use tower::ServiceExt as _;

async fn base_neuve(rang: u8) -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_borne_api_{}_{rang}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid, rang du test) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

fn auteur() -> AuteurAction {
    AuteurAction::nouveau("ADMIN-1", "ADMIN", OrigineAction::Cli, false).unwrap()
}

async fn appel(
    app: &axum::Router,
    methode: &str,
    chemin: &str,
    jeton: Option<&str>,
    corps: Option<Value>,
) -> (StatusCode, Value) {
    let mut r = Request::builder().method(methode).uri(chemin);
    if let Some(j) = jeton {
        r = r.header(header::AUTHORIZATION, format!("Bearer {j}"));
    }
    let requete = match corps {
        Some(c) => r
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(c.to_string()))
            .unwrap(),
        None => r.body(Body::empty()).unwrap(),
    };
    let reponse = app.clone().oneshot(requete).await.unwrap();
    let statut = reponse.status();
    let octets = reponse.into_body().collect().await.unwrap().to_bytes();
    (
        statut,
        serde_json::from_slice(&octets).unwrap_or(Value::Null),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn api_de_la_borne_pg() {
    let Some(depot) = base_neuve(0).await else {
        return;
    };
    let serveur = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    let t0 = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    depot
        .importer_catalogue(
            &serveur,
            &versions,
            &auteur(),
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            t0,
        )
        .await
        .unwrap();

    // Saisies refusées à l'enregistrement.
    for (etab, table, libelle) in [
        ("e01", "T1", "Salle"),
        ("E01", "t 1", "Salle"),
        ("E01", "T1", " "),
    ] {
        let demande = DemandeBorne {
            etablissement: etab.to_owned(),
            table: table.to_owned(),
            libelle: libelle.to_owned(),
        };
        assert!(
            depot
                .enregistrer_borne(&serveur, &demande, &auteur(), t0)
                .await
                .is_err()
        );
    }
    let demande = DemandeBorne {
        etablissement: "E01".to_owned(),
        table: "T12".to_owned(),
        libelle: "Terrasse".to_owned(),
    };
    let e = depot
        .enregistrer_borne(&serveur, &demande, &auteur(), t0)
        .await
        .unwrap();
    let jeton = e.jeton.as_str();
    assert!(jeton.starts_with(tilo_store_pg::borne::PREFIXE_JETON));

    let depot = Arc::new(depot);
    let horloge = Arc::new(HorlogeFixe::nouvelle(
        Horodatage::depuis_rfc3339("2027-01-04T08:00:00.000Z")
            .unwrap()
            .ms_unix(),
    ));
    let app = routeur(
        EtatBorne::nouveau(depot.clone(), ConfigBorne::default(), horloge),
        None,
    );

    // Sans jeton ou jeton inconnu : 401.
    assert_eq!(
        appel(&app, "GET", "/api/borne", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        appel(&app, "GET", "/api/borne", Some("tilo_borne_00_00"), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (s, b) = appel(&app, "GET", "/api/borne", Some(jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["table"], "T12");
    assert!(
        b["mention"]
            .as_str()
            .unwrap()
            .contains("NOTE NON VALANT TICKET")
    );

    // Catalogue non publié : carte indisponible.
    let (s, b) = appel(&app, "GET", "/api/carte", Some(jeton), None).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(b["code"], "CATALOGUE");
    depot
        .publier_catalogue(&serveur, "POSTE", t0, None, &auteur())
        .await
        .unwrap();
    let (s, carte) = appel(&app, "GET", "/api/carte", Some(jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    let cafe = carte["articles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["code"] == "CAFE")
        .unwrap();
    assert_eq!(cafe["pu_ttc"], 180);

    // Panier calculé par Rust ; article inconnu ou quantité invalide refusés.
    let lignes = json!({"lignes": [{"code_article": "CAFE", "quantite_milli": 2000}]});
    let (s, p) = appel(
        &app,
        "POST",
        "/api/panier",
        Some(jeton),
        Some(lignes.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["total_ttc"], 360);
    for faux in [
        json!({"lignes": [{"code_article": "INCONNU", "quantite_milli": 1000}]}),
        json!({"lignes": [{"code_article": "CAFE", "quantite_milli": 0}]}),
        json!({"lignes": []}),
        json!({"lignes": [{"code_article": "CAFE", "quantite_milli": 1000}], "total_ttc": 1}),
    ] {
        let (s, _) = appel(&app, "POST", "/api/panier", Some(jeton), Some(faux)).await;
        assert!(s.is_client_error(), "{s}");
    }

    // Commande : recalculée et conservée ; suivi de la table.
    let (s, c) = appel(&app, "POST", "/api/commandes", Some(jeton), Some(lignes)).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(c["total_ttc"], 360);
    assert_eq!(c["etat"], "RECUE");
    let commande_id = c["commande_id"].as_str().unwrap().to_owned();
    let (s, suivi) = appel(&app, "GET", "/api/commandes", Some(jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(suivi.as_array().unwrap().len(), 1);
    let (s, d) = appel(
        &app,
        "POST",
        "/api/demandes",
        Some(jeton),
        Some(json!({"nature": "APPEL_SERVEUR"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, d2) = appel(
        &app,
        "POST",
        "/api/demandes",
        Some(jeton),
        Some(json!({"nature": "APPEL_SERVEUR"})),
    )
    .await;
    assert_eq!(
        d["demande_id"], d2["demande_id"],
        "demande non traitée : idempotente"
    );

    // Transitions en avant seulement ; ENCAISSEE exige un ticket.
    let changer = |etat| ChangementEtatDto { etat, ticket: None };
    let t1 = Horodatage::depuis_rfc3339("2027-01-04T08:05:00.000Z").unwrap();
    let suivante = depot
        .changer_etat_commande_table(
            "E01",
            &commande_id,
            &changer(EtatCommandeTable::EnPreparation),
            "P-E01-P01",
            t1,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(suivante.etat, EtatCommandeTable::EnPreparation);
    assert!(
        depot
            .changer_etat_commande_table(
                "E01",
                &commande_id,
                &changer(EtatCommandeTable::PriseEnCharge),
                "P-E01-P01",
                t1
            )
            .await
            .is_err(),
        "retour en arrière refusé"
    );
    assert!(
        depot
            .changer_etat_commande_table(
                "E01",
                &commande_id,
                &changer(EtatCommandeTable::Encaissee),
                "P-E01-P01",
                t1
            )
            .await
            .is_err(),
        "encaissement sans ticket refusé"
    );
    let file = depot.file_commandes_table("E01").await.unwrap();
    assert_eq!(file.commandes.len(), 1);
    assert_eq!(file.demandes.len(), 1);

    // Données en ajout seul : UPDATE et DELETE refusés par la base.
    for sql in [
        "UPDATE borne.commande SET total_ttc = 0",
        "DELETE FROM borne.commande_etat",
        "UPDATE borne.borne SET libelle = 'x'",
    ] {
        assert!(
            sqlx::query(sql).execute(depot.pool()).await.is_err(),
            "{sql}"
        );
    }

    // Révocation : jeton refusé aussitôt.
    depot
        .revoquer_borne(
            &serveur,
            &e.borne.borne_id,
            "table supprimée",
            &auteur(),
            t1,
        )
        .await
        .unwrap();
    assert_eq!(
        appel(&app, "GET", "/api/carte", Some(jeton), None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

fn chaine(source: &str) -> ChaineServeur {
    ChaineServeur::nouvelle(
        SourceId::nouveau(source).unwrap(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap()
}

/// Catalogue de test plus une catégorie `EPICERIE` propre à E02 : `PATES` tarifé dans la seule
/// liste `ETAB-E02`, `HUILE` dans la liste `BASE`.
fn catalogue_deux_etablissements() -> FichierCatalogue {
    let id = |n: &str| format!("00000000-0000-4000-8000-000000000{n}");
    let version = |n: &str, contenu: Value| {
        json!({"id": id(n), "version": 1, "valide_depuis": "2026-12-01T00:00:00.000Z",
               "effet": "2026-12-01", "contenu": contenu})
    };
    // Articles de l'épicerie réservés à E02 (portée d'établissements, D-CAT-31).
    let article = |code: &str| {
        json!({"article": {"code": code, "libelle": code, "categorie": id("013"),
            "classe_fiscale": id("103"), "nature": "STANDARD", "nature_operation": "BIEN",
            "unite": "PIECE", "mode_quantite": "ENTIERE", "prix_libre": false, "actif": true,
            "etablissements": ["E02"]}})
    };
    let prix = |liste: &str, article: &str, montant: i64| {
        json!({"prix": {"liste": id(liste), "article": id(article), "actif": true,
            "periodes": [{"palier_milli": 0, "debut": "2026-12-01T00:00:00.000Z",
                          "montant": montant}]}})
    };
    let mut v: Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
    let versions = v["versions"].as_array_mut().unwrap();
    versions.push(version("013", json!({"categorie": {"code": "EPICERIE"}})));
    versions.push(version("405", article("PATES")));
    versions.push(version("406", article("HUILE")));
    versions.push(version("607", prix("503", "405", 450)));
    versions.push(version("608", prix("501", "406", 990)));
    FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap()
}

/// La carte d'un établissement n'affiche pas les articles réservés à un autre établissement
/// (portée publiée dans le jeu signé, D-CAT-31) ni leur catégorie, et respecte la liste de prix
/// de l'établissement quand elle existe (F-RES-12).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn carte_filtree_par_etablissement_pg() {
    let Some(depot) = base_neuve(1).await else {
        return;
    };
    let (e01, e02) = (chaine("SRV-E01"), chaine("SRV-E02"));
    depot.enroler_serveur(&e01).await.unwrap();
    depot.enroler_serveur(&e02).await.unwrap();
    let t0 = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
    let versions = catalogue_deux_etablissements().versions_scellees().unwrap();
    depot
        .importer_catalogue(
            &e01,
            &versions,
            &auteur(),
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            t0,
        )
        .await
        .unwrap();
    let mut jetons = Vec::new();
    for (serveur, etab) in [(&e01, "E01"), (&e02, "E02")] {
        depot
            .publier_catalogue_etablissement(serveur, etab, "POSTE", t0, None, &auteur())
            .await
            .unwrap();
        let demande = DemandeBorne {
            etablissement: etab.to_owned(),
            table: "T1".to_owned(),
            libelle: "Salle".to_owned(),
        };
        let e = depot
            .enregistrer_borne(serveur, &demande, &auteur(), t0)
            .await
            .unwrap();
        jetons.push(e.jeton);
    }
    let horloge = Arc::new(HorlogeFixe::nouvelle(
        Horodatage::depuis_rfc3339("2027-01-04T08:00:00.000Z")
            .unwrap()
            .ms_unix(),
    ));
    let app = routeur(
        EtatBorne::nouveau(Arc::new(depot), ConfigBorne::default(), horloge),
        None,
    );
    let codes = |carte: &Value, cle: &str| -> Vec<String> {
        carte[cle]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["code"].as_str().unwrap().to_owned())
            .collect()
    };

    // E01 : ni la catégorie de l'épicerie, ni son article au prix BASE ; panier refusé.
    let (s, carte) = appel(&app, "GET", "/api/carte", Some(&jetons[0]), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        !codes(&carte, "categories").contains(&"EPICERIE".to_owned()),
        "{carte}"
    );
    assert!(
        !codes(&carte, "articles").contains(&"HUILE".to_owned()),
        "{carte}"
    );
    assert!(codes(&carte, "articles").contains(&"CAFE".to_owned()));
    let huile = json!({"lignes": [{"code_article": "HUILE", "quantite_milli": 1000}]});
    let (s, b) = appel(&app, "POST", "/api/panier", Some(&jetons[0]), Some(huile)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    // E02 : sa catégorie et les prix de sa liste (ETAB-E02 prioritaire sur BASE).
    let (s, carte) = appel(&app, "GET", "/api/carte", Some(&jetons[1]), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        codes(&carte, "categories").contains(&"EPICERIE".to_owned()),
        "{carte}"
    );
    let pu = |code: &str| {
        carte["articles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["code"] == code)
            .unwrap()["pu_ttc"]
            .as_i64()
            .unwrap()
    };
    assert_eq!((pu("PATES"), pu("HUILE"), pu("MUG")), (450, 990, 900));
}
