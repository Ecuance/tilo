// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Moyens de paiement, règlements et rendu de monnaie (MET § 2.7, § 4.6).
//!
//! Le rendu se fait **toujours en espèces**, seulement sur les règlements d'un moyen
//! `rendu_autorise` (réservé aux espèces), sans dépasser ce qu'ils ont apporté. Pas d'arrondi de
//! caisse : hypothèse D-CLO-06 (a), le dû en espèces est le total exact au centime. Un surplus
//! apporté par un moyen sans rendu est refusé : hypothèse D-MET-10 (a).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::erreurs::ErreurReglement;
use crate::valeurs::{Code, Libelle, Montant};

/// Famille de moyen de paiement.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FamilleMoyen {
    /// Espèces.
    Especes,
    /// Paiement électronique (CB…).
    Electronique,
    /// Chèque.
    Cheque,
    /// Titre (titre-restaurant…).
    Titre,
    /// Bon, avoir, carte cadeau.
    Bon,
    /// Compte client.
    Compte,
    /// Paiement en ligne.
    EnLigne,
    /// Autre.
    Autre,
}

/// Moyen de paiement (référentiel).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct MoyenPaiement {
    /// Code recopié dans le règlement.
    pub code: Code,
    /// Libellé.
    pub libelle: Libelle,
    /// Famille.
    pub famille: FamilleMoyen,
    /// Rendu de monnaie autorisé (espèces seulement).
    pub rendu_autorise: bool,
    /// Utilisable en montant négatif sur une correction.
    pub remboursement_autorise: bool,
    /// Actif.
    pub actif: bool,
}

/// Référentiel validé des moyens de paiement.
#[derive(Clone, Debug, Default)]
pub struct MoyensPaiement(BTreeMap<Code, MoyenPaiement>);

impl MoyensPaiement {
    /// Valide et construit le référentiel : codes uniques, rendu réservé aux espèces.
    pub fn nouveau(moyens: Vec<MoyenPaiement>) -> Result<Self, ErreurReglement> {
        let mut m = BTreeMap::new();
        for x in moyens {
            if x.rendu_autorise && x.famille != FamilleMoyen::Especes {
                return Err(ErreurReglement::RenduHorsEspeces(x.code.to_string()));
            }
            let code = x.code.clone();
            if m.insert(code.clone(), x).is_some() {
                return Err(ErreurReglement::MoyenEnDouble(code.to_string()));
            }
        }
        Ok(Self(m))
    }

    /// Moyen actif par code.
    pub fn actif(&self, code: &Code) -> Result<&MoyenPaiement, ErreurReglement> {
        self.0
            .get(code)
            .filter(|m| m.actif)
            .ok_or_else(|| ErreurReglement::MoyenInconnu(code.to_string()))
    }
}

/// Règlement saisi (avant calcul du rendu).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
// F-PAI-03 : CB par TPE autonome.
pub struct ReglementSaisi {
    /// Code du moyen.
    pub moyen: Code,
    /// Montant apporté (négatif : remboursement d'une correction).
    pub montant: Montant,
    /// Référence externe (n° de chèque, d'autorisation…).
    pub ref_externe: Option<String>,
}

/// Règlement figé du ticket. Invariant du ticket : `Σ (montant − rendu) = total` (I-VEN-06).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Reglement {
    /// Numéro d'ordre (1, 2…).
    pub num: u32,
    /// Code du moyen.
    pub moyen: Code,
    /// Montant apporté.
    pub montant: Montant,
    /// Monnaie rendue (≥ 0, seulement sur un moyen `rendu_autorise`).
    pub rendu: Montant,
    /// Référence externe.
    pub ref_externe: Option<String>,
}

impl Reglement {
    /// Montant net encaissé : `montant − rendu`.
    pub fn net(&self) -> Result<Montant, ErreurReglement> {
        Ok(self.montant.checked_sub(self.rendu)?)
    }
}

// F-PAI-02 : Paiement fractionné.
fn figer(saisis: &[ReglementSaisi]) -> Vec<Reglement> {
    saisis
        .iter()
        .zip(1_u32..)
        .map(|(s, num)| Reglement {
            num,
            moyen: s.moyen.clone(),
            montant: s.montant,
            rendu: Montant::ZERO,
            ref_externe: s.ref_externe.clone(),
        })
        .collect()
}

/// Calcule le rendu et fige les règlements (MET § 4.6).
///
/// - total ≥ 0 (vente) : montants > 0 ; `Σ ≥ total` ; le surplus est rendu en espèces, en
///   partant du dernier règlement saisi, sans dépasser l'apport des espèces (I-VEN-07) ;
/// - total < 0 (correction) : montants < 0 sur des moyens `remboursement_autorise`,
///   remboursement **exact**, aucun rendu.
// F-PAI-01 : Espèces et rendu.
pub fn calculer_rendu(
    total: Montant,
    saisis: &[ReglementSaisi],
    moyens: &MoyensPaiement,
) -> Result<Vec<Reglement>, ErreurReglement> {
    let somme = Montant::somme(saisis.iter().map(|s| s.montant))?;
    if total.est_negatif() {
        for s in saisis {
            let m = moyens.actif(&s.moyen)?;
            if !s.montant.est_negatif() {
                return Err(ErreurReglement::MontantInvalide(s.montant));
            }
            if !m.remboursement_autorise {
                return Err(ErreurReglement::RemboursementNonAutorise(
                    s.moyen.to_string(),
                ));
            }
        }
        if somme != total {
            return Err(ErreurReglement::RemboursementInexact(
                somme.checked_sub(total)?,
            ));
        }
        return Ok(figer(saisis));
    }
    let mut rendable = Montant::ZERO;
    for s in saisis {
        let m = moyens.actif(&s.moyen)?;
        if !s.montant.est_positif() {
            return Err(ErreurReglement::MontantInvalide(s.montant));
        }
        if m.rendu_autorise {
            rendable = rendable.checked_add(s.montant)?;
        }
    }
    if somme < total {
        return Err(ErreurReglement::ResteAPayer(total.checked_sub(somme)?));
    }
    let surplus = somme.checked_sub(total)?;
    if surplus > rendable {
        // Hypothèse D-MET-10 a : refus du surplus apporté par un moyen sans rendu.
        return Err(ErreurReglement::SurplusNonRendable(
            surplus.checked_sub(rendable)?,
        ));
    }
    let mut reste = surplus;
    let mut out = figer(saisis);
    for r in out.iter_mut().rev() {
        if reste.est_nul() {
            break;
        }
        if moyens.actif(&r.moyen)?.rendu_autorise {
            let x = reste.min(r.montant);
            r.rendu = x;
            reste = reste.checked_sub(x)?;
        }
    }
    Ok(out)
}
