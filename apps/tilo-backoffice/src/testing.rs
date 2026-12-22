// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Application de test : base PostgreSQL de test dérivée de `TILO_TEST_DATABASE_URL`
//! (base `tilo_backoffice_test` et ses copies numérotées, jamais la base de développement).

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::foundation::ApplicationBuilder;

/// Nom de la base de test du back-office (copies `tilo_backoffice_test_unit_N` créées par
/// Laravel ; seules les tables du schéma `backoffice` y sont migrées).
pub const BASE_DE_TEST: &str = "tilo_backoffice_test";

/// Crée une application de test.
pub fn create() -> Application {
    configure().create()
}

/// Configuration de test : sessions en mémoire, base dédiée, registre fiscal de test.
pub fn configure() -> ApplicationBuilder {
    let fiscal = std::env::var("TILO_TEST_DATABASE_URL").unwrap_or_default();
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            (
                "APP_KEY",
                "base64:dGlsby1iYWNrb2ZmaWNlLWNsZS1kZS10ZXN0LTMyb2M=",
            ),
            ("CACHE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
        ])
        // Base jetable sans les migrations de tilo-store-pg : son schéma est créé ici.
        .with_config(|config, env| {
            config
                .database
                .add_connection(
                    "postgres",
                    ConnectionConfig::new("postgres://postgres@127.0.0.1/tilo_dev")
                        .initialize("CREATE SCHEMA IF NOT EXISTS backoffice")
                        .initialize("SET search_path TO backoffice"),
                )
                .apply_env(env);
        })
        .with_env("DATABASE_URL", url_base_de_test(&fiscal))
        .with_env("TILO_DATABASE_URL", fiscal)
        .refresh_database()
}

/// Remplace le nom de la base dans une URL PostgreSQL (`…/base?options`).
#[must_use]
pub fn url_base_de_test(url: &str) -> String {
    let (sans_options, options) = match url.split_once('?') {
        Some((u, o)) => (u, Some(o)),
        None => (url, None),
    };
    let racine = match sans_options.rsplit_once('/') {
        Some((r, _)) if r.contains("://") && r.len() > r.find("://").map_or(0, |i| i + 3) => r,
        _ => sans_options,
    };
    match options {
        Some(o) => format!("{racine}/{BASE_DE_TEST}?{o}"),
        None => format!("{racine}/{BASE_DE_TEST}"),
    }
}
