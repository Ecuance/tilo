// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Restauration sur une base PostgreSQL réelle (F-RES-01, F-RES-02, F-RES-07 ; lot M) : plan de
//! salle versionné en ajout seul avec JET `PARAM_MODIFIE`, plan transmis dans la file des postes,
//! bons de préparation idempotents, écran de cuisine (jeton, bons des postes et des bornes,
//! états en avant seulement, révocation). Ignoré sans TILO_TEST_DATABASE_URL.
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
use tilo_api_types::restauration::{
    BonPreparationDto, FormeTable, LigneBon, NatureBon, PlanSalle, PostePreparation,
    SortiePreparation, TableSalle, Zone,
};
use tilo_borne::{ConfigBorne, EtatBorne, HorlogeFixe, routeur};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::restauration::{DemandeEcran, RoleEcran};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tower::ServiceExt as _;

pub fn demande_ecran(poste: Option<&str>, role: RoleEcran) -> DemandeEcran {
    DemandeEcran {
        etablissement: "E01".into(),
        poste_preparation: poste.map(str::to_owned),
        libelle: "Écran".into(),
        role,
    }
}

pub async fn base_neuve(rang: u8) -> Option<(DepotPg, String)> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    // Préfixe de base de test reconnu par tilo-essais-pg (celui des tests de la borne).
    let nom = format!("tilo_borne_api_{}_7{rang}", std::process::id());
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url).await.unwrap();
    depot.migrer().await.unwrap();
    Some((depot, url))
}

pub fn auteur() -> AuteurAction {
    AuteurAction::nouveau("ADMIN-1", "ADMIN", OrigineAction::Cli, false).unwrap()
}

pub async fn appel(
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

pub fn plan(tables: u16) -> PlanSalle {
    PlanSalle {
        zones: vec![Zone {
            code: "SALLE".into(),
            libelle: "Salle".into(),
            ordre: 1,
        }],
        tables: (1..=tables)
            .map(|i| TableSalle {
                code: format!("T{i}"),
                zone: "SALLE".into(),
                couverts: 4,
                x: i * 10,
                y: 10,
                forme: FormeTable::Ronde,
            })
            .collect(),
        postes_preparation: vec![
            PostePreparation {
                code: "BAR".into(),
                libelle: "Bar".into(),
                categories: vec![],
                articles: vec!["CAFE".into()],
                sortie: SortiePreparation::Ecran,
                defaut: false,
            },
            PostePreparation {
                code: "CUISINE".into(),
                libelle: "Cuisine".into(),
                categories: vec![],
                articles: vec![],
                sortie: SortiePreparation::Ecran,
                defaut: true,
            },
        ],
    }
}

fn bon(rang: u32, poste: &str) -> BonPreparationDto {
    BonPreparationDto {
        bon_id: format!("P-E01-P01:CMD-1:{rang}:{poste}"),
        commande: "CMD-1".into(),
        table: Some("T1".into()),
        couverts: Some(2),
        poste_preparation: poste.into(),
        libelle_poste: poste.into(),
        nature: NatureBon::Envoi,
        rang,
        lignes: vec![LigneBon {
            num: 1,
            code_article: "PIZZA".into(),
            libelle: "Pizza".into(),
            quantite_milli: 2000,
        }],
        serveur: Some("Alice".into()),
        // Émis il y a longtemps : hors de la fenêtre de 12 heures de l'écran.
        emis_le: "2026-01-04T11:00:00.000Z".into(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restauration_plan_bons_et_ecran_de_cuisine_pg() {
    let Some((depot, url)) = base_neuve(0).await else {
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

    // F-RES-01 : plan incohérent refusé, version 1 puis identique (rien de créé), puis version 2.
    let mut faux = plan(2);
    faux.tables[1].zone = "TERRASSE".into();
    assert!(
        depot
            .definir_plan_salle(&serveur, "E01", &faux, &auteur(), t0)
            .await
            .is_err()
    );
    assert!(depot.plan_salle("E01").await.unwrap().is_none());
    let v1 = depot
        .definir_plan_salle(&serveur, "E01", &plan(2), &auteur(), t0)
        .await
        .unwrap();
    assert_eq!(v1.version, 1);
    let jet1 = v1.jet_seq.expect("JET PARAM_MODIFIE");
    let meme = depot
        .definir_plan_salle(&serveur, "E01", &plan(2), &auteur(), t0)
        .await
        .unwrap();
    assert_eq!(
        (meme.version, meme.jet_seq),
        (1, None),
        "plan identique : rien"
    );
    let v2 = depot
        .definir_plan_salle(&serveur, "E01", &plan(4), &auteur(), t0)
        .await
        .unwrap();
    assert_eq!(v2.version, 2);
    assert!(v2.jet_seq.unwrap() > jet1);
    let lu = depot.plan_salle("E01").await.unwrap().unwrap();
    assert_eq!(lu.version.version, 2);
    assert_eq!(lu.version.plan.tables.len(), 4);
    assert_eq!(lu.auteur, auteur().libelle());
    // Ajout seul : la version 1 ne peut être ni modifiée ni supprimée.
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    for sql in [
        "UPDATE restauration.plan_salle SET auteur = 'x' WHERE version = 1",
        "DELETE FROM restauration.plan_salle WHERE version = 1",
    ] {
        assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
    }
    // Le plan voyage avec la file des commandes à table (poste, tilo-sync).
    let file = depot.file_commandes_table("E01").await.unwrap();
    assert_eq!(file.plan_salle.unwrap().version, 2);

    // F-RES-02 : bons idempotents.
    let n = depot
        .enregistrer_bons_preparation("E01", "P-E01-P01", &[bon(1, "CUISINE"), bon(1, "BAR")], t0)
        .await
        .unwrap();
    assert_eq!(n, 2);
    let n = depot
        .enregistrer_bons_preparation("E01", "P-E01-P01", &[bon(1, "CUISINE")], t0)
        .await
        .unwrap();
    assert_eq!(n, 0, "renvoi idempotent");
    let mut vide = bon(2, "CUISINE");
    vide.lignes.clear();
    assert!(
        depot
            .enregistrer_bons_preparation("E01", "P-E01-P01", &[vide], t0)
            .await
            .is_err()
    );

    // F-RES-07 : écran de cuisine du poste CUISINE.
    let e = depot
        .enregistrer_ecran_cuisine(
            &serveur,
            &demande_ecran(Some("CUISINE"), RoleEcran::Preparateur),
            &auteur(),
            t0,
        )
        .await
        .unwrap();
    assert!(
        e.jeton
            .starts_with(tilo_store_pg::restauration::PREFIXE_JETON_ECRAN)
    );
    let depot = Arc::new(depot);
    let maintenant = {
        use tilo_borne::Horloge as _;
        Horodatage::depuis_ms_unix(tilo_borne::HorlogeSysteme.ms_unix()).unwrap()
    };
    let app = routeur(
        EtatBorne::nouveau(
            depot.clone(),
            ConfigBorne::default(),
            Arc::new(HorlogeFixe::nouvelle(maintenant.ms_unix())),
        ),
        None,
    );
    assert_eq!(
        appel(&app, "GET", "/api/cuisine/bons", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (s, page) = appel(&app, "GET", "/cuisine", None, None).await;
    assert_eq!(s, StatusCode::OK, "{page}");
    // Les bons émis il y a plus de 12 heures ne sont plus affichés : bon récent.
    let mut recent = bon(3, "CUISINE");
    recent.emis_le = maintenant.en_rfc3339();
    depot
        .enregistrer_bons_preparation("E01", "P-E01-P01", &[recent.clone()], maintenant)
        .await
        .unwrap();
    let (s, vue) = appel(&app, "GET", "/api/cuisine/bons", Some(&e.jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    let bons = vue["bons"].as_array().unwrap();
    assert_eq!(bons.len(), 1, "seul le poste CUISINE, bons récents : {vue}");
    assert_eq!(bons[0]["bon_id"], recent.bon_id);
    assert_eq!(bons[0]["etat"], "RECU");
    let chemin = format!(
        "/api/cuisine/bons/{}/etat",
        recent.bon_id.replace(':', "%3A")
    );
    let (s, _) = appel(
        &app,
        "POST",
        &chemin,
        Some(&e.jeton),
        Some(json!({"etat": "PRET"})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(
        &app,
        "POST",
        &chemin,
        Some(&e.jeton),
        Some(json!({"etat": "PRET"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "en avant seulement");
    let (s, _) = appel(
        &app,
        "POST",
        &chemin,
        Some(&e.jeton),
        Some(json!({"etat": "SERVI"})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, vue) = appel(&app, "GET", "/api/cuisine/bons", Some(&e.jeton), None).await;
    assert!(vue["bons"].as_array().unwrap().is_empty(), "servi : retiré");

    // Révocation : JET, puis jeton refusé.
    let r = depot
        .revoquer_ecran_cuisine(&serveur, &e.ecran.ecran_id, "écran remplacé", &auteur(), t0)
        .await
        .unwrap();
    assert!(!r.actif());
    assert_eq!(
        appel(&app, "GET", "/api/cuisine/bons", Some(&e.jeton), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

/// F-RES-07 : un écran limité à un poste de préparation ne change pas l'état des bons d'un autre
/// poste ; sans référentiel publié, les commandes de borne restent affichées sur tous les écrans,
/// avec un avertissement, au lieu de disparaître de l'écran qui devait les recevoir.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ecran_limite_a_son_poste_et_routage_indisponible_signale_pg() {
    let Some((depot, _)) = base_neuve(1).await else {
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
    let maintenant = {
        use tilo_borne::Horloge as _;
        Horodatage::depuis_ms_unix(tilo_borne::HorlogeSysteme.ms_unix()).unwrap()
    };
    let ecran = depot
        .enregistrer_ecran_cuisine(
            &serveur,
            &demande_ecran(Some("BAR"), RoleEcran::Preparateur),
            &auteur(),
            maintenant,
        )
        .await
        .unwrap();
    let mut b = bon(1, "CUISINE");
    b.emis_le = maintenant.en_rfc3339();
    depot
        .enregistrer_bons_preparation("E01", "P-E01-P01", &[b.clone()], maintenant)
        .await
        .unwrap();
    let demande = tilo_store_pg::borne::DemandeBorne {
        etablissement: "E01".into(),
        table: "T1".into(),
        libelle: "Salle".into(),
    };
    let borne = depot
        .enregistrer_borne(&serveur, &demande, &auteur(), maintenant)
        .await
        .unwrap()
        .borne;
    let ligne = tilo_api_types::commandes_table::LigneCommandeTableDto {
        code_article: "BIERE".into(),
        libelle: "Bière".into(),
        quantite_milli: 1000,
        pu_ttc: 500,
        total_ttc: 500,
        taux_bp: Some(2000),
    };
    depot
        .enregistrer_commande_table(&borne, &[ligne], 500, &"ab".repeat(64), maintenant)
        .await
        .unwrap();
    let depot = Arc::new(depot);
    let app = routeur(
        EtatBorne::nouveau(
            depot.clone(),
            ConfigBorne::default(),
            Arc::new(HorlogeFixe::nouvelle(maintenant.ms_unix())),
        ),
        None,
    );
    let chemin = format!("/api/cuisine/bons/{}/etat", b.bon_id.replace(':', "%3A"));
    let pret = Some(json!({"etat": "PRET"}));
    let (s, _) = appel(&app, "POST", &chemin, Some(&ecran.jeton), pret).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "bon d'un autre poste");
    let bons = depot.bons_cuisine("E01", None).await.unwrap();
    assert_eq!(bons[0].etat.code(), "RECU");

    let (s, vue) = appel(&app, "GET", "/api/cuisine/bons", Some(&ecran.jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(vue["bons"].as_array().unwrap().len(), 1, "{vue}");
    assert_eq!(vue["bons"][0]["origine"], "BORNE");
    assert!(
        vue["avertissement"].as_str().unwrap().contains("carte"),
        "{vue}"
    );
}
