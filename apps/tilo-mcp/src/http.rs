// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Transport HTTP « streamable » (MCP 2026-07-28), en option (fonctionnalité `http`) : point
//! d'entrée unique `/mcp`, sans état, réponses JSON. Le jeton de service est exigé à chaque
//! requête en en-tête `Authorization: Bearer` (comparaison à temps constant) ; l'écoute est
//! limitée à l'interface locale (exposition éventuelle par un mandataire TLS 1.3, ADR 0001).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use crate::ServeurMcp;

/// Vrai si l'en-tête porte exactement le jeton attendu.
fn autorise(entete: Option<&str>, attendu: &[u8]) -> bool {
    let Some(jeton) = entete.and_then(|v| v.strip_prefix("Bearer ")) else {
        return false;
    };
    aws_lc_rs::constant_time::verify_slices_are_equal(jeton.trim().as_bytes(), attendu).is_ok()
}

/// Sert le serveur MCP en HTTP sur `adresse` (boucle locale seulement).
pub async fn servir(serveur: ServeurMcp, adresse: &str, jeton: &str) -> Result<(), String> {
    let adresse: SocketAddr = adresse
        .parse()
        .map_err(|e| format!("TILO_MCP_HTTP_ADRESSE : {e}"))?;
    if !adresse.ip().is_loopback() {
        return Err(
            "écoute HTTP limitée à la boucle locale (127.0.0.1 / ::1) : exposer par un mandataire TLS"
                .to_owned(),
        );
    }
    let service = StreamableHttpService::new(
        move || Ok(serveur.clone()),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true),
    );
    let attendu: Arc<Vec<u8>> = Arc::new(jeton.trim().as_bytes().to_vec());
    let routeur = axum::Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let attendu = Arc::clone(&attendu);
            async move {
                let entete = req
                    .headers()
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok());
                if autorise(entete, &attendu) {
                    next.run(req).await
                } else {
                    tracing::warn!("requête MCP HTTP refusée : jeton absent ou faux");
                    StatusCode::UNAUTHORIZED.into_response()
                }
            }
        }));
    let ecoute = tokio::net::TcpListener::bind(adresse)
        .await
        .map_err(|e| format!("écoute sur {adresse} : {e}"))?;
    tracing::info!(%adresse, "serveur MCP HTTP prêt (/mcp)");
    axum::serve(ecoute, routeur)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton_bearer_exact() {
        assert!(autorise(Some("Bearer abc"), b"abc"));
        assert!(!autorise(Some("Bearer abd"), b"abc"));
        assert!(!autorise(Some("abc"), b"abc"));
        assert!(!autorise(None, b"abc"));
    }
}
