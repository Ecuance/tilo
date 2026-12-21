// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Script de construction : manifeste d'application Tauri (ACL des commandes).
//!
//! Chaque commande du contrat IPC reçoit une permission `allow-<commande>` ; seules celles
//! listées dans `capabilities/poste.json` sont accessibles au front.

/// Commandes du contrat (doit rester identique à `contrat::COMMANDES`, vérifié par un test).
const COMMANDES: &[&str] = &["tilo", "poste"];

fn main() {
    let attributs = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDES));
    if let Err(e) = tauri_build::try_build(attributs) {
        eprintln!("tauri-build : {e:#}");
        std::process::exit(1);
    }
}
