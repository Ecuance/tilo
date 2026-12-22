// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bornes des connexions des services TLS (F-SEC-08), communes à `tilo-serveur` et à la borne : un
//! client muet, lent ou trop nombreux ne prive pas les autres du service.
//!
//! Sans réseau ni exécution asynchrone : chaque service garde sa boucle d'`accept`, et prend ici
//! ses limites ([`Limites`]), le compte de ses connexions ([`Ouvertes`]) et sa réaction à une
//! erreur d'`accept` ([`pause_apres_erreur`]).

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Bornes des connexions servies. Par défaut, celles du serveur des postes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limites {
    /// Durée maximale de la poignée de main TLS (client non encore authentifié).
    pub poignee_de_main: Duration,
    /// Durée maximale d'attente des en-têtes d'une requête HTTP/1.1, attente entre deux requêtes
    /// comprise.
    pub en_tetes: Duration,
    /// Intervalle des PING HTTP/2 ; sans réponse dans le même délai, la connexion est fermée.
    pub ping_http2: Duration,
    /// Durée de vie d'une connexion, ensuite fermée proprement ; `None` : sans limite. À fixer
    /// quand les clients sont anonymes.
    pub connexion: Option<Duration>,
    /// À l'arrêt du service, temps laissé aux requêtes en cours.
    pub vidange: Duration,
    /// Connexions simultanées, toutes origines confondues.
    pub connexions: usize,
    /// Connexions simultanées par [`origine`].
    pub connexions_par_ip: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            poignee_de_main: Duration::from_secs(10),
            en_tetes: Duration::from_secs(60),
            ping_http2: Duration::from_secs(30),
            connexion: None,
            // Docker tue un conteneur dix secondes après SIGTERM.
            vidange: Duration::from_secs(8),
            connexions: 1024,
            connexions_par_ip: 64,
        }
    }
}

const PAUSE_MIN: Duration = Duration::from_millis(100);
const PAUSE_MAX: Duration = Duration::from_secs(1);

/// Pause avant le prochain `accept` : aucune pour une erreur propre à une connexion, sinon
/// croissante (une boucle immédiate occuperait un cœur et remplirait le journal).
#[must_use]
pub fn pause_apres_erreur(erreur: ErrorKind, precedente: Option<Duration>) -> Option<Duration> {
    match erreur {
        ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted => None,
        _ => Some(precedente.map_or(PAUSE_MIN, |p| p.saturating_mul(2).min(PAUSE_MAX))),
    }
}

/// Bits d'une IPv6 propres à un abonné : un accès grand public reçoit couramment un /56 entier,
/// soit 256 réseaux /64 dont il change librement.
const BITS_ABONNE_V6: u32 = 128 - 56;

/// Origine d'un client, unité des plafonds : IPv4, ou préfixe /56 d'une IPv6.
#[must_use]
pub fn origine(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(
            v6.to_bits() >> BITS_ABONNE_V6 << BITS_ABONNE_V6,
        )),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// Connexions ouvertes, par origine.
#[derive(Clone, Debug, Default)]
pub struct Ouvertes(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// Place occupée par une connexion, rendue à sa fermeture.
#[derive(Debug)]
pub struct Place {
    ouvertes: Ouvertes,
    origine: IpAddr,
}

impl Ouvertes {
    /// Place pour une connexion de `ip` ; `None` : plafond atteint, à refuser aussitôt.
    #[must_use]
    pub fn prendre(&self, ip: IpAddr, limites: &Limites) -> Option<Place> {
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
    fn origine_par_abonne() {
        let o = |t: &str| origine(t.parse().unwrap()).to_string();
        assert_eq!(o("192.0.2.7"), "192.0.2.7");
        assert_eq!(o("::ffff:192.0.2.7"), "192.0.2.7");
        assert_eq!(o("2001:db8:0:12ab::1"), "2001:db8:0:1200::");
        assert_eq!(o("2001:db8:0:12ff:1::2"), "2001:db8:0:1200::");
        assert_ne!(o("2001:db8:0:1300::1"), "2001:db8:0:1200::");
    }

    #[test]
    fn places_comptees_par_origine_et_rendues() {
        let limites = Limites {
            connexions: 3,
            connexions_par_ip: 2,
            ..Limites::default()
        };
        let o = Ouvertes::default();
        let [a, meme_abonne, b, c]: [IpAddr; 4] =
            ["2001:db8::1", "2001:db8:0:ff::2", "192.0.2.1", "192.0.2.2"]
                .map(|t| t.parse().unwrap());
        let p1 = o.prendre(a, &limites).unwrap();
        let _p2 = o.prendre(meme_abonne, &limites).unwrap();
        assert!(o.prendre(a, &limites).is_none(), "plafond par origine");
        let _p3 = o.prendre(b, &limites).unwrap();
        assert!(o.prendre(c, &limites).is_none(), "plafond global");
        drop(p1);
        assert!(o.prendre(c, &limites).is_some());
    }
}
