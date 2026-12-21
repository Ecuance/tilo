// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! TPE simulé complet (démonstration, tests, mode formation) : aucun débit réel.
//!
//! - **Idempotent** par `transaction_id` : une demande déjà traitée rend la réponse enregistrée,
//!   jamais un second débit (MS § 6.4) ;
//! - **scénarios** programmables (file) : acceptation, refus, annulation par le client, coupure
//!   après débit (réponse perdue), coupure sans traitement, TPE injoignable, panne
//!   d'interrogation ;
//! - **règles de montant** de démonstration (sans scénario programmé) : un montant dont les
//!   centimes valent `13` est refusé (code `51`), `66` simule une coupure après débit, `99`
//!   une annulation par le client ; sinon acceptation ;
//! - ticket CB de démonstration : quatre derniers chiffres seulement (TECH-PAI-01).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use crate::terminal::{
    CarteTpe, DemandeTpe, DescriptionTerminal, ErreurTpe, EtatTransaction, ModeLectureTpe,
    ReponseTpe, SensTpe, TerminalPaiement, TicketCb,
};

/// Plafond du sans contact simulé (50,00 €).
const PLAFOND_SANS_CONTACT: i64 = 5_000;

/// Comportement du TPE simulé pour la prochaine demande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// Accepter.
    Accepter,
    /// Refuser avec ce code.
    Refuser {
        /// Code réponse.
        code: String,
    },
    /// Annulation par le client sur le TPE.
    AnnulerClient,
    /// Débit effectué, réponse perdue (coupure après débit).
    CoupureApresDebit,
    /// Coupure après l'envoi, transaction jamais traitée.
    CoupureSansTraitement,
    /// TPE injoignable (rien présenté).
    Injoignable,
}

#[derive(Debug, Default)]
struct Etat {
    file: VecDeque<Scenario>,
    journal: BTreeMap<String, (DemandeTpe, ReponseTpe)>,
    debits: Vec<(String, i64)>,
    annulees: Vec<String>,
    autorisations: u64,
    pannes_interrogation: u32,
}

/// TPE simulé.
#[derive(Debug)]
pub struct TpeSimule {
    code: String,
    etat: Mutex<Etat>,
}

fn libelle_refus(code: &str) -> &'static str {
    match code {
        "51" => "PROVISION INSUFFISANTE",
        "54" => "CARTE EXPIREE",
        "55" => "CODE CONFIDENTIEL ERRONE",
        _ => "TRANSACTION REFUSEE",
    }
}

fn euros(centimes: i64) -> String {
    format!("{},{:02} EUR", centimes / 100, (centimes % 100).abs())
}

impl TpeSimule {
    /// TPE simulé de code `code`, sans scénario (règles de montant).
    #[must_use]
    pub fn nouveau(code: &str) -> Self {
        TpeSimule {
            code: code.to_owned(),
            etat: Mutex::new(Etat::default()),
        }
    }

    fn etat(&self) -> Result<std::sync::MutexGuard<'_, Etat>, ErreurTpe> {
        self.etat
            .lock()
            .map_err(|_| ErreurTpe::Protocole("simulateur : verrou empoisonné".to_owned()))
    }

    /// Programme le comportement d'une prochaine demande (file FIFO).
    pub fn programmer(&self, s: Scenario) {
        if let Ok(mut e) = self.etat() {
            e.file.push_back(s);
        }
    }

    /// Fait échouer les `n` prochaines interrogations (TPE muet).
    pub fn panne_interrogation(&self, n: u32) {
        if let Ok(mut e) = self.etat() {
            e.pannes_interrogation = n;
        }
    }

    /// Débits effectués `(transaction_id, centimes)`, dans l'ordre.
    #[must_use]
    pub fn debits(&self) -> Vec<(String, i64)> {
        self.etat().map(|e| e.debits.clone()).unwrap_or_default()
    }

    /// Transactions annulées après acceptation.
    #[must_use]
    pub fn annulees(&self) -> Vec<String> {
        self.etat().map(|e| e.annulees.clone()).unwrap_or_default()
    }

    fn scenario_par_montant(montant: i64) -> Scenario {
        match montant % 100 {
            13 => Scenario::Refuser {
                code: "51".to_owned(),
            },
            66 => Scenario::CoupureApresDebit,
            99 => Scenario::AnnulerClient,
            _ => Scenario::Accepter,
        }
    }

    fn carte(d: &DemandeTpe) -> CarteTpe {
        // Quatre derniers chiffres dérivés de l'identifiant (stables, démonstration).
        let somme = d
            .transaction_id
            .bytes()
            .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
        CarteTpe {
            marque: Some("CB".to_owned()),
            quatre_derniers: Some(format!("{:04}", somme % 10_000)),
            aid: Some("A0000000421010".to_owned()),
            mode_lecture: Some(if d.montant <= PLAFOND_SANS_CONTACT {
                ModeLectureTpe::SansContact
            } else {
                ModeLectureTpe::Contact
            }),
        }
    }

    fn accepter(&self, e: &mut Etat, d: &DemandeTpe) -> ReponseTpe {
        e.autorisations = e.autorisations.saturating_add(1);
        let autorisation = format!("S{:05}", e.autorisations % 100_000);
        let carte = Self::carte(d);
        let sens = match d.sens {
            SensTpe::Debit => "DEBIT",
            SensTpe::Remboursement => "CREDIT",
        };
        let lignes = vec![
            "CARTE BANCAIRE".to_owned(),
            match carte.mode_lecture {
                Some(ModeLectureTpe::SansContact) => "SANS CONTACT".to_owned(),
                _ => "CONTACT".to_owned(),
            },
            "A0000000421010".to_owned(),
            format!("TPE {} - SIMULATION", self.code),
            format!(
                "**** **** **** {}",
                carte.quatre_derniers.as_deref().unwrap_or("????")
            ),
            format!("{sens} {}", euros(d.montant)),
            format!("AUTO {autorisation}"),
            "TICKET CLIENT A CONSERVER".to_owned(),
        ];
        e.debits.push((d.transaction_id.clone(), d.montant));
        ReponseTpe::Acceptee {
            ticket: TicketCb {
                autorisation,
                code_reponse: "00".to_owned(),
                montant: d.montant,
                carte,
                lignes,
            },
        }
    }
}

impl TerminalPaiement for TpeSimule {
    fn description(&self) -> DescriptionTerminal {
        DescriptionTerminal {
            code: self.code.clone(),
            protocole: "SIMULE".to_owned(),
            mode_test: true,
        }
    }

    fn payer(&self, d: &DemandeTpe) -> Result<ReponseTpe, ErreurTpe> {
        d.valider()?;
        let mut e = self.etat()?;
        if let Some((deja, r)) = e.journal.get(&d.transaction_id) {
            // Idempotence : même transaction, même réponse ; montant différent refusé.
            if deja.montant != d.montant || deja.sens != d.sens {
                return Err(ErreurTpe::Demande(
                    "transaction déjà connue avec un autre montant".to_owned(),
                ));
            }
            return Ok(r.clone());
        }
        let s = e
            .file
            .pop_front()
            .unwrap_or_else(|| Self::scenario_par_montant(d.montant));
        let r = match s {
            Scenario::Accepter => self.accepter(&mut e, d),
            Scenario::Refuser { code } => ReponseTpe::Refusee {
                libelle: libelle_refus(&code).to_owned(),
                code,
                carte: Some(Self::carte(d)),
            },
            Scenario::AnnulerClient => ReponseTpe::Annulee {
                motif: "ANNULATION PAR LE CLIENT".to_owned(),
            },
            Scenario::CoupureApresDebit => {
                let r = self.accepter(&mut e, d);
                e.journal.insert(d.transaction_id.clone(), (d.clone(), r));
                return Err(ErreurTpe::Coupure(
                    "liaison interrompue après le débit (simulation)".to_owned(),
                ));
            }
            Scenario::CoupureSansTraitement => {
                return Err(ErreurTpe::Coupure(
                    "liaison interrompue avant traitement (simulation)".to_owned(),
                ));
            }
            Scenario::Injoignable => {
                return Err(ErreurTpe::Injoignable("TPE éteint (simulation)".to_owned()));
            }
        };
        e.journal
            .insert(d.transaction_id.clone(), (d.clone(), r.clone()));
        Ok(r)
    }

    fn interroger(&self, transaction_id: &str) -> Result<EtatTransaction, ErreurTpe> {
        let mut e = self.etat()?;
        if e.pannes_interrogation > 0 {
            e.pannes_interrogation -= 1;
            return Err(ErreurTpe::Injoignable("TPE muet (simulation)".to_owned()));
        }
        Ok(match e.journal.get(transaction_id) {
            None => EtatTransaction::Inconnue,
            Some((_, r)) => EtatTransaction::Terminee { reponse: r.clone() },
        })
    }

    fn annuler(&self, transaction_id: &str) -> Result<ReponseTpe, ErreurTpe> {
        let mut e = self.etat()?;
        let acceptee = matches!(
            e.journal.get(transaction_id),
            Some((_, ReponseTpe::Acceptee { .. }))
        );
        if !acceptee || e.annulees.iter().any(|t| t == transaction_id) {
            return Err(ErreurTpe::NonAnnulable(transaction_id.to_owned()));
        }
        e.annulees.push(transaction_id.to_owned());
        Ok(ReponseTpe::Annulee {
            motif: "ANNULATION CAISSE".to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::DEVISE;

    fn d(id: &str, montant: i64) -> DemandeTpe {
        DemandeTpe {
            transaction_id: id.to_owned(),
            sens: SensTpe::Debit,
            montant,
            devise: DEVISE.to_owned(),
            caisse: "01".to_owned(),
        }
    }

    #[test]
    fn regles_de_montant() {
        let t = TpeSimule::nouveau("T");
        assert!(matches!(
            t.payer(&d("a", 1000)),
            Ok(ReponseTpe::Acceptee { .. })
        ));
        assert!(matches!(
            t.payer(&d("b", 1013)),
            Ok(ReponseTpe::Refusee { .. })
        ));
        assert!(matches!(
            t.payer(&d("c", 1099)),
            Ok(ReponseTpe::Annulee { .. })
        ));
        assert!(matches!(t.payer(&d("e", 1066)), Err(ErreurTpe::Coupure(_))));
        assert_eq!(t.debits().len(), 2);
    }

    #[test]
    fn annulation_une_seule_fois() {
        let t = TpeSimule::nouveau("T");
        assert!(t.payer(&d("a", 500)).is_ok());
        assert!(t.annuler("a").is_ok());
        assert!(t.annuler("a").is_err());
        assert!(t.annuler("inconnue").is_err());
    }

    #[test]
    fn ticket_sans_pan() {
        let t = TpeSimule::nouveau("T");
        let r = t.payer(&d("a", 500)).map(ReponseTpe::assainir);
        assert!(matches!(r, Ok(Ok(_))));
    }
}
