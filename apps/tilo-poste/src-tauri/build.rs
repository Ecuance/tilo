//! Script de construction : manifeste d'application Tauri (ACL des commandes).
//!
//! Chaque commande du contrat IPC reçoit une permission `allow-<commande>` ; seules celles
//! listées dans `capabilities/poste.json` sont accessibles au front.

/// Commandes du contrat (doit rester identique à `contrat::COMMANDES`, vérifié par un test).
const COMMANDES: &[&str] = &[
    "etat_poste",
    "lister_articles",
    "connexion_pin",
    "deconnexion",
    "ouvrir_session",
    "ajouter_ligne",
    "retirer_ligne",
    "appliquer_remise",
    "vider_panier",
    "evaluer_reglements",
    "valider_vente",
    "corriger_ticket",
    "lister_tickets",
    "consulter_ticket",
    "duplicata",
    "mouvement_especes",
    "evaluer_comptage",
    "fermer_session",
    "cloture_z",
    "definir_mode_formation",
    "etat_synchronisation",
];

fn main() {
    let attributs = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDES));
    if let Err(e) = tauri_build::try_build(attributs) {
        eprintln!("tauri-build : {e:#}");
        std::process::exit(1);
    }
}
