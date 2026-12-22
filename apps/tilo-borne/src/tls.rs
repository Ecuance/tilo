// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! HTTPS de la borne : TLS 1.3 seul, échange de clés **ML-KEM-1024** (groupes
//! `SECP384R1MLKEM1024` et `MLKEM1024`), AES-256-GCM, certificat serveur ECDSA P-384 : fournisseur
//! `tilo_tls::fournisseur` restreint à l'ADR 0001. Pas de certificat client : la
//! borne s'authentifie par son jeton (en-tête `Authorization`).
//!
//! Compatibilité des navigateurs : voir D-BOR-03 (le navigateur de la tablette ou du téléphone
//! doit proposer un groupe ML-KEM-1024 ; sinon un mandataire TLS 1.3 conforme à l'ADR 0001 est
//! placé devant la borne, comme pour le back-office).

use std::collections::HashMap;
use std::future::Future;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::{TcpListener, TcpStream};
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

/// Bornes des connexions : la borne est joignable depuis le réseau des clients, une connexion
/// muette ou lente ne doit pas occuper le service. Mêmes principes que `tilo-serveur` (F-SEC-08).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limites {
    /// Durée maximale de la poignée de main TLS.
    pub poignee_de_main: Duration,
    /// Durée maximale d'attente des en-têtes d'une requête HTTP/1.1, attente entre deux requêtes
    /// comprise.
    pub en_tetes: Duration,
    /// Intervalle des PING HTTP/2 ; sans réponse dans le même délai, la connexion est fermée.
    pub ping_http2: Duration,
    /// Durée de vie d'une connexion : elle est ensuite fermée proprement, le navigateur en
    /// ouvre une autre (les clients de la borne sont anonymes, contrairement aux postes).
    pub connexion: Duration,
    /// Connexions simultanées, toutes origines confondues ; au-delà, refus immédiat.
    pub connexions: usize,
    /// Connexions simultanées par adresse IPv4 ou par préfixe IPv6 /64. Plus haut que pour les
    /// postes : derrière un mandataire ou un NAT, tous les clients ont la même adresse.
    pub connexions_par_ip: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            poignee_de_main: Duration::from_secs(10),
            en_tetes: Duration::from_secs(60),
            ping_http2: Duration::from_secs(30),
            connexion: Duration::from_secs(600),
            connexions: 1024,
            connexions_par_ip: 256,
        }
    }
}

/// Requêtes HTTP/2 simultanées par connexion.
const FLUX_HTTP2_MAX: u32 = 32;
/// Pauses après une erreur d'`accept` qui dure (descripteurs épuisés…).
const PAUSE_MIN: Duration = Duration::from_millis(100);
const PAUSE_MAX: Duration = Duration::from_secs(1);

/// Pause avant le prochain `accept` : aucune pour une erreur propre à une connexion, sinon
/// croissante.
fn pause_apres_erreur(erreur: ErrorKind, precedente: Option<Duration>) -> Option<Duration> {
    match erreur {
        ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted => None,
        _ => Some(precedente.map_or(PAUSE_MIN, |p| p.saturating_mul(2).min(PAUSE_MAX))),
    }
}

/// Origine d'une connexion : IPv4, ou préfixe /64 d'une IPv6 (un client en possède un entier).
fn origine(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & !u128::from(u64::MAX))),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// Connexions ouvertes, par origine.
#[derive(Clone, Default)]
struct Ouvertes(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// Place occupée par une connexion, rendue à sa fermeture.
struct Place {
    ouvertes: Ouvertes,
    origine: IpAddr,
}

impl Ouvertes {
    fn prendre(&self, ip: IpAddr, limites: &Limites) -> Option<Place> {
        let origine = origine(ip);
        let mut table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if table.values().sum::<usize>() >= limites.connexions
            || table.get(&origine).copied().unwrap_or(0) >= limites.connexions_par_ip
        {
            return None;
        }
        let n = table.entry(origine).or_insert(0);
        *n = n.saturating_add(1);
        Some(Place {
            ouvertes: self.clone(),
            origine,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut table = self
            .ouvertes
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = table.get_mut(&self.origine) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                table.remove(&self.origine);
            }
        }
    }
}

/// Sert `routeur` en HTTPS sur `ecouteur` jusqu'à la fin de `arret`, avec les [`Limites`] par
/// défaut.
pub async fn servir(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
) -> std::io::Result<()> {
    servir_avec(ecouteur, config, routeur, arret, Limites::default()).await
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
        connexions.spawn(async move {
            let _place = place;
            connexion(flux, pair, accepteur, routeur, &limites).await;
        });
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
) {
    let tls = match tokio::time::timeout(limites.poignee_de_main, accepteur.accept(flux)).await {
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
    let fin = tokio::select! {
        fin = connexion.as_mut() => Ok(fin),
        () = tokio::time::sleep(limites.connexion) => {
            connexion.as_mut().graceful_shutdown();
            tokio::time::timeout(limites.en_tetes, connexion).await
        }
    };
    if let Ok(Err(e)) = fin {
        tracing::debug!(%pair, erreur = %e, "connexion terminée en erreur");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn pause_croissante_seulement_si_l_erreur_dure() {
        assert_eq!(pause_apres_erreur(ErrorKind::ConnectionAborted, None), None);
        let mut p = None;
        let mut suite = Vec::new();
        for _ in 0..6 {
            p = pause_apres_erreur(ErrorKind::OutOfMemory, p);
            suite.push(p.unwrap().as_millis());
        }
        assert_eq!(suite, [100, 200, 400, 800, 1000, 1000]);
    }

    #[test]
    fn places_comptees_par_origine_et_rendues() {
        let limites = Limites {
            connexions: 3,
            connexions_par_ip: 2,
            ..Limites::default()
        };
        let o = Ouvertes::default();
        let [a, meme_prefixe, b, c]: [IpAddr; 4] =
            ["2001:db8::1", "2001:db8::2", "192.0.2.1", "192.0.2.2"].map(|t| t.parse().unwrap());
        let p1 = o.prendre(a, &limites).unwrap();
        let _p2 = o.prendre(meme_prefixe, &limites).unwrap();
        assert!(o.prendre(a, &limites).is_none(), "plafond par origine");
        let _p3 = o.prendre(b, &limites).unwrap();
        assert!(o.prendre(c, &limites).is_none(), "plafond global");
        drop(p1);
        assert!(o.prendre(c, &limites).is_some());
    }
}
