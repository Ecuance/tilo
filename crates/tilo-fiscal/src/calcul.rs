// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Formules normatives des montants d'un ticket, **figées par version** du moteur de calcul
//! (`moteur_v` du canon `TICKET`) : elles permettent de recalculer un ticket scellé à partir de
//! son seul canon (INV-04, I-VEN-01, I-VEN-02 ; modele-donnees-metier.md § 4.1 à 4.3).
//!
//! Le moteur métier qui produit les montants vit dans une crate propriétaire ; ces formules en sont
//! la contrepartie indépendante, sans dépendance vers lui (ADR 0003). Leur égalité est contrôlée
//! par les tests de propriétés de `tilo-scellement`. Une évolution d'un calcul est une **nouvelle
//! version** ajoutée ici ; une version publiée n'est jamais modifiée.
//!
//! Entiers seulement (`i128` pour les produits), aucun flottant (CLAUDE.md règle 9).

use crate::canon::ENTIER_MAX;
use crate::schema::ErreurSchema;
use crate::ticket::{BaseCalcul, Montants};

/// Versions du moteur de calcul des tickets que cette version sait recalculer.
pub const MOTEURS_TICKET: &[u16] = &[1];

/// `arrondir(n / d)` au plus proche, demi-unité en s'éloignant de zéro, symétrique (I-VEN-13).
fn arrondir(n: i128, d: i128) -> Result<i64, ErreurSchema> {
    let borne = |v: i128| {
        i64::try_from(v)
            .ok()
            .filter(|v| (-ENTIER_MAX..=ENTIER_MAX).contains(v))
            .ok_or(ErreurSchema::Depassement)
    };
    let q = n
        .checked_abs()
        .and_then(|a| a.checked_mul(2))
        .and_then(|a| a.checked_add(d))
        .and_then(|a| a.checked_div(d.checked_mul(2)?))
        .ok_or(ErreurSchema::Depassement)?;
    borne(if n < 0 { q.saturating_neg() } else { q })
}

/// `moteur_v = 1` : brut d'une ligne, `arrondir(pu × quantité / 1000)` (I-VEN-02).
pub fn brut_v1(pu: i64, quantite_milli: i64) -> Result<i64, ErreurSchema> {
    arrondir(
        i128::from(pu).saturating_mul(i128::from(quantite_milli)),
        1000,
    )
}

/// `moteur_v = 1` : HT, TVA et TTC d'un montant net exprimé dans la base du ticket (I-VEN-01).
/// Base TTC : `ht = arrondir(net × 10000 / (10000 + taux))`, TVA par différence. Base HT :
/// `tva = arrondir(net × taux / 10000)`.
pub fn montants_v1(net: i64, taux_bp: u32, base: BaseCalcul) -> Result<Montants, ErreurSchema> {
    let taux = i128::from(taux_bp);
    match base {
        BaseCalcul::Ttc => {
            let ht = arrondir(
                i128::from(net).saturating_mul(10_000),
                taux.saturating_add(10_000),
            )?;
            Ok(Montants {
                ht,
                tva: crate::schema::difference(net, ht)?,
                ttc: net,
            })
        }
        BaseCalcul::Ht => {
            let tva = arrondir(i128::from(net).saturating_mul(taux), 10_000)?;
            Ok(Montants {
                ht: net,
                tva,
                ttc: crate::schema::somme(net, tva)?,
            })
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn arrondi_demi_en_s_eloignant_de_zero() {
        for (n, d, r) in [
            (5, 10, 1),
            (-5, 10, -1),
            (4, 10, 0),
            (-4, 10, 0),
            (15, 10, 2),
        ] {
            assert_eq!(arrondir(n, d).unwrap(), r, "{n}/{d}");
        }
        assert!(arrondir(i128::MAX, 1).is_err());
        assert!(arrondir(i128::from(ENTIER_MAX) + 1, 1).is_err());
    }

    #[test]
    fn exemples_normatifs() {
        assert_eq!(brut_v1(349, 1500).unwrap(), 524);
        assert_eq!(brut_v1(349, -1500).unwrap(), -524);
        let m = montants_v1(12_000, 2000, BaseCalcul::Ttc).unwrap();
        assert_eq!((m.ht, m.tva, m.ttc), (10_000, 2_000, 12_000));
        let m = montants_v1(3, 2000, BaseCalcul::Ht).unwrap();
        assert_eq!((m.ht, m.tva, m.ttc), (3, 1, 4));
    }
}
