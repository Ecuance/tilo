// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Configuration de l'application : migrations, garde de session, routes, services.

use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::tilo::TiloConfig;
use crate::http::middleware::HandleInertiaRequests;
use crate::models::Compte;
use crate::routes;
use crate::services::exports::Exports;
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Configure l'application (partagé par le binaire et les tests).
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<Compte>>();
        })
        .with_services(|app| {
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Registre::depuis_config(&config).await
            });
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Ok(SecondFacteur::depuis_config(&config))
            });
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Ok(Exports::depuis_config(&config))
            });
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

/// Crée l'application.
pub fn create() -> Application {
    configure().create()
}
