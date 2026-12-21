// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai : registre fiscal de test (base `tilo_backoffice_fiscal_test_<empreinte>`,
//! migrée par `tilo-store-pg`), dérivée de `TILO_TEST_DATABASE_URL`.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod authentificateur;

use std::sync::OnceLock;

use laravel::Application;

/// Préfixe de la base du registre fiscal de test.
const BASE_FISCALE: &str = "tilo_backoffice_fiscal_test";

/// Nom de la base du registre fiscal de test, suffixé par une empreinte des migrations de
/// `tilo-store-pg` (versions et sommes de contrôle). Deux worktrees ou branches dont les
/// migrations diffèrent n'utilisent donc jamais la même base (sinon `VersionMismatch` de sqlx),
/// et un même jeu de migrations réutilise sa base d'un lancement à l'autre (pas de base orpheline).
/// Empreinte de nommage seulement, sans rôle d'intégrité (ni fiscal ni cryptographique).
fn nom_base_fiscale() -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for m in tilo_store_pg::MIGRATIONS.iter() {
        m.version.hash(&mut h);
        m.checksum.hash(&mut h);
    }
    format!("{BASE_FISCALE}_{:016x}", h.finish())
}

static URL_FISCALE: OnceLock<String> = OnceLock::new();

/// URL du registre fiscal de test, créé et migré une fois par processus.
pub fn url_fiscale() -> String {
    URL_FISCALE
        .get_or_init(|| {
            let admin =
                std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
            let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
            let nom = nom_base_fiscale();
            let url = format!("{racine}/{nom}");
            let cible = url.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async move {
                    let pool = sqlx::PgPool::connect(&admin).await.unwrap();
                    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
                    let _cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                    let existe: Option<i32> =
                        sqlx::query_scalar("SELECT 1 FROM pg_database WHERE datname = $1")
                            .bind(&nom)
                            .fetch_optional(&pool)
                            .await
                            .unwrap();
                    if existe.is_none() {
                        // Nom construit localement (préfixe + empreinte hexadécimale) : aucune
                        // entrée externe. Un processus concurrent (nextest, autre worktree) peut
                        // l'avoir créée entre-temps : 42P04 (duplicate_database) est accepté.
                        if let Err(e) =
                            sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nom}")))
                                .execute(&pool)
                                .await
                        {
                            let doublon = e
                                .as_database_error()
                                .and_then(|d| d.code())
                                .is_some_and(|c| c == "42P04");
                            assert!(doublon, "création de la base de test : {e}");
                        }
                    }
                    pool.close().await;
                    let depot = tilo_store_pg::DepotPg::connecter(&cible).await.unwrap();
                    depot.migrer().await.unwrap();
                });
            })
            .join()
            .unwrap();
            url
        })
        .clone()
}

/// Application de test branchée sur le registre fiscal de test.
pub fn app() -> Application {
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", url_fiscale())
        .create()
}

/// Session dont le second facteur est vérifié pour le compte (D-REF-06).
pub fn session_verifiee(compte: &app::models::Compte) -> serde_json::Value {
    serde_json::json!({ "second_facteur": compte.id })
}

/// Session portant un défi WebAuthn connu (`usage` : `inscription` ou `authentification`),
/// et éventuellement le drapeau du second facteur.
pub fn session_defi(
    compte: &app::models::Compte,
    usage: &str,
    defi: &[u8],
    verifiee: bool,
) -> serde_json::Value {
    let mut s = serde_json::json!({
        "webauthn_defi": {
            "usage": usage,
            "compte": compte.id,
            "defi": app::services::webauthn::b64(defi),
            "expire": i64::MAX,
        }
    });
    if verifiee {
        s["second_facteur"] = serde_json::json!(compte.id);
    }
    s
}

/// Options minimales portant un défi (pour l'authentificateur simulé).
pub fn options_defi(defi: &[u8]) -> serde_json::Value {
    serde_json::json!({ "challenge": app::services::webauthn::b64(defi) })
}
