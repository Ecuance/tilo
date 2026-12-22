// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Site servi et accès au serveur Tilo.

use laravel::config::Section;
use laravel::config::app::App;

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
    /// adresses ou réseaux CIDR séparés par des virgules. Vide : aucun. `*` est refusé.
    #[env("TILO_MANDATAIRES_CONFIANCE")]
    pub mandataires_confiance: Option<String>,
}

impl SiteConfig {
    /// Vrai si la page de paiement simulée est servie : jamais en production.
    #[must_use]
    pub fn simulation(&self, app: &App) -> bool {
        self.paiement_simule && !app.env.is_production()
    }

    /// Mandataires déclarés. « Tout le monde » (`*`, réseau de longueur nulle) est refusé : chacun
    /// pourrait alors annoncer l'adresse de son choix et échapper à la limite de commandes.
    pub fn mandataires(&self) -> Result<Vec<&str>, String> {
        let liste: Vec<&str> = self
            .mandataires_confiance
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .collect();
        match liste
            .iter()
            .find(|m| m.contains('*') || m.split_once('/').is_some_and(|(_, l)| l.trim() == "0"))
        {
            Some(m) => Err(format!(
                "TILO_MANDATAIRES_CONFIANCE : « {m} » refusé, aucun mandataire de confiance"
            )),
            None => Ok(liste),
        }
    }
}
