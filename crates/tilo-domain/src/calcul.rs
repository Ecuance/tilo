// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calculs normatifs (MET § 4) : arrondi unique, brut de ligne, TVA, remises, répartition au
//! plus fort reste, ventilation des menus.
//!
//! Toutes les fonctions sont pures. `Decimal` n'existe qu'à l'intérieur d'un calcul, jamais dans
//! une structure (MET § 4.1). Version du moteur : [`MOTEUR_V`].

use std::collections::BTreeSet;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;

use crate::erreurs::ErreurCalcul;
use crate::valeurs::{BasePrix, Montant, Quantite, TauxTva};

/// Version du moteur de calcul (CL § 8.2) : toute évolution d'un calcul = nouvelle version,
/// l'ancienne restant disponible pour vérifier les documents émis sous elle.
pub const MOTEUR_V: u16 = 1;

fn mul(a: Decimal, b: Decimal) -> Result<Decimal, ErreurCalcul> {
    a.checked_mul(b).ok_or(ErreurCalcul::Depassement)
}

fn div(a: Decimal, b: Decimal) -> Result<Decimal, ErreurCalcul> {
    a.checked_div(b).ok_or(ErreurCalcul::Depassement)
}

/// **Règle unique d'arrondi** (MS § 3.2 « demi supérieur », MET § 4.1) : au centime, demi-unité
/// en s'éloignant de zéro, donc **symétrique** : `arrondir(-x) == -arrondir(x)`.
/// Hypothèse D-MET-21 (option a). Mode figé pour `MOTEUR_V = 1` ; aucun autre arrondi n'existe
/// dans la crate. // I-VEN-13
pub fn arrondir(x_centimes: Decimal) -> Result<Montant, ErreurCalcul> {
    let r = x_centimes.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    Montant::depuis_decimal(r)
}

/// Brut d'une ligne : `arrondir(pu × q / 1000)`, un seul arrondi par ligne (MET § 4.2).
pub fn brut(pu: Montant, q: Quantite) -> Result<Montant, ErreurCalcul> {
    arrondir(div(
        mul(pu.en_decimal(), q.en_decimal())?,
        Decimal::from(1000),
    )?)
}

/// `arrondir(m × bp / 10000)` : pourcentage d'un montant (remise en %, MET § 4.9).
pub fn pourcentage(m: Montant, bp: u16) -> Result<Montant, ErreurCalcul> {
    arrondir(div(
        mul(m.en_decimal(), Decimal::from(bp))?,
        Decimal::from(10_000),
    )?)
}

/// Montants HT, TVA et TTC d'une ligne ou d'un agrégat. Invariant : `ht + tva == ttc`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
pub struct MontantsLigne {
    /// Montant hors taxes.
    pub ht: Montant,
    /// Montant de TVA.
    pub tva: Montant,
    /// Montant toutes taxes comprises.
    pub ttc: Montant,
}

impl MontantsLigne {
    /// Montants nuls.
    pub const ZERO: MontantsLigne = MontantsLigne {
        ht: Montant::ZERO,
        tva: Montant::ZERO,
        ttc: Montant::ZERO,
    };

    /// Addition terme à terme vérifiée.
    pub fn checked_add(self, o: MontantsLigne) -> Result<MontantsLigne, ErreurCalcul> {
        Ok(MontantsLigne {
            ht: self.ht.checked_add(o.ht)?,
            tva: self.tva.checked_add(o.tva)?,
            ttc: self.ttc.checked_add(o.ttc)?,
        })
    }

    /// Soustraction terme à terme vérifiée.
    pub fn checked_sub(self, o: MontantsLigne) -> Result<MontantsLigne, ErreurCalcul> {
        Ok(MontantsLigne {
            ht: self.ht.checked_sub(o.ht)?,
            tva: self.tva.checked_sub(o.tva)?,
            ttc: self.ttc.checked_sub(o.ttc)?,
        })
    }

    /// Vrai si `ht + tva == ttc` (I-VEN-01, première partie).
    pub fn est_coherent(&self) -> bool {
        self.ht.checked_add(self.tva).is_ok_and(|s| s == self.ttc)
    }
}

/// Négation exacte (annulation, I-VEN-12).
impl core::ops::Neg for MontantsLigne {
    type Output = MontantsLigne;
    fn neg(self) -> MontantsLigne {
        MontantsLigne {
            ht: -self.ht,
            tva: -self.tva,
            ttc: -self.ttc,
        }
    }
}

/// Base TTC (B2C, défaut ; hypothèse CP-05 / D-CAT-12) : le TTC net fait foi, le HT est extrait
/// par l'arrondi unique, la TVA est obtenue par différence (garantit `ht + tva == ttc`).
/// // I-VEN-01
pub fn montants_depuis_ttc(net_ttc: Montant, t: TauxTva) -> Result<MontantsLigne, ErreurCalcul> {
    let num = mul(net_ttc.en_decimal(), Decimal::from(10_000))?;
    let ht = arrondir(div(
        num,
        Decimal::from(10_000_u32 + u32::from(t.points_de_base())),
    )?)?;
    Ok(MontantsLigne {
        ht,
        tva: net_ttc.checked_sub(ht)?,
        ttc: net_ttc,
    })
}

/// Base HT (listes professionnelles) : le HT net fait foi ; TVA = `arrondir(HT × taux)`. // I-VEN-01
pub fn montants_depuis_ht(net_ht: Montant, t: TauxTva) -> Result<MontantsLigne, ErreurCalcul> {
    let tva = pourcentage(net_ht, t.points_de_base())?;
    Ok(MontantsLigne {
        ht: net_ht,
        tva,
        ttc: net_ht.checked_add(tva)?,
    })
}

/// Montants d'une ligne selon la base de saisie du ticket.
pub fn montants_ligne(
    net: Montant,
    t: TauxTva,
    base: BasePrix,
) -> Result<MontantsLigne, ErreurCalcul> {
    match base {
        BasePrix::Ttc => montants_depuis_ttc(net, t),
        BasePrix::Ht => montants_depuis_ht(net, t),
    }
}

/// Répartit un entier `r ≥ 0` entre des poids `p_i ≥ 0` (Σ p > 0) par la méthode du **plus fort
/// reste** (MET § 4.4) : `part_i = floor(r × p_i / P)`, puis le reliquat est distribué centime
/// par centime aux plus grands restes, égalité départagée par poids décroissant puis indice
/// croissant. Déterministe ; `Σ parts == r` exactement. // I-VEN-11
pub fn plus_fort_reste(r: i64, poids: &[i64]) -> Result<Vec<i64>, ErreurCalcul> {
    if r < 0 || poids.iter().any(|&p| p < 0) {
        return Err(ErreurCalcul::RepartitionImpossible);
    }
    let total: i128 = poids.iter().map(|&p| i128::from(p)).sum();
    if total <= 0 {
        return Err(ErreurCalcul::RepartitionImpossible);
    }
    let r128 = i128::from(r);
    // (indice, part entière, reste, poids)
    let mut parts: Vec<(usize, i128, i128, i64)> = Vec::with_capacity(poids.len());
    for (i, &p) in poids.iter().enumerate() {
        let num = r128
            .checked_mul(i128::from(p))
            .ok_or(ErreurCalcul::Depassement)?;
        parts.push((i, num / total, num % total, p));
    }
    let distribue: i128 = parts.iter().map(|x| x.1).sum();
    let reliquat = usize::try_from(r128 - distribue).map_err(|_| ErreurCalcul::Depassement)?;
    let mut ordre: Vec<&(usize, i128, i128, i64)> = parts.iter().collect();
    ordre.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then(a.0.cmp(&b.0)));
    // reliquat < nombre de poids : chaque indice reçoit au plus un centime.
    let bonus: BTreeSet<usize> = ordre.iter().take(reliquat).map(|x| x.0).collect();
    parts
        .iter()
        .map(|&(i, part, _, _)| {
            let v = if bonus.contains(&i) { part + 1 } else { part };
            i64::try_from(v).map_err(|_| ErreurCalcul::Depassement)
        })
        .collect()
}

/// Version typée de [`plus_fort_reste`] pour un montant positif ou nul.
pub fn repartir(r: Montant, poids: &[i64]) -> Result<Vec<Montant>, ErreurCalcul> {
    plus_fort_reste(r.centimes(), poids)?
        .into_iter()
        .map(|c| Montant::depuis_centimes(c).map_err(|_| ErreurCalcul::Depassement))
        .collect()
}

/// Ventile le prix unitaire d'un menu entre ses composants au prorata de leurs poids
/// (prix à la carte par défaut, hypothèse D-MET-06 c avec a par défaut), au plus fort reste.
/// Un poids nul est interdit (la TVA du composant disparaîtrait). Invariant :
/// `Σ parts == prix` (I-VEN-10).
pub fn ventiler_menu(prix_menu: Montant, poids: &[i64]) -> Result<Vec<Montant>, ErreurCalcul> {
    if poids.is_empty() || poids.iter().any(|&p| p <= 0) {
        return Err(ErreurCalcul::PoidsNul);
    }
    if prix_menu.est_negatif() {
        return Err(ErreurCalcul::MontantNegatif(prix_menu));
    }
    repartir(prix_menu, poids)
}

/// Plus bas prix pratiqué pendant les 30 jours précédant le début d'une réduction (prix de
/// référence annoncé, LEG-CAT-11, I-CAT-23). `historique` : prix publics par jour (donnée C
/// `metier.prix_public_jour`). `None` si aucun prix connu sur la fenêtre.
pub fn prix_reference_30_jours(
    historique: &[(crate::temps::DateCivile, Montant)],
    debut_reduction: crate::temps::DateCivile,
) -> Option<Montant> {
    let debut_fenetre = debut_reduction.decaler(-30)?;
    historique
        .iter()
        .filter(|(d, _)| *d >= debut_fenetre && *d < debut_reduction)
        .map(|(_, m)| *m)
        .min()
}
