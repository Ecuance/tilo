// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Connexion Laravel : tables propres au back-office dans le schéma `backoffice` (jamais dans
//! les schémas fiscaux `fiscal`, `referentiel`, `technique` : ADR 0004 § 4).

use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/tilo_dev")
                .initialize("CREATE SCHEMA IF NOT EXISTS backoffice")
                .initialize("SET search_path TO backoffice"),
        )
        .apply_env(env);

    database
}
