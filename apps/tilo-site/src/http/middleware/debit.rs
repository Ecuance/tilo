// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Limites de débit par adresse (F-WEB-01) : une boucle anonyme ne doit pas occuper le serveur, que
//! le site partage avec la synchronisation des postes.
//!
//! Les plafonds restent larges : les clients d'un même réseau (entreprise, opérateur mobile)
//! partagent une adresse. En IPv6, le compte porte sur le préfixe /56.

use laravel::http::middleware::Throttle;
use laravel::http::{Middleware, Next, Request, Response};

use crate::origine::reseau;

/// Limite d'un groupe de routes.
#[derive(Clone, Copy, Debug)]
pub struct Debit {
    seau: &'static str,
    par_minute: u32,
}

impl Debit {
    /// Toutes les pages : navigation, et suivi relu toutes les 15 secondes.
    pub const PAGES: Self = Self::nouveau("pages", 600);
    /// Choix du créneau : le calcul le plus lourd du serveur.
    pub const CRENEAUX: Self = Self::nouveau("creneaux", 120);
    /// Essais de secrets de suivi.
    pub const ACCES: Self = Self::nouveau("acces", 30);
    /// Notifications du prestataire, qui renotifie après un refus.
    pub const NOTIFICATIONS: Self = Self::nouveau("notifications", 240);
    /// Visiteurs sans session : chacun crée un fichier gardé plusieurs jours.
    pub(super) const NOUVEAUX: Self = Self::nouveau("nouveaux", 120);

    const fn nouveau(seau: &'static str, par_minute: u32) -> Self {
        Debit { seau, par_minute }
    }
}

impl Middleware for Debit {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let client = hex::encode(reseau(request.ip()));
        Throttle::per_minute(self.par_minute)
            .bucket(self.seau)
            .by(client)
            .handle(request, next)
            .await
    }
}
