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
    Some(crate::commun::base_neuve(&rang.to_string()).await?.0)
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
    // Prise par un poste d'une commande déjà en préparation : l'état ne recule pas (F-RES-12).
    let prise = depot
        .changer_etat_commande_table(
            "E01",
            &commande_id,
            &changer(EtatCommandeTable::PriseEnCharge),
            "P-E01-P01",
            t1,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(prise.etat, EtatCommandeTable::EnPreparation);
    assert_eq!(prise.prise_par.as_deref(), Some("P-E01-P01"));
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

/// Base prête : catalogue de test publié, une borne par table demandée.
async fn salle(
    rang: u8,
    tables: &[&str],
) -> Option<(Arc<DepotPg>, Arc<HorlogeFixe>, axum::Router, Vec<String>)> {
    let depot = base_neuve(rang).await?;
    let serveur = chaine("SRV-E01");
    depot.enroler_serveur(&serveur).await.unwrap();
    let t0 = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let validateurs = ["RESP-1".to_owned(), "RESP-2".to_owned()];
    depot
        .importer_catalogue(&serveur, &versions, &auteur(), &validateurs, t0)
        .await
        .unwrap();
    depot
        .publier_catalogue(&serveur, "POSTE", t0, None, &auteur())
        .await
        .unwrap();
    let mut jetons = Vec::new();
    for t in tables {
        let demande = DemandeBorne {
            etablissement: "E01".to_owned(),
            table: (*t).to_owned(),
            libelle: "Salle".to_owned(),
        };
        let e = depot
            .enregistrer_borne(&serveur, &demande, &auteur(), t0)
            .await
            .unwrap();
        jetons.push(e.jeton);
    }
    let depot = Arc::new(depot);
    let horloge = Arc::new(HorlogeFixe::nouvelle(
        Horodatage::depuis_rfc3339("2027-01-04T08:00:00.000Z")
            .unwrap()
            .ms_unix(),
    ));
    let app = routeur(
        EtatBorne::nouveau(depot.clone(), ConfigBorne::default(), horloge.clone()),
        None,
    );
    Some((depot, horloge, app, jetons))
}

const CLE: &str = "3f0c1c52-8a55-4b52-9d3b-0a5b0e6d1f01";

fn cafes(milli: i64, cle: Option<&str>) -> Value {
    let mut v = json!({"lignes": [{"code_article": "CAFE", "quantite_milli": milli}]});
    if let Some(c) = cle {
        v["cle"] = json!(c);
    }
    v
}

/// Renvoi après une réponse perdue : la même clé et le même panier rendent la commande déjà
/// reçue ; un autre panier sous la même clé est refusé ; une clé ne vaut que pour sa borne
/// (F-RES-12, TECH-RES-01).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_renvoyee_une_seule_fois_pg() {
    let Some((depot, _, app, jetons)) = salle(2, &["T1", "T2"]).await else {
        return;
    };
    let envoyer = |jeton: usize, corps: Value| {
        let (app, jeton) = (app.clone(), jetons[jeton].clone());
        async move { appel(&app, "POST", "/api/commandes", Some(&jeton), Some(corps)).await }
    };
    let (s, c1) = envoyer(0, cafes(2000, Some(CLE))).await;
    assert_eq!(s, StatusCode::CREATED, "{c1}");
    let (s, c2) = envoyer(0, cafes(2000, Some(CLE))).await;
    assert_eq!(s, StatusCode::OK, "{c2}");
    assert_eq!(c1["commande_id"], c2["commande_id"]);
    let (s, e) = envoyer(0, cafes(3000, Some(CLE))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["code"], "CLE_REUTILISEE");
    let (s, c3) = envoyer(1, cafes(2000, Some(CLE))).await;
    assert_eq!(s, StatusCode::CREATED, "clé propre à chaque borne : {c3}");
    assert_ne!(c1["commande_id"], c3["commande_id"]);
    let (s, e) = envoyer(0, cafes(2000, Some("pas-un-uuid"))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");

    // Deux envois simultanés de la même clé : une seule commande.
    let autre = "3f0c1c52-8a55-4b52-9d3b-0a5b0e6d1f02";
    let (a, b) = tokio::join!(
        envoyer(0, cafes(1000, Some(autre))),
        envoyer(0, cafes(1000, Some(autre)))
    );
    assert!(a.0.is_success() && b.0.is_success(), "{a:?} {b:?}");
    assert_eq!(a.1["commande_id"], b.1["commande_id"]);
    // Sans clé (ancienne page encore ouverte) : comportement inchangé.
    assert_eq!(envoyer(0, cafes(1000, None)).await.0, StatusCode::CREATED);
    assert_eq!(
        depot
            .file_commandes_table("E01")
            .await
            .unwrap()
            .commandes
            .len(),
        4
    );
}

/// SB-01 : le total montré au client est comparé au total recalculé ; il n'est jamais facturé
/// (F-RES-12, TECH-RES-03).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn total_affiche_different_commande_refusee_pg() {
    let Some((depot, _, app, jetons)) = salle(5, &["T1"]).await else {
        return;
    };
    let jeton = Some(jetons[0].as_str());
    let (_, panier) = appel(&app, "POST", "/api/panier", jeton, Some(cafes(2000, None))).await;
    let total = panier["total_ttc"].as_i64().unwrap();
    let avec = |t: i64| {
        let mut c = cafes(2000, Some(CLE));
        c["total_affiche"] = json!(t);
        Some(c)
    };
    let (s, e) = appel(&app, "POST", "/api/commandes", jeton, avec(total - 60)).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["code"], "CARTE_CHANGEE");
    let file = depot.file_commandes_table("E01").await.unwrap();
    assert!(file.commandes.is_empty(), "rien n'est enregistré");
    // Total confirmé : la même clé sert, et la commande porte le total recalculé.
    let (s, c) = appel(&app, "POST", "/api/commandes", jeton, avec(total)).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    assert_eq!(c["total_ttc"], total);
    // Renvoi d'une commande déjà reçue : rendue telle quelle, même si le prix a bougé depuis.
    let (s, c2) = appel(&app, "POST", "/api/commandes", jeton, avec(total - 60)).await;
    assert_eq!(s, StatusCode::OK, "{c2}");
    assert_eq!(c2["commande_id"], c["commande_id"]);
}

/// Un jeton de table photographié ne peut pas inonder la cuisine : débit et nombre de commandes
/// ouvertes bornés par table (F-RES-12).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commandes_bornees_par_table_pg() {
    use tilo_store_pg::borne::{COMMANDES_OUVERTES_MAX, COMMANDES_PAR_MINUTE_MAX};
    let Some((depot, horloge, app, jetons)) = salle(3, &["T1", "T2"]).await else {
        return;
    };
    let envoyer = |jeton: usize| {
        let (app, jeton) = (app.clone(), jetons[jeton].clone());
        async move {
            appel(
                &app,
                "POST",
                "/api/commandes",
                Some(&jeton),
                Some(cafes(1000, None)),
            )
            .await
        }
    };
    for _ in 0..COMMANDES_PAR_MINUTE_MAX {
        assert_eq!(envoyer(0).await.0, StatusCode::CREATED);
    }
    let (s, e) = envoyer(0).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{e}");
    assert_eq!(e["code"], "LIMITE");
    assert_eq!(
        envoyer(1).await.0,
        StatusCode::CREATED,
        "autre table servie"
    );

    let mut ouvertes = COMMANDES_PAR_MINUTE_MAX;
    while ouvertes < COMMANDES_OUVERTES_MAX {
        horloge.regler(tilo_borne::Horloge::ms_unix(&*horloge) + 61_000);
        assert_eq!(envoyer(0).await.0, StatusCode::CREATED);
        ouvertes += 1;
    }
    horloge.regler(tilo_borne::Horloge::ms_unix(&*horloge) + 61_000);
    assert_eq!(envoyer(0).await.0, StatusCode::TOO_MANY_REQUESTS);
    // Une commande close libère une place.
    let file = depot.file_commandes_table("E01").await.unwrap();
    let premiere = file.commandes.iter().find(|c| c.table == "T1").unwrap();
    let maintenant = Horodatage::depuis_ms_unix(tilo_borne::Horloge::ms_unix(&*horloge)).unwrap();
    let annuler = ChangementEtatDto {
        etat: EtatCommandeTable::Annulee,
        ticket: None,
    };
    depot
        .changer_etat_commande_table(
            "E01",
            &premiere.commande_id,
            &annuler,
            "P-E01-P01",
            maintenant,
        )
        .await
        .unwrap();
    assert_eq!(envoyer(0).await.0, StatusCode::CREATED);
}

/// TECH-RES-02 : une commande encaissée n'est rattachée qu'à un seul ticket. Relance identique
/// idempotente ; autre ticket refusé ; aucun état ne s'ajoute après un état final, même en
/// concurrence.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commande_encaissee_par_un_seul_ticket_pg() {
    use tilo_api_types::commandes_table::RefTicketDto;
    let Some((depot, _, app, jetons)) = salle(4, &["T1", "T2", "T3", "T4", "T5"]).await else {
        return;
    };
    let t = Horodatage::depuis_rfc3339("2027-01-04T08:05:00.000Z").unwrap();
    let encaisser = |seq: u64| ChangementEtatDto {
        etat: EtatCommandeTable::Encaissee,
        ticket: Some(RefTicketDto {
            source_id: "P-E01-P01".to_owned(),
            seq,
            numero: format!("E01-P01-{seq}"),
            hash: "ab".repeat(64),
        }),
    };
    let annuler = ChangementEtatDto {
        etat: EtatCommandeTable::Annulee,
        ticket: None,
    };
    let (_, c) = appel(
        &app,
        "POST",
        "/api/commandes",
        Some(&jetons[0]),
        Some(cafes(1000, None)),
    )
    .await;
    let id = c["commande_id"].as_str().unwrap().to_owned();
    let changer = |id: String, ch: ChangementEtatDto| {
        let depot = depot.clone();
        async move {
            depot
                .changer_etat_commande_table("E01", &id, &ch, "P-E01-P01", t)
                .await
        }
    };
    assert!(changer(id.clone(), encaisser(7)).await.is_ok());
    let rejeu = changer(id.clone(), encaisser(7)).await.unwrap().unwrap();
    assert_eq!(rejeu.ticket.unwrap().seq, 7, "relance idempotente");
    let refus = changer(id.clone(), encaisser(8)).await;
    assert!(
        matches!(refus, Err(tilo_store_pg::ErreurDepot::Borne(_))),
        "{refus:?}"
    );
    assert!(changer(id, annuler.clone()).await.is_err());

    // Encaissement et annulation simultanés : un seul gagne, jamais les deux.
    for jeton in &jetons[1..] {
        for _ in 0..4 {
            let (s, c) = appel(
                &app,
                "POST",
                "/api/commandes",
                Some(jeton),
                Some(cafes(1000, None)),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let id = c["commande_id"].as_str().unwrap().to_owned();
            let (a, b) = tokio::join!(
                tokio::spawn(changer(id.clone(), encaisser(9))),
                tokio::spawn(changer(id.clone(), annuler.clone()))
            );
            let gagnants = [a.unwrap().is_ok(), b.unwrap().is_ok()];
            assert_eq!(gagnants.iter().filter(|x| **x).count(), 1, "{gagnants:?}");
            let finaux: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM borne.commande_etat WHERE commande_id = $1::uuid \
                 AND etat IN ('ENCAISSEE','ANNULEE')",
            )
            .bind(&id)
            .fetch_one(depot.pool())
            .await
            .unwrap();
            assert_eq!(finaux, 1);
        }
    }
}
