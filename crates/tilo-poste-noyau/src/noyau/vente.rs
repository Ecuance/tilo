// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vente : grille d'articles construite depuis le jeu de catalogue appliqué (prix et taux
//! résolus par `tilo-domain` à l'instant, ADR 0004 point 1, D-CAT-03 a) et choix du régime de
//! consommation par ticket (sur place, à emporter… : F-TAR-01, CAT § 7.1 `regime_panier`).
//! Filtre de catégorie et recherche sont faits ici : l'IHM ne calcule ni ne trie rien.

use tilo_domain::catalogue::LigneResolue;

use super::{Coeur, PosteNoyau};
use crate::erreurs::ErreurNoyau;
use crate::ipc::{VueArticleGrille, VueGrille, VuePanier};
use crate::vues::{RegimesPanier, code_regime, regime_depuis_code};

/// Forme de comparaison d'un texte : minuscules, sans accents ni espaces superflus.
fn normaliser(texte: &str) -> String {
    texte
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ÿ' => 'y',
            autre => autre,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn vue_article(l: &LigneResolue) -> VueArticleGrille {
    VueArticleGrille {
        code: l.code_article.as_str().to_owned(),
        libelle: l.libelle.as_str().to_owned(),
        categorie: l.categorie.as_str().to_owned(),
        pu: l.prix.pu.centimes(),
        taux_bp: l.taux.as_ref().map(|t| t.taux.points_de_base()),
        promotion: !l.remises.is_empty(),
    }
}

impl Coeur {
    /// Régime affiché (choisi, sinon par défaut) et régimes proposés au choix.
    pub(super) fn regimes_panier(&self) -> RegimesPanier {
        match self.services.catalogue.regimes() {
            None => RegimesPanier::default(),
            Some((defaut, proposes)) => RegimesPanier {
                regime: Some(code_regime(self.regime_ticket.unwrap_or(defaut)).to_owned()),
                regimes: if proposes.len() > 1 {
                    proposes
                        .iter()
                        .map(|r| code_regime(*r).to_owned())
                        .collect()
                } else {
                    Vec::new()
                },
            },
        }
    }

    fn articles(
        &self,
        categorie: Option<&str>,
        recherche: Option<&str>,
    ) -> Result<VueGrille, ErreurNoyau> {
        self.exiger_operateur()?;
        let inst = self.maintenant()?;
        let mut tous: Vec<VueArticleGrille> = self
            .services
            .catalogue
            .articles(&inst, self.regime_ticket)?
            .iter()
            .map(vue_article)
            .collect();
        tous.sort_by(|a, b| {
            (
                a.categorie.as_str(),
                normaliser(&a.libelle),
                a.code.as_str(),
            )
                .cmp(&(
                    b.categorie.as_str(),
                    normaliser(&b.libelle),
                    b.code.as_str(),
                ))
        });
        let mut categories: Vec<String> = tous.iter().map(|a| a.categorie.clone()).collect();
        categories.dedup();
        let total = u32::try_from(tous.len()).unwrap_or(u32::MAX);
        let motif = recherche.map(normaliser).filter(|m| !m.is_empty());
        let articles = tous
            .into_iter()
            .filter(|a| categorie.is_none_or(|c| a.categorie == c))
            .filter(|a| {
                motif.as_ref().is_none_or(|m| {
                    normaliser(&a.libelle).contains(m.as_str())
                        || normaliser(&a.code).contains(m.as_str())
                })
            })
            .collect();
        Ok(VueGrille {
            categories,
            articles,
            regime: self.regimes_panier().regime,
            total,
        })
    }

    fn choisir_regime(&mut self, code: &str) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        let (_, proposes) = self.services.catalogue.regimes().ok_or_else(|| {
            ErreurNoyau::Interdit("aucun régime de consommation configuré sur ce poste".to_owned())
        })?;
        let regime = regime_depuis_code(code)
            .filter(|r| proposes.contains(r))
            .ok_or_else(|| {
                ErreurNoyau::Metier(format!("régime {code} non proposé sur ce poste"))
            })?;
        if self
            .panier
            .as_ref()
            .is_some_and(|p| !p.panier.lignes().is_empty())
        {
            return Err(ErreurNoyau::Interdit(
                "le régime se choisit avant la première ligne du ticket (prix et taux résolus à \
                 l'ajout) : abandonner ou valider le panier en cours"
                    .to_owned(),
            ));
        }
        self.regime_ticket = Some(regime);
        self.vue_panier()
    }
}

impl PosteNoyau {
    /// Grille d'articles du jeu de catalogue appliqué (prix et taux résolus en Rust), filtrée
    /// par catégorie et recherche ; opérateur connecté exigé.
    pub fn articles(
        &self,
        categorie: Option<&str>,
        recherche: Option<&str>,
    ) -> Result<VueGrille, ErreurNoyau> {
        self.verrou()?.articles(categorie, recherche)
    }

    /// Choisit le régime de consommation du ticket en cours, avant sa première ligne.
    pub fn choisir_regime(&self, regime: &str) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.choisir_regime(regime)
    }
}

#[cfg(test)]
mod tests {
    use super::normaliser;

    #[test]
    fn recherche_sans_casse_ni_accents() {
        assert_eq!(normaliser("  Café   CRÈME "), "cafe creme");
        assert!(normaliser("Thé glacé").contains(&normaliser("THE")));
    }
}
