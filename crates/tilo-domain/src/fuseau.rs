// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Heure locale d'un établissement : **règle unique** du passage à l'heure d'été, partagée par le
//! poste (journée commerciale, F-ACC-06), la borne, le site et le planning de cuisine (D-BOR-05,
//! F-RES-07). Sans base de fuseaux : les territoires servis suivent la règle de l'Union
//! européenne ou un décalage constant.

use crate::temps::DateMetier;

/// Durée d'un jour (ms).
const JOUR_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;
/// 9999-12-31T23:59:59.999Z : dernier instant représentable par les horodatages de Tilo.
const INSTANT_MAX_MS: i64 = 253_402_300_799_999;
/// Jour julien du 1970-01-01.
const JOUR_JULIEN_1970: i64 = 2_440_588;

fn date_du_jour(jours: i64) -> Option<time::Date> {
    let julien = i32::try_from(jours.checked_add(JOUR_JULIEN_1970)?).ok()?;
    time::Date::from_julian_day(julien).ok()
}

/// Dernier dimanche de `mois` (un mois de 31 jours), 01:00 UTC, en ms Unix.
fn dernier_dimanche_01h_utc(annee: i32, mois: time::Month) -> Option<i64> {
    let dernier = time::Date::from_calendar_date(annee, mois, 31).ok()?;
    let recul = i64::from(dernier.weekday().number_days_from_sunday());
    let jours = i64::from(dernier.to_julian_day()) - JOUR_JULIEN_1970 - recul;
    Some(jours * JOUR_MS + 3_600_000)
}

/// Vrai si l'heure d'été de l'Union européenne s'applique à l'instant `ms_unix` : du dernier
/// dimanche de mars, 01:00 UTC, au dernier dimanche d'octobre, 01:00 UTC exclu (directive
/// 2000/84/CE). Faux hors de 1970 à 9999.
#[must_use]
pub fn heure_ete_ue(ms_unix: i64) -> bool {
    if !(0..=INSTANT_MAX_MS).contains(&ms_unix) {
        return false;
    }
    let bornes = date_du_jour(ms_unix.div_euclid(JOUR_MS)).and_then(|d| {
        Some((
            dernier_dimanche_01h_utc(d.year(), time::Month::March)?,
            dernier_dimanche_01h_utc(d.year(), time::Month::October)?,
        ))
    });
    bornes.is_some_and(|(debut, fin)| (debut..fin).contains(&ms_unix))
}

/// Heure locale d'un établissement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fuseau {
    /// `Europe/Paris` : UTC+1, UTC+2 à l'heure d'été ([`heure_ete_ue`]).
    #[default]
    Paris,
    /// Décalage constant, en minutes.
    Fixe(i16),
}

impl Fuseau {
    /// Décalage local en minutes à l'instant `ms_unix`.
    #[must_use]
    pub fn decalage_min(self, ms_unix: i64) -> i16 {
        match self {
            Fuseau::Fixe(minutes) => minutes,
            Fuseau::Paris if heure_ete_ue(ms_unix) => 120,
            Fuseau::Paris => 60,
        }
    }

    /// Jour civil local de l'instant ; `None` hors calendrier.
    #[must_use]
    pub fn jour_local(self, ms_unix: i64) -> Option<JourLocal> {
        let local = ms_unix.checked_add(i64::from(self.decalage_min(ms_unix)) * MINUTE_MS)?;
        JourLocal::nouveau(local.div_euclid(JOUR_MS))
    }

    /// Instant (ms Unix) où l'horloge murale marque `minutes` après minuit le jour `jour`, avec
    /// le décalage **de cet instant-là** : un jour de changement d'heure, 17:00 reste 17:00. Une
    /// heure sautée au printemps donne l'heure d'été qui la remplace ; une heure doublée à
    /// l'automne, sa seconde occurrence.
    #[must_use]
    pub fn instant_mural(self, jour: JourLocal, minutes: u16) -> i64 {
        let mural = jour.jours * JOUR_MS + i64::from(minutes) * MINUTE_MS;
        let decaler = |ms| mural - i64::from(self.decalage_min(ms)) * MINUTE_MS;
        decaler(decaler(mural))
    }
}

/// Jour civil local d'un établissement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JourLocal {
    /// Jours depuis le 1970-01-01.
    jours: i64,
    date: DateMetier,
}

impl JourLocal {
    fn nouveau(jours: i64) -> Option<Self> {
        let date = DateMetier::depuis_date(date_du_jour(jours)?);
        Some(JourLocal { jours, date })
    }

    /// Date du jour (affichée `AAAA-MM-JJ`).
    #[must_use]
    pub const fn date(self) -> DateMetier {
        self.date
    }

    /// Veille ; `None` hors calendrier.
    #[must_use]
    pub fn veille(self) -> Option<Self> {
        Self::nouveau(self.jours.checked_sub(1)?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use proptest::prelude::*;

    /// Règle de `tilo-carte` avant l'unification (référence du test d'identité).
    fn ancienne_carte(annee: i64, jour_an: i64) -> i64 {
        let bissextile = (annee % 4 == 0 && annee % 100 != 0) || annee % 400 == 0;
        let premier_janvier =
            365 * (annee - 1970) + (annee - 1969) / 4 - (annee - 1901) / 100 + (annee - 1601) / 400;
        let dernier_jour = premier_janvier + jour_an + i64::from(bissextile);
        let dimanche = dernier_jour - (dernier_jour + 4).rem_euclid(7);
        dimanche * JOUR_MS + 3_600_000
    }

    /// Mêmes bascules que l'ancienne règle, à la milliseconde, pour toutes les années.
    #[test]
    fn bascules_identiques_a_l_ancienne_regle_de_1970_a_9999() {
        for annee in 1970_i64..=9999 {
            let (mars, octobre) = (ancienne_carte(annee, 89), ancienne_carte(annee, 303));
            for (instant, ete) in [
                (mars - 1, false),
                (mars, true),
                (octobre - 1, true),
                (octobre, false),
            ] {
                assert_eq!(heure_ete_ue(instant), ete, "{annee} : {instant}");
            }
        }
    }

    #[test]
    fn hors_plage_heure_d_hiver() {
        for ms in [i64::MIN, -1, INSTANT_MAX_MS + 1, i64::MAX] {
            assert!(!heure_ete_ue(ms), "{ms}");
        }
        assert_eq!(Fuseau::Paris.jour_local(i64::MAX), None);
        assert_eq!(Fuseau::Paris.jour_local(i64::MIN), None);
    }

    /// 28/03/2027 et 31/10/2027 : une échéance de 17:00 garde son heure murale.
    #[test]
    fn heure_murale_les_jours_de_changement_d_heure() {
        // 2027-03-28T00:30Z = 01:30 locale, avant la bascule ; 17:00 locale = 15:00Z.
        let printemps = Fuseau::Paris.jour_local(1_806_193_800_000).unwrap();
        assert_eq!(printemps.date().to_string(), "2027-03-28");
        assert_eq!(
            Fuseau::Paris.instant_mural(printemps, 17 * 60),
            1_806_246_000_000
        );
        // Minuit est à l'heure d'hiver ; 02:30 n'existe pas : 03:30 (01:30Z).
        assert_eq!(Fuseau::Paris.instant_mural(printemps, 0), 1_806_188_400_000);
        assert_eq!(
            Fuseau::Paris.instant_mural(printemps, 150),
            1_806_197_400_000
        );
        // 2027-10-31T00:30Z = 02:30 locale, avant la bascule ; 17:00 locale = 16:00Z.
        let automne = Fuseau::Paris.jour_local(1_824_942_600_000).unwrap();
        assert_eq!(automne.date().to_string(), "2027-10-31");
        assert_eq!(
            Fuseau::Paris.instant_mural(automne, 17 * 60),
            1_824_998_400_000
        );
        assert_eq!(Fuseau::Paris.instant_mural(automne, 0), 1_824_933_600_000);
        assert_eq!(automne.veille().unwrap().date().to_string(), "2027-10-30");
    }

    proptest! {
        /// Aller-retour : l'instant d'une heure murale retombe sur ce jour et cette heure, sauf
        /// l'heure sautée au printemps, décalée d'une heure.
        #[test]
        fn heure_murale_aller_retour(ms in 0_i64..4_102_444_800_000, minutes in 0_u16..1440) {
            let f = Fuseau::Paris;
            let jour = f.jour_local(ms).unwrap();
            let instant = f.instant_mural(jour, minutes);
            let local = instant + i64::from(f.decalage_min(instant)) * MINUTE_MS;
            let ecart = local - (jour.jours * JOUR_MS + i64::from(minutes) * MINUTE_MS);
            prop_assert!(ecart == 0 || (ecart == 3_600_000 && minutes / 60 == 2));
        }
    }
}
