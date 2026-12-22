// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Pages du site (session, CSRF, Inertia).

use laravel::prelude::*;

use crate::http::handlers::{carte, commande, paiement, panier, retrait, suivi, textes};
use crate::http::middleware::Debit;

/// Déclare les routes.
pub fn routes(route: &mut Router) {
    route.get("/", carte::show);
    route.get("/panier", panier::show);
    route.post("/panier", panier::store);
    route
        .get("/retrait", retrait::show)
        .middleware(Debit::CRENEAUX);
    route
        .post("/retrait", retrait::store)
        .middleware(Debit::CRENEAUX);
    route.get("/coordonnees", commande::create);
    route.post("/commandes", commande::store);
    route.get("/commandes/{id}", suivi::show);
    route
        .post("/commandes/{id}/acces", suivi::ouvrir)
        .middleware(Debit::ACCES);
    route.post("/commandes/{id}/paiement", paiement::ouvrir);
    route.get("/commandes/{id}/ticket", suivi::ticket_rouvert);
    route.post("/commandes/{id}/ticket", suivi::ticket);
    route.get("/mentions-legales", textes::mentions);
    route.get("/conditions-de-vente", textes::conditions);
    route.get("/allergenes", textes::allergenes);
    route.fallback(async || laravel::abort(404));
}

/// Page de paiement simulée : déclarée hors production seulement.
pub fn simulation(route: &mut Router) {
    route.get("/paiement-simule/{transaction}", paiement::simuler_page);
    route.post("/paiement-simule/{transaction}", paiement::simuler);
}
