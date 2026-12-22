// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-carte — carte, panier et ticket d'un catalogue publié (sans I/O)
//!
//! Un seul chemin de calcul pour la borne (F-RES-12) et le site de vente en ligne (F-WEB-01 à
//! 04) : le canal, le régime de consommation, l'établissement et le territoire viennent de
//! [`tilo_referentiel::ParametresVente`]. Les montants sont ceux de `tilo-domain`
//! (TECH-RES-03) ; rien n'est recalculé ailleurs.

pub mod calcul;
pub mod fuseau;

pub use calcul::{
    ArticleCarteDto, CarteDto, CatalogueVente, CategorieCarteDto, ErreurCalcul, InstantVente,
    MENTION_ALLERGENES, MOYEN_EN_LIGNE, PanierCalculeDto, QUANTITE_MAX_MILLI, moyens_en_ligne,
};
pub use fuseau::Fuseau;
