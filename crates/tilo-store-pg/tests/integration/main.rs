// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du registre PostgreSQL : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod administration;
mod administration_web;
mod catalogue;
mod concurrence;
mod demarrage;
mod durcissement;
mod export;
mod facturation;
mod ingestion;
mod lectures;
mod paiements_web;
mod preparation;
mod site_et_retrait;
mod succession;
mod trousseau;
mod vente_en_ligne;
mod version;
