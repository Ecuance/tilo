// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Application de test : sessions en mémoire, aucun serveur configuré. Mettre un
//! [`ApiFactice`](crate::api::ApiFactice) ou un client réel par `app.swap_as`.

use laravel::foundation::ApplicationBuilder;

/// Configuration de test.
pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            (
                "APP_KEY",
                "base64:dGlsby1zaXRlLWNsZS1kZS10ZXN0LTMyLW9jdGV0cyE=",
            ),
            ("APP_NAME", "Épicerie du Port"),
            ("APP_URL", "https://commande.exemple.fr"),
            ("SESSION_DRIVER", "memory"),
            ("INERTIA_SSR", "false"),
            ("TILO_SITE_PAIEMENT_SIMULE", "true"),
        ])
}
