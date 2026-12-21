// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Séries datées et règle de lecture dans le temps (catalogue § 2.3).

use serde::Serialize;

use crate::temps::{DateMetier, Horodatage};

/// Intervalle semi-ouvert `[debut, fin)` ; `fin = None` : sans fin.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct Intervalle<B> {
    /// Début inclus.
    pub debut: B,
    /// Fin exclue (`None` : +∞).
    pub fin: Option<B>,
}

impl<B: Ord + Copy> Intervalle<B> {
    /// Intervalle `[debut, fin)`.
    pub const fn nouveau(debut: B, fin: Option<B>) -> Self {
        Self { debut, fin }
    }

    /// Intervalle `[debut, +∞)`.
    pub const fn depuis(debut: B) -> Self {
        Self { debut, fin: None }
    }

    /// Vrai si l'intervalle est non vide (`fin > debut`).
    pub fn est_valide(&self) -> bool {
        self.fin.is_none_or(|f| f > self.debut)
    }

    /// Vrai si `x` appartient à l'intervalle.
    pub fn contient(&self, x: B) -> bool {
        self.debut <= x && self.fin.is_none_or(|f| x < f)
    }

    /// Vrai si les deux intervalles ont au moins un point commun.
    pub fn chevauche(&self, autre: &Self) -> bool {
        self.fin.is_none_or(|f| autre.debut < f) && autre.fin.is_none_or(|f| self.debut < f)
    }
}

/// Version d'un objet versionné (temps de décision, REF § 1.4).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Version<C> {
    /// Numéro de version (strictement croissant dans la série).
    pub version: u32,
    /// Instant de publication (`valide_depuis`).
    pub valide_depuis: Horodatage,
    /// Date métier d'effet (`coalesce(effet_au, date_metier(valide_depuis))`, calculée par l'appelant).
    pub effet: DateMetier,
    /// Contenu de la version (périodes, entrées…).
    pub contenu: C,
}

/// **Règle de lecture normative** (catalogue § 2.3) : version applicable = la plus grande
/// version telle que `valide_depuis ≤ t` et `effet ≤ D`. `None` si aucune.
pub fn en_vigueur<C>(versions: &[Version<C>], t: Horodatage, d: DateMetier) -> Option<&Version<C>> {
    versions
        .iter()
        .filter(|v| v.valide_depuis <= t && v.effet <= d)
        .max_by_key(|v| v.version)
}
