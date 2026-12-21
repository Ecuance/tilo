// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Transports vers l'imprimante (et le tiroir qu'elle pilote) : **TCP** brut (port 9100 des
//! imprimantes réseau), **fichier** (périphérique série ou USB exposé comme fichier : `COM3`,
//! `\\.\COM3`, `/dev/usb/lp0`, `/dev/ttyUSB0`…) et **simulé** (capture des octets pour les
//! tests et le développement). Aucun pilote propriétaire.

use std::io::Write as _;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ErreurPeripherique;

/// Port TCP usuel des imprimantes réseau (« raw », JetDirect).
pub const PORT_IMPRIMANTE: u16 = 9100;

/// Délai de connexion et d'écriture par défaut.
pub const DELAI_DEFAUT: Duration = Duration::from_secs(3);

/// Envoi d'octets à un périphérique.
pub trait Transport: Send {
    /// Envoie le flux complet (ou échoue sans réessayer : la reprise est décidée par l'appelant,
    /// qui trace l'échec, INA § 8.2 règle 5).
    fn envoyer(&mut self, octets: &[u8]) -> Result<(), ErreurPeripherique>;

    /// Description courte (journaux techniques `tracing`, jamais le JET).
    fn description(&self) -> String;
}

/// Imprimante réseau en TCP brut.
#[derive(Clone, Debug)]
pub struct TransportTcp {
    adresse: String,
    delai: Duration,
}

impl TransportTcp {
    /// Imprimante à `hote:port` (le port 9100 est ajouté s'il manque).
    #[must_use]
    pub fn nouveau(adresse: &str, delai: Duration) -> Self {
        let adresse = if adresse
            .rsplit_once(':')
            .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
        {
            adresse.to_owned()
        } else {
            format!("{adresse}:{PORT_IMPRIMANTE}")
        };
        TransportTcp { adresse, delai }
    }
}

impl Transport for TransportTcp {
    fn envoyer(&mut self, octets: &[u8]) -> Result<(), ErreurPeripherique> {
        let connexion = |source: std::io::Error| ErreurPeripherique::Connexion {
            adresse: self.adresse.clone(),
            source,
        };
        let cible = self
            .adresse
            .to_socket_addrs()
            .map_err(connexion)?
            .next()
            .ok_or_else(|| ErreurPeripherique::Resolution(self.adresse.clone()))?;
        let mut flux = TcpStream::connect_timeout(&cible, self.delai).map_err(connexion)?;
        flux.set_write_timeout(Some(self.delai))
            .map_err(ErreurPeripherique::Ecriture)?;
        flux.write_all(octets)
            .map_err(ErreurPeripherique::Ecriture)?;
        flux.flush().map_err(ErreurPeripherique::Ecriture)?;
        flux.shutdown(std::net::Shutdown::Write)
            .map_err(ErreurPeripherique::Ecriture)
    }

    fn description(&self) -> String {
        format!("TCP {}", self.adresse)
    }
}

/// Périphérique exposé comme fichier (port série, imprimante USB « lp », partage d'impression).
/// Le fichier n'est jamais créé ni tronqué : il doit exister (périphérique branché).
#[derive(Clone, Debug)]
pub struct TransportFichier {
    chemin: PathBuf,
}

impl TransportFichier {
    /// Périphérique au chemin donné.
    #[must_use]
    pub fn nouveau(chemin: PathBuf) -> Self {
        TransportFichier { chemin }
    }
}

impl Transport for TransportFichier {
    fn envoyer(&mut self, octets: &[u8]) -> Result<(), ErreurPeripherique> {
        let fichier = |source: std::io::Error| ErreurPeripherique::Fichier {
            chemin: self.chemin.display().to_string(),
            source,
        };
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(&self.chemin)
            .map_err(fichier)?;
        f.write_all(octets).map_err(fichier)?;
        f.flush().map_err(fichier)
    }

    fn description(&self) -> String {
        format!("fichier {}", self.chemin.display())
    }
}

#[derive(Debug, Default)]
struct EtatSimule {
    envois: Vec<Vec<u8>>,
    panne: Option<String>,
}

/// Poignée sur un transport simulé : lecture des envois capturés, panne provoquée.
#[derive(Clone, Debug, Default)]
pub struct CaptureSimulee(Arc<Mutex<EtatSimule>>);

impl CaptureSimulee {
    /// Flux reçus, dans l'ordre.
    pub fn envois(&self) -> Result<Vec<Vec<u8>>, ErreurPeripherique> {
        Ok(self
            .0
            .lock()
            .map_err(|_| ErreurPeripherique::Verrou)?
            .envois
            .clone())
    }

    /// Provoque (`Some`) ou lève (`None`) une panne : les envois suivants échouent.
    pub fn panne(&self, motif: Option<&str>) -> Result<(), ErreurPeripherique> {
        self.0.lock().map_err(|_| ErreurPeripherique::Verrou)?.panne = motif.map(str::to_owned);
        Ok(())
    }
}

/// Transport simulé : capture les octets (tests, développement sans imprimante).
#[derive(Clone, Debug, Default)]
pub struct TransportSimule {
    capture: CaptureSimulee,
}

impl TransportSimule {
    /// Nouveau transport simulé et sa poignée de lecture.
    #[must_use]
    pub fn nouveau() -> (Self, CaptureSimulee) {
        let t = TransportSimule::default();
        let c = t.capture.clone();
        (t, c)
    }
}

impl Transport for TransportSimule {
    fn envoyer(&mut self, octets: &[u8]) -> Result<(), ErreurPeripherique> {
        let mut etat = self
            .capture
            .0
            .lock()
            .map_err(|_| ErreurPeripherique::Verrou)?;
        if let Some(motif) = &etat.panne {
            return Err(ErreurPeripherique::Simulee(motif.clone()));
        }
        etat.envois.push(octets.to_vec());
        Ok(())
    }

    fn description(&self) -> String {
        "simulé".to_owned()
    }
}

/// Aucun périphérique : tout envoi échoue (impression refusée, tracée en échec).
#[derive(Clone, Copy, Debug, Default)]
pub struct TransportAucun;

impl Transport for TransportAucun {
    fn envoyer(&mut self, _octets: &[u8]) -> Result<(), ErreurPeripherique> {
        Err(ErreurPeripherique::NonConfigure)
    }

    fn description(&self) -> String {
        "aucun".to_owned()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn port_par_defaut() {
        assert_eq!(
            TransportTcp::nouveau("192.168.1.50", DELAI_DEFAUT).description(),
            "TCP 192.168.1.50:9100"
        );
        assert_eq!(
            TransportTcp::nouveau("imprimante:9101", DELAI_DEFAUT).description(),
            "TCP imprimante:9101"
        );
    }

    #[test]
    fn simule_capture_et_panne() {
        let (mut t, c) = TransportSimule::nouveau();
        t.envoyer(b"abc").unwrap();
        c.panne(Some("papier épuisé")).unwrap();
        assert!(t.envoyer(b"def").is_err());
        c.panne(None).unwrap();
        t.envoyer(b"ghi").unwrap();
        assert_eq!(c.envois().unwrap(), vec![b"abc".to_vec(), b"ghi".to_vec()]);
    }

    #[test]
    fn fichier_existant_seulement() {
        let dir = tempfile::tempdir().unwrap();
        let absent = dir.path().join("lp0");
        assert!(
            TransportFichier::nouveau(absent.clone())
                .envoyer(b"x")
                .is_err()
        );
        assert!(!absent.exists(), "jamais créé");
        std::fs::write(&absent, b"").unwrap();
        TransportFichier::nouveau(absent.clone())
            .envoyer(b"\x1b@ok")
            .unwrap();
        assert_eq!(std::fs::read(&absent).unwrap(), b"\x1b@ok");
    }
}
