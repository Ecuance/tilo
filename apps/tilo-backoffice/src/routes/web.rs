//! Routes web (sessions, cookies chiffrés, CSRF, Inertia). Le registre fiscal n'est exposé
//! qu'en `GET` ; les seules routes d'écriture fiscale passent par les services communs (import
//! et publication du catalogue).

use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{
    catalogue, clotures, connexion, imports_catalogue, journal, publications_catalogue, tableau,
    tickets,
};

/// Déclare les routes.
pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/connexion", connexion::create);
        route.post("/connexion", connexion::store);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/deconnexion", connexion::destroy);
        route.get("/", tableau::show);
        route.get("/catalogue", catalogue::index);
        route.get("/catalogue/import", imports_catalogue::create);
        route.post("/catalogue/import", imports_catalogue::store);
        route.post("/catalogue/publications", publications_catalogue::store);
        route.get("/tickets", tickets::index);
        route.get("/tickets/{source}/{seq}", tickets::show);
        route.get("/clotures", clotures::index);
        route.get("/clotures/{source}/{seq}", clotures::show);
        route.get("/journal", journal::index);
        route.get("/journal/{source}/{seq}", journal::show);
    });

    route.fallback(async || laravel::abort(404));
}
