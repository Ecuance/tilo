// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Supprime les bases de test orphelines (préfixes de [`tilo_essais_pg::PREFIXES_BASES_DE_TEST`])
//! laissées par les tests PostgreSQL interrompus ou terminés : chaque lancement en crée une par
//! test (pid), jamais supprimée. Base de **test** seulement : la base de développement et toute
//! base sans préfixe de test sont ignorées ; une base encore ouverte par un test en cours est
//! laissée (`DROP DATABASE` sans `FORCE` échoue alors).
//!
//! Usage : `cargo run -p tilo-essais-pg --bin tilo-nettoyer-bases-test [-- --supprimer]`
//! (sans `--supprimer` : liste seulement). URL : `TILO_TEST_DATABASE_URL`.

use sqlx::{Connection, PgConnection};

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let supprimer = std::env::args().any(|a| a == "--supprimer");
    let url = std::env::var(tilo_essais_pg::VARIABLE_URL).map_err(|_| {
        sqlx::Error::Configuration(format!("{} absente", tilo_essais_pg::VARIABLE_URL).into())
    })?;
    let mut c = PgConnection::connect(&url).await?;
    let noms: Vec<String> =
        sqlx::query_scalar("SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY 1")
            .fetch_all(&mut c)
            .await?;
    let cibles: Vec<&String> = noms
        .iter()
        .filter(|n| tilo_essais_pg::est_base_de_test(n))
        .collect();
    println!(
        "{} base(s) de test orpheline(s) sur {} base(s).",
        cibles.len(),
        noms.len()
    );
    if !supprimer {
        println!("Liste seulement : relancer avec --supprimer pour les supprimer.");
        return Ok(());
    }
    let (mut faites, mut ouvertes) = (0_u32, 0_u32);
    for nom in cibles {
        // Nom lu dans pg_database et filtré par est_base_de_test (préfixe connu, chiffres et
        // « _ » seulement) : aucune injection possible ; guillemets doubles par prudence.
        match sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS \"{nom}\""
        )))
        .execute(&mut c)
        .await
        {
            Ok(_) => faites += 1,
            Err(e) => {
                ouvertes += 1;
                eprintln!("{nom} laissée : {e}");
            }
        }
    }
    println!("{faites} base(s) supprimée(s), {ouvertes} laissée(s) (en cours d'utilisation).");
    c.close().await
}
