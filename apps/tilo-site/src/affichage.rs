// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Textes affichés : montants, quantités, dates. Le navigateur ne reçoit que ces textes.

use laravel::time::{Timestamp, civil::Date};

/// Fuseau des établissements servis (métropole et Corse).
const FUSEAU: &str = "Europe/Paris";
const JOURS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const MOIS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// Montant en centimes : `1 234,50 €` (espaces insécables).
#[must_use]
pub fn montant(centimes: i64) -> String {
    let absolu = centimes.unsigned_abs();
    let entier = (absolu / 100).to_string();
    let mut groupes = String::new();
    for (i, c) in entier.chars().enumerate() {
        if i > 0 && (entier.len() - i).is_multiple_of(3) {
            groupes.push('\u{202f}');
        }
        groupes.push(c);
    }
    let signe = if centimes < 0 { "-" } else { "" };
    format!("{signe}{groupes},{:02}\u{a0}€", absolu % 100)
}

/// Quantité en millièmes : `2`, `0,5`.
#[must_use]
pub fn quantite(milli: i64) -> String {
    let (entier, reste) = (milli / 1000, (milli % 1000).unsigned_abs());
    if reste == 0 {
        return entier.to_string();
    }
    let decimales = format!("{reste:03}");
    format!("{entier},{}", decimales.trim_end_matches('0'))
}

/// Jour : `lundi 4 janvier`.
#[must_use]
pub fn jour(d: Date) -> String {
    let nom = usize::try_from(d.weekday().to_monday_zero_offset())
        .ok()
        .and_then(|i| JOURS.get(i));
    let mois = usize::try_from(d.month() - 1)
        .ok()
        .and_then(|i| MOIS.get(i));
    let numero = match d.day() {
        1 => "1er".to_owned(),
        n => n.to_string(),
    };
    format!(
        "{} {numero} {}",
        nom.copied().unwrap_or_default(),
        mois.copied().unwrap_or_default()
    )
}

/// Date locale d'un instant.
#[must_use]
pub fn date_locale(instant: Timestamp) -> Option<Date> {
    Some(instant.in_tz(FUSEAU).ok()?.date())
}

/// Heure locale d'un instant RFC 3339 : `12:30`.
fn heure(instant: &str) -> Option<(Date, String)> {
    let z = instant.parse::<Timestamp>().ok()?.in_tz(FUSEAU).ok()?;
    Some((z.date(), format!("{:02}:{:02}", z.hour(), z.minute())))
}

/// Heures d'un créneau : `12:30 – 12:45`. Un instant illisible est rendu tel quel.
#[must_use]
pub fn heures(debut: &str, fin: &str) -> String {
    match (heure(debut), heure(fin)) {
        (Some((_, d)), Some((_, f))) => format!("{d} – {f}"),
        _ => format!("{debut} – {fin}"),
    }
}

/// Créneau complet : `lundi 4 janvier, 12:30 – 12:45`.
#[must_use]
pub fn creneau(debut: &str, fin: &str) -> String {
    match heure(debut) {
        Some((d, _)) => format!("{}, {}", jour(d), heures(debut, fin)),
        None => heures(debut, fin),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn montants_et_quantites() {
        assert_eq!(montant(180), "1,80\u{a0}€");
        assert_eq!(montant(5), "0,05\u{a0}€");
        assert_eq!(montant(123_456_700), "1\u{202f}234\u{202f}567,00\u{a0}€");
        assert_eq!(quantite(2000), "2");
        assert_eq!(quantite(1500), "1,5");
        assert_eq!(quantite(50), "0,05");
    }

    #[test]
    fn heures_de_paris_hiver_et_ete() {
        assert_eq!(
            creneau("2027-01-04T11:30:00.000Z", "2027-01-04T11:45:00.000Z"),
            "lundi 4 janvier, 12:30 – 12:45"
        );
        assert_eq!(
            creneau("2027-07-31T22:30:00.000Z", "2027-07-31T23:00:00.000Z"),
            "dimanche 1er août, 00:30 – 01:00"
        );
        assert_eq!(heures("x", "y"), "x – y");
    }
}
