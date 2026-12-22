// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Tests d'intégration de `tilo-fiscal` : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod archive;
mod chaine;
mod export_canon;
mod jet;
mod kat_sha512;
mod sessions;
mod signatures;
mod ticket_cloture;
