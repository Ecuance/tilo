// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! HTTPS de la borne : TLS 1.3 seul, échange de clés **ML-KEM-1024** (groupes
//! `SECP384R1MLKEM1024` et `MLKEM1024`), AES-256-GCM, certificat serveur ECDSA P-384 : fournisseur
//! `tilo_tls::fournisseur` restreint à l'ADR 0001. Pas de certificat client : la
//! borne s'authentifie par son jeton (en-tête `Authorization`).
//!
//! Compatibilité des navigateurs : voir D-BOR-03 (le navigateur de la tablette ou du téléphone
//! doit proposer un groupe ML-KEM-1024 ; sinon un mandataire TLS 1.3 conforme à l'ADR 0001 est
//! placé devant la borne, comme pour le back-office).

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;

/// Configuration TLS du serveur de borne (sans authentification du client).
pub fn config_serveur(
    chaine: Vec<CertificateDer<'static>>,
    cle: PrivateKeyDer<'static>,
) -> Result<ServerConfig, rustls::Error> {
    let mut config = ServerConfig::builder_with_provider(tilo_tls::fournisseur())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chaine, cle)?;
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// Sert `routeur` en HTTPS sur `ecouteur` jusqu'à la fin de `arret`.
pub async fn servir(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
) -> std::io::Result<()> {
    let accepteur = TlsAcceptor::from(config);
    let mut connexions = JoinSet::new();
    tokio::pin!(arret);
    loop {
        let (flux, pair) = tokio::select! {
            () = &mut arret => break,
            Some(_) = connexions.join_next(), if !connexions.is_empty() => continue,
            accepte = ecouteur.accept() => match accepte {
                Ok(a) => a,
                Err(e) => {
                    tracing::warn!(erreur = %e, "accept TCP");
                    continue;
                }
            },
        };
        let accepteur = accepteur.clone();
        let routeur = routeur.clone();
        connexions.spawn(async move {
            let tls = match accepteur.accept(flux).await {
                Ok(t) => t,
                Err(e) => {
                    tracing::debug!(%pair, erreur = %e, "poignée de main TLS refusée");
                    return;
                }
            };
            if let Err(e) = auto::Builder::new(TokioExecutor::new())
                .serve_connection(TokioIo::new(tls), TowerToHyperService::new(routeur))
                .await
            {
                tracing::debug!(%pair, erreur = %e, "connexion terminée en erreur");
            }
        });
    }
    connexions.shutdown().await;
    Ok(())
}
