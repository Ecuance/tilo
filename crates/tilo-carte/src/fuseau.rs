// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Heure locale de l'établissement (journée commerciale et bascules datées, D-BOR-05, F-ACC-06) :
//! heure de Paris avec passage à l'heure d'été, ou décalage fixe imposé par configuration. Les
//! territoires servis (métropole, Corse) partagent cette heure.

use tilo_fiscal::temps::Horodatage;

/// Heure locale d'un établissement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fuseau {
    /// `Europe/Paris` : UTC+1, UTC+2 du dernier dimanche de mars, 01:00 UTC, au dernier
    /// dimanche d'octobre, 01:00 UTC (directive 2000/84/CE).
    #[default]
    Paris,
    /// Décalage constant, en minutes.
    Fixe(i16),
}

/// Dernier dimanche de mars ou d'octobre, 01:00 UTC, en ms Unix ; `jour_an` : rang du 31 du mois
/// dans une année commune (89 pour mars, 303 pour octobre), à partir de zéro.
fn dernier_dimanche(annee: i64, jour_an: i64) -> i64 {
    let bissextile = (annee % 4 == 0 && annee % 100 != 0) || annee % 400 == 0;
    let premier_janvier =
        365 * (annee - 1970) + (annee - 1969) / 4 - (annee - 1901) / 100 + (annee - 1601) / 400;
    let dernier_jour = premier_janvier + jour_an + i64::from(bissextile);
    // Le 1970-01-01 était un jeudi : (jours + 4) mod 7 vaut 0 le dimanche.
    let dimanche = dernier_jour - (dernier_jour + 4).rem_euclid(7);
    dimanche * 86_400_000 + 3_600_000
}

impl Fuseau {
    /// Décalage local en minutes à l'instant `ms_unix`.
    #[must_use]
    pub fn decalage_min(self, ms_unix: i64) -> i16 {
        match self {
            Fuseau::Fixe(minutes) => minutes,
            Fuseau::Paris => {
                let annee = Horodatage::depuis_ms_unix(ms_unix)
                    .ok()
                    .and_then(|h| h.en_rfc3339().get(..4).and_then(|a| a.parse::<i64>().ok()));
                let ete = annee.is_some_and(|a| {
                    (dernier_dimanche(a, 89)..dernier_dimanche(a, 303)).contains(&ms_unix)
                });
                if ete { 120 } else { 60 }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ms(texte: &str) -> i64 {
        Horodatage::depuis_rfc3339(texte).unwrap().ms_unix()
    }

    /// Bascules de 2027 et 2028 (année bissextile), à la milliseconde.
    #[test]
    fn heure_ete_de_paris() {
        for (avant, apres) in [
            ("2027-03-28T00:59:59.999Z", "2027-03-28T01:00:00.000Z"),
            ("2028-03-26T00:59:59.999Z", "2028-03-26T01:00:00.000Z"),
        ] {
            assert_eq!(Fuseau::Paris.decalage_min(ms(avant)), 60, "{avant}");
            assert_eq!(Fuseau::Paris.decalage_min(ms(apres)), 120, "{apres}");
        }
        for (avant, apres) in [
            ("2027-10-31T00:59:59.999Z", "2027-10-31T01:00:00.000Z"),
            ("2028-10-29T00:59:59.999Z", "2028-10-29T01:00:00.000Z"),
        ] {
            assert_eq!(Fuseau::Paris.decalage_min(ms(avant)), 120, "{avant}");
            assert_eq!(Fuseau::Paris.decalage_min(ms(apres)), 60, "{apres}");
        }
        assert_eq!(
            Fuseau::Fixe(60).decalage_min(ms("2027-07-01T10:00:00.000Z")),
            60
        );
    }
}
