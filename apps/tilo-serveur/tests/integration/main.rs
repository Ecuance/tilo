// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du serveur fiscal : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

mod annulation;
mod api;
mod connexions;
mod demarrage;
mod retrait;
mod robustesse;
mod web;
