// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Le back-office et ses migrations sous le rôle applicatif `caisse_app` (I-INA-02), qui n'a ni
//! `CREATE` sur la base ni la propriété des tables d'un autre rôle : sur une base neuve, puis sur
//! une base que son propriétaire avait déjà migrée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;
#[path = "commun/signe.rs"]
mod signe;

use std::process::Command;
use std::sync::OnceLock;

use app::models::{Compte, MOT_DE_PASSE_TEST};
use laravel::testing::prelude::*;
use signe::{SERVEUR, banc};
use tilo_store_pg::DepotPg;

const APP_KEY: &str = "base64:dGlsby1iYWNrb2ZmaWNlLWNsZS1kZS10ZXN0LTMyb2M=";

/// Même base, sous le rôle applicatif.
fn sous_le_service(url: &str) -> String {
    let separateur = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separateur}options=-c%20role%3Dcaisse_app")
}

/// Lance le vrai binaire `tilo-backoffice migrate`.
fn migrer_backoffice(url: &str) -> (bool, String) {
    let ailleurs = tempfile::tempdir().unwrap();
    let r = Command::new(env!("CARGO_BIN_EXE_tilo-backoffice"))
        .args(["migrate", "--force"])
        .current_dir(ailleurs.path())
        .env("DATABASE_URL", url)
        .env("APP_KEY", APP_KEY)
        .env("APP_ENV", "production")
        .output()
        .unwrap();
    let texte = format!(
        "{}{}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    (r.status.success(), texte)
}

async fn base(rang: u8) -> String {
    let admin = std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
    let nom = format!("tilo_backoffice_reporting_{}_{rang}", std::process::id());
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
    format!("{racine}/{nom}")
}

async fn migrer_registre(url: &str) {
    let _cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    DepotPg::connecter(url)
        .await
        .unwrap()
        .migrer()
        .await
        .unwrap();
}

#[tokio::test]
async fn migrations_sous_le_role_applicatif_sur_une_base_neuve() {
    let url = base(2).await;
    migrer_registre(&url).await;
    let (reussi, sortie) = migrer_backoffice(&sous_le_service(&url));
    assert!(reussi, "{sortie}");
}

/// Installation antérieure : le propriétaire de la base avait créé le schéma et les tables. Après
/// les migrations du registre, le rôle applicatif passe la suivante, qui modifie une table.
#[tokio::test]
async fn migrations_sous_le_role_applicatif_sur_une_base_du_proprietaire() {
    reprendre_base_du_proprietaire(&base(3).await).await;
}

/// La même, dont le rôle de migration n'est pas superutilisateur : il administre `caisse_app` sans
/// pouvoir l'endosser, et ne le peut pas davantage ensuite.
#[tokio::test]
async fn migrations_par_un_proprietaire_sans_superpouvoirs() {
    let admin = std::env::var("TILO_TEST_DATABASE_URL").unwrap();
    let url = base(4).await;
    let nom = url.rsplit_once('/').unwrap().1.to_owned();
    let role = format!("tilo_essai_migration_{}", std::process::id());
    let pool = sqlx::PgPool::connect(&admin).await.unwrap();
    let executer = async |sql: String| {
        let _cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&pool).await
    };
    executer(format!(
        "CREATE ROLE {role} NOLOGIN; GRANT caisse_app TO {role} \
           WITH ADMIN TRUE, INHERIT FALSE, SET FALSE; ALTER DATABASE {nom} OWNER TO {role}"
    ))
    .await
    .unwrap();
    let essai = tokio::task::spawn_blocking({
        let url = format!("{url}?options=-c%20role%3D{role}");
        move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(reprendre_base_du_proprietaire(&url));
        }
    })
    .await;
    let endosse: bool = sqlx::query_scalar("SELECT pg_has_role($1, 'caisse_app', 'SET')")
        .bind(&role)
        .fetch_one(&pool)
        .await
        .unwrap();
    // Le rôle est commun au cluster : retiré même si l'essai a échoué.
    executer(format!("DROP DATABASE {nom} WITH (FORCE)"))
        .await
        .unwrap();
    executer(format!("DROP OWNED BY {role}; DROP ROLE {role}"))
        .await
        .unwrap();
    essai.unwrap();
    assert!(!endosse, "caisse_app laissé au rôle de migration");
}

async fn reprendre_base_du_proprietaire(url: &str) {
    let pool = sqlx::PgPool::connect(url).await.unwrap();
    sqlx::raw_sql("CREATE SCHEMA backoffice")
        .execute(&pool)
        .await
        .unwrap();
    let (reussi, sortie) = migrer_backoffice(url);
    assert!(reussi, "{sortie}");
    // État d'avant la dernière migration du back-office.
    let retirees =
        sqlx::query("DELETE FROM backoffice.migrations WHERE migration LIKE '%_000011_%'")
            .execute(&pool)
            .await
            .unwrap();
    assert_eq!(retirees.rows_affected(), 1);
    sqlx::raw_sql("ALTER TABLE backoffice.cles_webauthn DROP COLUMN revoquee_le")
        .execute(&pool)
        .await
        .unwrap();
    migrer_registre(url).await;

    let service = match url.split_once('?') {
        Some((sans_role, _)) => sous_le_service(sans_role),
        None => sous_le_service(url),
    };
    let (reussi, sortie) = migrer_backoffice(&service);
    assert!(reussi, "{sortie}");
    let ailleurs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_class WHERE relnamespace = 'backoffice'::regnamespace \
         AND relkind IN ('r', 'S') AND relowner <> 'caisse_app'::regrole",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ailleurs, 0, "objets restés à un autre rôle");
}

static BASE_APPLICATION: OnceLock<String> = OnceLock::new();

/// L'application comme en production : une seule base, un seul rôle, aucune transaction de test.
fn app_du_service() -> Application {
    let b = banc();
    let url = BASE_APPLICATION.get_or_init(|| {
        let url = sous_le_service(&b.url);
        let (reussi, sortie) = migrer_backoffice(&url);
        assert!(reussi, "{sortie}");
        url
    });
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_KEY", APP_KEY),
            ("CACHE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("SESSION_DRIVER", "database"),
        ])
        .with_env("DATABASE_URL", url.clone())
        .with_env("TILO_DATABASE_URL", url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", b.cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
        .create()
}

/// Connexion (inscrite au JET), puis chaque page et une écriture de catalogue.
#[laravel::test(app = app_du_service)]
async fn application_sous_le_role_applicatif(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE_TEST),
        ])
        .await
        .assert_redirect();
    for page in [
        "/",
        "/catalogue",
        "/catalogue/apercu",
        "/catalogue/articles/nouveau",
        "/catalogue/listes",
        "/catalogue/promotions",
        "/catalogue/propositions",
        "/cuisine",
        "/site/commandes",
        "/site/reglages",
        "/compte/securite",
        "/tickets",
        "/factures",
        "/clotures",
        "/journal",
        "/synchronisation",
        "/archives",
        "/exports",
    ] {
        let r = app.get(page).acting_as(&compte).await;
        assert_eq!(r.status().as_u16(), 200, "{page}");
    }
    app.post("/catalogue/import")
        .acting_as(&compte)
        .with_session(commun::session_verifiee(&compte))
        .form([("catalogue", tilo_referentiel::exemple::CATALOGUE_TEST_JSON)])
        .await
        .assert_redirect_to("/catalogue/propositions");
    Ok(())
}
