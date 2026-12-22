// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du stockage local du poste : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod chaine;
mod formation;
mod lot;
mod outbox;
mod sauvegarde;
mod verification;
