// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Handlers HTTP, par ressource.

pub mod archives;
pub mod catalogue;
pub mod clotures;
pub mod connexion;
pub mod cuisine;
pub mod edition_catalogue;
pub mod exports;
pub mod factures;
pub mod imports_catalogue;
pub mod journal;
pub mod publications_catalogue;
pub mod securite;
pub mod site_web;
pub mod synchronisation;
pub mod tableau;
pub mod tickets;

use tilo_store_pg::consultation::Selection;

use crate::models::{Compte, Droit};
use crate::services::consultation;

/// Pagination et filtres des listes du registre (lecture seule).
#[laravel::query]
pub struct Pagination {
    /// Page demandée (à partir de 1).
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
    /// Filtre sur une source.
    pub source: Option<String>,
    /// Première journée commerciale (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernière journée commerciale (`AAAA-MM-JJ`).
    pub au: Option<String>,
    /// Code JET.
    pub code: Option<String>,
    /// Gravité JET.
    pub gravite: Option<String>,
    /// Niveau de clôture (`J`, `M`, `A`).
    pub niveau: Option<String>,
}

/// Taille d'une page de liste.
pub const PAR_PAGE: u32 = 50;

impl Pagination {
    /// Décalage SQL de la page.
    #[must_use]
    pub fn decalage(&self) -> u32 {
        self.page.saturating_sub(1).saturating_mul(PAR_PAGE)
    }

    /// Bornes de la page (limite, décalage).
    #[must_use]
    pub fn bornes(&self) -> (u32, u32) {
        (PAR_PAGE, self.decalage())
    }

    /// Source filtrée (vide : toutes).
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        non_vide(self.source.as_deref())
    }

    /// Sélection SQL (source et journées ; une date invalide est ignorée).
    #[must_use]
    pub fn selection(&self) -> Selection<'_> {
        Selection {
            source: self.source(),
            du: consultation::date(self.du.as_deref()),
            au: consultation::date(self.au.as_deref()),
        }
    }

    /// Filtres retenus, renvoyés à la page (dates normalisées).
    #[must_use]
    pub fn filtres(&self) -> serde_json::Value {
        let s = self.selection();
        serde_json::json!({
            "source": s.source,
            "du": s.du.map(|d| d.en_texte()),
            "au": s.au.map(|d| d.en_texte()),
            "code": non_vide(self.code.as_deref()),
            "gravite": non_vide(self.gravite.as_deref()),
            "niveau": non_vide(self.niveau.as_deref()),
        })
    }
}

/// Chaîne non vide (espaces retirés), ou `None`.
#[must_use]
pub fn non_vide(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

/// Refuse (403) un compte qui ne détient pas le droit du référentiel (REF § 9.1).
pub fn exiger_droit(compte: &Compte, droit: Droit) -> laravel::Result<()> {
    if compte.a_droit(droit) {
        Ok(())
    } else {
        tracing::info!(
            compte = compte.id,
            droit = droit.code(),
            "accès refusé : droit manquant"
        );
        Err(laravel::abort(403))
    }
}
