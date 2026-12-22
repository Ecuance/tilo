// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Connexion Laravel : tables propres au back-office dans le schéma `backoffice` (jamais dans
//! les schémas fiscaux `fiscal`, `referentiel`, `technique` : ADR 0004 § 4). Le schéma est créé par
//! les migrations de `tilo-store-pg` (0017), à passer avant celles du back-office : le rôle
//! applicatif `caisse_app` n'a pas `CREATE` sur la base (I-INA-02).

use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/tilo_dev")
                .initialize("SET search_path TO backoffice"),
        )
        .apply_env(env);

    database
}
