// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Routes web (sessions, cookies chiffrés, CSRF, Inertia). Le registre fiscal n'est exposé
//! qu'en `GET` (accès selon les droits du référentiel, REF § 9.1) ; les seules routes d'écriture
//! fiscale passent par les services communs (import, édition et publication du catalogue, export
//! de contrôle attesté par un enregistrement `EXPORT`), après le second facteur (D-REF-06).

use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{
    archives, catalogue, clotures, connexion, cuisine, edition_catalogue, exports, factures,
    imports_catalogue, journal, publications_catalogue, securite, site_web, synchronisation,
    tableau, tickets,
};

/// Déclare les routes.
pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/connexion", connexion::create);
        route.post("/connexion", connexion::store);
        route.get("/connexion/second-facteur", securite::create);
        route.post("/connexion/second-facteur", securite::store);
        route.post("/connexion/secours", securite::secours);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/deconnexion", connexion::destroy);
        route.get("/", tableau::show);
        route.get("/catalogue", catalogue::index);
        route.get("/catalogue/import", imports_catalogue::create);
        route.post("/catalogue/import", imports_catalogue::store);
        route.post("/catalogue/publications", publications_catalogue::store);
        route.get("/catalogue/apercu", edition_catalogue::apercu);
        route.get("/catalogue/articles/nouveau", edition_catalogue::nouveau);
        route.post("/catalogue/articles", edition_catalogue::creer);
        route.get("/catalogue/articles/{id}", edition_catalogue::afficher);
        route.post("/catalogue/articles/{id}", edition_catalogue::modifier);
        route.post(
            "/catalogue/articles/{id}/prix",
            edition_catalogue::changer_prix,
        );
        route.get("/catalogue/listes", edition_catalogue::listes);
        route.post("/catalogue/listes", edition_catalogue::creer_liste);
        route.get("/catalogue/promotions", edition_catalogue::promotions);
        route.post("/catalogue/promotions", edition_catalogue::creer_promotion);
        route.post(
            "/catalogue/promotions/{id}",
            edition_catalogue::corriger_promotion,
        );
        route.post(
            "/catalogue/promotions/{id}/arret",
            edition_catalogue::arreter_promotion,
        );
        route.get("/catalogue/propositions", edition_catalogue::propositions);
        route.post(
            "/catalogue/propositions/classes",
            edition_catalogue::proposer_classe,
        );
        route.post(
            "/catalogue/propositions/taux",
            edition_catalogue::proposer_taux,
        );
        route.post(
            "/catalogue/propositions/{proposition}/validation",
            edition_catalogue::valider,
        );
        route.post(
            "/catalogue/propositions/{proposition}/refus",
            edition_catalogue::refuser,
        );
        // Une seule décision par lot cohérent (D-MCP-02).
        route.post(
            "/catalogue/lots/acceptation",
            edition_catalogue::accepter_lot,
        );
        route.post("/catalogue/lots/refus", edition_catalogue::refuser_lot);
        // Cuisine (F-RES-07) : paramètres non fiscaux, JET PARAM_MODIFIE.
        route.get("/cuisine", cuisine::index);
        route.post("/cuisine/temps", cuisine::definir_temps);
        route.post("/cuisine/preparateurs", cuisine::creer_preparateur);
        route.post("/cuisine/preparateurs/{id}", cuisine::modifier_preparateur);
        route.post(
            "/cuisine/preparateurs/{id}/effacement",
            cuisine::effacer_preparateur,
        );
        // Site de vente (F-WEB-01 à 04) : une vente en ligne s'annule par une demande que le
        // serveur exécute ; aucun ticket n'est modifié (LEG-INALT-02).
        route.get("/site/commandes", site_web::commandes);
        route.get("/site/commandes/{id}", site_web::commande);
        route.post("/site/commandes/{id}/annulation", site_web::annuler);
        route.post("/site/commandes/{id}/liberation", site_web::liberer);
        route.post("/site/alertes/{id}/traitement", site_web::traiter_alerte);
        route.get("/site/reglages", site_web::reglages);
        route.post("/site/reglages", site_web::definir);
        route.post("/site/textes", site_web::definir_textes);
        route.get("/compte/securite", securite::edit);
        route.post("/compte/securite/cles", securite::enroler);
        route.post("/compte/securite/cles/{id}/retrait", securite::retirer);
        route.post("/compte/securite/codes", securite::regenerer_codes);
        route.get(
            "/compte/securite/verification",
            securite::options_verification,
        );
        route.post("/compte/securite/verification", securite::verifier);
        route.get("/tickets", tickets::index);
        route.get("/tickets/{source}/{seq}", tickets::show);
        // Factures : lecture seule (émission par le serveur MCP), XML CII et PDF.
        route.get("/factures", factures::index);
        route.get("/factures/{numero}", factures::show);
        route.get("/factures/{numero}/{format}", factures::telecharger);
        route.get("/clotures", clotures::index);
        route.get("/clotures/{source}/{seq}", clotures::show);
        route.get("/journal", journal::index);
        route.get("/journal/{source}/{seq}", journal::show);
        route.get("/synchronisation", synchronisation::index);
        route.get("/archives", archives::index);
        // Export de contrôle : relit le registre, puis y inscrit l'attestation EXPORT.
        route.get("/exports", exports::index);
        route.post("/exports", exports::store);
        route.get("/exports/{id}/{fichier}", exports::telecharger);
    });

    route.fallback(async || laravel::abort(404));
}
