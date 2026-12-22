// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Temps métier, toujours **injecté** par l'appelant : la crate ne lit jamais l'horloge système.
//!
//! - [`Horodatage`] : instant UTC (microsecondes depuis l'époque Unix) de l'ajout d'une ligne ;
//! - [`DateCivile`] : date civile locale de l'établissement (lecture des périodes fiscales, D-CAT-17) ;
//! - [`DateMetier`] : date de la journée métier (lecture des versions, REF § 1.4) ;
//! - [`HeureLocale`] : heure locale (créneaux de promotion).
//!
//! Le décalage local d'un établissement vient de [`crate::fuseau`] (heure d'été de l'Union
//! européenne ou décalage constant) : aucune base de fuseaux n'est lue.

use core::fmt;

use serde::{Serialize, Serializer};

use crate::erreurs::ErreurValeur;

/// Instant UTC en microsecondes depuis 1970-01-01T00:00:00Z.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(transparent)]
pub struct Horodatage(i64);

impl Horodatage {
    /// Construit un horodatage depuis des microsecondes Unix.
    pub const fn depuis_micros(us: i64) -> Self {
        Self(us)
    }

    /// Valeur en microsecondes Unix.
    pub const fn micros(self) -> i64 {
        self.0
    }
}

/// Jour de la semaine (créneaux de promotion).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JourSemaine {
    /// Lundi.
    Lundi,
    /// Mardi.
    Mardi,
    /// Mercredi.
    Mercredi,
    /// Jeudi.
    Jeudi,
    /// Vendredi.
    Vendredi,
    /// Samedi.
    Samedi,
    /// Dimanche.
    Dimanche,
}

macro_rules! type_date {
    ($(#[$doc:meta])* $nom:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub struct $nom(time::Date);

        impl $nom {
            /// Construit la date depuis année, mois (1 à 12) et jour.
            pub fn depuis_amj(annee: i32, mois: u8, jour: u8) -> Result<Self, ErreurValeur> {
                let m = time::Month::try_from(mois).map_err(|_| ErreurValeur::DateInvalide)?;
                time::Date::from_calendar_date(annee, m, jour)
                    .map(Self)
                    .map_err(|_| ErreurValeur::DateInvalide)
            }

            /// Jour de la semaine.
            pub fn jour_semaine(self) -> JourSemaine {
                match self.0.weekday() {
                    time::Weekday::Monday => JourSemaine::Lundi,
                    time::Weekday::Tuesday => JourSemaine::Mardi,
                    time::Weekday::Wednesday => JourSemaine::Mercredi,
                    time::Weekday::Thursday => JourSemaine::Jeudi,
                    time::Weekday::Friday => JourSemaine::Vendredi,
                    time::Weekday::Saturday => JourSemaine::Samedi,
                    time::Weekday::Sunday => JourSemaine::Dimanche,
                }
            }

            /// Date sous-jacente (usage interne : comparaison date civile / date métier).
            pub(crate) const fn date(self) -> time::Date {
                self.0
            }

            /// Construit depuis une date sous-jacente (usage interne).
            #[allow(dead_code)]
            pub(crate) const fn depuis_date(d: time::Date) -> Self {
                Self(d)
            }

            /// Date décalée de `jours` jours (négatif : vers le passé) ; `None` hors calendrier.
            pub fn decaler(self, jours: i64) -> Option<Self> {
                self.0.checked_add(time::Duration::days(jours)).map(Self)
            }
        }

        impl fmt::Display for $nom {
            /// Format ISO 8601 `AAAA-MM-JJ`.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{:04}-{:02}-{:02}", self.0.year(), u8::from(self.0.month()), self.0.day())
            }
        }

        impl Serialize for $nom {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
    };
}

type_date!(
    /// Date civile locale de l'établissement (lecture des périodes `DATERANGE` : taux, matrice).
    DateCivile
);
type_date!(
    /// Date de la journée métier (lecture des versions : `effet_au ≤ D`).
    DateMetier
);

/// Heure locale en minutes depuis minuit (0 à 1 439).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(transparent)]
pub struct HeureLocale(u16);

impl HeureLocale {
    /// Construit une heure locale depuis heures et minutes.
    pub fn depuis_hm(h: u8, m: u8) -> Result<Self, ErreurValeur> {
        if h < 24 && m < 60 {
            Ok(Self(u16::from(h) * 60 + u16::from(m)))
        } else {
            Err(ErreurValeur::DateInvalide)
        }
    }

    /// Fin de journée exclusive (24:00), pour borner un créneau.
    pub const MINUIT_FIN: HeureLocale = HeureLocale(1440);

    /// Minutes depuis minuit.
    pub const fn minutes(self) -> u16 {
        self.0
    }
}

/// Instant de l'**ajout** d'une ligne, sous ses quatre formes (catalogue § 7.1 ; D-CAT-03 a,
/// D-MET-07 a : la ligne est résolue à son ajout). Fourni par l'application.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct InstantLigne {
    /// Instant UTC.
    pub horodatage: Horodatage,
    /// Date de la journée métier.
    pub date_metier: DateMetier,
    /// Date civile locale (fuseau de l'établissement).
    pub date_civile: DateCivile,
    /// Heure locale.
    pub heure: HeureLocale,
}
