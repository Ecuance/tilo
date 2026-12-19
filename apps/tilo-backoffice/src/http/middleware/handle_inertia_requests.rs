//! Données partagées par toutes les pages Inertia : compte connecté (sans empreinte de mot de
//! passe), droits d'affichage.

use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

use crate::models::Compte;

/// Middleware Inertia du back-office.
pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let compte: Option<Compte> = request.user().await?;
        let peut_gerer = compte.as_ref().is_some_and(Compte::peut_gerer_catalogue);
        Ok(props! {
            auth => json!({ "compte": compte, "peut_gerer_catalogue": peut_gerer }),
        })
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Erreur")
    }
}
