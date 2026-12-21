// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Chargement du **jeu publié** d'un établissement depuis le registre du serveur (`tilo-store-pg` :
//! publication courante `REFERENTIEL_PUBLIE`, manifeste, canons des versions) et cache par
//! établissement, renouvelé dès qu'une nouvelle publication apparaît.
//!
//! Les catégories propres à d'autres établissements (articles tarifés dans les seules listes
//! d'un autre établissement) sont écartées de la carte, d'après la portée des listes de prix lue
//! dans le registre (`portees_prix_articles`), au chargement de chaque nouvelle publication.
//!
//! Le jeu est **revérifié** avant usage (`JeuCatalogue::recu` : manifeste canonique, SHA-512 de
//! chaque version, racine de Merkle égale à la publication, I-CAT-25). La borne lit le registre
//! du serveur dans le même domaine de confiance que `tilo-serveur` ; elle ne fait foi d'aucune
//! vente (TECH-RES-01).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_fiscal::referentiel::decoder_manifeste;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_store_pg::DepotPg;

use crate::calcul::{CatalogueBorne, categories_d_autres_etablissements};

/// Périmètre publié lu par la borne : celui des postes (la borne affiche les prix du poste).
pub const PERIMETRE: &str = "POSTE";

/// Erreur de chargement du catalogue.
#[derive(Debug, thiserror::Error)]
pub enum ErreurChargement {
    /// Aucun jeu publié pour l'établissement.
    #[error("aucun catalogue publié pour l'établissement {0}")]
    Absent(String),
    /// Registre inaccessible.
    #[error("registre : {0}")]
    Depot(#[from] tilo_store_pg::ErreurDepot),
    /// Jeu publié incohérent (refusé entier).
    #[error("jeu publié refusé : {0}")]
    Jeu(String),
    /// Verrou du cache empoisonné.
    #[error("verrou du cache empoisonné")]
    Verrou,
}

/// Cache des catalogues par établissement.
#[derive(Debug)]
pub struct Catalogues {
    territoire: TerritoireTva,
    cache: Mutex<BTreeMap<String, Arc<CatalogueBorne>>>,
}

impl Catalogues {
    /// Cache vide pour un territoire de TVA.
    #[must_use]
    pub fn nouveau(territoire: TerritoireTva) -> Self {
        Catalogues {
            territoire,
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    /// Paramètres de vente du poste encaisseur de l'établissement (sur place, canal caisse).
    #[must_use]
    pub fn parametres(&self, etablissement: &str) -> ParametresVente {
        ParametresVente {
            etablissement: etablissement.to_owned(),
            territoire: self.territoire,
            regime_defaut: RegimeConsommation::SurPlace,
            canal: Canal::Caisse,
        }
    }

    /// Catalogue courant de l'établissement : la publication courante est relue à chaque appel
    /// (une requête) ; le jeu n'est rechargé et revérifié que s'il a changé.
    pub async fn courant(
        &self,
        depot: &DepotPg,
        etablissement: &str,
    ) -> Result<Arc<CatalogueBorne>, ErreurChargement> {
        let (hash, _) = depot
            .publication_courante(etablissement, PERIMETRE)
            .await?
            .ok_or_else(|| ErreurChargement::Absent(etablissement.to_owned()))?;
        {
            let cache = self.cache.lock().map_err(|_| ErreurChargement::Verrou)?;
            if let Some(c) = cache.get(etablissement)
                && *c.jeu_hash() == hash
            {
                return Ok(c.clone());
            }
        }
        let manifeste = depot
            .manifeste_jeu(etablissement, &hash)
            .await?
            .ok_or_else(|| ErreurChargement::Jeu("manifeste absent".to_owned()))?;
        let membres =
            decoder_manifeste(&manifeste).map_err(|e| ErreurChargement::Jeu(e.to_string()))?;
        let cles: Vec<(String, String, u32)> = membres
            .into_iter()
            .map(|m| (m.domaine, m.objet_id, m.version))
            .collect();
        let canons: BTreeMap<(String, String, u32), Vec<u8>> = depot
            .versions_catalogue(&cles)
            .await?
            .into_iter()
            .map(|(d, i, n, c)| ((d, i, n), c))
            .collect();
        let jeu = JeuCatalogue::recu(&manifeste, &hash, &canons)
            .map_err(|e| ErreurChargement::Jeu(e.to_string()))?;
        // Catégories propres à d'autres établissements : écartées de la carte (la portée des
        // listes des autres établissements n'est pas dans le jeu publié, elle est lue ici).
        let exclues = categories_d_autres_etablissements(
            etablissement,
            &depot.portees_prix_articles().await?,
        );
        let catalogue = Arc::new(
            CatalogueBorne::nouveau(jeu, self.parametres(etablissement))
                .avec_categories_exclues(exclues),
        );
        tracing::info!(etablissement, jeu = %hash.en_hex(),
            exclues = ?catalogue.categories_exclues(), "catalogue publié chargé par la borne");
        self.cache
            .lock()
            .map_err(|_| ErreurChargement::Verrou)?
            .insert(etablissement.to_owned(), catalogue.clone());
        Ok(catalogue)
    }
}
