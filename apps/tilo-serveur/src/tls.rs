// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Service HTTPS à authentification mutuelle (MS § 7.1) : TLS 1.3, groupes ML-KEM-1024 et
//! certificats ECDSA P-384 (configuration : [`tilo_tls`]).
//!
//! Chaque connexion acceptée porte le certificat client vérifié par `rustls` (chaîne jusqu'à
//! l'autorité des postes) ; son CN est la `source_id` du poste, injectée dans chaque requête
//! comme [`IdentiteClient`]. Un certificat sans CN de source valide n'obtient aucune identité :
//! toutes ses requêtes sont refusées (403) si le mTLS est exigé.

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use hyper::body::Incoming;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::CertificateDer;
use tilo_fiscal::numerotation::SourceId;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt as _;

use crate::IdentiteClient;

/// Erreur d'identification d'un certificat client.
#[derive(Debug, thiserror::Error)]
pub enum ErreurIdentite {
    /// Certificat illisible.
    #[error("certificat illisible : {0}")]
    Certificat(String),
    /// Le sujet ne porte pas exactement un CN.
    #[error("le sujet du certificat doit porter exactement un CN")]
    CnAbsentOuMultiple,
    /// CN qui n'est pas un identifiant de source.
    #[error("CN {0:?} : identifiant de source invalide")]
    SourceInvalide(String),
}

/// Source portée par un certificat client : le CN unique du sujet (ex. `P-E01-P03`).
pub fn source_du_certificat(der: &CertificateDer<'_>) -> Result<SourceId, ErreurIdentite> {
    let (_, certificat) = x509_parser::parse_x509_certificate(der.as_ref())
        .map_err(|e| ErreurIdentite::Certificat(e.to_string()))?;
    let mut cns = certificat.subject().iter_common_name();
    let (Some(cn), None) = (cns.next(), cns.next()) else {
        return Err(ErreurIdentite::CnAbsentOuMultiple);
    };
    let texte = cn
        .as_str()
        .map_err(|e| ErreurIdentite::Certificat(e.to_string()))?;
    SourceId::nouveau(texte).map_err(|_| ErreurIdentite::SourceInvalide(texte.to_owned()))
}

/// Sert `routeur` en HTTPS mTLS sur `ecouteur` jusqu'à ce que `arret` se termine. Les
/// connexions en cours sont interrompues à l'arrêt (elles sont rattachées à cette tâche).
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
                    tracing::warn!(%pair, erreur = %e, "poignée de main TLS refusée");
                    return;
                }
            };
            let identite = tls
                .get_ref()
                .1
                .peer_certificates()
                .and_then(|c| c.first())
                .map(source_du_certificat);
            let identite = match identite {
                Some(Ok(source)) => Some(IdentiteClient(source)),
                Some(Err(e)) => {
                    tracing::warn!(%pair, erreur = %e, "certificat client sans identité de source");
                    None
                }
                None => None,
            };
            let service = routeur.map_request(move |mut requete: axum::http::Request<Incoming>| {
                if let Some(id) = &identite {
                    requete.extensions_mut().insert(id.clone());
                }
                requete
            });
            if let Err(e) = auto::Builder::new(TokioExecutor::new())
                .serve_connection(TokioIo::new(tls), TowerToHyperService::new(service))
                .await
            {
                tracing::debug!(%pair, erreur = %e, "connexion terminée en erreur");
            }
        });
    }
    connexions.shutdown().await;
    Ok(())
}
