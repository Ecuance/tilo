// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils MCP de bout en bout, par le client `rmcp` en mémoire (transport `tokio::io::duplex`) :
//! authentification par jeton (Argon2id), droits du back-office et plafond du jeton (refus
//! compris), révocation immédiate, écritures du catalogue avec JET d'auteur `MCP:<compte>`,
//! propositions fiscales sans écriture, publication soumise à autorisation et confirmation,
//! gestion des comptes, archivage derrière son interface, export et contrôle d'intégrité.
//! Base PostgreSQL de test (`TILO_TEST_DATABASE_URL`), registre fiscal propre au processus.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use app::models::{Compte, Droit, Proposition, Role};
use app::services::jetons;
use laravel::testing::prelude::*;
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_mcp::ServeurMcp;
use tilo_mcp::archivage::{Archivage, ArchivageIndisponible};
use tilo_mcp::config::{Autorisation, ConfigMcp, PolitiqueValidation};
use tilo_store_pg::{ChaineServeur, DepotPg};

const SERVEUR: &str = "SRV-E01";

struct Banc {
    url: String,
    cle_pq: PathBuf,
    cle_cl: PathBuf,
    exports: PathBuf,
}

static BANC: OnceLock<Banc> = OnceLock::new();

/// Sérialise les tests qui écrivent ou publient le catalogue du registre partagé : une
/// publication « identique » ne doit pas voir les versions inscrites par un test concurrent.
static CATALOGUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Sérialise la création d'établissements (nouvelles sources `SRV-*`) et le contrôle d'intégrité
/// global : une source tout juste créée, encore vide, ne doit pas être vue à mi-parcours.
static ORGANISATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn maintenant() -> Horodatage {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(ms).unwrap()).unwrap()
}

/// Registre fiscal neuf (pid), clés serveur PKCS#8 et catalogue de test importé (double
/// validation) par la même chaîne serveur que l'application.
fn banc() -> &'static Banc {
    BANC.get_or_init(|| {
        let admin =
            std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
        let nom = format!("tilo_mcp_fiscal_{}", std::process::id());
        let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
        let url = format!("{racine}/{nom}");
        let dossier = tempfile::tempdir().unwrap().keep();
        let cle_pq = dossier.join("mldsa87.pk8");
        let cle_cl = dossier.join("ecdsa-p384.pk8");
        let pq = SignataireMlDsa87::generer().unwrap().vers_pkcs8().unwrap();
        let cl = SignataireEcdsaP384::generer()
            .unwrap()
            .vers_pkcs8()
            .unwrap();
        tilo_tls::fichiers::creer_secret(&cle_pq, pq.octets()).unwrap();
        tilo_tls::fichiers::creer_secret(&cle_cl, cl.octets()).unwrap();
        let cible = url.clone();
        let (fpq, fcl) = (cle_pq.clone(), cle_cl.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
                let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                // Nom construit localement (pid) : base neuve, même si un processus mort de même pid
                // en a laissé une (elle serait réutilisée avec ses anciennes données).
                cluster.creer_base_neuve(&nom).await.unwrap();
                let depot = DepotPg::connecter(&cible).await.unwrap();
                depot.migrer().await.unwrap();
                drop(cluster);
                let serveur = ChaineServeur::nouvelle(
                    SourceId::nouveau(SERVEUR).unwrap(),
                    "Serveur Tilo",
                    Siren::nouveau("123456789").unwrap(),
                    SignataireMlDsa87::depuis_pkcs8(&std::fs::read(fpq).unwrap()).unwrap(),
                    SignataireEcdsaP384::depuis_pkcs8(&std::fs::read(fcl).unwrap()).unwrap(),
                    // Même version de livraison que le registre du back-office (D-STO-18) :
                    // pas de changement de version sans VERSION_LOGICIEL (INV-INALT-14).
                    tilo_version::version_livraison().unwrap(),
                )
                .unwrap();
                depot.enroler_serveur(&serveur).await.unwrap();
                let versions = tilo_referentiel::exemple::catalogue_test()
                    .unwrap()
                    .versions_scellees()
                    .unwrap();
                depot
                    .importer_catalogue(
                        &serveur,
                        &versions,
                        &auteur_test(),
                        &["amorcage".to_owned(), "second".to_owned()],
                        maintenant(),
                    )
                    .await
                    .unwrap();
            });
        })
        .join()
        .unwrap();
        Banc {
            url,
            cle_pq,
            cle_cl,
            exports: dossier.join("exports"),
        }
    })
}

/// Application du back-office branchée sur le registre de test, chaîne serveur signée.
fn app_signee() -> Application {
    let b = banc();
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", b.url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", b.cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
        .with_env(
            "TILO_EXPORTS_REPERTOIRE",
            b.exports.to_string_lossy().into_owned(),
        )
        .create()
}

/// F-WEB-01 : site réglé par l'agent, fermé tant que les textes de l'exploitant manquent ; aucune
/// annulation ni levée de réservation n'est proposée.
#[laravel::test(app = app_signee)]
async fn le_site_se_regle_sans_texte_invente(app: Application) {
    let (_, lecteur) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let refuse = connecter(&app, &lecteur).await;
    for (outil, args) in [
        ("site_lire", json!({ "site": "MCP1" })),
        ("site_definir", json!({ "site": "MCP1" })),
        (
            "site_textes_definir",
            json!({ "site": "MCP1", "confirmer": true }),
        ),
    ] {
        let (err, v) = appeler(&refuse, outil, args).await;
        assert!(err && erreur(&v) == "REFUS", "{outil} : {v}");
    }
    let noms: Vec<String> = refuse
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .filter(|n| n.starts_with("site_"))
        .collect();
    assert_eq!(noms.len(), 4, "{noms:?}");
    assert!(
        noms.iter()
            .all(|n| !n.contains("annul") && !n.contains("liber"))
    );

    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    // Le gérant peut annuler une vente au back-office ; son agent, jamais.
    let droits = jetons::authentifier(&jeton).await.unwrap().droits();
    for d in [Droit::Correction, Droit::Responsable] {
        assert!(compte.a_droit(d) && !droits.contains(&d), "{d:?}");
    }
    let creneaux = json!([{ "jour": 1, "debut": "11:00", "fin": "14:00", "duree_min": 15,
        "capacite": 4, "delai_min": 30 }]);
    for args in [
        json!({ "site": "MCP1", "libelle": "Site" }),
        json!({ "site": "MCP1", "etablissement": "E99", "libelle": "Site" }),
        json!({ "site": "MCP1", "etablissement": "E01", "libelle": "Site",
            "creneaux": [{ "jour": 1, "debut": "11h", "fin": "14:00", "duree_min": 15,
                "capacite": 4, "delai_min": 30 }] }),
    ] {
        let (err, v) = appeler(&client, "site_definir", args.clone()).await;
        assert!(err && erreur(&v) == "SAISIE_INVALIDE", "{args} : {v}");
    }
    let (err, v) = appeler(
        &client,
        "site_definir",
        json!({ "site": "mcp1", "etablissement": "E01", "libelle": "Site", "actif": true,
            "creneaux": creneaux }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!((&v["actif"], &v["ouvert"]), (&json!(true), &json!(false)));
    assert_eq!(v["textes_manquants"].as_array().unwrap().len(), 3);
    let (err, v) = appeler(
        &client,
        "site_definir",
        json!({ "site": "MCP1", "libelle": "Autre" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["creneaux"], creneaux, "rubrique absente conservée");
    assert_eq!((&v["version"], &v["actif"]), (&json!(2), &json!(true)));

    let textes = |confirmer: bool, allergenes: &str| {
        json!({ "site": "MCP1", "confirmer": confirmer, "mentions_legales": "Essai",
            "conditions_vente": "Essai", "information_allergenes": allergenes })
    };
    for args in [
        textes(false, "Essai"),
        textes(true, " "),
        json!({ "site": "MCP1", "confirmer": true, "mentions_legales": "Essai" }),
    ] {
        let (err, v) = appeler(&client, "site_textes_definir", args.clone()).await;
        assert!(err, "{args} : {v}");
    }
    let (err, v) = appeler(&client, "site_textes_definir", textes(true, "Essai")).await;
    assert!(!err, "{v}");
    assert_eq!(
        (&v["ouvert"], &v["version_textes"]),
        (&json!(true), &json!(1))
    );
    let (err, v) = appeler(&refuse, "site_commandes_lister", json!({ "site": "MCP1" })).await;
    assert!(!err, "{v}");
    assert_eq!(v["commandes_en_cours"], json!([]));

    let auteur = format!("MCP:{}", compte.identifiant);
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let trace: String =
        sqlx::query_scalar("SELECT auteur FROM web.site_mentions WHERE site = 'MCP1'")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    assert_eq!(trace, auteur);
}

/// F-RES-07 : temps et capacités (rubriques absentes conservées), préparateurs et tâches d'avance,
/// avec le droit CATALOGUE_GERER et le JET `PARAM_MODIFIE` d'auteur `MCP:<compte>`.
#[laravel::test(app = app_signee)]
async fn la_cuisine_se_parametre_avec_trace(app: Application) {
    let (_, lecteur) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let refuse = connecter(&app, &lecteur).await;
    for (outil, args) in [
        ("temps_preparation_lire", json!({ "etablissement": "E01" })),
        (
            "temps_preparation_definir",
            json!({ "etablissement": "E01" }),
        ),
        ("preparateurs_lister", json!({ "etablissement": "E01" })),
        (
            "preparateur_creer",
            json!({ "etablissement": "E01", "nom": "Zoé" }),
        ),
        (
            "preparateur_modifier",
            json!({ "etablissement": "E01", "preparateur_id": "x" }),
        ),
        (
            "preparateur_effacer",
            json!({ "etablissement": "E01", "preparateur_id": "x", "confirmer": true }),
        ),
        ("taches_avance_lister", json!({ "etablissement": "E01" })),
    ] {
        let (err, v) = appeler(&refuse, outil, args).await;
        assert!(err && erreur(&v) == "REFUS", "{outil} : {v}");
    }

    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "routage_cuisine_definir",
        json!({ "etablissement": "E01", "postes_preparation": [
            { "code": "CUISINE", "libelle": "Cuisine", "defaut": true },
            { "code": "BAR", "libelle": "Bar" },
        ] }),
    )
    .await;
    assert!(!err, "{v}");

    // Temps et capacités.
    let (err, v) = appeler(
        &client,
        "temps_preparation_lire",
        json!({ "etablissement": "e01" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["version"], 0, "{v}");
    assert_eq!(
        v["postes"][0],
        json!({ "code": "CUISINE", "libelle": "Cuisine", "capacite": 1, "fixe_s": 300,
                "par_unite_s": 0, "parametre": false })
    );
    let (err, v) = appeler(
        &client,
        "temps_preparation_definir",
        json!({ "etablissement": "E01",
            "postes": [{ "code": "cuisine", "capacite": 3, "fixe_s": 120, "par_unite_s": 30 }],
            "articles": [{ "code": "CAFE", "fixe_s": 45 }] }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!((&v["version"], &v["inchange"]), (&json!(1), &json!(false)));
    let (err, v) = appeler(
        &client,
        "temps_preparation_definir",
        json!({ "etablissement": "E01", "delai_sans_promesse_s": 600 }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["version"], 2);
    assert_eq!(v["postes"][0]["capacite"], 3, "rubrique absente conservée");
    assert_eq!(v["articles"][0]["code"], "CAFE");
    for args in [
        json!({ "etablissement": "E01", "postes": [{ "code": "FOUR", "capacite": 1, "fixe_s": 60 }] }),
        json!({ "etablissement": "E01", "postes": [{ "code": "BAR", "capacite": 0, "fixe_s": 60 }] }),
        json!({ "etablissement": "E01", "postes": [
            { "code": "BAR", "capacite": 1, "fixe_s": 60 },
            { "code": "bar", "capacite": 2, "fixe_s": 60 },
        ] }),
        json!({ "etablissement": "E01", "articles": [{ "code": "INCONNU", "fixe_s": 60 }] }),
        json!({ "etablissement": "E99", "delai_sans_promesse_s": 60 }),
    ] {
        let (err, v) = appeler(&client, "temps_preparation_definir", args.clone()).await;
        assert!(err && erreur(&v) == "SAISIE_INVALIDE", "{args} : {v}");
    }

    // Préparateurs.
    let (err, v) = appeler(
        &client,
        "preparateur_creer",
        json!({ "etablissement": "E01", "nom": "Zoé" }),
    )
    .await;
    assert!(!err, "{v}");
    let id = v["preparateur"]["preparateur_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (err, v) = appeler(
        &client,
        "preparateur_modifier",
        json!({ "etablissement": "E01", "preparateur_id": id, "actif": false }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["preparateur"]["nom"], "Zoé", "nom absent : conservé");
    assert_eq!(v["preparateur"]["actif"], false);
    let effacer = json!({ "etablissement": "E01", "preparateur_id": id });
    let (err, v) = appeler(&client, "preparateur_effacer", effacer).await;
    assert!(err && erreur(&v) == "CONFIRMATION_REQUISE", "{v}");
    let effacer = json!({ "etablissement": "E01", "preparateur_id": id, "confirmer": true });
    let (err, v) = appeler(&client, "preparateur_effacer", effacer).await;
    assert!(!err, "{v}");
    let (_, v) = appeler(
        &client,
        "preparateurs_lister",
        json!({ "etablissement": "E01" }),
    )
    .await;
    let vu = &v["preparateurs"][0];
    assert_eq!((&vu["nom"], &vu["efface"]), (&Value::Null, &json!(true)));

    // Tâches d'avance : créées aux écrans de cuisine, seulement listées ici.
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let jour = |j| tilo_fiscal::temps::DateMetier::nouvelle(2030, 1, j).unwrap();
    depot
        .ajouter_tache_avance(
            "E01",
            &tilo_store_pg::preparation::NouvelleTacheAvance {
                libelle: "Éplucher les oignons".to_owned(),
                quantite_milli: 1500,
                poste: "CUISINE".to_owned(),
                duree_s: Some(600),
                echeance_min: 675,
                a_partir_du: jour(7),
                jours: vec![],
            },
            "KDS:test",
            maintenant(),
        )
        .await
        .unwrap();
    for (date, nombre) in [("2030-01-07", 1), ("2030-01-08", 0)] {
        let (err, v) = appeler(
            &client,
            "taches_avance_lister",
            json!({ "etablissement": "E01", "a_partir_du": date }),
        )
        .await;
        assert!(!err, "{v}");
        assert_eq!(v["nombre"], nombre, "{date} : {v}");
    }

    let (_, page) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "PARAM_MODIFIE" }),
    )
    .await;
    let mut vues = std::collections::BTreeSet::new();
    for l in page["elements"].as_array().unwrap() {
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": l["seq"] }),
        )
        .await;
        let texte = d.to_string();
        assert!(!texte.contains("Zoé"), "jamais de prénom au JET");
        if texte.contains(&format!("MCP:{}", compte.identifiant)) {
            for table in ["preparation.temps", "preparation.preparateur"] {
                if texte.contains(table) {
                    vues.insert(table);
                }
            }
        }
    }
    assert_eq!(vues.len(), 2, "{page}");
}

/// Application sans chaîne serveur (lecture seule).
fn app_lecture() -> Application {
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", banc().url.clone())
        .create()
}

type Client = RunningService<RoleClient, ()>;

async fn compte_et_jeton(role_compte: Role, plafond: Role) -> (Compte, String) {
    let compte = Compte::factory()
        .state(move |c, _| c.role(role_compte.code()))
        .create()
        .await
        .unwrap();
    let (jeton, _) = jetons::creer(&compte, plafond, "tests", "test", None)
        .await
        .unwrap();
    (compte, jeton)
}

async fn connecter_avec(
    app: &Application,
    jeton: &str,
    config: ConfigMcp,
    archivage: Arc<dyn Archivage>,
) -> Client {
    let serveur = ServeurMcp::demarrer(app.clone(), jeton, config, archivage)
        .await
        .unwrap();
    let (a, b) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        if let Ok(s) = serveur.serve(a).await {
            let _ = s.waiting().await;
        }
    });
    ().serve(b).await.unwrap()
}

async fn connecter(app: &Application, jeton: &str) -> Client {
    connecter_avec(
        app,
        jeton,
        ConfigMcp::default(),
        Arc::new(ArchivageIndisponible("non configuré (test)".to_owned())),
    )
    .await
}

/// Appelle un outil : (en erreur, contenu structuré).
async fn appeler(client: &Client, outil: &'static str, arguments: Value) -> (bool, Value) {
    let mut params = CallToolRequestParams::new(outil);
    if let Value::Object(o) = arguments {
        params = params.with_arguments(o);
    }
    let r = client.call_tool(params).await.unwrap();
    (
        r.is_error.unwrap_or(false),
        r.structured_content.unwrap_or(Value::Null),
    )
}

fn erreur(v: &Value) -> &str {
    v["erreur"].as_str().unwrap_or_default()
}

#[laravel::test(app = app_lecture)]
async fn un_lecteur_consulte_et_ne_peut_rien_ecrire(app: Application) {
    let (compte, jeton) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let client = connecter(&app, &jeton).await;

    let outils = client.list_all_tools().await.unwrap();
    let noms: Vec<&str> = outils.iter().map(|t| t.name.as_ref()).collect();
    for attendu in [
        "identite",
        "tickets_lister",
        "jet_lister",
        "synchronisation_etat",
        "catalogue_publier",
        "integrite_controler",
        "compte_desactiver",
    ] {
        assert!(noms.contains(&attendu), "{attendu} absent");
    }
    // Aucun outil de suppression ni de SQL libre (CLAUDE.md règle 1).
    assert!(
        !noms
            .iter()
            .any(|n| n.contains("supprim") || n.contains("sql"))
    );
    let publier = outils
        .iter()
        .find(|t| t.name == "catalogue_publier")
        .unwrap();
    let a = publier.annotations.as_ref().unwrap();
    assert_eq!(a.destructive_hint, Some(false));
    assert_eq!(a.read_only_hint, Some(false));
    let lister = outils.iter().find(|t| t.name == "tickets_lister").unwrap();
    assert_eq!(
        lister.annotations.as_ref().unwrap().read_only_hint,
        Some(true)
    );

    let (err, v) = appeler(&client, "identite", json!({})).await;
    assert!(!err);
    assert_eq!(v["compte"], compte.identifiant);
    assert_eq!(
        v["droits_effectifs"],
        json!(["BACKOFFICE_ACCES", "LECTURE_FISCALE"])
    );
    assert_eq!(v["politique"]["publication_catalogue"], "INTERDITE");

    let (err, v) = appeler(&client, "tickets_lister", json!({ "page": 1 })).await;
    assert!(!err, "{v}");
    assert!(v["elements"].is_array());
    let (err, _) = appeler(&client, "base_etat", json!({})).await;
    assert!(!err);
    let (err, v) = appeler(&client, "referentiel_consulter", json!({})).await;
    assert!(!err, "{v}");
    assert_eq!(v["moyens_paiement"]["disponible"], false);

    for (outil, args) in [
        ("comptes_lister", json!({})),
        ("catalogue_references", json!({})),
        ("export_controle_creer", json!({})),
        ("integrite_controler", json!({})),
        ("catalogue_publier", json!({ "confirmer": true })),
        (
            "categorie_creer",
            json!({ "code": "LECTEUR", "libelle": "Refusée" }),
        ),
        (
            "liste_prix_creer",
            json!({ "code": "LECTEUR", "libelle": "Refusée", "etablissements": ["E01"] }),
        ),
        (
            "compte_desactiver",
            json!({ "identifiant": "x", "motif": "test" }),
        ),
        (
            "archive_produire",
            json!({ "debut": "2026-01-01", "fin": "2026-12-31", "raison_sociale": "X", "confirmer": true }),
        ),
        // F-FIS-15, F-FIS-20 : droits ARCHIVE_GERER et EXPORT_CONTROLE exigés.
        ("ancrage_produire", json!({})),
        ("dossier_justification", json!({})),
    ] {
        let (err, v) = appeler(&client, outil, args).await;
        assert!(err, "{outil} aurait dû être refusé");
        assert_eq!(erreur(&v), "REFUS", "{outil} : {v}");
    }
    client.cancel().await.unwrap();
}

#[laravel::test(app = app_lecture)]
async fn le_role_plafond_du_jeton_borne_les_droits_et_la_revocation_est_immediate(
    app: Application,
) {
    let (_, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Lecteur).await;
    let client = connecter(&app, &jeton).await;
    let (_, v) = appeler(&client, "identite", json!({})).await;
    assert_eq!(
        v["droits_effectifs"],
        json!(["BACKOFFICE_ACCES", "LECTURE_FISCALE"])
    );
    let (err, v) = appeler(&client, "promotions_lister", json!({})).await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");

    let prefixe = jetons::decouper(&jeton).unwrap().0.to_owned();
    assert!(jetons::revoquer(&prefixe).await.unwrap());
    let (err, v) = appeler(&client, "identite", json!({})).await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    client.cancel().await.unwrap();

    // Jeton faux ou révoqué : le serveur ne démarre pas.
    assert!(
        ServeurMcp::demarrer(
            app.clone(),
            &jeton,
            ConfigMcp::default(),
            Arc::new(ArchivageIndisponible(String::new()))
        )
        .await
        .is_err()
    );
    let faux = format!("{}x", &jeton[..jeton.len() - 1]);
    assert!(
        ServeurMcp::demarrer(
            app.clone(),
            &faux,
            ConfigMcp::default(),
            Arc::new(ArchivageIndisponible(String::new()))
        )
        .await
        .is_err()
    );
}

#[laravel::test(app = app_lecture)]
async fn un_rôle_plafond_superieur_au_compte_est_refuse(app: Application) {
    let _ = app;
    let compte = Compte::factory().create().await.unwrap();
    assert!(
        jetons::creer(&compte, Role::Admin, "x", "test", None)
            .await
            .is_err()
    );
}

fn id_de(references: &Value, cle: &str, libelle: &str) -> String {
    references[cle]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["libelle"].as_str().unwrap().contains(libelle))
        .unwrap_or_else(|| panic!("{libelle} absent de {cle} : {references}"))["valeur"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[laravel::test(app = app_signee)]
async fn un_gestionnaire_edite_le_catalogue_avec_un_jet_d_auteur_mcp(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let auteur = format!("MCP:{}", compte.identifiant);

    let (err, refs) = appeler(&client, "catalogue_references", json!({})).await;
    assert!(!err, "{refs}");
    let categorie = refs["categories"][0]["valeur"].as_str().unwrap().to_owned();
    let classe = refs["classes"][0]["valeur"].as_str().unwrap().to_owned();
    let liste = id_de(&refs, "listes", "BASE");
    let code = format!("MCP-{}", compte.id);

    let (err, v) = appeler(
        &client,
        "article_creer",
        json!({
            "code": code,
            "libelle": "Article créé par l'agent",
            "categorie": categorie,
            "classe_fiscale": classe,
            "nature": "STANDARD",
            "nature_operation": "BIEN",
            "unite": "PIECE",
            "mode_quantite": "ENTIERE",
            "liste": liste,
            "prix": "2,50",
        }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["versions_inscrites"], 2);
    let id = v["id"].as_str().unwrap().to_owned();

    let (err, fiche) = appeler(&client, "article_detail", json!({ "id": id })).await;
    assert!(!err, "{fiche}");
    assert_eq!(
        fiche["prix"][0]["montant"]
            .as_str()
            .unwrap()
            .replace(['\u{a0}', '\u{202f}'], " "),
        "2,50 €"
    );

    // Prix rétroactif refusé (I-CAT-06) : saisie invalide, rien d'écrit.
    let (err, v) = appeler(
        &client,
        "prix_changer",
        json!({ "article": id, "liste": liste, "montant": "3", "debut": "2020-01-01T00:00:00Z" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{v}");

    // JET PARAM_MODIFIE de la chaîne serveur, auteur MCP:<compte>.
    let (err, page) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "PARAM_MODIFIE" }),
    )
    .await;
    assert!(!err, "{page}");
    let mut trouve = false;
    for l in page["elements"].as_array().unwrap() {
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": l["seq"] }),
        )
        .await;
        if d.to_string().contains(&auteur) {
            trouve = true;
            break;
        }
    }
    assert!(trouve, "aucun JET PARAM_MODIFIE d'auteur {auteur}");

    // Session de service tracée : JET CONNEXION, opérateur MCP:<compte>.
    let (_, connexions) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "CONNEXION" }),
    )
    .await;
    assert!(
        connexions["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["operateur"].as_str() == Some(auteur.as_str())),
        "{connexions}"
    );

    // Paramètre fiscal : proposition seulement, auteur MCP, rien au registre.
    let (err, v) = appeler(
        &client,
        "classe_fiscale_proposer",
        json!({ "code": format!("CL-MCP-{}", compte.id) }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["statut"], "EN_ATTENTE");
    let p = Proposition::query()
        .filter(Proposition::id.eq(v["proposition"].as_u64().unwrap()))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(p.auteur, auteur);
    let (_, fiscaux) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "PARAM_FISCAL_MODIFIE" }),
    )
    .await;
    assert!(!fiscaux.to_string().contains(&auteur));

    // Publication : interdite par défaut, quelle que soit la confirmation.
    let (err, v) = appeler(&client, "catalogue_publier", json!({ "confirmer": true })).await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    let (err, v) = appeler(&client, "catalogue_apercu", json!({})).await;
    assert!(!err, "{v}");
    assert_eq!(v["etablissement"], "E01");
    client.cancel().await.unwrap();

    // Autorisée par l'exploitant : confirmation exigée, puis publication signée.
    let config = ConfigMcp {
        publication: Autorisation::Autorisee,
        ..ConfigMcp::default()
    };
    let client = connecter_avec(
        &app,
        &jeton,
        config,
        Arc::new(ArchivageIndisponible(String::new())),
    )
    .await;
    let (err, v) = appeler(&client, "catalogue_publier", json!({})).await;
    assert!(err);
    assert_eq!(erreur(&v), "CONFIRMATION_REQUISE");
    let (err, v) = appeler(&client, "catalogue_publier", json!({ "confirmer": true })).await;
    assert!(!err, "{v}");
    assert_eq!(v["jet"]["source"], SERVEUR);
    // Auteur de la publication dans REFERENTIEL_PUBLIE (LEG-INALT-02) : MCP:<compte>, rôle,
    // sans second facteur.
    let (_, d) = appeler(
        &client,
        "jet_detail",
        json!({ "source": SERVEUR, "seq": v["jet"]["seq"] }),
    )
    .await;
    let texte = d.to_string();
    assert!(texte.contains("REFERENTIEL_PUBLIE"), "{d}");
    assert!(texte.contains(&auteur), "{d}");
    assert!(texte.contains("second_facteur"), "{d}");
    let (err, v) = appeler(&client, "catalogue_publier", json!({ "confirmer": true })).await;
    assert!(!err, "{v}");
    assert_eq!(v["nouvelle"], false);
    client.cancel().await.unwrap();
}

/// Portée d'établissements des articles (D-CAT-31) : paramètre `etablissements` à la création,
/// conservé par une nouvelle version qui ne le précise pas ; réservation en lot d'une sélection
/// de catégories (préfixe `*`, sous-catégories comprises), idempotente ; saisies invalides
/// refusées sans écriture.
#[laravel::test(app = app_signee)]
async fn un_gestionnaire_reserve_des_categories_a_un_etablissement(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let (_, refs) = appeler(&client, "catalogue_references", json!({})).await;
    let classe = refs["classes"][0]["valeur"].as_str().unwrap().to_owned();
    let prefixe = format!("RES{}", compte.id);

    // Catégorie et sous-catégorie.
    let (err, v) = appeler(
        &client,
        "categorie_creer",
        json!({ "code": format!("{prefixe}_EPICERIE"), "libelle": "Épicerie" }),
    )
    .await;
    assert!(!err, "{v}");
    let racine = v["id"].as_str().unwrap().to_owned();
    let (err, v) = appeler(
        &client,
        "categorie_creer",
        json!({ "code": format!("SOUS{}", compte.id), "libelle": "Pâtes", "parent": racine }),
    )
    .await;
    assert!(!err, "{v}");
    let sous = v["id"].as_str().unwrap().to_owned();

    let article = |code: String, categorie: &str, etabs: Option<Value>| {
        let mut a = json!({
            "code": code, "libelle": "Produit d'épicerie", "categorie": categorie,
            "classe_fiscale": classe, "nature": "STANDARD", "nature_operation": "BIEN",
            "unite": "PIECE", "mode_quantite": "ENTIERE",
        });
        if let Some(e) = etabs {
            a["etablissements"] = e;
        }
        a
    };
    let (err, v) = appeler(
        &client,
        "article_creer",
        article(format!("{prefixe}-HUILE"), &racine, Some(json!(["E02"]))),
    )
    .await;
    assert!(!err, "{v}");
    let huile = v["id"].as_str().unwrap().to_owned();
    let (err, v) = appeler(
        &client,
        "article_creer",
        article(format!("{prefixe}-PATES"), &sous, None),
    )
    .await;
    assert!(!err, "{v}");
    let pates = v["id"].as_str().unwrap().to_owned();
    let portee = |fiche: &Value| fiche["article"]["etablissements"].clone();
    let (_, f) = appeler(&client, "article_detail", json!({ "id": huile })).await;
    assert_eq!(portee(&f), json!(["E02"]), "{f}");
    let (_, f) = appeler(&client, "article_detail", json!({ "id": pates })).await;
    assert!(portee(&f).is_null(), "portée vide omise : {f}");

    // Nouvelle version sans `etablissements` : portée précédente conservée.
    let mut modif = article(format!("{prefixe}-HUILE"), &racine, None);
    modif["id"] = json!(huile);
    modif["libelle"] = json!("Huile d'olive");
    let (err, v) = appeler(&client, "article_modifier", modif).await;
    assert!(!err, "{v}");
    let (_, f) = appeler(&client, "article_detail", json!({ "id": huile })).await;
    assert_eq!(portee(&f), json!(["E02"]), "{f}");
    assert_eq!(f["article"]["version"], 2);

    // Réservation en lot (préfixe, sous-catégorie comprise) : une version par article.
    let reserver = json!({ "categorie": format!("{prefixe}_*"), "etablissements": ["E01"] });
    let (err, v) = appeler(&client, "categorie_reserver", reserver.clone()).await;
    assert!(!err, "{v}");
    assert_eq!(v["versions_inscrites"], 2, "{v}");
    assert_eq!(v["categories"].as_array().unwrap().len(), 2, "{v}");
    for id in [&huile, &pates] {
        let (_, f) = appeler(&client, "article_detail", json!({ "id": id })).await;
        assert_eq!(portee(&f), json!(["E01"]), "{f}");
    }
    // Rejouée : rien à écrire (idempotente).
    let (err, v) = appeler(&client, "categorie_reserver", reserver).await;
    assert!(!err, "{v}");
    assert_eq!(v["versions_inscrites"], 0, "{v}");
    assert_eq!(v["inchanges"].as_array().unwrap().len(), 2, "{v}");

    // Saisies invalides : refusées, rien d'écrit.
    for p in [
        json!({ "categorie": format!("{prefixe}_*"), "etablissements": ["e01"] }),
        json!({ "categorie": "INCONNUE-XYZ", "etablissements": ["E01"] }),
        json!({ "categorie": "*", "etablissements": ["E01"] }),
    ] {
        let (err, v) = appeler(&client, "categorie_reserver", p).await;
        assert!(err, "{v}");
        assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{v}");
    }

    // Levée de la réservation : vendables partout.
    let (err, v) = appeler(
        &client,
        "categorie_reserver",
        json!({ "categorie": format!("{prefixe}_EPICERIE"), "etablissements": [] }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["versions_inscrites"], 2, "{v}");
    let (_, f) = appeler(&client, "article_detail", json!({ "id": pates })).await;
    assert!(portee(&f).is_null(), "{f}");
    client.cancel().await.unwrap();
}

#[laravel::test(app = app_signee)]
async fn un_gestionnaire_cree_categories_et_listes_de_prix_en_ajout_seul(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let auteur = format!("MCP:{}", compte.identifiant);
    let outils = client.list_all_tools().await.unwrap();
    for nom in [
        "categorie_creer",
        "categorie_modifier",
        "liste_prix_creer",
        "liste_prix_consulter",
    ] {
        let outil = outils.iter().find(|t| t.name == nom).unwrap();
        let a = outil.annotations.as_ref().unwrap();
        let lecture = nom.ends_with("consulter");
        assert_eq!(a.read_only_hint, Some(lecture), "{nom}");
        if !lecture {
            assert_eq!(a.destructive_hint, Some(false), "{nom}");
        }
    }

    // Catégorie racine puis sous-catégorie (code figé, libellé, ordre).
    let code = format!("RESTO-{}", compte.id);
    let (err, v) = appeler(
        &client,
        "categorie_creer",
        json!({ "code": code, "libelle": "Restauration", "ordre": 1 }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["versions_inscrites"], 1);
    let racine = v["id"].as_str().unwrap().to_owned();
    let (err, v) = appeler(
        &client,
        "categorie_creer",
        json!({ "code": format!("{code}-PLATS"), "libelle": "Plats", "parent": racine, "ordre": 2 }),
    )
    .await;
    assert!(!err, "{v}");
    let enfant = v["id"].as_str().unwrap().to_owned();
    for (args, motif) in [
        (
            json!({ "code": code, "libelle": "Doublon" }),
            "code en double",
        ),
        (
            json!({ "code": "minuscules", "libelle": "X" }),
            "code invalide",
        ),
        (
            json!({ "code": format!("{code}-X"), "libelle": "" }),
            "libellé vide",
        ),
        (
            json!({ "code": format!("{code}-Y"), "libelle": "Y", "parent": "00000000-0000-4000-8000-00000000ffff" }),
            "parent inconnu",
        ),
    ] {
        let (err, v) = appeler(&client, "categorie_creer", args).await;
        assert!(err, "{motif}");
        assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{motif} : {v}");
    }
    // Nouvelle version (v2) ; cycle refusé ; catégorie inconnue introuvable.
    let (err, v) = appeler(
        &client,
        "categorie_modifier",
        json!({ "id": racine, "libelle": "Restauration (carte)", "ordre": 5 }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "categorie_modifier",
        json!({ "id": racine, "libelle": "Cycle", "parent": enfant }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{v}");
    let (err, v) = appeler(
        &client,
        "categorie_modifier",
        json!({ "id": "00000000-0000-4000-8000-00000000fffe", "libelle": "X" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "INTROUVABLE", "{v}");
    let (_, refs) = appeler(&client, "catalogue_references", json!({})).await;
    assert_eq!(
        id_de(&refs, "categories", "Restauration (carte)"),
        racine,
        "{refs}"
    );

    // Listes de prix : établissement (TTC, EUR) ; seconde BASE, devise étrangère refusées.
    let code_liste = format!("ETAB-{}", compte.id);
    let (err, v) = appeler(
        &client,
        "liste_prix_creer",
        json!({ "code": code_liste, "libelle": "Terrasse", "etablissements": ["E01"] }),
    )
    .await;
    assert!(!err, "{v}");
    let liste = v["id"].as_str().unwrap().to_owned();
    for (args, motif) in [
        (
            json!({ "code": format!("B-{}", compte.id), "libelle": "Base bis" }),
            "BASE unique",
        ),
        (
            json!({ "code": format!("U-{}", compte.id), "libelle": "Dollars", "etablissements": ["E01"], "devise": "USD" }),
            "devise",
        ),
        (
            json!({ "code": format!("C-{}", compte.id), "libelle": "Canal", "type_liste": "CANAL", "etablissements": ["E01"] }),
            "canal autre que WEB",
        ),
        (
            json!({ "code": "WEB-LYON", "libelle": "Site", "type_liste": "CANAL" }),
            "site sans établissement",
        ),
    ] {
        let (err, v) = appeler(&client, "liste_prix_creer", args).await;
        assert!(err, "{motif}");
        assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{motif} : {v}");
    }
    // Vente en ligne (F-WEB-01) : liste de canal WEB, puis un prix propre au site.
    let (err, v) = appeler(
        &client,
        "liste_prix_creer",
        json!({ "code": "WEB", "libelle": "Prix en ligne", "type_liste": "CANAL" }),
    )
    .await;
    assert!(!err, "{v}");
    let web = v["id"].as_str().unwrap().to_owned();
    let (err, v) = appeler(&client, "liste_prix_consulter", json!({})).await;
    assert!(!err, "{v}");
    let vue_web = v["listes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == web.as_str())
        .unwrap();
    assert_eq!(vue_web["type_liste"], "CANAL");
    assert_eq!(vue_web["etablissements"], json!([]));
    let creee = v["listes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == liste.as_str())
        .unwrap();
    assert_eq!(creee["type_liste"], "ETABLISSEMENT");
    assert_eq!(creee["base_prix"], "TTC");
    assert_eq!(creee["priorite"], 10);
    assert_eq!(creee["etablissements"], json!(["E01"]));
    assert_eq!(creee["libelle"], "Terrasse");

    // JET PARAM_MODIFIE d'auteur MCP:<compte> pour la catégorie et la liste.
    let (_, page) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "PARAM_MODIFIE" }),
    )
    .await;
    let (mut categorie_vue, mut liste_vue) = (false, false);
    for l in page["elements"].as_array().unwrap() {
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": l["seq"] }),
        )
        .await;
        let texte = d.to_string();
        if texte.contains(&auteur) {
            categorie_vue |= texte.contains(&racine);
            liste_vue |= texte.contains(&liste);
        }
    }
    assert!(categorie_vue && liste_vue, "JET d'auteur {auteur} manquant");
    // Matrice de TVA : proposition seulement (double validation), rien n'est écrit au registre.
    let classe = id_de(&refs, "classes", "BOISSON");
    let (err, v) = appeler(
        &client,
        "regle_tva_proposer",
        json!({ "entrees": [
            { "classe": classe, "regime": "A_EMPORTER", "code_taux": "INTERMEDIAIRE" }
        ] }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["statut"], "EN_ATTENTE");
    assert_eq!(v["nature"], "REGLE_TVA");
    for (entree, motif) in [
        (
            json!({ "classe": "00000000-0000-4000-8000-00000000fffd", "regime": "SUR_PLACE", "code_taux": "NORMAL" }),
            "classe inconnue",
        ),
        (
            json!({ "classe": classe, "regime": "SUR_PLACE", "code_taux": "PARTICULIER" }),
            "série de taux absente",
        ),
    ] {
        let (err, v) = appeler(
            &client,
            "regle_tva_proposer",
            json!({ "entrees": [entree] }),
        )
        .await;
        assert!(err, "{motif}");
        assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{motif} : {v}");
    }

    // Le jeu reste cohérent et publiable (aperçu sans erreur).
    let (err, v) = appeler(&client, "catalogue_apercu", json!({})).await;
    assert!(!err, "{v}");
    assert!(v["erreur"].is_null(), "{v}");
    client.cancel().await.unwrap();
}

#[laravel::test(app = app_signee)]
async fn la_gestion_des_comptes_est_bornee_et_journalisee(app: Application) {
    let (admin, jeton) = compte_et_jeton(Role::Admin, Role::Admin).await;
    let cible = Compte::factory().create().await.unwrap();

    // Par défaut : création, changement de rôle et réactivation interdits ; désactivation permise.
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "compte_creer",
        json!({ "identifiant": "nouveau.agent", "nom": "Nouveau", "role": "LECTEUR" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    let (err, v) = appeler(
        &client,
        "compte_desactiver",
        json!({ "identifiant": cible.identifiant, "motif": "départ" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["jet"]["source"], SERVEUR);
    let relu = Compte::query()
        .filter(Compte::id.eq(cible.id))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert!(!relu.actif);
    // Jamais sur soi-même.
    let (err, v) = appeler(
        &client,
        "compte_desactiver",
        json!({ "identifiant": admin.identifiant, "motif": "x" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    client.cancel().await.unwrap();

    let config = ConfigMcp {
        gestion_comptes: Autorisation::Autorisee,
        ..ConfigMcp::default()
    };
    let client = connecter_avec(
        &app,
        &jeton,
        config,
        Arc::new(ArchivageIndisponible(String::new())),
    )
    .await;
    let identifiant = format!("agent.{}", cible.id);
    let (err, v) = appeler(
        &client,
        "compte_creer",
        json!({ "identifiant": identifiant, "nom": "Créé par l'agent", "role": "COMPTABLE" }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "compte_creer",
        json!({ "identifiant": format!("x{identifiant}"), "nom": "X", "role": "ADMIN" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    let (err, v) = appeler(
        &client,
        "compte_changer_role",
        json!({ "identifiant": identifiant, "role": "LECTEUR" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["avant"], "COMPTABLE");
    let (err, v) = appeler(
        &client,
        "compte_reactiver",
        json!({ "identifiant": cible.identifiant, "motif": "retour" }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(&client, "comptes_lister", json!({})).await;
    assert!(!err);
    assert!(v.to_string().contains(&identifiant));
    assert!(!v.to_string().contains("argon2"));
    let (_, page) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "COMPTE_VERROUILLE" }),
    )
    .await;
    assert!(page["total"].as_u64().unwrap() >= 2, "{page}");
    // Vocabulaire du catalogue normatif (TECH-JET-01, INA § 6.4.2).
    let mut actions = std::collections::BTreeSet::new();
    for l in page["elements"].as_array().unwrap() {
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": l["seq"] }),
        )
        .await;
        let d = d.to_string();
        assert!(!d.contains("VERROUILLAGE"), "{d}");
        actions.insert(d.contains("DEVERROUILLE"));
    }
    assert_eq!(actions.len(), 2, "un verrouillage et un déverrouillage");
    client.cancel().await.unwrap();
}

#[laravel::test(app = app_signee)]
async fn archivage_export_et_controle_d_integrite(app: Application) {
    let _organisation = ORGANISATION.lock().await;
    let (_, jeton) = compte_et_jeton(Role::Admin, Role::Admin).await;
    let client = connecter(&app, &jeton).await;
    let demande =
        json!({ "debut": "2025-01-01", "fin": "2025-12-31", "raison_sociale": "Exemple SAS" });
    let (err, v) = appeler(&client, "archive_produire", demande.clone()).await;
    assert!(err);
    assert_eq!(erreur(&v), "CONFIRMATION_REQUISE");
    let mut confirme = demande;
    confirme["confirmer"] = json!(true);
    let (err, v) = appeler(&client, "archive_produire", confirme).await;
    assert!(err);
    assert_eq!(erreur(&v), "INDISPONIBLE");

    let (err, v) = appeler(&client, "export_controle_creer", json!({})).await;
    assert!(!err, "{v}");
    assert!(v["demandeur"].as_str().unwrap().starts_with("MCP:"));
    assert!(v["enregistrements"].as_i64().unwrap() > 0);
    // Attestation (F-FIS-13) : enregistrement EXPORT + miroir JET d'auteur MCP:<compte>.
    assert_eq!(v["attestation"]["type"], "EXPORT");
    assert_eq!(v["attestation"]["source_id"], SERVEUR);
    let seq1 = v["attestation"]["seq"].as_i64().unwrap();
    let nom1 = v["nom"].as_str().unwrap().to_owned();
    let (_, miroirs) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "EXPORT" }),
    )
    .await;
    assert!(
        miroirs["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["seq"].as_i64() == Some(seq1 + 1)),
        "{miroirs}"
    );
    // Export suivant : il contient l'enregistrement EXPORT du premier, avec son auteur.
    let (err, v2) = appeler(&client, "export_controle_creer", json!({})).await;
    assert!(!err, "{v2}");
    assert!(v2["attestation"]["seq"].as_i64().unwrap() > seq1);
    let contenu = std::fs::read_to_string(
        banc()
            .exports
            .join(v2["nom"].as_str().unwrap())
            .join("donnees/enregistrements.jsonl"),
    )
    .unwrap();
    let ligne = contenu
        .lines()
        .find(|l| l.contains(r#""type_enr":"EXPORT""#) && l.contains(&nom1))
        .unwrap();
    assert!(ligne.contains(r#""origine":"MCP:"#), "{ligne}");

    let (err, v) = appeler(&client, "integrite_controler", json!({})).await;
    assert!(!err, "{v}");
    // Un poste enrôlé par un autre test de ce banc (etablissements_et_caisses_par_mandat) déclare
    // une source encore vide tant qu'il n'a rien synchronisé : seul cet INCOMPLET est admis,
    // toute autre anomalie fait échouer le test (AR-14.4).
    let seulement_postes_vides = v["rapport"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| {
            let id = s["source_id"].as_str().unwrap_or_default().to_owned();
            s["anomalies"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(move |a| (id.clone(), a))
        })
        .all(|(id, a)| id.starts_with("P-") && a["code"] == "SOURCE_SANS_ENREGISTREMENT")
        && v["rapport"]["anomalies_generales"]
            .as_array()
            .is_none_or(|a| a.is_empty());
    let verdict = v["verdict"].as_str().unwrap();
    assert!(
        ["INTEGRE", "AVEC_AVERTISSEMENTS"].contains(&verdict)
            || (verdict == "INCOMPLET" && seulement_postes_vides),
        "{v}"
    );
    let (err, v) = appeler(&client, "archive_verifier", json!({ "nom": "../hors.zip" })).await;
    assert!(err);
    assert_eq!(erreur(&v), "INDISPONIBLE", "{v}");
    client.cancel().await.unwrap();

    // Un gestionnaire n'a pas ARCHIVE_GERER.
    let (_, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "archive_produire",
        json!({ "debut": "2025-01-01", "fin": "2025-12-31", "raison_sociale": "X", "confirmer": true }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS");
    client.cancel().await.unwrap();
}

/// Auteur des écritures de test (LEG-INALT-02).
fn auteur_test() -> tilo_fiscal::auteur::AuteurAction {
    tilo_fiscal::auteur::AuteurAction::nouveau(
        "amorcage",
        "ADMIN",
        tilo_fiscal::auteur::OrigineAction::Cli,
        false,
    )
    .unwrap()
}

/// D-MCP-02 : validation par l'agent refusée en politique HUMAIN (refus structuré), acceptée en
/// AGENT_MANDATE (lot entier en un appel, JET d'auteur MCP:<compte> avec la mention du mandat et
/// l'empreinte de la proposition) ; la politique est inscrite au JET au démarrage.
#[laravel::test(app = app_signee)]
async fn la_validation_par_l_agent_suit_la_politique(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let auteur = format!("MCP:{}", compte.identifiant);
    let lot = format!("TVA test {}", compte.id);

    // Politique HUMAIN (défaut) : propositions en lot, validation par l'agent refusée.
    let client = connecter(&app, &jeton).await;
    let (_, id) = appeler(&client, "identite", json!({})).await;
    assert_eq!(id["politique"]["validation_parametres_fiscaux"], "HUMAIN");
    let mut ids = Vec::new();
    for i in 0..2 {
        let (err, v) = appeler(
            &client,
            "classe_fiscale_proposer",
            json!({ "code": format!("CL-LOT-{}-{i}", compte.id), "lot": lot, "actif": false }),
        )
        .await;
        assert!(!err, "{v}");
        assert_eq!(v["lot"], lot.as_str());
        ids.push(v["proposition"].as_u64().unwrap());
    }
    let (err, v) = appeler(
        &client,
        "propositions_valider",
        json!({ "lot": lot, "confirmer": true }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "POLITIQUE_HUMAIN", "{v}");
    assert_eq!(v["activation"]["variable"], "TILO_MCP_VALIDATION_FISCALE");
    assert_eq!(v["activation"]["valeur"], "AGENT_MANDATE");
    for id in &ids {
        assert!(
            !app::models::DecisionProposition::query()
                .filter(app::models::DecisionProposition::proposition_id.eq(*id))
                .exists()
                .await
                .unwrap()
        );
    }
    client.cancel().await.unwrap();

    // Politique AGENT_MANDATE : tracée au démarrage, lot validé en un appel.
    let config = ConfigMcp {
        validation_fiscale: PolitiqueValidation::AgentMandate,
        ..ConfigMcp::default()
    };
    let client = connecter_avec(
        &app,
        &jeton,
        config,
        Arc::new(ArchivageIndisponible(String::new())),
    )
    .await;
    let (_, page) = appeler(
        &client,
        "jet_lister",
        json!({ "source": SERVEUR, "code": "PARAM_MODIFIE" }),
    )
    .await;
    let mut tracee = false;
    for l in page["elements"].as_array().unwrap() {
        if l["operateur"].as_str() != Some(auteur.as_str()) {
            continue;
        }
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": l["seq"] }),
        )
        .await;
        let t = d.to_string();
        if t.contains("mcp.politique_validation_fiscale")
            && t.contains("AGENT_MANDATE")
            && t.contains("version_logicielle")
        {
            tracee = true;
            break;
        }
    }
    assert!(
        tracee,
        "politique AGENT_MANDATE non inscrite au JET au démarrage"
    );

    let (err, v) = appeler(&client, "propositions_valider", json!({ "lot": lot })).await;
    assert!(err);
    assert_eq!(erreur(&v), "CONFIRMATION_REQUISE");
    let (err, v) = appeler(
        &client,
        "propositions_valider",
        json!({ "lot": lot, "confirmer": true }),
    )
    .await;
    assert!(!err, "{v}");
    let resultat = &v["lots"][0];
    assert_eq!(resultat["statut"], "VALIDEE", "{v}");
    assert_eq!(resultat["bilan"]["inserees"], 2);
    assert_eq!(resultat["bilan"]["mandat"], true);
    let premier = resultat["bilan"]["jet"]["premier"].clone();
    let (_, d) = appeler(
        &client,
        "jet_detail",
        json!({ "source": SERVEUR, "seq": premier }),
    )
    .await;
    let texte = d.to_string();
    assert!(texte.contains("PARAM_FISCAL_MODIFIE"), "{d}");
    assert!(texte.contains(&auteur), "{d}");
    assert!(
        texte.contains("validation par mandat (politique AGENT_MANDATE)"),
        "{d}"
    );
    let empreintes: Vec<String> = {
        let mut e = Vec::new();
        for id in &ids {
            let p = Proposition::query()
                .filter(Proposition::id.eq(*id))
                .first()
                .await
                .unwrap()
                .unwrap();
            e.push(p.empreinte);
        }
        e
    };
    assert!(empreintes.iter().any(|e| texte.contains(e.as_str())), "{d}");
    for id in &ids {
        let decision = app::models::DecisionProposition::query()
            .filter(app::models::DecisionProposition::proposition_id.eq(*id))
            .first()
            .await
            .unwrap()
            .unwrap();
        assert_eq!(decision.decision, "VALIDEE");
        assert_eq!(decision.validateur, auteur);
        assert_eq!(decision.mandat, Some(true));
    }

    // « Tout valider » : toutes les propositions de l'agent en attente, en un appel.
    let (err, v) = appeler(
        &client,
        "classe_fiscale_proposer",
        json!({ "code": format!("CL-TOUT-B-{}", compte.id), "actif": false }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "classe_fiscale_proposer",
        json!({ "code": format!("CL-TOUT-{}", compte.id), "actif": false }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "propositions_valider",
        json!({ "toutes": true, "confirmer": true }),
    )
    .await;
    assert!(!err, "{v}");
    assert!(
        v["lots"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["statut"] == "VALIDEE"),
        "{v}"
    );
    let (err, v) = appeler(
        &client,
        "propositions_valider",
        json!({ "toutes": true, "confirmer": true }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "INTROUVABLE");

    // Refus (retrait) d'une proposition de l'agent : rien n'est inscrit.
    let (_, v) = appeler(
        &client,
        "classe_fiscale_proposer",
        json!({ "code": format!("CL-REFUS-{}", compte.id), "lot": "Retrait", "actif": false }),
    )
    .await;
    let retiree = v["proposition"].as_u64().unwrap();
    let (err, v) = appeler(
        &client,
        "propositions_refuser",
        json!({ "ids": [retiree], "motif": "Doublon" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["refusees"][0], retiree);
    client.cancel().await.unwrap();
}

/// Établissements et caisses : refus sous la politique HUMAIN ; sous AGENT_MANDATE, établissement
/// (JET PARAM_FISCAL_MODIFIE avec mention du mandat), enrôlement d'un poste (source, clés,
/// certificat mTLS, configuration du poste, JET CLE_ENROLEMENT), liste de prix d'établissement et
/// publication d'un jeu par établissement.
#[laravel::test(app = app_signee)]
async fn etablissements_et_caisses_par_mandat(app: Application) {
    let _organisation = ORGANISATION.lock().await;
    let _verrou = CATALOGUE.lock().await;
    let (_compte, jeton) = compte_et_jeton(Role::Admin, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "etablissement_creer",
        json!({ "code": "PIZZ", "enseigne": "Pizzeria (test)", "adresse": "1 rue du Test" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "POLITIQUE_HUMAIN");
    client.cancel().await.unwrap();

    let postes = tempfile::tempdir().unwrap();
    let config = ConfigMcp {
        validation_fiscale: PolitiqueValidation::AgentMandate,
        publication: Autorisation::Autorisee,
        postes_repertoire: Some(postes.path().to_path_buf()),
        siren: None,
        ..ConfigMcp::default()
    };
    let client = connecter_avec(
        &app,
        &jeton,
        config,
        Arc::new(ArchivageIndisponible("non configuré (test)".to_owned())),
    )
    .await;
    let code = format!("T{}", std::process::id() % 100_000);
    let fiche = json!({
        "code": code,
        "enseigne": "Pizzeria (test)",
        "adresse": "1 rue du Test, 75000 Paris",
        "siret": tilo_enrolement::dev::siret_fictif("123456789"),
    });
    // Production : les clés d'une chaîne serveur sont fournies, jamais créées par le serveur MCP ;
    // sans elles, rien n'est inscrit.
    let (err, v) = appeler(&client, "etablissement_creer", fiche.clone()).await;
    assert!(err, "{v}");
    assert_eq!(erreur(&v), "INDISPONIBLE");
    assert!(!postes.path().join("serveurs").exists());
    let (_, v) = appeler(
        &client,
        "etablissement_consulter",
        json!({ "etablissement": code }),
    )
    .await;
    assert!(!v.to_string().contains("Pizzeria (test)"), "{v}");
    let dossier = postes.path().join("serveurs").join(format!("SRV-{code}"));
    std::fs::create_dir_all(&dossier).unwrap();
    let pq = SignataireMlDsa87::generer().unwrap().vers_pkcs8().unwrap();
    let cl = SignataireEcdsaP384::generer()
        .unwrap()
        .vers_pkcs8()
        .unwrap();
    tilo_tls::fichiers::creer_secret(&dossier.join("mldsa87.pk8"), pq.octets()).unwrap();
    tilo_tls::fichiers::creer_secret(&dossier.join("ecdsa-p384.pk8"), cl.octets()).unwrap();
    let (err, v) = appeler(&client, "etablissement_creer", fiche).await;
    assert!(!err, "{v}");
    assert_eq!(v["etablissement"]["territoire"], "METROPOLE");
    let seq = v["etablissement"]["jet"]["seq"].clone();
    let (_, d) = appeler(
        &client,
        "jet_detail",
        json!({ "source": SERVEUR, "seq": seq }),
    )
    .await;
    let texte = d.to_string();
    assert!(texte.contains("PARAM_FISCAL_MODIFIE"), "{d}");
    assert!(texte.contains("ETABLISSEMENT"), "{d}");
    assert!(texte.contains("validation par mandat"), "{d}");
    // Code figé : pas de seconde création.
    let (err, _) = appeler(
        &client,
        "etablissement_creer",
        json!({ "code": code, "enseigne": "Autre", "adresse": "2 rue du Test" }),
    )
    .await;
    assert!(err);

    // Production : l'autorité des postes est fournie, jamais créée par le serveur MCP.
    let (err, v) = appeler(
        &client,
        "poste_enroler",
        json!({ "code": "P01", "etablissement": code, "libelle": "Caisse salle", "role": "SALLE" }),
    )
    .await;
    assert!(err, "{v}");
    assert!(!postes.path().join("autorite").exists());
    // Autorité de démonstration déposée par le test (tilo-enrolement, pki-dev en dev-dependency).
    tilo_enrolement::AutoriteEnrolement::charger_ou_creer(postes.path()).unwrap();

    // Enrôlement d'une caisse de salle.
    let (err, v) = appeler(
        &client,
        "poste_enroler",
        json!({ "code": "P01", "etablissement": code, "libelle": "Caisse salle", "role": "SALLE" }),
    )
    .await;
    assert!(!err, "{v}");
    let source = format!("P-{code}-P01");
    assert_eq!(v["poste"]["source"], source.as_str());
    assert_eq!(v["poste"]["role"], "SALLE");
    let dossier = postes.path().join(&source);
    for f in [
        "tilo-poste.json",
        "cles-developpement/reel-ml-dsa-87.graine",
        "cles-developpement/reel-ecdsa-p384.pk8",
        "cles-developpement/formation-ml-dsa-87.graine",
        "tls/poste.pem",
        "serveur/ml-dsa-87.spki.der",
    ] {
        assert!(dossier.join(f).exists(), "{f} absent");
    }
    assert!(postes.path().join("autorite").join("ca.pem").exists());
    let config: Value =
        serde_json::from_slice(&std::fs::read(dossier.join("tilo-poste.json")).unwrap()).unwrap();
    // Une chaîne serveur par établissement : ses postes n'acceptent que ses publications.
    let chaine = format!("SRV-{code}");
    assert_eq!(config["synchronisation"]["serveur_id"], chaine.as_str());
    assert!(
        !postes
            .path()
            .join("serveurs")
            .join(&chaine)
            .join("cles-developpement")
            .exists()
    );
    assert_eq!(config["etablissement"]["siren"], "123456789");
    let seq = v["poste"]["jet"]["enrolement_seq"].clone();
    let (_, d) = appeler(
        &client,
        "jet_detail",
        json!({ "source": SERVEUR, "seq": seq }),
    )
    .await;
    assert!(d.to_string().contains("CLE_ENROLEMENT"), "{d}");
    // Un poste n'est jamais enrôlé deux fois ; rôle inconnu refusé.
    let (err, _) = appeler(
        &client,
        "poste_enroler",
        json!({ "code": "P01", "etablissement": code, "libelle": "Doublon", "role": "SALLE" }),
    )
    .await;
    assert!(err);
    let (err, v) = appeler(
        &client,
        "poste_enroler",
        json!({ "code": "P02", "etablissement": code, "libelle": "X", "role": "CUISINE" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "SAISIE_INVALIDE");
    let (err, v) = appeler(&client, "postes_lister", json!({ "etablissement": code })).await;
    assert!(!err, "{v}");
    assert_eq!(v["nombre"], 1);

    // Remplacement de la caisse : confirmation, puis déclaration du responsable exigées ; des
    // enregistrements encore à transmettre le refusent. Rien n'est inscrit ni préparé.
    let demande = |plus: Value| {
        let mut d = json!({
            "source": source,
            "motif": "Sauvegarde ancienne restaurée",
            "responsable": "Mme Martin",
            "confirmer": true,
        });
        for (k, v) in plus.as_object().unwrap() {
            d[k] = v.clone();
        }
        d
    };
    for refusee in [
        json!({ "confirmer": false, "aucune_perte": true, "dernier_seq_poste": 0 }),
        json!({}),
        json!({ "aucune_perte": true }),
        json!({ "aucune_perte": true, "dernier_seq_poste": 4 }),
        json!({ "aucune_perte": true, "dernier_seq_poste": 0, "perte": { "estimations": "x" } }),
        json!({ "dernier_seq_poste": 4, "perte": { "jusqu_a_seq": 3, "estimations": "x" } }),
        json!({ "dernier_seq_poste": 4, "perte": { "estimations": "fin de la perte inconnue" } }),
        json!({ "dernier_seq_poste": 4, "perte": { "jusqu_a_seq": 9, "estimations": "x" } }),
    ] {
        let (err, v) = appeler(&client, "poste_remplacer", demande(refusee.clone())).await;
        assert!(err, "{refusee} : {v}");
    }
    let successeur = format!("P-{code}-P01B");
    assert!(!postes.path().join(&successeur).exists());
    // Refus de la base (motif trop long) après préparation : dossier mis de côté, outil relançable.
    let perte = json!({ "perte": { "jusqu_a_seq": 7, "estimations": "Z imprimé n° 3" } });
    let mut longue = demande(perte.clone());
    longue["motif"] = json!("m".repeat(300));
    let (err, _) = appeler(&client, "poste_remplacer", longue).await;
    assert!(err);
    assert!(!postes.path().join(&successeur).exists());

    let (err, v) = appeler(&client, "poste_remplacer", demande(perte.clone())).await;
    assert!(!err, "{v}");
    assert_eq!(v["poste"]["source"], successeur.as_str());
    assert_eq!(v["source_precedente"]["dernier_seq"], 0);
    let dossier = postes.path().join(&successeur);
    let config: Value =
        serde_json::from_slice(&std::fs::read(dossier.join("tilo-poste.json")).unwrap()).unwrap();
    assert_eq!(config["poste"], "P01B");
    assert_eq!(config["source_precedente"]["source_id"], source.as_str());
    // Dossier autonome : chemins relatifs, autorité comprise, clés au nom de la source.
    let ca = config["synchronisation"]["ca_serveur"].as_str().unwrap();
    assert!(std::path::Path::new(ca).is_relative() && dossier.join(ca).exists());
    assert!(
        dossier
            .join("cles-developpement/reel-P01B-ml-dsa-87.graine")
            .exists()
    );
    let premier = v["poste"]["jet"]["seq"].as_u64().unwrap();
    for (rang, attendu) in [(1, "SOURCE_REMPLACEE"), (2, "PERTE_DONNEES")] {
        let (_, d) = appeler(
            &client,
            "jet_detail",
            json!({ "source": SERVEUR, "seq": premier + rang }),
        )
        .await;
        assert!(d.to_string().contains(attendu), "{d}");
        assert!(d.to_string().contains(&source), "{d}");
    }
    let (err, _) = appeler(&client, "poste_remplacer", demande(perte)).await;
    assert!(err, "déjà remplacée");
    let (_, v) = appeler(&client, "postes_lister", json!({ "etablissement": code })).await;
    assert_eq!(v["postes"][0]["remplace_par"], successeur.as_str(), "{v}");

    // Liste de prix d'établissement : établissement connu exigé.
    let (err, v) = appeler(
        &client,
        "liste_prix_creer",
        json!({ "code": format!("ETAB-{code}"), "libelle": "Prix test", "etablissements": [code] }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "liste_prix_creer",
        json!({ "code": "ETAB-INCONNU", "libelle": "Prix", "etablissements": ["INCONNU"] }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "INTROUVABLE");

    // Publication : un jeu par établissement, dont le nouveau.
    let (err, v) = appeler(
        &client,
        "catalogue_publier",
        json!({ "confirmer": true, "etablissements": [code] }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["publications"][0]["etablissement"], code.as_str());
    assert_eq!(v["publications"][0]["jet"]["source"], chaine.as_str());
    let (err, v) = appeler(
        &client,
        "etablissement_consulter",
        json!({ "etablissement": code }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(
        v["etablissements"][0]["postes"][0]["source"],
        source.as_str()
    );
    assert!(
        v["etablissements"][0]["catalogue_publie"]["jeu"].is_string(),
        "{v}"
    );
    client.cancel().await.unwrap();
}

/// F-DOC-01, F-DOC-02, F-INT-03 (lot N) : facture depuis un ticket ingéré, sans ressaisie du
/// client la seconde fois, droits FACTURE_EMETTRE / FACTURE_AVOIR (refus au lecteur), avoir
/// soumis à confirmation, détail avec XML CII et PDF, e-reporting préparé en lecture seule.
#[laravel::test(app = app_signee)]
async fn un_comptable_facture_des_tickets_et_prepare_l_e_reporting(app: Application) {
    use base64::Engine as _;
    use tilo_fiscal::chaine::EtatChaine;
    use tilo_fiscal::jet::RefOperateur;
    use tilo_fiscal::numerotation::TypeEnr;
    use tilo_fiscal::politique::PolitiqueVerification;
    use tilo_fiscal::signature::Signataire;
    use tilo_fiscal::temps::DateMetier;
    use tilo_fiscal::ticket::*;
    use tilo_store_pg::Enrolement;

    let _verrou = ORGANISATION.lock().await;
    // Un poste réel avec deux ventes du jour, ingérées dans le registre.
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let source = SourceId::nouveau("P-EFAC-P01").unwrap();
    let pq = SignataireMlDsa87::generer().unwrap();
    let cl = SignataireEcdsaP384::generer().unwrap();
    let genese = depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: source.clone(),
            libelle: "Caisse facturation".to_owned(),
            spki_pq: pq.spki_der().to_vec(),
            spki_cl: cl.spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    let mut etat = EtatChaine::depuis_genese(source.clone(), genese);
    let politique = PolitiqueVerification::pol_fr_2027_1();
    let h = maintenant();
    let jour = DateMetier::depuis_texte(&h.en_rfc3339()[..10]).unwrap();
    let mut lot = Vec::new();
    for (i, pu) in [(1u32, 1200i64), (2, 3600)] {
        let net = Montants {
            ht: pu * 10_000 / 12_000,
            tva: pu - pu * 10_000 / 12_000,
            ttc: pu,
        };
        let ligne = LigneTicket {
            num: 1,
            parent_num: None,
            ref_num: None,
            role: RoleLigne::Article,
            article_ref: ArticleRef {
                id: format!("00000000-0000-0000-0000-00000000000{i}"),
                version: 1,
            },
            code_article: format!("ART{i}"),
            libelle: format!("Article {i}"),
            categorie: "DIVERS".to_owned(),
            unite: "PIECE".to_owned(),
            nature_operation: "BIEN".to_owned(),
            quantite_milli: 1000,
            pu,
            origine_prix: OriginePrix {
                type_origine: "LISTE".to_owned(),
                liste: Some("BASE".to_owned()),
                version_prix: Some(1),
                palier_milli: Some(0),
                menu: None,
                methode: None,
            },
            pu_affiche: None,
            prix_reference: None,
            motif_prix: None,
            prix_barre: None,
            taux_tva_bp: Some(2000),
            taux: Some(ExplicationTaux {
                code_taux: "NORMAL".to_owned(),
                categorie_tva: "S".to_owned(),
                vatex: None,
                mention: None,
                classe_fiscale: "STANDARD".to_owned(),
                regime_conso: "A_EMPORTER".to_owned(),
                version_regle: 1,
                version_taux: 1,
            }),
            brut: pu,
            remises: vec![],
            remise: 0,
            total: net,
            parts_remise_ticket: vec![],
            part_remise_ticket: 0,
            net,
            regime: RegimeLigne::Ca,
        };
        let ticket = TicketCanonV1 {
            mode: source.mode(),
            nature: NatureTicket::Vente,
            correction: None,
            forme: FormeTicket::Ticket,
            lien: None,
            etablissement: Etablissement {
                siren: Siren::nouveau("732829320").unwrap(),
                siret: "73282932000074".to_owned(),
                nom: "Boutique Tilo".to_owned(),
                adresse: "1 place de la Gare, 69000 Lyon".to_owned(),
            },
            poste: source.clone(),
            libelle_poste: "Caisse facturation".to_owned(),
            operateur: Some(RefOperateur {
                id: "OP-1".to_owned(),
                nom_affiche: "Alice".to_owned(),
            }),
            session: None,
            horodatage: Horodatage::depuis_ms_unix(h.ms_unix() - 60_000 + i64::from(i)).unwrap(),
            tz_min: 0,
            date_metier: jour,
            base_calcul: BaseCalcul::Ttc,
            moteur_v: 1,
            lignes: vec![ligne],
            remises_globales: vec![],
            tva: vec![LigneTva {
                taux_tva_bp: 2000,
                montants: net,
            }],
            totaux: net,
            reglements: vec![Reglement {
                num: 1,
                moyen: "CB".to_owned(),
                montant: pu,
                rendu: 0,
                ref_externe: None,
            }],
            client_ref: None,
            version_logicielle: tilo_version::version_livraison().unwrap(),
            hors_ligne: false,
        };
        let signataires: [&dyn Signataire; 2] = [&pq, &cl];
        let enr = etat
            .sceller(
                TypeEnr::TICKET,
                ticket.canoniser().unwrap(),
                &politique,
                &signataires,
            )
            .unwrap();
        etat.avancer(&enr, &politique).unwrap();
        lot.push(enr);
    }
    depot.ingerer_lot(&source, &lot, b"lot").await.unwrap();

    // Lecteur : outils visibles, écriture refusée.
    let (_, jeton) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let lecteur = connecter(&app, &jeton).await;
    let noms: Vec<String> = lecteur
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    for attendu in [
        "facture_creer",
        "facture_avoir",
        "factures_lister",
        "facture_detail",
        "ereporting_preparer",
    ] {
        assert!(noms.iter().any(|n| n == attendu), "{attendu} absent");
    }
    let (err, v) = appeler(
        &lecteur,
        "facture_creer",
        json!({ "client_siren": "552100554", "tickets": ["EFAC-P01-00000001"] }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "REFUS", "{v}");
    lecteur.cancel().await.unwrap();

    // Comptable : facture, puis seconde facture sans ressaisie du client.
    let (_, jeton) = compte_et_jeton(Role::Comptable, Role::Comptable).await;
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "facture_creer",
        json!({ "client_siren": "552100554", "tickets": ["EFAC-P01-00000001"] }),
    )
    .await;
    assert!(err, "client inconnu sans identité : {v}");
    assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{v}");
    let (err, v) = appeler(
        &client,
        "facture_creer",
        json!({
            "client_siren": "552100554",
            "client": { "nom": "Société Cliente", "adresse": "10 rue des Lilas, 75011 Paris" },
            "tickets": ["EFAC-P01-00000001"],
        }),
    )
    .await;
    assert!(!err, "{v}");
    let numero = v["facture"]["numero"].as_str().unwrap().to_owned();
    assert_eq!(v["facture"]["total_ttc"], 1200);
    assert!(v["facture"]["auteur"].as_str().unwrap().starts_with("MCP:"));
    let (err, v) = appeler(
        &client,
        "facture_creer",
        json!({ "client_siren": "552100554", "tickets": ["EFAC-P01-00000002"] }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["facture"]["client"]["nom"], "Société Cliente");
    // Ticket déjà facturé : refus.
    let (err, v) = appeler(
        &client,
        "facture_creer",
        json!({ "client_siren": "552100554", "tickets": ["EFAC-P01-00000001"] }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "SAISIE_INVALIDE", "{v}");

    // Détail : XML CII et PDF.
    let (err, v) = appeler(
        &client,
        "facture_detail",
        json!({ "numero": numero, "pdf": true }),
    )
    .await;
    assert!(!err, "{v}");
    assert!(
        v["xml_cii"]
            .as_str()
            .unwrap()
            .contains("urn:cen.eu:en16931:2017")
    );
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(v["pdf_base64"].as_str().unwrap())
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));

    // Avoir : confirmation exigée, puis émis.
    let (err, v) = appeler(
        &client,
        "facture_avoir",
        json!({ "numero": numero, "motif": "Erreur" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "CONFIRMATION_REQUISE", "{v}");
    let (err, v) = appeler(
        &client,
        "facture_avoir",
        json!({ "numero": numero, "motif": "Erreur de destinataire", "confirmer": true }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["avoir"]["total_ttc"], -1200);
    let (err, v) = appeler(
        &client,
        "factures_lister",
        json!({ "client_siren": "552100554" }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["total"], 3);

    // E-reporting du jour : tickets sans Z, exclus et signalés.
    let (err, v) = appeler(
        &client,
        "ereporting_preparer",
        json!({ "du": jour.en_texte(), "au": jour.en_texte() }),
    )
    .await;
    assert!(!err, "{v}");
    assert_eq!(v["lot"]["format"], "TILO-EREPORTING-B2C/1");
    assert_eq!(v["sha512"].as_str().unwrap().len(), 128);
    client.cancel().await.unwrap();
}

/// D-MCP-02 : le mandat ne couvre que les propositions faites par l'agent. Une proposition saisie
/// au back-office par la même personne (même compte) reste soumise à un autre humain, que
/// l'agent la cite par identifiant, par lot ou demande tout.
#[laravel::test(app = app_signee)]
async fn le_mandat_ne_couvre_pas_une_proposition_humaine_du_meme_compte(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let config = ConfigMcp {
        validation_fiscale: PolitiqueValidation::AgentMandate,
        ..ConfigMcp::default()
    };
    let client = connecter_avec(
        &app,
        &jeton,
        config,
        Arc::new(ArchivageIndisponible(String::new())),
    )
    .await;
    let lot = format!("TVA humaine {}", compte.id);
    let (err, v) = appeler(
        &client,
        "classe_fiscale_proposer",
        json!({ "code": format!("CL-HUM-{}", compte.id), "lot": lot, "actif": false }),
    )
    .await;
    assert!(!err, "{v}");
    // La même proposition, telle que l'inscrit le back-office : auteur = le compte, sans « MCP: ».
    let de_l_agent = Proposition::query()
        .filter(Proposition::id.eq(v["proposition"].as_u64().unwrap()))
        .first()
        .await
        .unwrap()
        .unwrap();
    let lot_humain = format!("{lot} saisie");
    let humaine = laravel::model::create!(Proposition {
        compte_id: compte.id,
        auteur: &compte.identifiant,
        nature: &de_l_agent.nature,
        lot: Some(lot_humain.as_str()),
        resume: &de_l_agent.resume,
        versions: &de_l_agent.versions,
        empreinte: &de_l_agent.empreinte,
    })
    .await
    .unwrap();
    for selection in [
        json!({ "ids": [humaine.id], "confirmer": true }),
        json!({ "lot": lot_humain, "confirmer": true }),
        json!({ "toutes": true, "confirmer": true }),
    ] {
        let (_, v) = appeler(&client, "propositions_valider", selection).await;
        let decidee = app::models::DecisionProposition::query()
            .filter(app::models::DecisionProposition::proposition_id.eq(humaine.id))
            .exists()
            .await
            .unwrap();
        assert!(!decidee, "{v}");
    }
    // Le service commun refuse aussi, sans passer par la sélection de l'outil.
    let registre = laravel::resolve::<app::services::registre::Registre>()
        .await
        .unwrap();
    let decideur = app::services::catalogue::Decideur::Mandat {
        compte_id: compte.id,
        mandataire: format!("MCP:{}", compte.identifiant),
    };
    let refus = app::services::catalogue::valider_lot(
        &registre,
        std::slice::from_ref(&humaine),
        &decideur,
        &auteur_test(),
    )
    .await
    .unwrap();
    assert!(refus.unwrap_err().contains("le mandat ne couvre que"));
    client.cancel().await.unwrap();
}

/// Chaîne serveur configurée mais clé de signature illisible.
fn app_cle_absente() -> Application {
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", banc().url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", "/inexistant/mldsa87.pk8".to_owned())
        .with_env("TILO_CLE_ECDSA_P384", "/inexistant/ecdsa.pk8".to_owned())
        .create()
}

/// TECH-JET-01 : pas de session de service sans son `CONNEXION`.
#[laravel::test(app = app_cle_absente)]
async fn aucune_session_mcp_sans_trace(app: Application) {
    let (_, jeton) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let refus = ServeurMcp::demarrer(
        app.clone(),
        &jeton,
        ConfigMcp::default(),
        Arc::new(ArchivageIndisponible(String::new())),
    )
    .await;
    assert!(matches!(
        refus,
        Err(tilo_mcp::serveur::ErreurDemarrage::Jet(_))
    ));
}

/// Instant à `jours` d'aujourd'hui (RFC 3339).
fn dans(jours: i64) -> String {
    Horodatage::depuis_ms_unix(maintenant().ms_unix() + jours * 86_400_000)
        .unwrap()
        .en_rfc3339()
}

/// TECH-CAT-04, I-CAT-06 : une modification immédiate n'avance pas un changement programmé, une
/// modification sur version périmée est refusée ; une promotion se corrige puis s'arrête par de
/// nouvelles versions (LEG-INALT-01).
#[laravel::test(app = app_signee)]
async fn un_changement_programme_et_une_promotion_se_modifient_sans_perte(app: Application) {
    let _verrou = CATALOGUE.lock().await;
    let (compte, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let (_, refs) = appeler(&client, "catalogue_references", json!({})).await;
    let mut article = json!({
        "code": format!("PROG-{}", compte.id),
        "libelle": "Avant",
        "categorie": refs["categories"][0]["valeur"],
        "classe_fiscale": refs["classes"][0]["valeur"],
        "nature": "STANDARD",
        "nature_operation": "BIEN",
        "unite": "PIECE",
        "mode_quantite": "ENTIERE",
        "liste": id_de(&refs, "listes", "BASE"),
        "prix": "10",
    });
    let (err, v) = appeler(&client, "article_creer", article.clone()).await;
    assert!(!err, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    let champs = article.as_object_mut().unwrap();
    champs.remove("liste");
    champs.remove("prix");
    champs.insert("id".to_owned(), json!(id));

    // Libellé programmé dans dix jours, puis marque changée tout de suite.
    let mut futur = article.clone();
    futur["libelle"] = json!("Après");
    futur["effet"] = json!(dans(10)[..10]);
    let (err, v) = appeler(&client, "article_modifier", futur).await;
    assert!(!err, "{v}");
    let (_, fiche) = appeler(&client, "article_detail", json!({ "id": id })).await;
    assert_eq!(fiche["article"]["libelle"], "Avant", "{fiche}");
    assert_eq!(fiche["programmes"].as_array().unwrap().len(), 1, "{fiche}");
    let mut immediat = article.clone();
    immediat["unite"] = json!("KG");
    immediat["mode_quantite"] = json!("PESEE");
    immediat["version"] = fiche["article"]["version"].clone();
    let (err, v) = appeler(&client, "article_modifier", immediat).await;
    assert!(!err, "{v}");
    let (_, fiche) = appeler(&client, "article_detail", json!({ "id": id })).await;
    assert_eq!(fiche["article"]["libelle"], "Avant", "{fiche}");
    assert_eq!(fiche["article"]["unite"], "KG", "{fiche}");
    assert_eq!(fiche["programmes"].as_array().unwrap().len(), 1, "{fiche}");
    assert!(fiche["programmes"].to_string().contains("Après"), "{fiche}");

    let (err, v) = appeler(
        &client,
        "promotion_creer",
        json!({
            "code": format!("PR-{}", compte.id),
            "libelle": "Remise",
            "type_valeur": "REMISE_POURCENT",
            "valeur": "50",
            "debut": dans(1),
            "articles": [id],
        }),
    )
    .await;
    assert!(!err, "{v}");
    let promo = v["id"].as_str().unwrap().to_owned();
    let (err, v) = appeler(
        &client,
        "promotion_corriger",
        json!({ "id": promo, "type_valeur": "REMISE_POURCENT", "valeur": "5" }),
    )
    .await;
    assert!(!err, "{v}");
    let (err, v) = appeler(
        &client,
        "promotion_corriger",
        json!({ "id": promo, "valeur": "5" }),
    )
    .await;
    assert!(err);
    assert_eq!(erreur(&v), "SAISIE_INVALIDE");
    let (err, v) = appeler(&client, "promotion_arreter", json!({ "id": promo })).await;
    assert!(!err, "{v}");
    // Une liste est rendue en texte : le contenu structuré du protocole est un objet.
    let r = client
        .call_tool(CallToolRequestParams::new("promotions_lister"))
        .await
        .unwrap();
    let texte = format!("{:?}", r.content);
    assert!(texte.contains("ANNULEE"), "{texte}");
    client.cancel().await.unwrap();
}

/// F-RES-12 : une table invalide au milieu d'un lot n'en crée aucune.
#[laravel::test(app = app_signee)]
async fn un_lot_de_bornes_est_controle_avant_d_ecrire(app: Application) {
    let (_, jeton) = compte_et_jeton(Role::Gestionnaire, Role::Gestionnaire).await;
    let client = connecter(&app, &jeton).await;
    let lot = |tables: Value| {
        json!({
            "etablissement": "E01", "tables": tables, "libelle": "Borne de table",
            "url_borne": "https://borne.exemple.fr",
        })
    };
    for tables in [json!(["LOT1", "table invalide"]), json!(["LOT1", "LOT1"])] {
        let (err, v) = appeler(&client, "borne_enregistrer", lot(tables)).await;
        assert!(err, "{v}");
        assert_eq!(erreur(&v), "SAISIE_INVALIDE");
    }
    let (_, v) = appeler(&client, "bornes_lister", json!({})).await;
    assert!(!v.to_string().contains("LOT1"), "{v}");
    let (err, v) = appeler(&client, "borne_enregistrer", lot(json!(["LOT1", "LOT2"]))).await;
    assert!(!err, "{v}");
    assert_eq!(v["bornes"].as_array().unwrap().len(), 2);
    assert!(v["interruption"].is_null());
    client.cancel().await.unwrap();
}

/// Tableau de bord borné : une période de dix ans est refusée, pas calculée.
#[laravel::test(app = app_lecture)]
async fn une_periode_trop_longue_est_refusee(app: Application) {
    let (_, jeton) = compte_et_jeton(Role::Lecteur, Role::Lecteur).await;
    let client = connecter(&app, &jeton).await;
    let (err, v) = appeler(
        &client,
        "tableau_de_bord",
        json!({ "du": "2020-01-01", "au": "2030-01-01" }),
    )
    .await;
    assert!(err, "{v}");
    assert_eq!(erreur(&v), "SAISIE_INVALIDE");
    let (err, v) = appeler(&client, "tableau_de_bord", json!({})).await;
    assert!(!err, "{v}");
    client.cancel().await.unwrap();
}
