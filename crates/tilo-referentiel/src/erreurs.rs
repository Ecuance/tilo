// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs du jeu de catalogue.

use tilo_domain::erreurs::{ErreurInstantane, ErreurResolution};
use tilo_fiscal::referentiel::ErreurReferentiel;

/// Erreurs du jeu de catalogue (format, intégrité, cohérence, résolution).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCatalogue {
    /// Donnée mal formée (identifiant, date, entier, schéma).
    #[error("format : {0}")]
    Format(String),
    /// Intégrité du jeu (manifeste, empreintes, racine, publication) : I-CAT-25.
    #[error("intégrité du jeu : {0}")]
    Integrite(#[from] ErreurReferentiel),
    /// Jeu incohérent : instantané refusé par `tilo-domain` (I-CAT-*).
    #[error("jeu incohérent : {0}")]
    Incoherent(#[from] ErreurInstantane),
    /// Résolution d'une ligne impossible.
    #[error("résolution : {0}")]
    Resolution(#[from] ErreurResolution),
    /// Article inconnu dans le jeu applicable.
    #[error("article {0} inconnu")]
    ArticleInconnu(String),
}

pub(crate) fn format(m: impl Into<String>) -> ErreurCatalogue {
    ErreurCatalogue::Format(m.into())
}
