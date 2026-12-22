// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Montants en centimes (`i64`, jamais de flottant, CLAUDE.md règle 9) : sommes bornées et mise
//! en forme décimale pour le XML et le PDF.

use tilo_fiscal::ticket::Montants;

/// Somme bornée de montants.
pub(crate) fn plus(a: &Montants, b: &Montants) -> Option<Montants> {
    Some(Montants {
        ht: a.ht.checked_add(b.ht)?,
        tva: a.tva.checked_add(b.tva)?,
        ttc: a.ttc.checked_add(b.ttc)?,
    })
}

/// Opposé (avoir).
pub(crate) fn oppose(m: &Montants) -> Option<Montants> {
    Some(Montants {
        ht: m.ht.checked_neg()?,
        tva: m.tva.checked_neg()?,
        ttc: m.ttc.checked_neg()?,
    })
}

/// Valeur entière à `decimales` décimales en texte (`-1234`, 2 → `-12.34`).
#[must_use]
pub fn decimal(valeur: i128, decimales: u32) -> String {
    let signe = if valeur < 0 { "-" } else { "" };
    let abs = valeur.unsigned_abs();
    if decimales == 0 {
        return format!("{signe}{abs}");
    }
    let unite = 10u128.pow(decimales);
    let largeur = usize::try_from(decimales).unwrap_or(2);
    format!("{signe}{}.{:0largeur$}", abs / unite, abs % unite)
}

/// Centimes en euros à deux décimales (`1234` → `12.34`).
#[must_use]
pub fn euros(centimes: i64) -> String {
    decimal(i128::from(centimes), 2)
}

/// Centimes en euros au format français (`1234` → `12,34`).
#[must_use]
pub fn euros_fr(centimes: i64) -> String {
    euros(centimes).replace('.', ",")
}

/// Taux en points de base en pourcentage (`2000` → `20.00`).
#[must_use]
pub fn taux(bp: u32) -> String {
    decimal(i128::from(bp), 2)
}

/// Quantité en millièmes (`2500` → `2.500`).
#[must_use]
pub fn quantite(milli: i64) -> String {
    decimal(i128::from(milli), 3)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn mise_en_forme() {
        assert_eq!(euros(0), "0.00");
        assert_eq!(euros(5), "0.05");
        assert_eq!(euros(-1234), "-12.34");
        assert_eq!(euros_fr(100_000), "1000,00");
        assert_eq!(taux(550), "5.50");
        assert_eq!(quantite(-1500), "-1.500");
        assert_eq!(decimal(12_345, 4), "1.2345");
    }
}
