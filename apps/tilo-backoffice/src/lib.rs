// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-backoffice — back-office web de Tilo
//!
//! Laravel Rust + Inertia + React 19 + Astryx (ADR 0004 § 2). Le back-office :
//! - authentifie ses propres comptes (schéma PostgreSQL `backoffice`, mots de passe Argon2id) ;
//! - lit le registre fiscal et le catalogue **en lecture seule** par `tilo-store-pg` ;
//! - n'écrit dans le périmètre fiscal que par les services Rust communs (`importer_catalogue`,
//!   `publier_catalogue` : JET `PARAM_*`, `REFERENTIEL_PUBLIE` doublement signé).
//!
//! Aucune fonction de modification ni de suppression d'une donnée fiscale (CLAUDE.md règle 1).
//! Tous les montants affichés sont calculés et formatés en Rust ; React n'affiche que.

mod app;
pub mod config;
mod console;
pub mod http;
pub mod models;
pub mod routes;
pub mod services;
pub mod testing;

pub use app::{configure, create};
