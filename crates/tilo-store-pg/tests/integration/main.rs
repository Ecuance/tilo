// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du registre PostgreSQL : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod administration;
mod administration_web;
mod catalogue;
mod durcissement;
mod export;
mod facturation;
mod ingestion;
mod preparation;
mod site_et_retrait;
mod vente_en_ligne;
mod version;
