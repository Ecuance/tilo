// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue publié pour les sites (périmètre `SITE`), revérifié à chaque chargement
//! (`JeuCatalogue::recu`, I-CAT-25). Un jeu ne change pas : il est gardé par empreinte.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use tilo_carte::CatalogueVente;
use tilo_domain::catalogue::{Canal, RegimeConsommation};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::referentiel::decoder_manifeste;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_store_pg::DepotPg;

use super::{ErreurWeb, SiteServi};

/// Périmètre de publication lu par les sites.
const PERIMETRE: &str = "SITE";
/// Jeux gardés en mémoire : le courant et ceux de commandes encore à sceller.
const JEUX_MAX: usize = 4;

impl SiteServi {
    /// Catalogue publié à cet instant.
    pub(super) async fn catalogue_courant(
        &self,
        depot: &DepotPg,
    ) -> Result<Arc<CatalogueVente>, ErreurWeb> {
        let (hash, _) = depot
            .publication_courante(&self.etablissement, PERIMETRE)
            .await?
            .ok_or_else(ErreurWeb::ferme)?;
        self.jeu(depot, hash).await
    }

    /// Catalogue figé par une commande.
    pub(super) async fn catalogue_du_jeu(
        &self,
        depot: &DepotPg,
        jeu_hash: &str,
    ) -> Result<Arc<CatalogueVente>, ErreurWeb> {
        self.jeu(
            depot,
            Empreinte512::depuis_hex(jeu_hash).map_err(ErreurWeb::interne)?,
        )
        .await
    }

    async fn jeu(
        &self,
        depot: &DepotPg,
        hash: Empreinte512,
    ) -> Result<Arc<CatalogueVente>, ErreurWeb> {
        let cle = hash.en_hex();
        {
            let jeux = self.jeux.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(c) = jeux.iter().find(|c| *c.jeu_hash() == hash) {
                return Ok(Arc::clone(c));
            }
        }
        let manifeste = depot
            .manifeste_jeu(&self.etablissement, &hash)
            .await?
            .ok_or_else(|| ErreurWeb::interne(format!("manifeste du jeu {cle} absent")))?;
        let membres: Vec<(String, String, u32)> = decoder_manifeste(&manifeste)
            .map_err(ErreurWeb::interne)?
            .into_iter()
            .map(|m| (m.domaine, m.objet_id, m.version))
            .collect();
        let canons: BTreeMap<(String, String, u32), Vec<u8>> = depot
            .versions_catalogue(&membres)
            .await?
            .into_iter()
            .map(|(d, i, n, c)| ((d, i, n), c))
            .collect();
        let jeu = JeuCatalogue::recu(&manifeste, &hash, &canons).map_err(ErreurWeb::interne)?;
        let catalogue = Arc::new(CatalogueVente::nouveau(
            jeu,
            ParametresVente {
                etablissement: self.etablissement.clone(),
                territoire: self.territoire,
                regime_defaut: RegimeConsommation::AEmporter,
                canal: Canal::Web,
            },
        ));
        let mut jeux = self.jeux.lock().unwrap_or_else(PoisonError::into_inner);
        if jeux.len() >= JEUX_MAX {
            jeux.pop_front();
        }
        jeux.push_back(Arc::clone(&catalogue));
        Ok(catalogue)
    }
}
