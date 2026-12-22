// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Données partagées par toutes les pages.

use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::config::site::SiteConfig;
use crate::session;

/// Middleware Inertia du site.
pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let config = laravel::config();
        // Commandes déjà passées dans ce navigateur : le client les retrouve sans son lien.
        let commandes: Vec<String> = request
            .session()
            .map(|s| {
                session::commandes(s)
                    .into_iter()
                    .rev()
                    .map(|c| c.id)
                    .collect()
            })
            .unwrap_or_default();
        Ok(props! {
            nom => config.app.name.clone(),
            simulation => config.section::<SiteConfig>().simulation(&config.app),
            commandes => commandes,
        })
    }

    // Les pages de suivi et de ticket restent dans l'historique du navigateur : chiffrées.
    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Erreur")
    }
}
