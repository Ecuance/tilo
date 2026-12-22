// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sessions : fichiers chiffrés. Un cookie (4 Kio) ne tiendrait pas un panier de 60 lignes, et le
//! site n'a pas de base.

use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};

#[config::section]
fn session(env: &Env) -> Session {
    let mut s = Session::from_env(env);
    if env.get::<String>("SESSION_DRIVER").is_none() {
        s.driver = Driver::File;
    }
    if let Some(dossier) = env.get::<String>("TILO_SITE_SESSIONS") {
        s.files = dossier.into();
    }
    // Secrets de suivi : jamais en clair sur le disque.
    s.encrypt = true;
    s
}
