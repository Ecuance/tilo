//! Binaire du serveur de stockage fiscal Tilo.
//!
//! Variables d'environnement :
//! - `TILO_DATABASE_URL` (obligatoire) : URL PostgreSQL du rôle applicatif ;
//! - `TILO_ECOUTE` (défaut `127.0.0.1:8080`) : adresse d'écoute ;
//! - `TILO_MIGRER=1` : applique les migrations au démarrage (développement ; en production, les
//!   migrations sont passées par le rôle de migration, jamais par le rôle applicatif).

use std::process::ExitCode;
use std::sync::Arc;

use tilo_store_pg::DepotPg;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    match demarrer().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(erreur = %e, "arrêt du serveur");
            ExitCode::FAILURE
        }
    }
}

async fn demarrer() -> Result<(), String> {
    let url =
        std::env::var("TILO_DATABASE_URL").map_err(|_| "TILO_DATABASE_URL manquante".to_owned())?;
    let ecoute = std::env::var("TILO_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8080".to_owned());
    let depot = DepotPg::connecter(&url).await.map_err(|e| e.to_string())?;
    if std::env::var("TILO_MIGRER").is_ok_and(|v| v == "1") {
        depot.migrer().await.map_err(|e| e.to_string())?;
    }
    let ecouteur = tokio::net::TcpListener::bind(&ecoute)
        .await
        .map_err(|e| format!("écoute sur {ecoute} : {e}"))?;
    tracing::info!(%ecoute, version = env!("CARGO_PKG_VERSION"), "serveur Tilo démarré");
    axum::serve(ecouteur, tilo_serveur::routeur(Arc::new(depot)))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| e.to_string())
}
