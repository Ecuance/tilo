// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Corrections : annulation (inverse exact) et retour lié ligne à ligne (MET § 2.8, IN § 4.2-4.4).
//!
//! Toutes les valeurs viennent **du ticket d'origine** (IN § 4.3 règle 3), jamais d'une nouvelle
//! résolution du catalogue. Hypothèse D-INA-04 a : aucun retour sans ticket d'origine (le type
//! l'impose : une correction ne se construit que depuis un [`TicketValide`] de vente).

use std::collections::BTreeMap;

use serde::Serialize;

use super::ticket::{
    Assemblage, LigneSource, LigneTicket, NatureTicket, ReferenceDocument, TicketValide, assembler,
};
use crate::calcul::{MOTEUR_V, MontantsLigne, plus_fort_reste};
use crate::catalogue::{RemiseAppliquee, RoleLigne};
use crate::erreurs::{ErreurCalcul, ErreurVente};
use crate::reglement::{MoyensPaiement, Reglement, ReglementSaisi, calculer_rendu};
use crate::valeurs::{Code, Libelle, Montant, Quantite};

/// Demande de retour d'une ligne de premier niveau (article ou menu entier) de l'original.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct DemandeRetour {
    /// Numéro de la ligne dans l'original.
    pub num: u32,
    /// Quantité retournée (positive).
    pub quantite: Quantite,
}

/// Cumul déjà retourné pour une ligne de l'original (valeurs absolues).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
pub struct CumulLigne {
    /// Quantité déjà retournée.
    pub quantite: Quantite,
    /// Brut déjà remboursé.
    pub brut: Montant,
    /// Remises de ligne déjà reprises (dans l'ordre des remises de la ligne).
    pub remises: Vec<Montant>,
    /// Parts de remise de ticket déjà reprises (dans l'ordre des remises de ticket).
    pub parts: Vec<Montant>,
}

/// Cumul des retours d'un ticket, par ligne de l'original (F-COR-09). Tenu par l'appelant
/// (serveur) à partir des tickets de retour déjà scellés.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
pub struct CumulRetours(BTreeMap<u32, CumulLigne>);

fn plus(a: Option<&Montant>, b: Montant) -> Result<Montant, ErreurCalcul> {
    a.copied().unwrap_or(Montant::ZERO).checked_add(b.abs())
}

impl CumulRetours {
    /// Cumul vide.
    pub fn nouveau() -> Self {
        Self::default()
    }

    /// Cumul d'une ligne de l'original.
    pub fn ligne(&self, num: u32) -> CumulLigne {
        self.0.get(&num).cloned().unwrap_or_default()
    }

    /// Ajoute un ticket de retour déjà validé au cumul.
    pub fn enregistrer(&mut self, retour: &TicketValide) -> Result<(), ErreurVente> {
        if retour.nature() != NatureTicket::Retour {
            return Err(ErreurVente::CorrectionInvalide(
                "seul un retour s'ajoute au cumul".to_owned(),
            ));
        }
        for l in retour.lignes() {
            let Some(n) = l.ref_num else { continue };
            let c = self.0.entry(n).or_default();
            c.quantite = c.quantite.checked_add(-l.quantite)?;
            c.brut = c.brut.checked_add(l.brut.abs())?;
            let mut remises = Vec::with_capacity(l.remises.len());
            for (i, r) in l.remises.iter().enumerate() {
                remises.push(plus(c.remises.get(i), r.montant)?);
            }
            c.remises = remises;
            let mut parts = Vec::with_capacity(l.parts_remise_ticket.len());
            for (i, p) in l.parts_remise_ticket.iter().enumerate() {
                parts.push(plus(c.parts.get(i), *p)?);
            }
            c.parts = parts;
        }
        Ok(())
    }
}

/// Part au plus fort reste du restant `r` pour les poids `[retour, reste]`.
fn part(r: i64, poids: &[i64; 2]) -> Result<i64, ErreurCalcul> {
    if r == 0 {
        return Ok(0);
    }
    plus_fort_reste(r, poids)?
        .first()
        .copied()
        .ok_or(ErreurCalcul::RepartitionImpossible)
}

fn part_montant(restant: Montant, poids: &[i64; 2]) -> Result<Montant, ErreurCalcul> {
    Montant::depuis_centimes(part(restant.centimes(), poids)?)
        .map_err(|_| ErreurCalcul::Depassement)
}

/// Plafonne les réductions d'un retour (`parts` : remises de ligne puis parts de remise de ticket)
/// au brut retourné et au net restant de l'original.
///
/// Le brut et chaque réduction sont répartis séparément au plus fort reste : leurs arrondis
/// peuvent se cumuler, si bien que les réductions dépassent le brut d'un centime ou plus (retour
/// refusé à tort), ou que le net remboursé dépasse le net restant (solde impossible à retourner,
/// INV-INALT-06). Dans ces seuls cas, la réduction fautive est ajustée pour que le net après
/// chaque étape reste entre zéro et ce qu'il restait de l'original à la même étape. Une
/// répartition déjà correcte n'est **jamais** modifiée (MET § 4.4).
fn plafonner(
    (brut, brut_restant): (i64, i64),
    parts: &mut [i64],
    restants: &[i64],
    nb_remises: usize,
) -> Result<(), ErreurCalcul> {
    // Premier passage : la répartition est-elle correcte ? Les remises de ligne ne sont
    // contrôlées qu'ensemble, comme à la vente ; les parts de ticket, une à une.
    let (mut net, mut plafond) = (brut, brut_restant);
    let mut correcte = true;
    for (i, (p, r)) in parts.iter().zip(restants).enumerate() {
        net = net.checked_sub(*p).ok_or(ErreurCalcul::Depassement)?;
        plafond = plafond.checked_sub(*r).ok_or(ErreurCalcul::Depassement)?;
        if i.saturating_add(1) >= nb_remises {
            correcte &= (0..=plafond).contains(&net);
        }
    }
    if correcte {
        return Ok(());
    }
    let (mut net, mut plafond) = (brut, brut_restant);
    for (p, r) in parts.iter_mut().zip(restants) {
        plafond = plafond.checked_sub(*r).ok_or(ErreurCalcul::Depassement)?;
        let apres = net
            .checked_sub(*p)
            .ok_or(ErreurCalcul::Depassement)?
            .min(plafond)
            .max(0);
        *p = net.checked_sub(apres).ok_or(ErreurCalcul::Depassement)?;
        net = apres;
    }
    Ok(())
}

fn negatif_ligne(mut l: LigneTicket) -> LigneTicket {
    l.quantite = -l.quantite;
    l.brut = -l.brut;
    for r in &mut l.remises {
        r.montant = -r.montant;
    }
    l.remise_totale = -l.remise_totale;
    l.montants = -l.montants;
    for p in &mut l.parts_remise_ticket {
        *p = -*p;
    }
    l.part_remise_ticket = -l.part_remise_ticket;
    l.montants_nets = -l.montants_nets;
    l
}

impl TicketValide {
    /// Annulation totale : **inverse exact** de la vente (lignes, remises, `tva[]`, totaux,
    /// règlements au signe près, remboursés par les moyens d'origine, sans rendu). // I-VEN-12
    pub fn annulation(&self, origine: ReferenceDocument) -> Result<TicketValide, ErreurVente> {
        if self.nature != NatureTicket::Vente {
            return Err(ErreurVente::CorrectionInvalide(
                "seule une vente s'annule".to_owned(),
            ));
        }
        let lignes = self
            .lignes
            .iter()
            .map(|l| {
                let mut n = negatif_ligne(l.clone());
                n.ref_num = Some(l.num);
                n
            })
            .collect();
        let mut remises = self.remises.clone();
        for r in &mut remises {
            r.montant = -r.montant;
            for v in &mut r.ventilation {
                v.montants = -v.montants;
            }
        }
        let mut tva = self.tva.clone();
        for v in &mut tva {
            v.montants = -v.montants;
        }
        let mut reglements = Vec::with_capacity(self.reglements.len());
        for r in &self.reglements {
            let net = r.net()?;
            if net.est_nul() {
                continue;
            }
            reglements.push(Reglement {
                num: u32::try_from(reglements.len())
                    .map_err(|_| ErreurCalcul::Depassement)?
                    .saturating_add(1),
                moyen: r.moyen.clone(),
                montant: -net,
                rendu: Montant::ZERO,
                ref_externe: r.ref_externe.clone(),
            });
        }
        let t = TicketValide {
            nature: NatureTicket::Annulation,
            devise: self.devise,
            base_calcul: self.base_calcul,
            moteur_v: self.moteur_v,
            origine: Some(origine),
            lignes,
            remises,
            tva,
            totaux: -self.totaux,
            reglements,
            evenements: Vec::new(),
        };
        t.verifier_invariants()?;
        Ok(t)
    }

    /// Retour lié ligne à ligne : quantités négatives, PU, taux et valeurs recopiés de l'original.
    /// Brut, remises de ligne et parts de remise de ticket sont repris **au plus fort reste du
    /// restant** (poids `[retourné, restant après retour]`), de sorte que la somme des retours
    /// d'une ligne ne rembourse jamais plus que l'original, et que le retour de tout le restant
    /// rembourse exactement le restant. Un menu se retourne entier (ses composants suivent).
    /// Le remboursement doit être exact (`remboursements` négatifs, sans rendu).
    pub fn retour(
        &self,
        origine: ReferenceDocument,
        demandes: &[DemandeRetour],
        cumul: &CumulRetours,
        remboursements: &[ReglementSaisi],
        moyens: &MoyensPaiement,
    ) -> Result<TicketValide, ErreurVente> {
        let a = self.assembler_retour(demandes, cumul)?;
        let reglements = calculer_rendu(a.totaux.ttc, remboursements, moyens)?;
        let t = TicketValide {
            nature: NatureTicket::Retour,
            devise: self.devise,
            base_calcul: self.base_calcul,
            moteur_v: MOTEUR_V,
            origine: Some(origine),
            lignes: a.lignes,
            remises: a.remises,
            tva: a.tva,
            totaux: a.totaux,
            reglements,
            evenements: Vec::new(),
        };
        t.verifier_invariants()?;
        Ok(t)
    }

    /// Montants (négatifs) d'un retour **sans le valider** : même calcul que
    /// [`TicketValide::retour`] (prorata au plus fort reste du restant, cumul des retours
    /// antérieurs contrôlé, INV-INALT-06). Sert à proposer le remboursement exact à l'écran ;
    /// le ticket de retour reste calculé et contrôlé par `retour` à la validation.
    pub fn montants_retour(
        &self,
        demandes: &[DemandeRetour],
        cumul: &CumulRetours,
    ) -> Result<MontantsLigne, ErreurVente> {
        Ok(self.assembler_retour(demandes, cumul)?.totaux)
    }

    /// Lignes, remises, TVA et totaux (négatifs) du retour demandé.
    fn assembler_retour(
        &self,
        demandes: &[DemandeRetour],
        cumul: &CumulRetours,
    ) -> Result<Assemblage, ErreurVente> {
        if self.nature != NatureTicket::Vente {
            return Err(ErreurVente::CorrectionInvalide(
                "seule une vente donne lieu à retour".to_owned(),
            ));
        }
        if demandes.is_empty() {
            return Err(ErreurVente::CorrectionInvalide(
                "aucune ligne retournée".to_owned(),
            ));
        }
        // Poids de prorata par ligne de premier niveau, propagés aux descendants.
        let mut poids: BTreeMap<u32, [i64; 2]> = BTreeMap::new();
        for d in demandes {
            let l = self.lignes.iter().find(|l| l.num == d.num).ok_or_else(|| {
                ErreurVente::CorrectionInvalide(format!("ligne {} inconnue", d.num))
            })?;
            if l.parent_num.is_some()
                || !matches!(
                    l.description.role,
                    RoleLigne::Article | RoleLigne::Composition
                )
            {
                return Err(ErreurVente::CorrectionInvalide(format!(
                    "ligne {} : retourner la ligne parent",
                    d.num
                )));
            }
            let restant = l.quantite.checked_sub(cumul.ligne(l.num).quantite)?;
            if !d.quantite.est_positive() || d.quantite > restant {
                return Err(ErreurVente::CorrectionInvalide(format!(
                    "ligne {} : quantité hors restant",
                    d.num
                )));
            }
            let w = [
                d.quantite.milliemes(),
                restant.checked_sub(d.quantite)?.milliemes(),
            ];
            if poids.insert(l.num, w).is_some() {
                return Err(ErreurVente::CorrectionInvalide(format!(
                    "ligne {} demandée deux fois",
                    d.num
                )));
            }
        }
        let mut sources = Vec::new();
        let mut nouveaux: BTreeMap<u32, u32> = BTreeMap::new();
        for l in &self.lignes {
            let w = match l.parent_num {
                None => poids.get(&l.num).copied(),
                Some(p) => {
                    let w = nouveaux.get(&p).and_then(|_| poids.get(&p).copied());
                    if let Some(w) = w {
                        poids.insert(l.num, w);
                    }
                    w
                }
            };
            let Some(w) = w else { continue };
            let c = cumul.ligne(l.num);
            let q = Quantite::depuis_milliemes(part(
                l.quantite.checked_sub(c.quantite)?.milliemes(),
                &w,
            )?)
            .map_err(|_| ErreurCalcul::Depassement)?;
            let brut_restant = l.brut.checked_sub(c.brut)?;
            let brut = part_montant(brut_restant, &w)?;
            // Réductions restantes de l'original : remises de ligne, puis parts de ticket.
            let deja = |v: &[Montant], i: usize| v.get(i).copied().unwrap_or(Montant::ZERO);
            let mut restants = Vec::new();
            for (i, r) in l.remises.iter().enumerate() {
                restants.push(r.montant.checked_sub(deja(&c.remises, i))?.centimes());
            }
            for (i, p) in l.parts_remise_ticket.iter().enumerate() {
                restants.push(p.checked_sub(deja(&c.parts, i))?.centimes());
            }
            let mut reductions = restants
                .iter()
                .map(|r| part(*r, &w))
                .collect::<Result<Vec<_>, _>>()?;
            plafonner(
                (brut.centimes(), brut_restant.centimes()),
                &mut reductions,
                &restants,
                l.remises.len(),
            )?;
            let mut reductions = reductions
                .into_iter()
                .map(|c| Montant::depuis_centimes(c).map_err(|_| ErreurCalcul::Depassement))
                .collect::<Result<Vec<_>, _>>()?;
            let parts = reductions.split_off(l.remises.len());
            let remises = l
                .remises
                .iter()
                .zip(reductions)
                .map(|(r, montant)| RemiseAppliquee {
                    origine: r.origine.clone(),
                    libelle: r.libelle.clone(),
                    montant,
                })
                .collect();
            let num = u32::try_from(sources.len())
                .map_err(|_| ErreurCalcul::Depassement)?
                .saturating_add(1);
            nouveaux.insert(l.num, num);
            sources.push(LigneSource {
                num,
                parent_num: l.parent_num.and_then(|p| nouveaux.get(&p).copied()),
                ref_num: Some(l.num),
                description: l.description.clone(),
                quantite: q,
                brut,
                remises,
                parts,
            });
        }
        let defs: Vec<(Libelle, Option<Code>)> = self
            .remises
            .iter()
            .map(|r| (r.libelle.clone(), r.motif.clone()))
            .collect();
        let a = assembler(self.base_calcul, sources, &defs)?;
        let lignes: Vec<LigneTicket> = a.lignes.into_iter().map(negatif_ligne).collect();
        let mut remises = a.remises;
        for r in &mut remises {
            r.montant = -r.montant;
            for v in &mut r.ventilation {
                v.montants = -v.montants;
            }
        }
        let mut tva = a.tva;
        for v in &mut tva {
            v.montants = -v.montants;
        }
        Ok(Assemblage {
            lignes,
            remises,
            tva,
            totaux: -a.totaux,
        })
    }
}
