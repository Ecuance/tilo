//! Catalogue du poste alimenté par le référentiel signé du serveur (schema-catalogue-prix § 6.4,
//! § 7) : [`CatalogueReferentiel`] implémente [`Catalogue`] à partir du jeu **appliqué**
//! (vérifié, JET `REFERENTIEL_APPLIQUE`). Les bascules programmées (prix, taux datés) sont
//! appliquées hors ligne par le poste lui-même : à chaque ligne, la sélection des versions en
//! vigueur est recalculée à l'instant d'ajout (CAT § 2.3) et l'instantané `tilo-domain` mis en
//! cache par sélection. Toute la résolution reste en Rust (D-CAT-03 a).

use std::sync::{Arc, Mutex, RwLock};

use tilo_domain::catalogue::LigneResolue;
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
            actif: RwLock::new(None),
        }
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

impl Catalogue for CatalogueReferentiel {
    fn resoudre(
        &self,
        code_article: &str,
        quantite: Quantite,
        instant: &InstantPoste,
    ) -> Result<LigneResolue, ErreurNoyau> {
        let actif = self
            .actif
            .read()
            .map_err(|_| ErreurNoyau::Verrou)?
            .clone()
            .ok_or_else(|| {
                ErreurNoyau::Catalogue("aucun référentiel appliqué sur ce poste".to_owned())
            })?;
        let t = instant.horodatage.ms_unix();
        let calc = self.instantane(&actif, actif.jeu.selection(t, instant.date_metier))?;
        let ligne =
            tilo_referentiel::instantane::instant_ligne(t, instant.tz_min, instant.date_metier)
                .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))?;
        tilo_referentiel::instantane::resoudre(
            &calc,
            &self.parametres,
            code_article,
            quantite,
            ligne,
        )
        .map_err(|e| ErreurNoyau::Catalogue(e.to_string()))
    }
}
