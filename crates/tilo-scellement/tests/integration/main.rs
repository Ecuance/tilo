// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration de `tilo-scellement` : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod avoir;
mod cloture_differee;
mod falsifications;
mod paiements;
mod proprietes;
mod scenarios;
mod sessions;
