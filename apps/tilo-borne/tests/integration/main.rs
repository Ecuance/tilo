// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration de la borne : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

mod api_pg;
#[allow(clippy::unwrap_used)]
mod commun;
mod cuisine_pg;
mod planning_pg;
mod tls;
