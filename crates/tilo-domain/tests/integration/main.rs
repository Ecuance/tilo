// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration de `tilo-domain` : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod calculs;
mod catalogue;
mod vente;
