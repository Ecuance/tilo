// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Fichiers des fronts construits (`ui/dist`, `ui-cuisine/dist`), servis sans dépendance supplémentaire : chemins
//! normalisés (aucun segment `..`, caché ou absolu), types MIME fixés, repli sur `index.html`
//! pour les routes de l'application.

use std::path::{Path, PathBuf};

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Répertoire de la PWA.
#[derive(Clone, Debug)]
pub struct Statique {
    racine: PathBuf,
}

fn type_mime(chemin: &Path) -> &'static str {
    match chemin.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Segments sûrs d'un chemin d'URL (`None` si un segment est vide, caché ou remontant).
fn segments(chemin: &str) -> Option<Vec<&str>> {
    let mut sortie = Vec::new();
    for s in chemin.split('/').filter(|s| !s.is_empty()) {
        let sur = !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if !sur {
            return None;
        }
        sortie.push(s);
    }
    Some(sortie)
}

impl Statique {
    /// PWA construite dans `racine` (doit contenir `index.html`).
    pub fn nouveau(racine: impl Into<PathBuf>) -> Result<Self, String> {
        let racine = racine.into();
        if !racine.join("index.html").is_file() {
            return Err(format!(
                "{} ne contient pas index.html (lancer « bun run build » dans le front)",
                racine.display()
            ));
        }
        Ok(Statique { racine })
    }

    /// Sert un fichier, ou `index.html` pour une route de l'application.
    pub async fn servir(&self, chemin: &str) -> Response {
        let Some(parties) = segments(chemin) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let mut fichier = self.racine.clone();
        for p in &parties {
            fichier.push(p);
        }
        let fichier = if parties.is_empty() || !fichier.is_file() {
            if parties.last().is_some_and(|p| p.contains('.')) {
                return StatusCode::NOT_FOUND.into_response();
            }
            self.racine.join("index.html")
        } else {
            fichier
        };
        match tokio::fs::read(&fichier).await {
            Ok(octets) => {
                let mut r = octets.into_response();
                let h = r.headers_mut();
                h.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(type_mime(&fichier)),
                );
                let immuable = parties.first() == Some(&"assets");
                h.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(if immuable {
                        "public, max-age=31536000, immutable"
                    } else {
                        "no-cache"
                    }),
                );
                r
            }
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_surs_seulement() {
        assert_eq!(
            segments("/assets/index.js"),
            Some(vec!["assets", "index.js"])
        );
        assert_eq!(segments("/"), Some(vec![]));
        assert_eq!(segments("/../secret"), None);
        assert_eq!(segments("/.env"), None);
        assert_eq!(segments("/a%2e%2e/b"), None);
        assert_eq!(
            type_mime(Path::new("x.webmanifest")),
            "application/manifest+json"
        );
    }
}
