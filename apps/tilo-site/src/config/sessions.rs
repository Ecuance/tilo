// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sessions : fichiers chiffrés. Un cookie (4 Kio) ne tiendrait pas un panier de 60 lignes, et le
//! site n'a pas de base.

use std::time::Duration;

use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};
use laravel::lottery::Lottery;

/// Durée d'une session sans visite : les sept jours de créneaux proposés, plus un. Une commande
/// payée le lundi pour le dimanche garde ainsi son suivi et son ticket (F-WEB-04).
const DUREE: Duration = Duration::from_secs(8 * 24 * 3600);

#[config::section]
fn session(env: &Env) -> Session {
    let mut s = Session::from_env(env);
    if env.get::<String>("SESSION_DRIVER").is_none() {
        s.driver = Driver::File;
    }
    if let Some(dossier) = env.get::<String>("TILO_SITE_SESSIONS") {
        s.files = dossier.into();
    }
    if env.get::<String>("SESSION_LIFETIME").is_none() {
        s.lifetime = DUREE.into();
    }
    // Le ménage relit tout le dossier : plus rare que par défaut (2 %), les sessions durent plus.
    s.lottery = Lottery::odds(1, 500);
    // Secrets de suivi : jamais en clair sur le disque.
    s.encrypt = true;
    s
}
