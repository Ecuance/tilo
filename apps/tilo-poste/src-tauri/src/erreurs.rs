// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs typées du démarrage de l'application (`thiserror`) et leur forme IPC.

use tilo_poste_noyau::{ErreurIpc, ErreurNoyau};

/// Erreur qui empêche le poste de démarrer. Le poste reste alors **bloqué** et affiche le
/// refus : aucune opération fiscale n'est possible (LEG-INALT-01, INA § 3.13).
#[derive(Debug, thiserror::Error)]
pub enum ErreurDemarrage {
    /// Répertoire de données de l'application introuvable ou inaccessible.
    #[error("répertoire de données : {0}")]
    Repertoire(String),
    /// Fichier de configuration illisible ou invalide.
    #[error("configuration du poste ({chemin}) : {detail}")]
    Configuration {
        /// Fichier en cause.
        chemin: String,
        /// Détail.
        detail: String,
    },
    /// Clés de signature logicielles de développement illisibles ou incohérentes.
    #[error("clés de signature de développement : {0}")]
    Cles(String),
    /// Version logicielle (semver + empreinte SHA-512 du binaire) impossible à établir.
    #[error("version logicielle : {0}")]
    Version(String),
    /// Poste d'exploitation dont des composants ne sont que de développement (LEG-SECU-01).
    #[error(
        "poste configuré pour l'exploitation (developpement = false) avec des composants de \
         développement : {}. Aucune vente réelle n'est possible avec eux ; rien n'a été écrit",
        .0.join(" ; ")
    )]
    ComposantsDeveloppement(Vec<&'static str>),
    /// Refus du noyau (base altérée, configuration refusée…).
    #[error(transparent)]
    Noyau(#[from] ErreurNoyau),
}

impl ErreurDemarrage {
    /// Code stable pour l'IHM (ceux du noyau sont repris tels quels).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ErreurDemarrage::Repertoire(_) => "REPERTOIRE",
            ErreurDemarrage::Configuration { .. } => "CONFIGURATION",
            ErreurDemarrage::Cles(_) => "CLES",
            ErreurDemarrage::Version(_) => "VERSION",
            ErreurDemarrage::ComposantsDeveloppement(_) => "COMPOSANTS_DEVELOPPEMENT",
            ErreurDemarrage::Noyau(e) => e.code(),
        }
    }
}

impl From<ErreurDemarrage> for ErreurIpc {
    fn from(e: ErreurDemarrage) -> Self {
        match e {
            ErreurDemarrage::Noyau(n) => ErreurIpc::from(n),
            autre => ErreurIpc {
                code: autre.code().to_owned(),
                message: autre.to_string(),
            },
        }
    }
}

/// Erreur IPC construite par l'application (codes stables, message en français).
pub(crate) fn erreur(code: &str, message: impl Into<String>) -> ErreurIpc {
    ErreurIpc {
        code: code.to_owned(),
        message: message.into(),
    }
}
