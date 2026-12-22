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
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
pub use tilo_tls::connexions::Limites;
use tilo_tls::connexions::{Ouvertes, pause_apres_erreur};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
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

/// Limites de la borne : joignable depuis le réseau des clients, elle sert des navigateurs anonymes
/// (F-SEC-08). Une connexion est donc fermée après dix minutes, le navigateur en ouvre une autre ;
/// le plafond par origine est plus haut que pour les postes : derrière un mandataire ou un NAT,
/// tous les clients ont la même adresse.
#[must_use]
pub fn limites() -> Limites {
    Limites {
        connexion: Some(Duration::from_secs(600)),
        connexions_par_ip: 256,
        ..Limites::default()
    }
}

/// Requêtes HTTP/2 simultanées par connexion.
const FLUX_HTTP2_MAX: u32 = 32;

/// Sert `routeur` en HTTPS sur `ecouteur` jusqu'à la fin de `arret`, avec les [`limites`] de
/// la borne. À l'arrêt, les requêtes en cours ont [`Limites::vidange`] pour finir.
pub async fn servir(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
) -> std::io::Result<()> {
    servir_avec(ecouteur, config, routeur, arret, limites()).await
}

/// Comme [`servir`], avec des limites choisies.
pub async fn servir_avec(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
    limites: Limites,
) -> std::io::Result<()> {
    let accepteur = TlsAcceptor::from(config);
    let ouvertes = Ouvertes::default();
    let mut connexions = JoinSet::new();
    let mut pause: Option<Duration> = None;
    let mut dernier_refus: Option<Instant> = None;
    let (fin, fin_demandee) = watch::channel(false);
    tokio::pin!(arret);
    loop {
        let accepte = tokio::select! {
            () = &mut arret => break,
            Some(_) = connexions.join_next(), if !connexions.is_empty() => continue,
            accepte = ecouteur.accept() => accepte,
        };
        let (flux, pair) = match accepte {
            Ok(a) => {
                pause = None;
                a
            }
            Err(e) => {
                tracing::warn!(erreur = %e, "accept TCP");
                if let Some(duree) = pause_apres_erreur(e.kind(), pause) {
                    pause = Some(duree);
                    tokio::select! {
                        () = &mut arret => break,
                        () = tokio::time::sleep(duree) => {}
                    }
                }
                continue;
            }
        };
        let Some(place) = ouvertes.prendre(pair.ip(), &limites) else {
            // Fermée aussitôt ; une ligne de journal par seconde au plus.
            if dernier_refus.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                dernier_refus = Some(Instant::now());
                tracing::warn!(%pair, "connexion refusée : plafond de connexions atteint");
            }
            continue;
        };
        let accepteur = accepteur.clone();
        let routeur = routeur.clone();
        let fin = fin_demandee.clone();
        connexions.spawn(async move {
            let _place = place;
            connexion(flux, pair, accepteur, routeur, &limites, fin).await;
        });
    }
    drop(ecouteur);
    let _ = fin.send(true);
    let vidange = async { while connexions.join_next().await.is_some() {} };
    if tokio::time::timeout(limites.vidange, vidange)
        .await
        .is_err()
    {
        tracing::warn!(
            restantes = connexions.len(),
            "arrêt : connexions interrompues"
        );
    }
    connexions.shutdown().await;
    Ok(())
}

async fn connexion(
    flux: TcpStream,
    pair: SocketAddr,
    accepteur: TlsAcceptor,
    routeur: Router,
    limites: &Limites,
    mut fin: watch::Receiver<bool>,
) {
    let poignee = tokio::time::timeout(limites.poignee_de_main, accepteur.accept(flux));
    let poignee = tokio::select! {
        p = poignee => p,
        _ = fin.changed() => return,
    };
    let tls = match poignee {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => {
            tracing::debug!(%pair, erreur = %e, "poignée de main TLS refusée");
            return;
        }
        Err(_) => {
            tracing::debug!(%pair, "poignée de main TLS trop longue : connexion fermée");
            return;
        }
    };
    let http2 = tls.get_ref().1.alpn_protocol() == Some(b"h2");
    let mut serveur = auto::Builder::new(TokioExecutor::new());
    serveur
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(limites.en_tetes);
    serveur
        .http2()
        .timer(TokioTimer::new())
        .keep_alive_interval(limites.ping_http2)
        .keep_alive_timeout(limites.ping_http2)
        .max_concurrent_streams(FLUX_HTTP2_MAX);
    // Protocole fixé par l'ALPN : la détection automatique attendrait sans délai les premiers
    // octets d'un client muet.
    let serveur = if http2 {
        serveur.http2_only()
    } else {
        serveur.http1_only()
    };
    let connexion = serveur.serve_connection(TokioIo::new(tls), TowerToHyperService::new(routeur));
    tokio::pin!(connexion);
    let duree = async {
        match limites.connexion {
            Some(d) => tokio::time::sleep(d).await,
            None => std::future::pending().await,
        }
    };
    let issue = tokio::select! {
        issue = connexion.as_mut() => issue,
        _ = fin.changed() => {
            connexion.as_mut().graceful_shutdown();
            connexion.await
        }
        () = duree => {
            connexion.as_mut().graceful_shutdown();
            tokio::time::timeout(limites.en_tetes, connexion).await.unwrap_or(Ok(()))
        }
    };
    if let Err(e) = issue {
        tracing::debug!(%pair, erreur = %e, "connexion terminée en erreur");
    }
}
