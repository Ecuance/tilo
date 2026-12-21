// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue du poste alimenté par le référentiel signé du serveur (schema-catalogue-prix § 6.4,
//! § 7) : [`CatalogueReferentiel`] implémente [`Catalogue`] à partir du jeu **appliqué**
//! (vérifié, JET `REFERENTIEL_APPLIQUE`). Les bascules programmées (prix, taux datés) sont
//! appliquées hors ligne par le poste lui-même : à chaque ligne, la sélection des versions en
//! vigueur est recalculée à l'instant d'ajout (CAT § 2.3) et l'instantané `tilo-domain` mis en
//! cache par sélection. Toute la résolution reste en Rust (D-CAT-03 a).
//!
//! Portée d'établissements (D-CAT-31) : un article réservé à d'autres établissements n'est ni
//! proposé dans la grille ni accepté à la saisie (règle normative de `tilo-referentiel`,
//! appliquée à la version de l'article en vigueur à l'instant de la ligne, hors ligne compris).

use std::sync::{Arc, Mutex, RwLock};

use tilo_domain::catalogue::{DemandeLigne, LigneResolue, RegimeConsommation, SaisiePrix};
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::hachage::Empreinte512;
use tilo_referentiel::{InstantaneCalcule, JeuCatalogue, ParametresVente, Selection};

use crate::erreurs::ErreurNoyau;
use crate::services::{Catalogue, InstantPoste};

/// Jeu appliqué et instantané de la dernière sélection.
struct JeuActif {
    jeu: JeuCatalogue,
    hash: Empreinte512,
    instantane: Mutex<Option<(Selection, Arc<InstantaneCalcule>)>>,
}

/// Catalogue issu du référentiel publié par le serveur.
pub struct CatalogueReferentiel {
    parametres: ParametresVente,
    /// Régimes proposés au choix par ticket (vide : régime par défaut seulement).
    regimes_proposes: Vec<RegimeConsommation>,
    actif: RwLock<Option<Arc<JeuActif>>>,
}

impl core::fmt::Debug for CatalogueReferentiel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CatalogueReferentiel")
            .field("parametres", &self.parametres)
            .field(
                "jeu",
                &self.jeu_courant().ok().flatten().map(|h| h.en_hex()),
            )
            .finish()
    }
}

impl CatalogueReferentiel {
    /// Catalogue sans jeu : toute vente est refusée tant qu'aucun jeu n'est appliqué.
    #[must_use]
    pub fn nouveau(parametres: ParametresVente) -> Self {
        CatalogueReferentiel {
            parametres,
            regimes_proposes: Vec::new(),
            actif: RwLock::new(None),
        }
    }

    /// Régimes de consommation proposés au choix par ticket (F-TAR-01) ; le régime par défaut
    /// est ajouté s'il manque.
    #[must_use]
    pub fn avec_regimes(mut self, regimes: Vec<RegimeConsommation>) -> Self {
        let mut r = regimes;
        if !r.is_empty() && !r.contains(&self.parametres.regime_defaut) {
            r.insert(0, self.parametres.regime_defaut);
        }
        r.dedup();
        self.regimes_proposes = r;
        self
    }

    /// Paramètres de vente du poste (établissement, territoire, régime par défaut, canal).
    #[must_use]
    pub fn parametres(&self) -> &ParametresVente {
        &self.parametres
    }

    /// Racine du jeu appliqué.
    pub fn jeu_courant(&self) -> Result<Option<Empreinte512>, ErreurNoyau> {
        Ok(self
            .actif
            .read()
            .map_err(|_| ErreurNoyau::Verrou)?
            .as_ref()
            .map(|a| a.hash))
    }

    /// Remplace le jeu courant (appelé par le noyau après vérification et JET).
    pub(crate) fn installer(
        &self,
        jeu: JeuCatalogue,
        hash: Empreinte512,
    ) -> Result<(), ErreurNoyau> {
        let actif = Arc::new(JeuActif {
            jeu,
            hash,
            instantane: Mutex::new(None),
        });
        *self.actif.write().map_err(|_| ErreurNoyau::Verrou)? = Some(actif);
        Ok(())
    }

    fn instantane(
        &self,
        actif: &JeuActif,
        selection: Selection,
    ) -> Result<Arc<InstantaneCalcule>, ErreurNoyau> {
        let mut cache = actif.instantane.lock().map_err(|_| ErreurNoyau::Verrou)?;
        if let Some((s, calc)) = cache.as_ref()
            && *s == selection
        {
            return Ok(calc.clone());
        }
        let calc = Arc::new(
            actif
                .jeu
                .instantane(&selection, &self.parametres.etablissement)
                .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))?,
        );
        *cache = Some((selection, calc.clone()));
        Ok(calc)
    }
}

impl CatalogueReferentiel {
    fn jeu_actif(&self) -> Result<Arc<JeuActif>, ErreurNoyau> {
        self.actif
            .read()
            .map_err(|_| ErreurNoyau::Verrou)?
            .clone()
            .ok_or_else(|| {
                ErreurNoyau::Catalogue("aucun référentiel appliqué sur ce poste".to_owned())
            })
    }

    /// Instantané en vigueur à l'instant et contexte de vente (régime du ticket le cas échéant).
    fn preparer(
        &self,
        instant: &InstantPoste,
        regime: Option<RegimeConsommation>,
    ) -> Result<
        (
            Arc<InstantaneCalcule>,
            tilo_domain::catalogue::ContexteVente,
            tilo_domain::temps::InstantLigne,
        ),
        ErreurNoyau,
    > {
        let actif = self.jeu_actif()?;
        let t = instant.horodatage.ms_unix();
        let calc = self.instantane(&actif, actif.jeu.selection(t, instant.date_metier))?;
        let ligne =
            tilo_referentiel::instantane::instant_ligne(t, instant.tz_min, instant.date_metier)
                .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))?;
        let mut ctx = tilo_referentiel::instantane::contexte(&self.parametres);
        // Régime choisi pour le ticket (CAT § 7.1 : regime_panier avant le régime par défaut).
        ctx.regime_panier = regime;
        Ok((calc, ctx, ligne))
    }
}

impl Catalogue for CatalogueReferentiel {
    fn resoudre(
        &self,
        code_article: &str,
        quantite: Quantite,
        instant: &InstantPoste,
    ) -> Result<LigneResolue, ErreurNoyau> {
        self.resoudre_regime(code_article, quantite, instant, None)
    }

    fn resoudre_regime(
        &self,
        code_article: &str,
        quantite: Quantite,
        instant: &InstantPoste,
        regime: Option<RegimeConsommation>,
    ) -> Result<LigneResolue, ErreurNoyau> {
        let (calc, ctx, ligne) = self.preparer(instant, regime)?;
        let article = *calc
            .par_code
            .get(code_article)
            .ok_or_else(|| ErreurNoyau::Catalogue(format!("article {code_article} inconnu")))?;
        // D-CAT-31 : refus d'un article hors de la portée de l'établissement du poste.
        calc.verifier_portee(code_article, &self.parametres.etablissement)
            .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))?;
        tilo_domain::catalogue::resoudre_ligne(
            &calc.instantane,
            &ctx,
            &DemandeLigne {
                article,
                quantite,
                instant: ligne,
                regime_ligne: None,
                saisie: SaisiePrix::Catalogue,
            },
        )
        .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))
    }

    /// Articles du jeu appliqué résolus pour une unité : les articles non vendables à l'instant
    /// (inactifs, hors de la portée de l'établissement, sans prix en vigueur, prix libre) ne sont
    /// pas proposés.
    fn articles(
        &self,
        instant: &InstantPoste,
        regime: Option<RegimeConsommation>,
    ) -> Result<Vec<LigneResolue>, ErreurNoyau> {
        let (calc, ctx, ligne) = self.preparer(instant, regime)?;
        let mut lignes = Vec::with_capacity(calc.par_code.len());
        for (code, article) in &calc.par_code {
            if !calc.dans_portee(code, &self.parametres.etablissement) {
                continue;
            }
            let demande = DemandeLigne {
                article: *article,
                quantite: Quantite::UNE,
                instant: ligne,
                regime_ligne: None,
                saisie: SaisiePrix::Catalogue,
            };
            if let Ok(l) = tilo_domain::catalogue::resoudre_ligne(&calc.instantane, &ctx, &demande)
            {
                lignes.push(l);
            }
        }
        Ok(lignes)
    }

    fn regimes(&self) -> Option<(RegimeConsommation, Vec<RegimeConsommation>)> {
        Some((self.parametres.regime_defaut, self.regimes_proposes.clone()))
    }
}
