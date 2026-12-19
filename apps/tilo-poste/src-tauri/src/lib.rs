//! Application Tauri 2 du poste de caisse Tilo (ADR 0004).
//!
//! - [`contrat`] : contrat IPC typé (modèles d'affichage, demandes, erreurs, commandes Tauri) ;
//! - [`provisoire`] : adaptateur **PROVISOIRE** en mémoire, à remplacer par `tilo-poste-noyau`.
//!
//! Le front React (`../ui`) n'effectue aucun calcul fiscal : il affiche les valeurs renvoyées
//! par les commandes et transmet des intentions.

pub mod contrat;
pub mod provisoire;

use contrat::EtatApplication;

/// Erreur de démarrage de l'application.
#[derive(Debug, thiserror::Error)]
pub enum ErreurLancement {
    /// Le service n'a pas pu être construit.
    #[error("service du poste : {0}")]
    Service(#[from] contrat::ErreurContrat),
    /// Erreur Tauri (fenêtre, WebView2…).
    #[error("Tauri : {0}")]
    Tauri(#[from] tauri::Error),
}

/// Construit le service (PROVISOIRE : adaptateur mémoire) et lance l'application.
pub fn lancer() -> Result<(), ErreurLancement> {
    // PROVISOIRE : remplacer par le service de tilo-poste-noyau.
    let service = provisoire::AdaptateurMemoire::demonstration()?;
    tauri::Builder::default()
        .manage(EtatApplication::nouveau(Box::new(service)))
        .invoke_handler(tauri::generate_handler![
            contrat::etat_poste,
            contrat::lister_articles,
            contrat::connexion_pin,
            contrat::deconnexion,
            contrat::ouvrir_session,
            contrat::ajouter_ligne,
            contrat::retirer_ligne,
            contrat::appliquer_remise,
            contrat::vider_panier,
            contrat::evaluer_reglements,
            contrat::valider_vente,
            contrat::corriger_ticket,
            contrat::lister_tickets,
            contrat::consulter_ticket,
            contrat::duplicata,
            contrat::mouvement_especes,
            contrat::evaluer_comptage,
            contrat::fermer_session,
            contrat::cloture_z,
            contrat::definir_mode_formation,
            contrat::etat_synchronisation,
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Le manifeste de `build.rs` et la capacité déclarent exactement les commandes du contrat.
    #[test]
    fn commandes_coherentes() {
        let build = include_str!("../build.rs");
        let capacite = include_str!("../capabilities/poste.json");
        for c in crate::contrat::COMMANDES {
            assert!(
                build.contains(&format!("\"{c}\"")),
                "{c} absent de build.rs"
            );
            let permission = format!("\"allow-{}\"", c.replace('_', "-"));
            assert!(
                capacite.contains(&permission),
                "{permission} absente de la capacité"
            );
        }
        assert_eq!(
            build
                .lines()
                .filter(|l| l.trim().starts_with('"') && l.trim().ends_with("\","))
                .count(),
            crate::contrat::COMMANDES.len()
        );
        assert_eq!(
            capacite.matches("\"allow-").count(),
            crate::contrat::COMMANDES.len()
        );
    }
}
