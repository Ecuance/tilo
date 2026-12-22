// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Configuration de l'application : migrations, garde de session, routes, services.

use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::config::tilo::TiloConfig;
use crate::http::middleware::HandleInertiaRequests;
use crate::routes;
use crate::services::comptes::ComptesActifs;
use crate::services::exports::Exports;
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Mandataires déclarés ; « tout le monde » (`*`, réseau de longueur nulle) est refusé : chacun
/// pourrait alors annoncer l'adresse de son choix et échapper aux limites d'essais.
fn mandataires_confiance(texte: Option<&str>) -> Result<Vec<&str>, String> {
    let liste: Vec<&str> = texte
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .collect();
    match liste
        .iter()
        .find(|m| m.contains('*') || m.split_once('/').is_some_and(|(_, l)| l.trim() == "0"))
    {
        Some(m) => Err(format!(
            "TILO_MANDATAIRES_CONFIANCE : « {m} » refusé, aucun mandataire de confiance"
        )),
        None => Ok(liste),
    }
}

/// Configure l'application (partagé par le binaire et les tests).
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<ComptesActifs>();
        })
        .with_services(|app| {
            app.instance(ComptesActifs);
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Registre::depuis_config(&config).await
            });
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Ok(SecondFacteur::depuis_config(
                    &config,
                    app.config().app.env.is_production(),
                ))
            });
            app.singleton(async |app| {
                let config = app.config().section::<TiloConfig>().clone();
                Ok(Exports::depuis_config(&config))
            });
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).health("/up");
        })
        .with_middleware(|middleware, config| {
            let mandataires = config
                .section::<TiloConfig>()
                .mandataires_confiance
                .as_deref();
            match mandataires_confiance(mandataires) {
                Ok(liste) => {
                    if let Err(e) = middleware.try_trust_proxies(liste) {
                        tracing::error!(erreur = %e,
                            "TILO_MANDATAIRES_CONFIANCE illisible : aucun mandataire de confiance");
                    }
                }
                Err(e) => tracing::error!("{e}"),
            }
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

/// Crée l'application.
pub fn create() -> Application {
    configure().create()
}

#[cfg(test)]
mod tests {
    use super::mandataires_confiance;

    #[test]
    fn mandataires_declares_un_a_un() {
        assert_eq!(mandataires_confiance(None), Ok(vec![]));
        assert_eq!(mandataires_confiance(Some(" ")), Ok(vec![]));
        assert_eq!(
            mandataires_confiance(Some("10.0.0.1, 10.1.0.0/16")),
            Ok(vec!["10.0.0.1", "10.1.0.0/16"])
        );
        for tous in ["*", "10.0.0.1,*", "0.0.0.0/0", "::/0"] {
            assert!(mandataires_confiance(Some(tous)).is_err(), "{tous}");
        }
    }
}
