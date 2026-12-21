// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! URL et QR code d'une borne. Le jeton est placé dans le **fragment** (`#jeton=…`) : le
//! navigateur ne l'envoie jamais au serveur web (absent des journaux d'accès et des en-têtes
//! `Referer`) ; la PWA le lit puis le transmet en `Authorization: Bearer`.

use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};

/// URL à inscrire dans le QR code (ou à ouvrir sur la tablette) : `<base>/#jeton=<jeton>`.
#[must_use]
pub fn url_borne(base: &str, jeton: &str) -> String {
    format!("{}/#jeton={jeton}", base.trim_end_matches('/'))
}

/// QR code SVG (correction d'erreur M) de `texte`, imprimable tel quel.
pub fn qr_svg(texte: &str) -> Result<String, String> {
    let code = QrCode::with_error_correction_level(texte.as_bytes(), EcLevel::M)
        .map_err(|e| e.to_string())?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(256, 256)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn url_et_qr() {
        let u = url_borne("https://borne.exemple.fr/", "tilo_borne_ab_cd");
        assert_eq!(u, "https://borne.exemple.fr/#jeton=tilo_borne_ab_cd");
        let svg = qr_svg(&u).unwrap();
        assert!(svg.contains("<svg"));
    }
}
