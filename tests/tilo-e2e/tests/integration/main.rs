// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests de bout en bout (poste, serveur, borne) : un seul binaire, un module par sujet (docs/dev/productivite.md).
//! Un nouveau fichier de test se déclare ici ; un sujet : `cargo test -p <paquet> <module>::`.

#[path = "../../../../crates/tilo-poste-noyau/tests/commun/mod.rs"]
mod commun;
#[path = "../commun_sync/mod.rs"]
mod commun_sync;

mod cycle_fiscal_pg;
mod noyau_borne_table_pg;
mod noyau_referentiel_pg;
mod noyau_refus_sync;
mod noyau_retrait_web_pg;
mod noyau_site_journee_pg;
mod noyau_succession_pg;
mod noyau_synchronisation_pg;
mod site_vente_pg;
mod sync_bout_en_bout_pg;
mod sync_synchronisation;
