// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Données partagées par toutes les pages Inertia : compte connecté (sans empreinte de mot de
//! passe), droits d'affichage, second facteur vérifié dans la session (D-REF-06).

use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Compte, Droit};
use crate::services::second_facteur::{self, Politique, SecondFacteur};

/// Middleware Inertia du back-office.
pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let compte: Option<Compte> = request.user().await?;
        let peut_gerer = compte.as_ref().is_some_and(Compte::peut_gerer_catalogue);
        let droits = compte
            .as_ref()
            .map(Compte::codes_droits)
            .unwrap_or_default();
        let second_facteur = match (&compte, request.session()) {
            (Some(c), Ok(session)) => second_facteur::est_verifie(session, c),
            _ => false,
        };
        // Dit avant la saisie, et non après, qu'une écriture serait refusée (D-REF-06).
        let ecrit = |c: &Compte| {
            [
                Droit::CatalogueGerer,
                Droit::PrixGerer,
                Droit::ExportControle,
                Droit::Correction,
                Droit::Responsable,
            ]
            .into_iter()
            .any(|d| c.a_droit(d))
        };
        let verification = match &compte {
            Some(c) if !second_facteur && ecrit(c) => {
                let service = laravel::resolve::<SecondFacteur>().await?;
                if service.politique == Politique::Aucun {
                    None
                } else if second_facteur::cles(c).await?.is_empty() {
                    Some("ENROLER")
                } else {
                    Some("VERIFIER")
                }
            }
            _ => None,
        };
        Ok(props! {
            auth => json!({
                "compte": compte,
                "peut_gerer_catalogue": peut_gerer,
                "droits": droits,
                "second_facteur": second_facteur,
                "verification": verification,
            }),
        })
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Erreur")
    }
}
