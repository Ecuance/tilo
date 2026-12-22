// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Configuration de l'application : client du serveur, routes, en-têtes.

use std::sync::Arc;

use laravel::config::app::Environment;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::cookie::EncryptCookies;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::{Application, inertia};

use crate::api::{ApiCache, ApiHttp, ApiVente};
use crate::config::site::SiteConfig;
use crate::http::middleware::{Debit, HandleInertiaRequests, SessionUnique, entetes_securite};
use crate::origine::Origines;
use crate::routes;

/// Découverte des sections de configuration : Laravel ne cherche de lui-même que dans une
/// bibliothèque nommée `app` (README, « Nom de la bibliothèque »).
#[derive(Debug)]
struct Locale;

impl ServiceProvider for Locale {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}

/// Les cookies ne sont réservés à HTTPS que si l'adresse publique l'est : un oubli ne se verrait pas.
fn adresse_publique_sure(url: &str) -> bool {
    url.starts_with("https://")
}

/// Configure l'application (partagé par le binaire et les tests).
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|p| {
            p.add(Locale);
        })
        .with_services(|app| {
            app.singleton_as(async |app| {
                let config = app.config().section::<SiteConfig>().clone();
                let api = ApiHttp::depuis_config(&config).map_err(std::io::Error::other)?;
                Ok(Arc::new(ApiCache::nouveau(api)) as Arc<dyn ApiVente>)
            });
            app.singleton(async |_| Ok(Origines::nouvelles().map_err(std::io::Error::other)?));
        })
        .booted(async |app| {
            let config = app.config();
            if config.app.env == Environment::Testing {
                return Ok(());
            }
            let site = config.section::<SiteConfig>();
            if site.paiement_simule && config.app.env.is_production() {
                return Err(std::io::Error::other(
                    "TILO_SITE_PAIEMENT_SIMULE est refusé quand APP_ENV=production",
                )
                .into());
            }
            // Certificat, clé ou URL fautifs : le site refuse de démarrer.
            app.resolve::<dyn ApiVente>().await?;
            if config.app.env.is_production() && !adresse_publique_sure(&config.app.url) {
                return Err(std::io::Error::other(
                    "APP_URL : https:// attendu quand APP_ENV=production (cookies et liens de suivi)",
                )
                .into());
            }
            site.verifier_exposition(config.app.env.is_production())
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .with_routing(|routing, config| {
            routing
                .web(routes::web::routes)
                .routes(routes::prestataire::routes)
                .health("/up");
            if config.section::<SiteConfig>().simulation(&config.app) {
                routing.web(routes::web::simulation);
            }
        })
        .with_errors(|errors, _| {
            // Coordonnées et secret : jamais recopiés dans la session.
            errors.dont_flash(["nom", "telephone", "secret"]);
        })
        .with_middleware(|middleware, config| {
            match config.section::<SiteConfig>().mandataires() {
                Ok(liste) => {
                    if let Err(e) = middleware.try_trust_proxies(liste.unwrap_or_default()) {
                        tracing::error!(erreur = %e,
                            "TILO_MANDATAIRES_CONFIANCE illisible : aucun mandataire de confiance");
                    }
                }
                Err(e) => tracing::error!("{e}"),
            }
            middleware.append(entetes_securite);
            middleware.web(|web| {
                // La session se lit et s'écrit en entier : son verrou se prend une fois le cookie
                // déchiffré, avant qu'elle ne soit lue.
                web.remove::<EncryptCookies>();
                web.prepend((EncryptCookies::default(), SessionUnique::default()));
                web.append(inertia::middleware(HandleInertiaRequests));
                // Après Inertia : un refus s'affiche dans la page d'erreur du site.
                web.append(Debit::PAGES);
            });
        })
}

/// Crée l'application.
pub fn create() -> Application {
    configure().create()
}

#[cfg(test)]
mod tests {
    use super::adresse_publique_sure;

    #[test]
    fn adresse_publique_en_https_seulement() {
        assert!(adresse_publique_sure("https://commande.example"));
        assert!(!adresse_publique_sure("http://localhost"));
        assert!(!adresse_publique_sure(""));
    }
}
