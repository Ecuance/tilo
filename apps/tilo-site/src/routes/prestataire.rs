// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Notifications du prestataire de paiement : seule route sans CSRF, ni session, ni cookie.

use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::api::TAILLE_MAX_NOTIFICATION;
use crate::http::handlers::paiement;
use crate::http::middleware::Debit;

/// Déclare les routes.
pub fn routes(route: &mut Router) {
    route
        .post("/paiements/notification", paiement::notifier)
        .middleware(Debit::NOTIFICATIONS)
        .middleware(LimitBody::bytes(TAILLE_MAX_NOTIFICATION));
}
