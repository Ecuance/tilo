// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Service HTTPS à authentification mutuelle (MS § 7.1) : TLS 1.3, groupes ML-KEM-1024 et
//! certificats ECDSA P-384 (configuration : [`tilo_tls`]).
//!
//! Chaque connexion acceptée porte le certificat client vérifié par `rustls` (chaîne jusqu'à
//! l'autorité des postes) ; son CN est la `source_id` du poste, injectée dans chaque requête
//! comme [`IdentiteClient`]. Un certificat sans CN de source valide n'obtient aucune identité :
//! toutes ses requêtes sont refusées (403) si le mTLS est exigé.
//!
//! Les ressources sont bornées ([`Limites`]) : un client muet, lent ou trop nombreux ne prive pas
//! les postes de synchronisation (F-SEC-08).

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use hyper::body::Incoming;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::CertificateDer;
use tilo_fiscal::numerotation::SourceId;
use tokio::net::{TcpListener, TcpStream};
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

/// Bornes des connexions servies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limites {
    /// Durée maximale de la poignée de main TLS (client non encore authentifié).
    pub poignee_de_main: Duration,
    /// Durée maximale d'attente des en-têtes d'une requête HTTP/1.1, attente entre deux requêtes
    /// comprise.
    pub en_tetes: Duration,
    /// Intervalle des PING HTTP/2 ; sans réponse dans le même délai, la connexion est fermée.
    pub ping_http2: Duration,
    /// Connexions simultanées, toutes origines confondues.
    pub connexions: usize,
    /// Connexions simultanées par adresse IPv4 ou par préfixe IPv6 /64.
    pub connexions_par_ip: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            poignee_de_main: Duration::from_secs(10),
            en_tetes: Duration::from_secs(60),
            ping_http2: Duration::from_secs(30),
            connexions: 1024,
            connexions_par_ip: 64,
        }
    }
}

/// Requêtes HTTP/2 simultanées par connexion (un poste en émet quelques-unes).
const FLUX_HTTP2_MAX: u32 = 32;
/// Pauses après une erreur d'`accept` qui dure (descripteurs épuisés…).
const PAUSE_MIN: Duration = Duration::from_millis(100);
const PAUSE_MAX: Duration = Duration::from_secs(1);
/// Avertissement avant l'expiration d'un certificat de poste.
const PREAVIS_EXPIRATION_JOURS: i64 = 30;
/// Au-delà, le certificat vient d'une version sans durée de validité bornée (MS § 5.1).
const VALIDITE_ANORMALE_JOURS: i64 = 1_100;

/// Pause avant le prochain `accept` : aucune pour une erreur propre à une connexion, sinon
/// croissante (une boucle immédiate occuperait un cœur et remplirait le journal).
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
        if table.values().sum::<usize>() >= limites.connexions {
            return None;
        }
        let n = table.entry(origine).or_insert(0);
        if *n >= limites.connexions_par_ip.max(1) {
            return None;
        }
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

/// Avertissements déjà émis (un par certificat et par démarrage).
#[derive(Clone, Default)]
struct Avertis(Arc<Mutex<HashSet<Vec<u8>>>>);

impl Avertis {
    /// Signale au journal technique un certificat bientôt expiré, ou émis sans durée bornée.
    fn controler(&self, der: &CertificateDer<'_>) {
        let Ok((_, c)) = x509_parser::parse_x509_certificate(der.as_ref()) else {
            return;
        };
        let v = c.validity();
        let maintenant = x509_parser::time::ASN1Time::now().timestamp();
        let jours = |secondes: i64| secondes.div_euclid(86_400);
        let restants = jours(v.not_after.timestamp().saturating_sub(maintenant));
        let duree = jours(
            v.not_after
                .timestamp()
                .saturating_sub(v.not_before.timestamp()),
        );
        if restants >= PREAVIS_EXPIRATION_JOURS && duree <= VALIDITE_ANORMALE_JOURS {
            return;
        }
        let mut deja = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if deja.insert(c.raw_serial().to_vec()) {
            tracing::warn!(sujet = %c.subject(), serie = %c.raw_serial_as_string(),
                jours_restants = restants, duree_jours = duree,
                "certificat client à renouveler (poste : tilo-renouveler-certificat ; site : \
                 tilo-certificat-site --renouveler)");
        }
    }
}

/// Sert `routeur` en HTTPS mTLS sur `ecouteur` jusqu'à ce que `arret` se termine, avec les
/// [`Limites`] par défaut. Les connexions en cours sont interrompues à l'arrêt (elles sont
/// rattachées à cette tâche).
pub async fn servir(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
) -> std::io::Result<()> {
    servir_avec(ecouteur, config, routeur, arret, Limites::default()).await
}

/// Comme [`servir`], avec les limites données.
pub async fn servir_avec(
    ecouteur: TcpListener,
    config: Arc<ServerConfig>,
    routeur: Router,
    arret: impl Future<Output = ()>,
    limites: Limites,
) -> std::io::Result<()> {
    let accepteur = TlsAcceptor::from(config);
    let ouvertes = Ouvertes::default();
    let avertis = Avertis::default();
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
        let avertis = avertis.clone();
        connexions.spawn(async move {
            let _place = place;
            connexion(flux, pair, accepteur, routeur, &avertis, &limites).await;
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
    avertis: &Avertis,
    limites: &Limites,
) {
    let tls = match tokio::time::timeout(limites.poignee_de_main, accepteur.accept(flux)).await {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => {
            tracing::warn!(%pair, erreur = %e, "poignée de main TLS refusée");
            return;
        }
        Err(_) => {
            tracing::warn!(%pair, "poignée de main TLS trop longue : connexion fermée");
            return;
        }
    };
    let session = tls.get_ref().1;
    let http2 = session.alpn_protocol() == Some(b"h2");
    let certificat = session.peer_certificates().and_then(|c| c.first());
    if let Some(c) = certificat {
        avertis.controler(c);
    }
    let identite = match certificat.map(source_du_certificat) {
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
    if let Err(e) = serveur
        .serve_connection(TokioIo::new(tls), TowerToHyperService::new(service))
        .await
    {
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
        // EMFILE (descripteurs épuisés) : `ErrorKind::Uncategorized`, ici une autre erreur durable.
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
        let a: IpAddr = "2001:db8::1".parse().unwrap();
        let meme_prefixe: IpAddr = "2001:db8::2".parse().unwrap();
        let b: IpAddr = "192.0.2.1".parse().unwrap();
        let c: IpAddr = "192.0.2.2".parse().unwrap();
        let p1 = o.prendre(a, &limites).unwrap();
        let _p2 = o.prendre(meme_prefixe, &limites).unwrap();
        assert!(o.prendre(a, &limites).is_none(), "plafond par origine");
        let _p3 = o.prendre(b, &limites).unwrap();
        assert!(o.prendre(c, &limites).is_none(), "plafond global");
        drop(p1);
        assert!(o.prendre(c, &limites).is_some());
    }
}
