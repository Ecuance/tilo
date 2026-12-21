// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire `tilo-mcp` : `tilo-mcp` (stdio, défaut) ou `tilo-mcp http` (fonctionnalité `http`).
//! La sortie standard est réservée au protocole MCP ; le journal technique va sur la sortie
//! d'erreur (`RUST_LOG`, défaut `info`).

use std::process::ExitCode;

use rmcp::ServiceExt as _;
use tilo_mcp::ServeurMcp;
use tilo_mcp::config::{ConfigMcp, VAR_JETON};

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("démarrage du runtime : {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(executer()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn executer() -> Result<(), String> {
    let mode = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "stdio".to_owned());
    let jeton = std::env::var(VAR_JETON)
        .ok()
        .filter(|j| !j.trim().is_empty())
        .ok_or_else(|| {
            format!("{VAR_JETON} manquante (jeton créé par tilo-backoffice jeton:creer)")
        })?;
    let config = ConfigMcp::depuis_env();
    let app = app::configure().try_create().map_err(|e| e.to_string())?;
    let serveur = ServeurMcp::demarrer(
        app,
        &jeton,
        config.clone(),
        tilo_mcp::archivage::par_defaut(),
    )
    .await
    .map_err(|e| e.to_string())?;
    match mode.as_str() {
        "stdio" => {
            let service = serveur
                .serve(rmcp::transport::stdio())
                .await
                .map_err(|e| e.to_string())?;
            service.waiting().await.map_err(|e| e.to_string())?;
            Ok(())
        }
        #[cfg(feature = "http")]
        "http" => tilo_mcp::http::servir(serveur, &config.http_adresse, &jeton).await,
        autre => Err(format!(
            "mode {autre} inconnu : stdio (défaut){}",
            if cfg!(feature = "http") {
                " ou http"
            } else {
                ""
            }
        )),
    }
}
