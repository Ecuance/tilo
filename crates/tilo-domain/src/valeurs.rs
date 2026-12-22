// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Types de valeur : montants, quantités, taux, devise, codes et libellés.
//!
//! Montants en centimes entiers `i64` (règle 9 de CLAUDE.md : jamais de flottant), bornés à
//! `±(2^53 - 1)` (borne canonique, MET § 4.1). Toute arithmétique est vérifiée.

use core::fmt;
use core::ops::Neg;
use core::str::FromStr;

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::erreurs::{ErreurCalcul, ErreurValeur};

/// Borne canonique des entiers (montants, quantités) : `2^53 - 1` (MET § 4.1).
pub const BORNE_CANONIQUE: i64 = 9_007_199_254_740_991;

fn dans_bornes(v: i128) -> bool {
    v >= -i128::from(BORNE_CANONIQUE) && v <= i128::from(BORNE_CANONIQUE)
}

/// Analyse une chaîne décimale française ou internationale (`12,34` ou `12.34`) en entier
/// d'unités de `10^-decimales`. Jamais de flottant (leçon [TIB] 5.4).
fn analyser_decimal(s: &str, decimales: u32) -> Result<i128, ErreurValeur> {
    let propre = s.trim().replace(',', ".");
    if propre.is_empty() || propre.contains(['e', 'E', '_']) {
        return Err(ErreurValeur::FormatInvalide(s.to_owned()));
    }
    let d = Decimal::from_str(&propre).map_err(|_| ErreurValeur::FormatInvalide(s.to_owned()))?;
    let d = d.normalize();
    if d.scale() > decimales {
        return Err(ErreurValeur::PrecisionExcessive(s.to_owned()));
    }
    let echelle = Decimal::from(10_i64.pow(decimales));
    let v = d
        .checked_mul(echelle)
        .and_then(|x| x.to_i128())
        .ok_or_else(|| ErreurValeur::FormatInvalide(s.to_owned()))?;
    Ok(v)
}

/// Montant en centimes d'euro, signé (négatif sur une correction). Sérialisé en entier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
#[serde(transparent)]
pub struct Montant(i64);

impl Montant {
    /// Montant nul.
    pub const ZERO: Montant = Montant(0);

    /// Construit un montant depuis des centimes, borné à la borne canonique.
    pub fn depuis_centimes(c: i64) -> Result<Self, ErreurValeur> {
        if dans_bornes(i128::from(c)) {
            Ok(Self(c))
        } else {
            Err(ErreurValeur::MontantHorsBornes(i128::from(c)))
        }
    }

    /// Analyse une chaîne décimale en euros (`"12,34"`, `"-0.5"`), au plus 2 décimales.
    pub fn analyser(s: &str) -> Result<Self, ErreurValeur> {
        let v = analyser_decimal(s, 2)?;
        let c = i64::try_from(v).map_err(|_| ErreurValeur::MontantHorsBornes(v))?;
        Self::depuis_centimes(c)
    }

    /// Valeur en centimes.
    pub const fn centimes(self) -> i64 {
        self.0
    }

    /// Valeur décimale exacte en centimes (pour les calculs intermédiaires seulement).
    pub fn en_decimal(self) -> Decimal {
        Decimal::from(self.0)
    }

    /// Convertit un nombre décimal **entier** de centimes (déjà arrondi) en montant.
    pub fn depuis_decimal(d: Decimal) -> Result<Self, ErreurCalcul> {
        if !d.fract().is_zero() {
            return Err(ErreurCalcul::Depassement);
        }
        let v = d.to_i64().ok_or(ErreurCalcul::Depassement)?;
        Self::depuis_centimes(v).map_err(|_| ErreurCalcul::Depassement)
    }

    /// Addition vérifiée.
    pub fn checked_add(self, autre: Montant) -> Result<Montant, ErreurCalcul> {
        let v = self
            .0
            .checked_add(autre.0)
            .ok_or(ErreurCalcul::Depassement)?;
        Self::depuis_centimes(v).map_err(|_| ErreurCalcul::Depassement)
    }

    /// Soustraction vérifiée.
    pub fn checked_sub(self, autre: Montant) -> Result<Montant, ErreurCalcul> {
        let v = self
            .0
            .checked_sub(autre.0)
            .ok_or(ErreurCalcul::Depassement)?;
        Self::depuis_centimes(v).map_err(|_| ErreurCalcul::Depassement)
    }

    /// Somme vérifiée d'une suite de montants.
    pub fn somme<I: IntoIterator<Item = Montant>>(it: I) -> Result<Montant, ErreurCalcul> {
        it.into_iter().try_fold(Montant::ZERO, Montant::checked_add)
    }

    /// Valeur absolue (toujours représentable grâce à la borne canonique symétrique).
    pub fn abs(self) -> Montant {
        Montant(self.0.abs())
    }

    /// Vrai si le montant est strictement négatif.
    pub const fn est_negatif(self) -> bool {
        self.0 < 0
    }

    /// Vrai si le montant est strictement positif.
    pub const fn est_positif(self) -> bool {
        self.0 > 0
    }

    /// Vrai si le montant est nul.
    pub const fn est_nul(self) -> bool {
        self.0 == 0
    }

    /// Le plus petit des deux montants.
    pub fn min(self, autre: Montant) -> Montant {
        if self <= autre { self } else { autre }
    }
}

/// Négation exacte : la borne canonique est symétrique, donc jamais de dépassement.
/// Sert à la symétrie vente / annulation (I-VEN-12, I-VEN-13).
impl Neg for Montant {
    type Output = Montant;
    fn neg(self) -> Montant {
        Montant(0_i64.saturating_sub(self.0))
    }
}

impl fmt::Display for Montant {
    /// Affichage français : `-12,34`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signe = if self.0 < 0 { "-" } else { "" };
        let a = self.0.unsigned_abs();
        write!(f, "{signe}{},{:02}", a / 100, a % 100)
    }
}

/// Quantité en **millièmes** d'unité (1,5 kg = 1 500 ; 2 pièces = 2 000), signée
/// (négative sur une correction). Décimale à 3 chiffres, sans flottant (MET § 4.1).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
#[serde(transparent)]
// F-ENC-05 : Quantités décimales.
pub struct Quantite(i64);

impl Quantite {
    /// Quantité nulle.
    pub const ZERO: Quantite = Quantite(0);
    /// Une unité (1 000 millièmes).
    pub const UNE: Quantite = Quantite(1000);

    /// Construit une quantité depuis des millièmes.
    pub fn depuis_milliemes(m: i64) -> Result<Self, ErreurValeur> {
        if dans_bornes(i128::from(m)) {
            Ok(Self(m))
        } else {
            Err(ErreurValeur::QuantiteHorsBornes(i128::from(m)))
        }
    }

    /// Construit une quantité entière d'unités (pièces).
    pub fn unites(n: i64) -> Result<Self, ErreurValeur> {
        let m = i128::from(n).saturating_mul(1000);
        let v = i64::try_from(m).map_err(|_| ErreurValeur::QuantiteHorsBornes(m))?;
        Self::depuis_milliemes(v)
    }

    /// Construit une quantité depuis un poids net en grammes (unité de vente : kg).
    pub fn depuis_grammes(g: i64) -> Result<Self, ErreurValeur> {
        Self::depuis_milliemes(g)
    }

    /// Analyse une chaîne décimale (`"1,5"`, `"0.250"`), au plus 3 décimales.
    pub fn analyser(s: &str) -> Result<Self, ErreurValeur> {
        let v = analyser_decimal(s, 3)?;
        let m = i64::try_from(v).map_err(|_| ErreurValeur::QuantiteHorsBornes(v))?;
        Self::depuis_milliemes(m)
    }

    /// Valeur en millièmes.
    pub const fn milliemes(self) -> i64 {
        self.0
    }

    /// Valeur décimale en millièmes (calculs intermédiaires).
    pub fn en_decimal(self) -> Decimal {
        Decimal::from(self.0)
    }

    /// Vrai si la quantité est un nombre entier d'unités.
    pub const fn est_entiere(self) -> bool {
        self.0 % 1000 == 0
    }

    /// Vrai si strictement positive.
    pub const fn est_positive(self) -> bool {
        self.0 > 0
    }

    /// Addition vérifiée.
    pub fn checked_add(self, autre: Quantite) -> Result<Quantite, ErreurCalcul> {
        let v = self
            .0
            .checked_add(autre.0)
            .ok_or(ErreurCalcul::Depassement)?;
        Self::depuis_milliemes(v).map_err(|_| ErreurCalcul::Depassement)
    }

    /// Soustraction vérifiée.
    pub fn checked_sub(self, autre: Quantite) -> Result<Quantite, ErreurCalcul> {
        let v = self
            .0
            .checked_sub(autre.0)
            .ok_or(ErreurCalcul::Depassement)?;
        Self::depuis_milliemes(v).map_err(|_| ErreurCalcul::Depassement)
    }
}

impl Neg for Quantite {
    type Output = Quantite;
    fn neg(self) -> Quantite {
        Quantite(0_i64.saturating_sub(self.0))
    }
}

impl fmt::Display for Quantite {
    /// Affichage français à 3 décimales : `1,500`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signe = if self.0 < 0 { "-" } else { "" };
        let a = self.0.unsigned_abs();
        write!(f, "{signe}{},{:03}", a / 1000, a % 1000)
    }
}

/// Taux de TVA en points de base (20 % = 2 000), de 0 à 10 000.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(transparent)]
pub struct TauxTva(u16);

impl TauxTva {
    /// Taux nul (exonération, franchise, hors champ…).
    pub const ZERO: TauxTva = TauxTva(0);

    /// Construit un taux depuis des points de base (≤ 10 000).
    pub fn depuis_points_de_base(bp: u16) -> Result<Self, ErreurValeur> {
        if bp <= 10_000 {
            Ok(Self(bp))
        } else {
            Err(ErreurValeur::TauxHorsBornes(u32::from(bp)))
        }
    }

    /// Valeur en points de base.
    pub const fn points_de_base(self) -> u16 {
        self.0
    }
}

impl fmt::Display for TauxTva {
    /// Affichage français : `5,5 %`, `20 %`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let e = self.0 / 100;
        let c = self.0 % 100;
        if c == 0 {
            write!(f, "{e} %")
        } else if c.is_multiple_of(10) {
            write!(f, "{e},{} %", c / 10)
        } else {
            write!(f, "{e},{c:02} %")
        }
    }
}

/// Devise du ticket. Seul l'euro est géré (centimes, 2 décimales).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
pub enum Devise {
    /// Euro (code ISO 4217 `EUR`).
    #[default]
    #[serde(rename = "EUR")]
    Eur,
}

impl Devise {
    /// Code ISO 4217.
    pub const fn code_iso(self) -> &'static str {
        match self {
            Devise::Eur => "EUR",
        }
    }
}

/// Base de saisie des prix : TTC (B2C, défaut, liste BASE imposée TTC : CP-05 / D-CAT-12) ou HT
/// (listes professionnelles). Un ticket ne mélange pas les bases (MET § 4.3).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BasePrix {
    /// Le TTC fait foi ; HT extrait, TVA par différence.
    #[default]
    Ttc,
    /// Le HT fait foi ; TVA = arrondi(HT × taux).
    Ht,
}

/// Code métier figé (article, catégorie, liste, classe, moyen…) : `[A-Z0-9_-]{1,40}`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(transparent)]
pub struct Code(String);

impl Code {
    /// Valide et construit un code.
    pub fn nouveau(s: &str) -> Result<Self, ErreurValeur> {
        let ok = !s.is_empty()
            && s.chars().count() <= 40
            && s.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(ErreurValeur::CodeInvalide(s.to_owned()))
        }
    }

    /// Valeur textuelle.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Libellé recopié sur le ticket : normalisé NFC, non vide, 1 à 80 caractères, sans caractère
/// de contrôle, espaces de bord retirés (MET § 6.3).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(transparent)]
pub struct Libelle(String);

impl Libelle {
    /// Longueur maximale en caractères.
    pub const LONGUEUR_MAX: usize = 80;

    /// Valide et construit un libellé.
    pub fn nouveau(s: &str) -> Result<Self, ErreurValeur> {
        let t: String = s.trim().nfc().collect();
        let ok = !t.is_empty()
            && t.chars().count() <= Self::LONGUEUR_MAX
            && !t.chars().any(char::is_control);
        if ok {
            Ok(Self(t))
        } else {
            Err(ErreurValeur::LibelleInvalide(s.to_owned()))
        }
    }

    /// Valeur textuelle.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Libelle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
