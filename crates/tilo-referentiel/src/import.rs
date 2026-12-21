// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Fichier JSON de catalogue importé par l'outil du back-office minimal (`tilo-catalogue
//! importer`) : liste de versions au format de [`VersionCatalogue`] (schéma fermé).
//!
//! ```json
//! {"versions": [{"id": "…", "version": 1, "valide_depuis": "2027-01-01T00:00:00.000Z",
//!   "effet": "2027-01-01", "contenu": {"classe_fiscale": {"code": "ALIM", "actif": true}}}]}
//! ```

use serde::{Deserialize, Serialize};

use crate::erreurs::{ErreurCatalogue, format};
use crate::jeu::VersionScellee;
use crate::modele::VersionCatalogue;

/// Fichier de catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FichierCatalogue {
    /// Versions à importer (chacune insérée seule, jamais modifiée).
    pub versions: Vec<VersionCatalogue>,
}

impl FichierCatalogue {
    /// Lit un fichier JSON (refuse les champs inconnus et les nombres non entiers).
    pub fn depuis_json(octets: &[u8]) -> Result<Self, ErreurCatalogue> {
        serde_json::from_slice(octets).map_err(|e| format(format!("fichier de catalogue : {e}")))
    }

    /// Versions canonisées (contrôles de forme compris).
    pub fn versions_scellees(&self) -> Result<Vec<VersionScellee>, ErreurCatalogue> {
        self.versions
            .iter()
            .cloned()
            .map(VersionScellee::nouvelle)
            .collect()
    }
}
