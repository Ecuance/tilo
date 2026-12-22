// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Site servi et accès au serveur Tilo.

use std::net::IpAddr;

use laravel::config::Section;
use laravel::config::app::App;

/// Valeur de `TILO_MANDATAIRES_CONFIANCE` d'un site exposé sans mandataire.
pub const AUCUN: &str = "aucun";

/// Vrai pour une adresse ou un réseau CIDR qui ne couvre pas « tout le monde ».
fn mandataire_valide(m: &str) -> bool {
    let (adresse, longueur) = match m.split_once('/') {
        Some((a, l)) => (a, Some(l)),
        None => (m, None),
    };
    let Ok(ip) = adresse.parse::<IpAddr>() else {
        return false;
    };
    let max = if ip.is_ipv4() { 32 } else { 128 };
    longueur.is_none_or(|l| l.parse::<u8>().is_ok_and(|l| (1..=max).contains(&l)))
}

/// Site servi, serveur et mandataires.
#[derive(Clone, Section)]
pub struct SiteConfig {
    /// Code du site : celui du certificat `WEB-<site>`.
    #[env("TILO_SITE")]
    pub site: Option<String>,
    /// URL du serveur (`https://hôte:port`).
    #[env("TILO_SERVEUR_URL")]
    pub serveur_url: Option<String>,
    /// Certificat client `WEB-<site>` (PEM, ECDSA P-384).
    #[env("TILO_SITE_TLS_CERT")]
    pub tls_cert: Option<String>,
    /// Clé privée du certificat client (PEM PKCS#8, `0600`).
    #[env("TILO_SITE_TLS_CLE")]
    pub tls_cle: Option<String>,
    /// Autorité du certificat du serveur (PEM).
    #[env("TILO_SITE_TLS_CA")]
    pub tls_ca: Option<String>,
    /// Page de paiement simulée (développement et démonstration ; refusée en production).
    #[env("TILO_SITE_PAIEMENT_SIMULE", default = false)]
    pub paiement_simule: bool,
    /// Mandataires (reverse proxy) dont l'adresse client annoncée (`X-Forwarded-For`) est crue :
    /// adresses ou réseaux CIDR séparés par des virgules, ou [`AUCUN`] pour un site exposé
    /// directement. Vide : refusé en production. `*` est toujours refusé.
    #[env("TILO_MANDATAIRES_CONFIANCE")]
    pub mandataires_confiance: Option<String>,
}

impl SiteConfig {
    /// Vrai si la page de paiement simulée est servie : jamais en production.
    #[must_use]
    pub fn simulation(&self, app: &App) -> bool {
        self.paiement_simule && !app.env.is_production()
    }

    /// Mandataires déclarés ; `None` si la variable est vide. « Tout le monde » (`*`, réseau de
    /// longueur nulle) est refusé : chacun pourrait alors annoncer l'adresse de son choix et
    /// échapper aux limites de débit et de commandes.
    pub fn mandataires(&self) -> Result<Option<Vec<&str>>, String> {
        let liste: Vec<&str> = self
            .mandataires_confiance
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .collect();
        match liste.as_slice() {
            [] => return Ok(None),
            [m] if m.eq_ignore_ascii_case(AUCUN) => return Ok(Some(Vec::new())),
            _ => {}
        }
        match liste.iter().find(|m| !mandataire_valide(m)) {
            Some(m) => Err(format!(
                "TILO_MANDATAIRES_CONFIANCE : « {m} » refusé ; adresses ou réseaux CIDR séparés \
                 par des virgules, ou « {AUCUN} »"
            )),
            None => Ok(Some(liste)),
        }
    }

    /// En production, l'exposition du site doit être déclarée : derrière un mandataire oublié, tous
    /// les clients partageraient une adresse, donc une seule limite de commandes.
    pub fn verifier_exposition(&self, production: bool) -> Result<(), String> {
        match self.mandataires() {
            Err(e) if production => Err(e),
            Ok(None) if production => Err(format!(
                "TILO_MANDATAIRES_CONFIANCE manquante : adresses du mandataire TLS, ou « {AUCUN} » \
                 si le site est exposé directement"
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn config(mandataires: Option<&str>) -> SiteConfig {
        SiteConfig {
            site: None,
            serveur_url: None,
            tls_cert: None,
            tls_cle: None,
            tls_ca: None,
            paiement_simule: false,
            mandataires_confiance: mandataires.map(str::to_owned),
        }
    }

    #[test]
    fn exposition_declaree_en_production() {
        for refuse in [
            None,
            Some(""),
            Some(" , "),
            Some("*"),
            Some("0.0.0.0/0"),
            Some("10.0.0.0/00"),
            Some("::/0"),
            Some("10.0.0.1/33"),
            Some("mandataire.interne"),
            Some("10.0.0.1, aucun"),
        ] {
            let c = config(refuse);
            let e = c.verifier_exposition(true).unwrap_err();
            assert!(e.contains("TILO_MANDATAIRES_CONFIANCE"), "{refuse:?} : {e}");
            c.verifier_exposition(false).unwrap();
        }
        for (admis, liste) in [
            ("aucun", vec![]),
            (" Aucun ", vec![]),
            (
                "10.0.0.1, 192.168.0.0/16,2001:db8::/32",
                vec!["10.0.0.1", "192.168.0.0/16", "2001:db8::/32"],
            ),
        ] {
            let c = config(Some(admis));
            c.verifier_exposition(true).unwrap();
            assert_eq!(c.mandataires().unwrap().unwrap(), liste);
        }
    }
}
