// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Dialogue avec reprise (MS § 6.4) : envoi du montant, puis, sur coupure ou délai dépassé,
//! **interrogation** de la même transaction jusqu'à obtenir son issue. La caisse ne renvoie
//! jamais une nouvelle demande pour un même paiement tant que l'issue est incertaine : **aucun
//! double débit**. Une issue restée incertaine laisse la tentative `INITIEE` sans issue, ce qui
//! impose la réconciliation (écran de reprise, puis au redémarrage).

use std::time::Duration;

use crate::terminal::{DemandeTpe, ErreurTpe, EtatTransaction, ReponseTpe, TerminalPaiement};

/// Issue d'un paiement vue par la caisse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Réponse définitive du TPE (acceptée, refusée, annulée).
    Reponse(ReponseTpe),
    /// Le montant n'a jamais été présenté (TPE injoignable avant l'envoi, ou inconnu du TPE à
    /// l'interrogation) : aucun débit possible.
    Abandonnee {
        /// Motif.
        motif: String,
    },
    /// Issue incertaine : le TPE n'a pas pu être interrogé. Réconciliation obligatoire.
    Incertaine {
        /// Motif (dernière erreur).
        motif: String,
    },
}

/// Réglages de la reprise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReglagesReprise {
    /// Nombre d'interrogations après une coupure.
    pub interrogations: u32,
    /// Pause entre deux interrogations.
    pub pause: Duration,
}

impl Default for ReglagesReprise {
    fn default() -> Self {
        ReglagesReprise {
            interrogations: 5,
            pause: Duration::from_secs(2),
        }
    }
}

/// Envoie la demande puis, si l'issue est incertaine, interroge le TPE (même `transaction_id`).
#[must_use]
pub fn payer_avec_reprise(
    terminal: &dyn TerminalPaiement,
    demande: &DemandeTpe,
    reglages: ReglagesReprise,
) -> Issue {
    if let Err(e) = demande.valider() {
        return Issue::Abandonnee {
            motif: e.to_string(),
        };
    }
    match terminal.payer(demande).and_then(ReponseTpe::assainir) {
        Ok(r) => Issue::Reponse(r),
        Err(e) if e.rien_presente() => Issue::Abandonnee {
            motif: e.to_string(),
        },
        Err(e) => {
            tracing::warn!(erreur = %e, transaction = %demande.transaction_id, "issue incertaine : interrogation du TPE");
            interroger_jusqua_issue(terminal, &demande.transaction_id, reglages, e)
        }
    }
}

fn interroger_jusqua_issue(
    terminal: &dyn TerminalPaiement,
    transaction_id: &str,
    reglages: ReglagesReprise,
    premiere: ErreurTpe,
) -> Issue {
    let mut derniere = premiere.to_string();
    for essai in 0..reglages.interrogations {
        if essai > 0 && !reglages.pause.is_zero() {
            std::thread::sleep(reglages.pause);
        }
        match reconcilier(terminal, transaction_id) {
            Ok(Some(issue)) => return issue,
            Ok(None) => derniere = "transaction encore en cours sur le TPE".to_owned(),
            Err(e) => derniere = e.to_string(),
        }
    }
    Issue::Incertaine { motif: derniere }
}

/// Une interrogation : `Some(issue)` si le TPE connaît l'issue (ou ignore la transaction :
/// abandon sûr), `None` si la transaction est encore en cours.
pub fn reconcilier(
    terminal: &dyn TerminalPaiement,
    transaction_id: &str,
) -> Result<Option<Issue>, ErreurTpe> {
    match terminal.interroger(transaction_id)? {
        EtatTransaction::Inconnue => Ok(Some(Issue::Abandonnee {
            motif: "transaction inconnue du TPE : montant jamais présenté".to_owned(),
        })),
        EtatTransaction::EnCours => Ok(None),
        EtatTransaction::Terminee { reponse } => Ok(Some(Issue::Reponse(reponse.assainir()?))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulateur::{Scenario, TpeSimule};
    use crate::terminal::{DEVISE, SensTpe};

    fn demande(id: &str, montant: i64) -> DemandeTpe {
        DemandeTpe {
            transaction_id: id.to_owned(),
            sens: SensTpe::Debit,
            montant,
            devise: DEVISE.to_owned(),
            caisse: "01".to_owned(),
        }
    }

    const VITE: ReglagesReprise = ReglagesReprise {
        interrogations: 3,
        pause: Duration::ZERO,
    };

    #[test]
    fn coupure_apres_debit_retrouvee_sans_double_debit() {
        // MS § 6.4 : la coupure après débit est résolue par interrogation, un seul débit.
        let tpe = TpeSimule::nouveau("TPE1");
        tpe.programmer(Scenario::CoupureApresDebit);
        let issue = payer_avec_reprise(&tpe, &demande("T1", 1500), VITE);
        assert!(matches!(issue, Issue::Reponse(ReponseTpe::Acceptee { .. })));
        assert_eq!(tpe.debits(), vec![("T1".to_owned(), 1500)]);
        // Relance de la même transaction : réponse enregistrée, pas de second débit.
        let encore = payer_avec_reprise(&tpe, &demande("T1", 1500), VITE);
        assert_eq!(issue, encore);
        assert_eq!(tpe.debits().len(), 1);
    }

    #[test]
    fn coupure_avant_traitement_abandon_sur() {
        let tpe = TpeSimule::nouveau("TPE1");
        tpe.programmer(Scenario::CoupureSansTraitement);
        let issue = payer_avec_reprise(&tpe, &demande("T2", 900), VITE);
        assert!(matches!(issue, Issue::Abandonnee { .. }));
        assert!(tpe.debits().is_empty());
    }

    #[test]
    fn tpe_muet_issue_incertaine() {
        let tpe = TpeSimule::nouveau("TPE1");
        tpe.programmer(Scenario::CoupureApresDebit);
        tpe.panne_interrogation(10);
        let issue = payer_avec_reprise(&tpe, &demande("T3", 700), VITE);
        assert!(matches!(issue, Issue::Incertaine { .. }));
        // Réconciliation ultérieure : l'issue réelle est retrouvée.
        tpe.panne_interrogation(0);
        let r = reconcilier(&tpe, "T3");
        assert!(matches!(
            r,
            Ok(Some(Issue::Reponse(ReponseTpe::Acceptee { .. })))
        ));
    }

    #[test]
    fn injoignable_rien_presente() {
        let tpe = TpeSimule::nouveau("TPE1");
        tpe.programmer(Scenario::Injoignable);
        assert!(matches!(
            payer_avec_reprise(&tpe, &demande("T4", 100), VITE),
            Issue::Abandonnee { .. }
        ));
        assert!(tpe.debits().is_empty());
    }

    proptest::proptest! {
        /// Quelle que soit la suite de scénarios et de relances, une transaction n'est jamais
        /// débitée deux fois (MS § 6.4).
        #[test]
        fn jamais_de_double_debit(scenarios in proptest::collection::vec(0u8..6, 1..12), relances in 1usize..4) {
            let tpe = TpeSimule::nouveau("TPE1");
            for (i, s) in scenarios.iter().enumerate() {
                tpe.programmer(match s {
                    0 => Scenario::Accepter,
                    1 => Scenario::Refuser { code: "51".to_owned() },
                    2 => Scenario::AnnulerClient,
                    3 => Scenario::CoupureApresDebit,
                    4 => Scenario::CoupureSansTraitement,
                    _ => Scenario::Injoignable,
                });
                let d = demande(&format!("T{i}"), 100 + i64::try_from(i).unwrap_or(0));
                for _ in 0..relances {
                    let _ = payer_avec_reprise(&tpe, &d, VITE);
                }
            }
            let debits = tpe.debits();
            let mut ids: Vec<_> = debits.iter().map(|(t, _)| t.clone()).collect();
            ids.sort();
            ids.dedup();
            proptest::prop_assert_eq!(ids.len(), debits.len());
        }
    }
}
