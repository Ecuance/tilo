// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-site — site public de vente en ligne avec retrait
//!
//! Laravel Rust + Inertia + React 19 + Astryx (ADR 0004). Une instance sert **un** site
//! (F-WEB-01) : carte, panier, créneau, coordonnées, paiement, suivi et ticket.
//!
//! - Ni base de données ni clé fiscale : tout passe par `tilo-serveur`, en mTLS avec le certificat
//!   `WEB-<site>` ([`api`]). Prix, TVA, totaux, créneaux et ticket viennent du serveur ; le
//!   navigateur reçoit des textes déjà formatés.
//! - La session chiffrée garde le panier et les secrets de suivi des commandes du visiteur ; les
//!   coordonnées n'y entrent jamais.

pub mod affichage;
pub mod api;
mod app;
pub mod config;
pub mod http;
pub mod origine;
pub mod routes;
pub mod session;
pub mod testing;

pub use app::{configure, create};
