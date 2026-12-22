// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul de la carte et du panier de la borne : celui de [`tilo_carte`], partagé avec le site de
//! vente en ligne (TECH-RES-03). Le canal retenu est celui du poste (`CAISSE`) : la borne affiche
//! le prix que le poste encaissera (décision D-BOR-04).

pub use tilo_carte::calcul::*;

/// Catalogue de la borne : paramètres de vente du poste encaisseur.
pub type CatalogueBorne = tilo_carte::CatalogueVente;

/// Instant de la borne.
pub type InstantBorne = tilo_carte::InstantVente;
