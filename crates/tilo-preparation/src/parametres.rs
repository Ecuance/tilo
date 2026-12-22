// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paramètres du planning : temps par article et par poste, capacité des postes, préparateurs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tilo_domain::restauration::{POSTES_PREPARATION_MAX, code_valide};

use crate::ErreurPreparation;

/// Capacité maximale d'un poste (tâches menées de front).
pub const CAPACITE_MAX: u16 = 99;
/// Durée maximale d'un temps paramétré (24 heures).
pub const DUREE_MAX_S: u32 = 86_400;
/// Nombre maximal d'articles ayant leur propre temps.
pub const ARTICLES_MAX: usize = 10_000;
/// Longueur maximale du prénom ou code d'un préparateur.
pub const NOM_PREPARATEUR_MAX: usize = 24;

/// Délai visé par défaut pour une tâche sans heure promise (15 minutes).
pub const DELAI_SANS_PROMESSE_S: u32 = 900;

const fn delai_par_defaut() -> u32 {
    DELAI_SANS_PROMESSE_S
}

/// Temps de préparation : durée fixe et durée par unité, en secondes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempsPreparation {
    /// Durée fixe, quelle que soit la quantité.
    #[serde(default)]
    pub fixe_s: u32,
    /// Durée par unité.
    #[serde(default)]
    pub par_unite_s: u32,
}

impl TempsPreparation {
    /// Durée pour une quantité en millièmes, arrondie à la seconde **au-dessus** (une quantité
    /// négative compte pour zéro) ; sature au lieu de déborder.
    #[must_use]
    pub fn duree_s(self, quantite_milli: i64) -> u64 {
        let milli = u128::from(quantite_milli.max(0).unsigned_abs());
        let variable = (u128::from(self.par_unite_s) * milli).div_ceil(1000);
        u64::try_from(u128::from(self.fixe_s) + variable).unwrap_or(u64::MAX)
    }

    fn valider(self, objet: impl FnOnce() -> String) -> Result<(), ErreurPreparation> {
        let nul = self.fixe_s == 0 && self.par_unite_s == 0;
        if nul || self.fixe_s > DUREE_MAX_S || self.par_unite_s > DUREE_MAX_S {
            return Err(ErreurPreparation::Temps { objet: objet() });
        }
        Ok(())
    }
}

/// Capacité d'un poste et temps de ses tâches sans durée connue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapacitePoste {
    /// Nombre de tâches menées de front (1 à [`CAPACITE_MAX`]).
    pub capacite: u16,
    /// Temps appliqué à défaut de temps propre à l'article.
    pub temps: TempsPreparation,
}

impl CapacitePoste {
    /// Poste non paramétré : une tâche à la fois, 5 minutes.
    pub const PAR_DEFAUT: Self = CapacitePoste {
        capacite: 1,
        temps: TempsPreparation {
            fixe_s: 300,
            par_unite_s: 0,
        },
    };
}

/// Capacités **contrôlées** des postes (aucune capacité nulle, par construction) et délai visé
/// des tâches sans heure promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capacites {
    postes: BTreeMap<String, CapacitePoste>,
    delai_sans_promesse_s: u32,
}

impl Default for Capacites {
    fn default() -> Self {
        Capacites {
            postes: BTreeMap::new(),
            delai_sans_promesse_s: DELAI_SANS_PROMESSE_S,
        }
    }
}

impl Capacites {
    /// Contrôle et retient les capacités, par code de poste.
    pub fn nouvelles(
        postes: impl IntoIterator<Item = (String, CapacitePoste)>,
    ) -> Result<Self, ErreurPreparation> {
        let mut retenues = BTreeMap::new();
        for (poste, c) in postes {
            if !(1..=CAPACITE_MAX).contains(&c.capacite) {
                return Err(ErreurPreparation::Capacite {
                    poste,
                    capacite: c.capacite,
                });
            }
            c.temps.valider(|| format!("poste {poste}"))?;
            retenues.insert(poste, c);
        }
        Ok(Capacites {
            postes: retenues,
            ..Capacites::default()
        })
    }

    /// Fixe le délai visé des tâches sans heure promise (1 seconde à 24 heures ; par défaut
    /// [`DELAI_SANS_PROMESSE_S`]).
    pub fn avec_delai_sans_promesse_s(mut self, delai_s: u32) -> Result<Self, ErreurPreparation> {
        if !(1..=DUREE_MAX_S).contains(&delai_s) {
            return Err(ErreurPreparation::Temps {
                objet: "délai sans heure promise".to_owned(),
            });
        }
        self.delai_sans_promesse_s = delai_s;
        Ok(self)
    }

    /// Délai visé des tâches sans heure promise, en secondes.
    #[must_use]
    pub const fn delai_sans_promesse_s(&self) -> u32 {
        self.delai_sans_promesse_s
    }

    /// Capacité d'un poste ; [`CapacitePoste::PAR_DEFAUT`] s'il n'est pas paramétré.
    #[must_use]
    pub fn poste(&self, code: &str) -> CapacitePoste {
        self.postes
            .get(code)
            .copied()
            .unwrap_or(CapacitePoste::PAR_DEFAUT)
    }
}

/// Temps et capacités d'un établissement (référentiel non fiscal versionné côté serveur).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParametresPreparation {
    /// Postes, par code du plan de salle.
    #[serde(default)]
    pub postes: BTreeMap<String, CapacitePoste>,
    /// Temps propres à un article, par code article (prioritaires sur le temps du poste).
    #[serde(default)]
    pub articles: BTreeMap<String, TempsPreparation>,
    /// Délai visé d'une tâche sans heure promise, depuis sa réception : il la classe parmi les
    /// heures promises, sans retenir son début ni signaler de retard.
    #[serde(default = "delai_par_defaut")]
    pub delai_sans_promesse_s: u32,
}

impl Default for ParametresPreparation {
    fn default() -> Self {
        ParametresPreparation {
            postes: BTreeMap::new(),
            articles: BTreeMap::new(),
            delai_sans_promesse_s: DELAI_SANS_PROMESSE_S,
        }
    }
}

impl ParametresPreparation {
    /// Contrôle codes, nombres, capacités et temps.
    pub fn valider(&self) -> Result<(), ErreurPreparation> {
        if self.postes.len() > POSTES_PREPARATION_MAX || self.articles.len() > ARTICLES_MAX {
            return Err(ErreurPreparation::Parametres(format!(
                "{POSTES_PREPARATION_MAX} postes et {ARTICLES_MAX} articles au plus"
            )));
        }
        if let Some(p) = self.postes.keys().find(|p| !code_valide(p)) {
            return Err(ErreurPreparation::Parametres(format!(
                "poste {p} : code [A-Z0-9_-] de 1 à 16"
            )));
        }
        for (code, temps) in &self.articles {
            if code.trim().is_empty() || code.chars().count() > 64 {
                return Err(ErreurPreparation::Parametres(
                    "code article de 1 à 64 caractères".to_owned(),
                ));
            }
            temps.valider(|| format!("article {code}"))?;
        }
        self.capacites().map(|_| ())
    }

    /// Capacités et délai visé pour [`crate::planifier`].
    pub fn capacites(&self) -> Result<Capacites, ErreurPreparation> {
        Capacites::nouvelles(self.postes.iter().map(|(c, p)| (c.clone(), *p)))?
            .avec_delai_sans_promesse_s(self.delai_sans_promesse_s)
    }

    /// Durée propre à l'article ; `None` : le temps du poste s'applique.
    #[must_use]
    pub fn duree_article_s(&self, code_article: &str, quantite_milli: i64) -> Option<u64> {
        self.articles
            .get(code_article)
            .map(|t| t.duree_s(quantite_milli))
    }
}

/// Prénom ou code de préparateur, sans espaces autour : 1 à [`NOM_PREPARATEUR_MAX`] caractères
/// imprimables.
pub fn nom_preparateur(texte: &str) -> Result<String, ErreurPreparation> {
    let nom = texte.trim();
    let n = nom.chars().count();
    if !(1..=NOM_PREPARATEUR_MAX).contains(&n) || nom.chars().any(char::is_control) {
        return Err(ErreurPreparation::Preparateur);
    }
    Ok(nom.to_owned())
}
