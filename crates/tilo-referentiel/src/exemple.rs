// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue de test (`exemples/catalogue-test.json`) : quatre articles, trois taux, matrice
//! complète du territoire métropolitain, listes `BASE`, `ETAB-E01` et `ETAB-E02`, une
//! promotion, et un **changement de prix programmé** (café : 1,80 € puis 1,90 € à partir du
//! 2027-03-01). Données fictives, pour les tests et les démonstrations seulement.

use crate::erreurs::ErreurCatalogue;
use crate::import::FichierCatalogue;

/// Texte JSON du catalogue de test.
pub const CATALOGUE_TEST_JSON: &str = include_str!("../exemples/catalogue-test.json");

/// Catalogue de test.
pub fn catalogue_test() -> Result<FichierCatalogue, ErreurCatalogue> {
    FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
}
