// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Recoupement des tentatives de paiement d'une source (TECH-PAI-01, MS § 3.4.4 et § 6.4, INV-11,
//! LEG-CHAMP-04) : chaque issue avec son initiale, les issues entre elles, et chaque débit accepté
//! avec le règlement qui le cite.
//!
//! **Intégrité** (aucune application ne peut produire cet historique) : initiale absente de sa
//! chaîne, différente (hash, numéro, montant, sens, transaction) ou qui n'est pas une tentative
//! `INITIEE` ; issues incompatibles. Une issue inconnue ou un échec peut être suivi d'une autre
//! issue (réponse tardive du terminal ou du prestataire, D-FON-16) ; une tentative acceptée ne
//! peut plus qu'être annulée.
//!
//! **Avertissement** (une coupure peut l'expliquer) : débit accepté ni cité par un règlement ni
//! remboursé, tentative encore sans issue au moment d'une clôture journalière, initiale antérieure
//! au segment exporté.

use std::collections::{BTreeMap, BTreeSet};

use super::Contexte;
use crate::chaine::EnregistrementScelle;
use crate::cloture::{ClotureScellee, Niveau};
use crate::numerotation::{Seq, SourceId, TypeEnr};
use crate::paiement::{
    PaiementTentativeCanonV1, PhaseTentative, SensPaiement, reference_tentative,
};
use crate::ticket::{RefDocument, TicketCanonV1};

/// Préfixe de la tentative citée dans la référence externe d'un règlement (`TENT:<numéro>`).
const PREFIXE_TENTATIVE: &str = "TENT:";

/// Tentative `INITIEE` et ses issues, dans l'ordre de la chaîne.
struct Suivi {
    canon: PaiementTentativeCanonV1,
    numero: String,
    /// Dernière issue : phase et numéro d'autorisation.
    issue: Option<(PhaseTentative, Option<String>)>,
    /// Une issue `ACCEPTEE` a été scellée (éventuellement annulée depuis).
    acceptee: bool,
    /// Déjà signalée comme sans issue au moment d'un Z.
    signalee: bool,
}

/// Numéros des tentatives citées par les règlements de tous les tickets de l'export.
pub(super) fn tentatives_citees<'t>(
    tickets: impl Iterator<Item = &'t TicketCanonV1>,
) -> BTreeSet<String> {
    tickets
        .flat_map(|t| t.reglements.iter())
        .filter_map(|r| r.ref_externe.as_deref())
        .flat_map(str::split_whitespace)
        .filter_map(|m| m.strip_prefix(PREFIXE_TENTATIVE))
        .map(str::to_owned)
        .collect()
}

/// Recoupe les tentatives d'une source. `enrs` : pièces de contexte antérieures au segment, puis
/// segment exporté, dans l'ordre des `seq`.
pub(super) fn controler<'a>(
    cx: &mut Contexte<'a>,
    source: &SourceId,
    enrs: impl Iterator<Item = &'a EnregistrementScelle>,
    citees: &BTreeSet<String>,
) {
    let mut suivis: BTreeMap<Seq, Suivi> = BTreeMap::new();
    for e in enrs {
        if e.en_tete.type_enr == TypeEnr::CLOTURE {
            if ClotureScellee::depuis_enregistrement(e).is_ok_and(|c| c.cloture.niveau == Niveau::J)
            {
                signaler_sans_issue(cx, source, e, &mut suivis);
            }
            continue;
        }
        if e.en_tete.type_enr != TypeEnr::PAIEMENT_TENTATIVE {
            continue;
        }
        // Un canon illisible est rapporté par le contrôle de contenu.
        let Ok(canon) = PaiementTentativeCanonV1::depuis_enregistrement(e) else {
            continue;
        };
        match canon.initiale.clone() {
            None => {
                suivis.insert(
                    e.en_tete.seq,
                    Suivi {
                        canon,
                        numero: reference_tentative(e).numero,
                        issue: None,
                        acceptee: false,
                        signalee: false,
                    },
                );
            }
            Some(initiale) => controler_issue(cx, e, canon, &initiale, &mut suivis),
        }
    }
    signaler_debits_sans_vente(cx, source, &suivis, citees);
}

fn incoherent(cx: &mut Contexte<'_>, e: &EnregistrementScelle, detail: impl Into<String>) {
    cx.integrite(e, "PAIEMENT_INCOHERENT", "TECH-PAI-01", detail);
}

fn controler_issue(
    cx: &mut Contexte<'_>,
    e: &EnregistrementScelle,
    canon: PaiementTentativeCanonV1,
    initiale: &RefDocument,
    suivis: &mut BTreeMap<Seq, Suivi>,
) {
    let nom = &initiale.numero;
    if initiale.source_id != e.en_tete.source_id {
        incoherent(cx, e, format!("initiale {nom} d'une autre source"));
        return;
    }
    match cx.cite(&initiale.source_id, initiale.seq, &initiale.hash) {
        Err(()) => {
            incoherent(
                cx,
                e,
                format!("initiale {nom} : hash différent de celui de la chaîne"),
            );
            return;
        }
        Ok(None) if cx.attendu_dans_export(&initiale.source_id, initiale.seq) => {
            incoherent(cx, e, format!("initiale {nom} absente de sa chaîne"));
            return;
        }
        Ok(None) => {
            cx.bilan.avertissements.push(format!(
                "{} seq {} : tentative de paiement initiale {nom} antérieure au segment exporté : issue non recoupée (TECH-PAI-01)",
                e.en_tete.source_id, e.en_tete.seq
            ));
            return;
        }
        Ok(Some(_)) => {}
    }
    // Une initiale citée est toujours antérieure : le suivi la connaît déjà.
    let Some(suivi) = suivis.get_mut(&initiale.seq) else {
        incoherent(
            cx,
            e,
            format!("{nom} citée comme initiale n'est pas une tentative INITIEE antérieure"),
        );
        return;
    };
    let attendue = &suivi.canon;
    let ecarts: Vec<&str> = [
        (suivi.numero != *nom, "numéro"),
        (attendue.montant != canon.montant, "montant"),
        (attendue.sens != canon.sens, "sens"),
        (
            attendue.transaction_id != canon.transaction_id,
            "transaction",
        ),
    ]
    .into_iter()
    .filter_map(|(ecart, champ)| ecart.then_some(champ))
    .collect();
    if !ecarts.is_empty() {
        incoherent(
            cx,
            e,
            format!(
                "issue différente de son initiale {nom} : {}",
                ecarts.join(", ")
            ),
        );
        return;
    }
    if let Some((phase, autorisation)) = &suivi.issue {
        let compatible = match phase {
            // La même acceptation écrite deux fois ne change rien ; une autre serait un second débit.
            PhaseTentative::Acceptee => {
                canon.phase == PhaseTentative::Annulee
                    || (canon.phase == PhaseTentative::Acceptee
                        && *autorisation == canon.autorisation)
            }
            PhaseTentative::Annulee if suivi.acceptee => canon.phase == PhaseTentative::Annulee,
            _ => true,
        };
        if !compatible {
            let detail = format!(
                "issue {} de {nom} incompatible avec l'issue précédente {}",
                canon.phase.code(),
                phase.code()
            );
            incoherent(cx, e, detail);
        }
    }
    suivi.acceptee |= canon.phase == PhaseTentative::Acceptee;
    suivi.issue = Some((canon.phase, canon.autorisation));
}

/// Tentatives encore sans issue au moment du Z `z` (INV-11) : une fois chacune.
fn signaler_sans_issue(
    cx: &mut Contexte<'_>,
    source: &SourceId,
    z: &EnregistrementScelle,
    suivis: &mut BTreeMap<Seq, Suivi>,
) {
    for (seq, s) in suivis
        .iter_mut()
        .filter(|(_, s)| s.issue.is_none() && !s.signalee)
    {
        s.signalee = true;
        cx.bilan.avertissements.push(format!(
            "{source} seq {seq} : tentative de paiement {} de {} centimes sans issue au moment de la clôture journalière seq {} : débit éventuel du client à vérifier (TECH-PAI-01, INV-11)",
            s.numero, s.canon.montant, z.en_tete.seq
        ));
    }
}

/// Débits acceptés, non annulés, qu'aucun règlement ne cite et qu'aucun remboursement ne compense.
fn signaler_debits_sans_vente(
    cx: &mut Contexte<'_>,
    source: &SourceId,
    suivis: &BTreeMap<Seq, Suivi>,
    citees: &BTreeSet<String>,
) {
    let accepte = |s: &Suivi| matches!(s.issue, Some((PhaseTentative::Acceptee, _)));
    for (seq, s) in suivis
        .iter()
        // Les débits cités (presque tous) sont écartés d'abord : la recherche d'un remboursement
        // parcourt toutes les tentatives.
        .filter(|(_, s)| {
            accepte(s) && s.canon.sens == SensPaiement::Debit && !citees.contains(&s.numero)
        })
    {
        // Remboursement : transaction `<débit>-R<n>` de même montant.
        let prefixe = format!("{}-R", s.canon.transaction_id);
        let rembourse = suivis.values().any(|r| {
            accepte(r)
                && r.canon.sens == SensPaiement::Remboursement
                && r.canon.montant == s.canon.montant
                && r.canon.transaction_id.starts_with(&prefixe)
        });
        if !rembourse {
            cx.bilan.avertissements.push(format!(
                "{source} seq {seq} : débit {} de {} centimes accepté mais ni cité par un règlement ni remboursé dans cet export : vente non enregistrée ou coupure à justifier (TECH-PAI-01, LEG-CHAMP-04)",
                s.numero, s.canon.montant
            ));
        }
    }
}
