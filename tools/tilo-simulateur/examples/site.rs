// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Site de vente en ligne en local, paiement simulé compris : voir `scripts/demo-site.sh`.
//!
//! Crée sa propre base de test et ses propres clés, puis les supprime à l'arrêt (Ctrl-C).
//! Variables : `TILO_TEST_DATABASE_URL` (rôle qui peut créer des bases) et `SERVER_PORT` (défaut
//! 8000).
// Exemple de démonstration : une erreur l'arrête avec son message.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::ExitCode;

use tilo_simulateur::SiteSimule;
use tilo_store_pg::DepotPg;

fn main() -> ExitCode {
    let url = std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL attendue");
    let port = std::env::var("SERVER_PORT").unwrap_or_else(|_| "8000".to_owned());
    let nom = format!("tilo_simulateur_{}", std::process::id());
    let (racine_url, _) = url.rsplit_once('/').expect("URL PostgreSQL complète");
    let url_base = format!("{racine_url}/{nom}");
    let dossier = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let serveur = rt.block_on(async {
        let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
        cluster.creer_base_neuve(&nom).await.unwrap();
        let depot = DepotPg::connecter(&url_base).await.unwrap();
        depot.migrer().await.unwrap();
        cluster.liberer().await.unwrap();
        SiteSimule::demarrer(depot, dossier.path()).await.unwrap()
    });
    let adresse = format!("http://localhost:{port}");
    println!(
        "Site de démonstration : {adresse} (serveur {})",
        serveur.serveur.url()
    );
    let mut environnement = serveur.environnement();
    let sessions = dossier.path().join("sessions").display().to_string();
    for (n, v) in [
        (
            "APP_BASE_PATH",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/tilo-site"),
        ),
        ("APP_ENV", "local"),
        ("APP_DEBUG", "false"),
        ("APP_NAME", "Épicerie du Port"),
        ("APP_URL", &adresse),
        // Clé publique de démonstration : les sessions disparaissent avec le dossier temporaire.
        (
            "APP_KEY",
            "base64:dGlsby1zaXRlLWNsZS1kZS1kZW1vLTMyLW9jdGV0cyE=",
        ),
        ("INERTIA_SSR", "false"),
        ("LOG_CHANNEL", "stderr"),
        ("SERVER_PORT", &port),
        ("TILO_SITE_SESSIONS", &sessions),
    ] {
        environnement.push((n.to_owned(), v.to_owned()));
    }
    let code = tilo_site::configure().with_envs(environnement).run();
    rt.block_on(async {
        serveur.arreter().await;
        let sql = format!("DROP DATABASE IF EXISTS {nom} WITH (FORCE)");
        let mut c = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
            .await
            .unwrap();
        // Nom construit ici (pid) : aucune entrée extérieure.
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut c)
            .await
            .unwrap();
    });
    code
}
