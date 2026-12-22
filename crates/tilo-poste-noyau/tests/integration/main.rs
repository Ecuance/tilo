// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests d'intégration du noyau du poste : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../commun/mod.rs"]
mod commun;

mod clotures_differees;
mod complements;
mod continuite;
mod encaissement;
mod exploitation;
mod export_verify;
mod horloge;
mod impression;
mod miroirs;
mod paiement_carte;
mod poste;
mod rapports;
mod robustesse;
mod salle;
