// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! En-têtes de sécurité de toutes les réponses.

use laravel::http::{Next, Request, Response, middleware};

/// Scripts et styles : seulement les fichiers construits du site. Aucun tiers, aucun cadre.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
                   font-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; \
                   frame-ancestors 'none'";

/// Pose les en-têtes. Seuls les fichiers construits (nom haché) se gardent en cache : toutes les
/// pages dépendent de la session.
#[middleware]
pub async fn entetes_securite(request: Request, next: Next) -> Response {
    let fichier = request.path().starts_with("/build/");
    let https = laravel::config().app.url.starts_with("https://");
    let mut r = next.run(request).await.with_headers([
        ("content-security-policy", CSP),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("cross-origin-opener-policy", "same-origin"),
        (
            "permissions-policy",
            "camera=(), geolocation=(), microphone=(), payment=()",
        ),
    ]);
    if !fichier {
        r = r.with_header("cache-control", "no-store");
    }
    if https {
        r = r.with_header("strict-transport-security", "max-age=31536000");
    }
    r
}
