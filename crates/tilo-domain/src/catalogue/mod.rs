// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Instantané de catalogue en mémoire et résolution du prix et du taux d'une ligne
//! (schema-catalogue-prix § 4.2, § 7). Aucune I/O : l'instantané est construit par l'application
//! à partir du jeu de référentiel appliqué, puis validé (I-CAT-*).

mod donnees;
mod instantane;
mod resolution;
mod serie;

pub use donnees::*;
pub use instantane::InstantaneCatalogue;
pub use resolution::*;
pub use serie::{Intervalle, Version, en_vigueur};
