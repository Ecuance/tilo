// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Application Tauri 2 du poste de caisse Tilo (ADR 0004), branchée sur `tilo-poste-noyau`.
//!
//! - [`service`] : démarrage du noyau dans le répertoire de données de l'application (bases
//!   réelle et formation séparées, vérifiées ; refus de démarrer conservé et affiché) ;
//! - [`contrat`] : commandes Tauri `tilo` (requêtes du noyau) et `poste` (compléments sans
//!   écriture fiscale) ;
//! - [`config`], [`cles`], [`developpement`], [`synchro`] : configuration, signataires
//!   logiciels de **développement**, référentiel de **développement**, client de synchronisation.
//!
//! Le front React (`../ui`) n'effectue aucun calcul fiscal : il affiche les vues calculées par
//! Rust et transmet des intentions.

pub mod cles;
pub mod config;
pub mod contrat;
pub mod developpement;
pub mod erreurs;
pub mod referentiel;
pub mod service;
pub mod synchro;

use service::{OptionsDemarrage, ServicePoste};
use tauri::Manager;

/// Erreur de lancement de l'application.
#[derive(Debug, thiserror::Error)]
pub enum ErreurLancement {
    /// Erreur Tauri (fenêtre, WebView2…).
    #[error("Tauri : {0}")]
    Tauri(#[from] tauri::Error),
}

/// Répertoire imposé par `TILO_POSTE_REPERTOIRE` (développement), s'il est renseigné.
fn repertoire_impose() -> Option<std::path::PathBuf> {
    std::env::var_os(config::VARIABLE_REPERTOIRE)
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

/// Démarre le noyau dans le répertoire de données de l'application, puis lance l'interface.
/// Un refus de démarrer (base altérée…) n'empêche pas l'ouverture de la fenêtre : l'IHM
/// l'affiche et aucune opération n'est possible.
pub fn lancer() -> Result<(), ErreurLancement> {
    let application = tauri::Builder::default()
        .setup(|app| {
            let service = match repertoire_impose() {
                // Développement : dossier de poste enrôlé ouvert sur place (jamais copié).
                Some(dir) => match config::ConfigFichier::controler_repertoire_impose(&dir) {
                    Ok(_) => {
                        tracing::warn!(repertoire = %dir.display(), "répertoire de données imposé par {} (développement)", config::VARIABLE_REPERTOIRE);
                        ServicePoste::demarrer(&dir, OptionsDemarrage::application())
                    }
                    Err(e) => ServicePoste::refuse(dir, e),
                },
                None => match app.path().app_data_dir() {
                    Ok(dir) => ServicePoste::demarrer(&dir, OptionsDemarrage::application()),
                    Err(e) => ServicePoste::refuse(
                        std::path::PathBuf::new(),
                        erreurs::ErreurDemarrage::Repertoire(e.to_string()),
                    ),
                },
            };
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![contrat::tilo, contrat::poste])
        .build(tauri::generate_context!())?;
    application.run(|app, evenement| {
        if let tauri::RunEvent::Exit = evenement
            && let Some(service) = app.try_state::<ServicePoste>()
        {
            service.arreter();
        }
    });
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
            capacite.matches("\"allow-").count(),
            crate::contrat::COMMANDES.len()
        );
    }
}
