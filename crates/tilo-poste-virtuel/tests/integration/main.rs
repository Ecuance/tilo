// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du poste virtuel, sur PostgreSQL réel (un seul binaire). Ignorés sans
//! TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod banc;
mod clotures;
mod ventes;
mod verification;
