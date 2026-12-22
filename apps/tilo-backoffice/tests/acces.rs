// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Accès au back-office tracés au JET (LEG-SECU-01, TECH-JET-01, INA § 6.4.2, D-INA-09) :
//! connexions, déconnexions, échecs agrégés, verrouillages, secrets et comptes gérés en
//! console ; aucune session sans trace quand la chaîne est configurée. Registre fiscal propre au
//! processus, chaîne `SRV-E01`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;

use std::path::PathBuf;
use std::sync::OnceLock;

use app::models::{Compte, MOT_DE_PASSE_TEST};
use laravel::testing::prelude::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::DepotPg;

const SERVEUR: &str = "SRV-E01";

struct Banc {
    url: String,
    cle_pq: PathBuf,
    cle_cl: PathBuf,
}

static BANC: OnceLock<Banc> = OnceLock::new();

/// Registre neuf (pid) et clés de la chaîne serveur en PKCS#8.
fn banc() -> &'static Banc {
    BANC.get_or_init(|| {
        let admin =
            std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
        let nom = format!("tilo_backoffice_reporting_{}_1", std::process::id());
        let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
        let url = format!("{racine}/{nom}");
        let cible = url.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                cluster.creer_base_neuve(&nom).await.unwrap();
                let depot = DepotPg::connecter(&cible).await.unwrap();
                depot.migrer().await.unwrap();
            });
        })
        .join()
        .unwrap();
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
        Banc {
            url,
            cle_pq,
            cle_cl,
        }
    })
}

fn configuration(cle_pq: &std::path::Path) -> laravel::foundation::ApplicationBuilder {
    let b = banc();
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", b.url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
}

fn app_signee() -> Application {
    configuration(&banc().cle_pq).create()
}

/// Chaîne serveur configurée mais inutilisable (fichier de clé absent).
fn app_en_panne() -> Application {
    configuration(std::path::Path::new("/chemin/absent/mldsa87.pk8")).create()
}

/// Application sans chaîne serveur (les essais n'y sont pas inscrits) et ses mandataires déclarés.
fn app_mandataires(liste: &str) -> Application {
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", banc().url.clone())
        .with_env("TILO_MANDATAIRES_CONFIANCE", liste.to_owned())
        .create()
}

fn app_derriere_mandataire() -> Application {
    app_mandataires("10.0.0.1, 10.1.0.0/16")
}

/// « Tout le monde » : refusé, aucun mandataire de confiance.
fn app_mandataires_tous() -> Application {
    app_mandataires("*")
}

fn app_sans_mandataire() -> Application {
    app_mandataires("")
}

async fn evenements(code: CodeJet) -> Vec<EvenementJet> {
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let mut sortie = Vec::new();
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement(SERVEUR, seq).await.unwrap() {
        if let Ok(e) = EvenementJet::depuis_canon(&enr.canon)
            && e.code == code
        {
            sortie.push(e);
        }
        seq += 1;
    }
    sortie
}

fn texte(e: &EvenementJet, champ: &str) -> String {
    match e.details.get(champ) {
        Some(ValeurCanonique::Chaine(t)) => t.clone(),
        autre => format!("{autre:?}"),
    }
}

fn entier(e: &EvenementJet, champ: &str) -> i64 {
    match e.details.get(champ) {
        Some(ValeurCanonique::Entier(n)) => *n,
        _ => -1,
    }
}

async fn tenter(app: &Application, ip: [u8; 4], identifiant: &str, mdp: &str) -> u16 {
    app.post("/connexion")
        .with_ip(ip)
        .form([("identifiant", identifiant), ("mot_de_passe", mdp)])
        .await
        .status()
        .as_u16()
}

#[laravel::test(app = app_signee)]
async fn connexion_et_deconnexion_inscrites(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let reponse = app
        .post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE_TEST),
        ])
        .await;
    reponse
        .assert_redirect_to("/")
        .assert_authenticated_as(&compte);
    let siens = |e: &EvenementJet| {
        e.operateur
            .as_ref()
            .is_some_and(|o| o.id == compte.identifiant)
    };
    let connexions: Vec<_> = evenements(CodeJet::Connexion).await;
    let c = connexions.iter().find(|e| siens(e)).expect("JET CONNEXION");
    assert_eq!(texte(c, "methode"), "MOT_DE_PASSE");
    assert_eq!(texte(c, "role_effectif"), "GESTIONNAIRE");
    assert_eq!(texte(c, "terminal"), "BACKOFFICE");

    app.post("/deconnexion")
        .with_cookies_from(&reponse)
        .await
        .assert_redirect_to("/connexion")
        .assert_guest();
    let fins = evenements(CodeJet::Deconnexion).await;
    let d = fins.iter().find(|e| siens(e)).expect("JET DECONNEXION");
    assert_eq!(texte(d, "motif"), "MANUELLE");
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn echecs_d_un_compte_puis_verrouillage(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    let id = compte.identifiant.as_str();
    let saisie = "mot-de-passe-saisi-par-erreur";
    for _ in 0..5 {
        assert_ne!(tenter(&app, [192, 0, 2, 1], id, saisie).await, 429);
    }
    // Verrou : même le bon mot de passe est refusé depuis cette adresse, sans nouvel événement.
    for mdp in [saisie, MOT_DE_PASSE_TEST, MOT_DE_PASSE_TEST] {
        assert_eq!(tenter(&app, [192, 0, 2, 1], id, mdp).await, 429);
    }
    let echecs: Vec<_> = evenements(CodeJet::EchecConnexion)
        .await
        .into_iter()
        .filter(|e| texte(e, "identifiant") == id)
        .collect();
    let rangs: Vec<i64> = echecs
        .iter()
        .map(|e| entier(e, "echecs_consecutifs"))
        .collect();
    assert_eq!(rangs, [1, 2, 3, 4, 5]);
    assert!(echecs.iter().all(|e| texte(e, "methode") == "MOT_DE_PASSE"));
    assert!(!format!("{echecs:?}").contains(saisie));
    let verrous: Vec<_> = evenements(CodeJet::CompteVerrouille)
        .await
        .into_iter()
        .filter(|e| texte(e, "utilisateur") == id)
        .collect();
    assert_eq!(verrous.len(), 1, "un seul verrouillage par série");
    assert_eq!(texte(&verrous[0], "action"), "VERROUILLE");
    assert!(entier(&verrous[0], "duree_s") > 0);
    // Un tiers ne bloque pas le compte : son titulaire se connecte d'une autre adresse.
    app.post("/connexion")
        .with_ip([192, 0, 2, 2])
        .form([("identifiant", id), ("mot_de_passe", MOT_DE_PASSE_TEST)])
        .await
        .assert_authenticated_as(&compte);
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn identifiants_inconnus_agreges_sans_la_saisie(app: Application) -> laravel::Result<()> {
    for i in 0..12_u8 {
        let saisie = format!("saisie-brute-{i}@exemple.test");
        let statut = tenter(&app, [198, 51, 100, i], &saisie, "x").await;
        assert_ne!(statut, 429);
    }
    let echecs: Vec<_> = evenements(CodeJet::EchecConnexion)
        .await
        .into_iter()
        .filter(|e| texte(e, "identifiant") == "INCONNU")
        .collect();
    let rangs: Vec<i64> = echecs
        .iter()
        .map(|e| entier(e, "echecs_consecutifs"))
        .collect();
    assert_eq!(rangs, [1, 2, 3, 4, 5, 10], "chaîne bornée (D-INA-09)");
    assert!(!format!("{echecs:?}").contains("saisie-brute"));
    assert!(
        !evenements(CodeJet::CompteVerrouille)
            .await
            .iter()
            .any(|e| texte(e, "utilisateur") == "INCONNU")
    );
    Ok(())
}

#[laravel::test(app = app_en_panne)]
async fn aucune_session_sans_trace(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    let reponse = app
        .post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE_TEST),
        ])
        .await;
    reponse.assert_status(503).assert_guest();
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn comptes_et_jetons_de_la_console_inscrits(app: Application) -> laravel::Result<()> {
    let id = format!("console-{}", std::process::id());
    app.command_args(["compte:creer", &id, "Compte console", "--role", "COMPTABLE"])
        .expects_password("Mot de passe ?", "phrase-secrete-initiale")
        .await
        .assert_successful();
    app.command_args(["compte:mot-de-passe", &id])
        .expects_password("Mot de passe ?", "phrase-secrete-suivante")
        .await
        .assert_successful();
    app.command_args(["jeton:creer", &id, "Agent", "--role", "LECTEUR"])
        .await
        .assert_successful();
    let compte = Compte::query()
        .filter(Compte::identifiant.eq(id.as_str()))
        .first()
        .await?
        .unwrap();
    let jeton = app::models::JetonService::query()
        .filter(app::models::JetonService::compte_id.eq(compte.id))
        .first()
        .await?
        .unwrap();
    app.command_args(["jeton:revoquer", &jeton.prefixe])
        .await
        .assert_successful();

    let params = evenements(CodeJet::ParamModifie).await;
    let de = |table: &str, objet: &str| {
        params
            .iter()
            .filter(|e| texte(e, "table") == table && texte(e, "id") == objet)
            .count()
    };
    assert_eq!(de("backoffice.comptes", &id), 1);
    assert_eq!(de("backoffice.jetons_service", &jeton.prefixe), 2);
    let secrets = evenements(CodeJet::SecretUtilisateurModifie).await;
    let s = secrets
        .iter()
        .find(|e| texte(e, "utilisateur") == id)
        .expect("JET SECRET_UTILISATEUR_MODIFIE");
    assert_eq!(texte(s, "nature"), "MOT_DE_PASSE");
    assert!(!format!("{params:?}{secrets:?}").contains("phrase-secrete"));
    Ok(())
}

/// Essais depuis une même adresse, avec un identifiant et une adresse annoncée
/// (`X-Forwarded-For`) différents à chaque fois ; vrai si l'un des `max` essais est refusé (429).
async fn refuse_avant(app: &Application, max: u8) -> bool {
    for i in 0..max {
        let r = app
            .post("/connexion")
            .with_ip([10, 0, 0, 1])
            .header("x-forwarded-for", format!("203.0.113.{i}"))
            .form([
                ("identifiant", format!("essai-{i}").as_str()),
                ("mot_de_passe", "x"),
            ])
            .await;
        if r.status().as_u16() == 429 {
            return true;
        }
    }
    false
}

#[laravel::test(app = app_sans_mandataire)]
async fn adresse_annoncee_ignoree_par_defaut(app: Application) -> laravel::Result<()> {
    assert!(refuse_avant(&app, 60).await);
    Ok(())
}

#[laravel::test(app = app_mandataires_tous)]
async fn mandataires_tous_refuses(app: Application) -> laravel::Result<()> {
    assert!(refuse_avant(&app, 60).await);
    Ok(())
}

#[laravel::test(app = app_derriere_mandataire)]
async fn adresse_du_client_lue_derriere_un_mandataire(app: Application) -> laravel::Result<()> {
    assert!(!refuse_avant(&app, 30).await);
    Ok(())
}
