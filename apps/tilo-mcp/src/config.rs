//! Configuration propre au serveur MCP, lue dans l'environnement (jamais dans le dépôt). La
//! configuration du back-office (`DATABASE_URL`, `TILO_DATABASE_URL`, `TILO_SERVEUR_SOURCE`,
//! clés de la chaîne serveur…) est lue par l'application `app` comme pour le back-office web.

use std::path::PathBuf;

pub use app::services::politique_fiscale::{PolitiqueValidation, VAR_POLITIQUE};

/// Variable du jeton de service (`tilo_mcp_<préfixe>_<secret>`).
pub const VAR_JETON: &str = "TILO_MCP_JETON";

/// Autorisation explicite d'une capacité sensible (défaut : interdite).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Autorisation {
    /// Capacité refusée à l'agent (défaut).
    Interdite,
    /// Capacité activée explicitement par l'exploitant.
    Autorisee,
}

impl Autorisation {
    /// Lit `AUTORISEE` (tout autre valeur : interdite).
    #[must_use]
    pub fn depuis_texte(texte: Option<&str>) -> Self {
        match texte.map(str::trim) {
            Some("AUTORISEE") => Autorisation::Autorisee,
            _ => Autorisation::Interdite,
        }
    }

    /// Code affiché.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Autorisation::Interdite => "INTERDITE",
            Autorisation::Autorisee => "AUTORISEE",
        }
    }
}

/// Politique du serveur MCP (D-MCP-01).
#[derive(Clone, Debug)]
pub struct ConfigMcp {
    /// `TILO_MCP_PUBLICATION` : publication du catalogue par l'agent (défaut : interdite ; la
    /// publication se fait alors par un humain au back-office, après second facteur).
    pub publication: Autorisation,
    /// `TILO_MCP_GESTION_COMPTES` : création de comptes, changement de rôle et réactivation par
    /// l'agent (défaut : interdite ; la désactivation reste toujours possible).
    pub gestion_comptes: Autorisation,
    /// `TILO_MCP_ARCHIVES_REPERTOIRE` : répertoire des archives vérifiables par l'agent.
    pub archives_repertoire: Option<PathBuf>,
    /// `TILO_MCP_HTTP_ADRESSE` : adresse d'écoute du transport HTTP (défaut `127.0.0.1:8765`).
    pub http_adresse: String,
    /// `TILO_MCP_VALIDATION_FISCALE` : politique de validation des paramètres fiscaux (D-MCP-02) ;
    /// `HUMAIN` (défaut) ou `AGENT_MANDATE` (l'agent valide ses propres propositions), inscrite
    /// au JET à chaque changement effectif au démarrage.
    pub validation_fiscale: PolitiqueValidation,
    /// SIREN de l'assujetti, repris de la configuration du back-office (`TILO_SIREN`) au
    /// démarrage.
    pub siren: Option<String>,
}

impl Default for ConfigMcp {
    fn default() -> Self {
        ConfigMcp {
            publication: Autorisation::Interdite,
            gestion_comptes: Autorisation::Interdite,
            validation_fiscale: PolitiqueValidation::Humain,
            archives_repertoire: None,
            http_adresse: "127.0.0.1:8765".to_owned(),
            siren: None,
        }
    }
}

impl ConfigMcp {
    /// Lit l'environnement du processus.
    #[must_use]
    pub fn depuis_env() -> Self {
        let var = |nom: &str| std::env::var(nom).ok().filter(|v| !v.trim().is_empty());
        ConfigMcp {
            publication: Autorisation::depuis_texte(var("TILO_MCP_PUBLICATION").as_deref()),
            gestion_comptes: Autorisation::depuis_texte(var("TILO_MCP_GESTION_COMPTES").as_deref()),
            validation_fiscale: PolitiqueValidation::depuis_texte(var(VAR_POLITIQUE).as_deref()),
            archives_repertoire: var("TILO_MCP_ARCHIVES_REPERTOIRE").map(PathBuf::from),
            http_adresse: var("TILO_MCP_HTTP_ADRESSE")
                .unwrap_or_else(|| "127.0.0.1:8765".to_owned()),
            siren: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autorisation_explicite_seulement() {
        assert_eq!(
            Autorisation::depuis_texte(Some("AUTORISEE")),
            Autorisation::Autorisee
        );
        assert_eq!(
            Autorisation::depuis_texte(Some("oui")),
            Autorisation::Interdite
        );
        assert_eq!(Autorisation::depuis_texte(None), Autorisation::Interdite);
    }
}
