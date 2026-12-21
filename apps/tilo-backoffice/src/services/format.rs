// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Formatage français des montants (centimes), taux (points de base) et quantités (millièmes),
//! en arithmétique entière : React reçoit des chaînes prêtes à afficher (ADR 0004 § 1).

/// Espace fine insécable (séparateur de milliers et avant le symbole, usage français).
const ESPACE: char = '\u{202F}';

/// `123456` → `1 234,56 €` ; `-5` → `-0,05 €`.
#[must_use]
pub fn montant(centimes: i64) -> String {
    let signe = if centimes < 0 { "-" } else { "" };
    let absolu = centimes.unsigned_abs();
    format!(
        "{signe}{},{:02}{ESPACE}€",
        milliers(absolu / 100),
        absolu % 100
    )
}

/// `2000` → `20 %` ; `550` → `5,5 %` ; `210` → `2,1 %`.
#[must_use]
pub fn taux(points_de_base: u32) -> String {
    let entier = points_de_base / 100;
    let decimales = points_de_base % 100;
    if decimales == 0 {
        format!("{entier}{ESPACE}%")
    } else {
        let texte = format!("{decimales:02}");
        format!("{entier},{}{ESPACE}%", texte.trim_end_matches('0'))
    }
}

/// `1500` → `1,5` ; `2000` → `2` ; `-250` → `-0,25`.
#[must_use]
pub fn quantite(milliemes: i64) -> String {
    let signe = if milliemes < 0 { "-" } else { "" };
    let absolu = milliemes.unsigned_abs();
    let decimales = absolu % 1000;
    if decimales == 0 {
        format!("{signe}{}", absolu / 1000)
    } else {
        let texte = format!("{decimales:03}");
        format!("{signe}{},{}", absolu / 1000, texte.trim_end_matches('0'))
    }
}

fn milliers(n: u64) -> String {
    let chiffres = n.to_string();
    let mut sortie = String::with_capacity(chiffres.len() + chiffres.len() / 3);
    for (i, c) in chiffres.chars().enumerate() {
        if i > 0 && (chiffres.len() - i).is_multiple_of(3) {
            sortie.push(ESPACE);
        }
        sortie.push(c);
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn montants_taux_quantites() {
        assert_eq!(montant(123_456), "1\u{202F}234,56\u{202F}€");
        assert_eq!(montant(-5), "-0,05\u{202F}€");
        assert_eq!(montant(0), "0,00\u{202F}€");
        assert_eq!(montant(100_000_000), "1\u{202F}000\u{202F}000,00\u{202F}€");
        assert_eq!(taux(2000), "20\u{202F}%");
        assert_eq!(taux(550), "5,5\u{202F}%");
        assert_eq!(taux(210), "2,1\u{202F}%");
        assert_eq!(taux(1), "0,01\u{202F}%");
        assert_eq!(quantite(1500), "1,5");
        assert_eq!(quantite(2000), "2");
        assert_eq!(quantite(-250), "-0,25");
    }
}
