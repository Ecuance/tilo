// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios fiscaux du paiement par carte au TPE intégré (F-PAI-04 ; MS § 3.4.4, § 6.4 ;
//! TECH-PAI-01 ; D-INT-01, D-INT-02) : tentative INITIEE scellée avant l'envoi, issue scellée,
//! règlement qui cite la tentative acceptée, coupure après débit sans double débit et
//! réconciliation (JET RECONCILIATION_PAIEMENT), reprise après redémarrage, annulation, refus,
//! mode formation isolé (TPE réel jamais sollicité), TPE autonome sans intégration.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::Arc;
use std::time::Duration;

use commun::*;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::paiement::{PaiementTentativeCanonV1, PhaseTentative, contient_numero_carte};
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_poste_noyau::ipc::{AutorisationDto, ReglementDto, Reponse, Requete};
use tilo_poste_noyau::ipc_tpe::{ActionTpe, StatutPaiementCarte};
use tilo_poste_noyau::tpe::{ReglagesReprise, Scenario, TpeSimule};
use tilo_poste_noyau::{ErreurNoyau, PosteNoyau};

const VITE: ReglagesReprise = ReglagesReprise {
    interrogations: 2,
    pause: Duration::ZERO,
};

fn cb_ref(montant: i64, reference: &str) -> ReglementDto {
    ReglementDto {
        moyen: "CB".to_owned(),
        montant,
        ref_externe: Some(reference.to_owned()),
    }
}

fn poste_avec_tpe(b: &Banc) -> (PosteNoyau, Arc<TpeSimule>) {
    let p = b.demarrer();
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    p.brancher_tpe(tpe.clone()).unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    (p, tpe)
}

fn tentatives(b: &Banc) -> Vec<PaiementTentativeCanonV1> {
    b.relire(POSTE)
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::PAIEMENT_TENTATIVE)
        .map(|e| PaiementTentativeCanonV1::depuis_enregistrement(e).unwrap())
        .collect()
}

#[test]
fn vente_cb_acceptee_cite_la_tentative_et_ne_peut_servir_deux_fois() {
    let b = Banc::nouveau();
    let (p, tpe) = poste_avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap(); // 5,00 €
    // Règlement CB saisi sans passer par le TPE : refusé quand le TPE est intégré.
    assert!(matches!(p.valider(&[cb(500)]), Err(ErreurNoyau::Metier(_))));
    // Montant supérieur au reste dû : refusé avant tout envoi.
    assert!(matches!(
        p.payer_carte(600, None, false),
        Err(ErreurNoyau::Metier(_))
    ));
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Accepte);
    let reference = v.reference_reglement.clone().unwrap();
    assert!(reference.contains("TENT:") && reference.starts_with("AUT:"));
    assert!(v.ticket_cb.iter().all(|l| !contient_numero_carte(l)));
    let t = p.valider(&[cb_ref(500, &reference)]).unwrap();
    assert_eq!(t.totaux.ttc, 500);
    // La même tentative ne peut pas payer un second ticket.
    p.ajouter_ligne("CAFE", 2000).unwrap();
    assert!(matches!(
        p.valider(&[cb_ref(500, &reference)]),
        Err(ErreurNoyau::Metier(_))
    ));
    p.abandonner_panier("TEST").unwrap();
    assert_eq!(tpe.debits().len(), 1);
    p.arreter().unwrap();
    drop(p);
    let ts = tentatives(&b);
    let phases: Vec<_> = ts.iter().map(|t| t.phase).collect();
    assert_eq!(
        phases,
        vec![PhaseTentative::Initiee, PhaseTentative::Acceptee]
    );
    // L'issue cite la tentative initiale ; carte : quatre derniers chiffres seulement.
    assert!(ts[1].initiale.is_some() && ts[1].autorisation.is_some());
    let carte = ts[1].carte.as_ref().unwrap();
    assert_eq!(carte.quatre_derniers.as_ref().map(String::len), Some(4));
    // Le ticket porte la référence (autorisation + tentative).
    let enrs = b.relire(POSTE);
    let ticket = enrs
        .iter()
        .find(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .map(|e| TicketCanonV1::depuis_enregistrement(e).unwrap())
        .unwrap();
    assert_eq!(
        ticket.reglements[0].ref_externe.as_deref(),
        Some(reference.as_str())
    );
    verifier_miroirs(&enrs);
}

#[test]
fn refus_et_annulation_client_scelles() {
    let b = Banc::nouveau();
    let (p, tpe) = poste_avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    tpe.programmer(Scenario::Refuser {
        code: "51".to_owned(),
    });
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Refuse);
    assert!(v.reference_reglement.is_none());
    tpe.programmer(Scenario::AnnulerClient);
    assert_eq!(
        p.payer_carte(500, None, false).unwrap().statut,
        StatutPaiementCarte::Annule
    );
    // Nouvel essai accepté, puis vente.
    let v = p.payer_carte(500, None, false).unwrap();
    p.valider(&[cb_ref(500, &v.reference_reglement.unwrap())])
        .unwrap();
    p.arreter().unwrap();
    drop(p);
    let phases: Vec<_> = tentatives(&b).iter().map(|t| t.phase).collect();
    assert_eq!(
        phases,
        vec![
            PhaseTentative::Initiee,
            PhaseTentative::Refusee,
            PhaseTentative::Initiee,
            PhaseTentative::Annulee,
            PhaseTentative::Initiee,
            PhaseTentative::Acceptee,
        ]
    );
}

#[test]
fn coupure_apres_debit_tpe_muet_puis_reprise_apres_redemarrage_sans_double_debit() {
    let b = Banc::nouveau();
    let (p, tpe) = poste_avec_tpe(&b);
    p.ajouter_ligne("BIERE", 1000).unwrap(); // 5,00 €
    tpe.programmer(Scenario::CoupureApresDebit);
    tpe.panne_interrogation(10);
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Incertain);
    // Tentative en suspens : listée, aucun second envoi avant la réconciliation.
    assert!(matches!(
        p.payer_carte(500, None, false),
        Err(ErreurNoyau::Interdit(_))
    ));
    let etat = p.action_tpe(ActionTpe::Etat).unwrap();
    assert_eq!(etat.tentatives.len(), 1);
    assert_eq!(etat.tentatives[0].phase, "INITIEE");
    // Arrêt (coupure de courant) puis redémarrage : la tentative est retrouvée dans la chaîne.
    p.abandonner_panier("COUPURE").unwrap();
    p.arreter().unwrap();
    drop(p);
    let p = b.demarrer();
    p.brancher_tpe(tpe.clone()).unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
    p.connecter("OP-1", "1234").unwrap();
    let etat = p.action_tpe(ActionTpe::Etat).unwrap();
    assert_eq!(etat.tentatives.len(), 1);
    // Le TPE répond de nouveau : la réconciliation retrouve le débit, une seule fois.
    tpe.panne_interrogation(0);
    let r = p.action_tpe(ActionTpe::Reconcilier).unwrap();
    assert_eq!(r.reconciliations.len(), 1);
    assert_eq!(r.reconciliations[0].statut, StatutPaiementCarte::Accepte);
    assert_eq!(tpe.debits().len(), 1);
    // Paiement accepté non utilisé (panier abandonné) : annulation au TPE, scellée.
    let id = r.tentatives[0].transaction_id.clone();
    assert_eq!(r.tentatives[0].phase, "ACCEPTEE");
    let a = p
        .action_tpe(ActionTpe::Annuler { transaction_id: id })
        .unwrap();
    assert_eq!(a.paiement.unwrap().statut, StatutPaiementCarte::Annule);
    assert!(a.tentatives.is_empty());
    assert_eq!(tpe.annulees().len(), 1);
    p.arreter().unwrap();
    drop(p);
    let phases: Vec<_> = tentatives(&b).iter().map(|t| t.phase).collect();
    assert_eq!(
        phases,
        vec![
            PhaseTentative::Initiee,
            PhaseTentative::Acceptee,
            PhaseTentative::Annulee
        ]
    );
    let codes = codes_jet(&b.relire(POSTE));
    assert!(codes.iter().any(|c| c == "PERIPHERIQUE_ERREUR"));
    assert!(codes.iter().any(|c| c == "RECONCILIATION_PAIEMENT"));
}

fn accord() -> Option<AutorisationDto> {
    Some(AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "9999".to_owned(),
    })
}

#[test]
fn tpe_definitivement_muet_issue_inconnue_avec_motif() {
    let b = Banc::nouveau();
    let (p, tpe) = poste_avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    tpe.programmer(Scenario::CoupureApresDebit);
    tpe.panne_interrogation(100);
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Incertain);
    assert!(
        p.action_tpe(ActionTpe::ForcerInconnue {
            transaction_id: v.transaction_id.clone(),
            motif: " ".to_owned(),
            responsable: accord(),
        })
        .is_err()
    );
    // Un caissier seul ne libère pas le panier : le client a peut-être été débité (F-SEC-04).
    assert!(matches!(
        p.action_tpe(ActionTpe::ForcerInconnue {
            transaction_id: v.transaction_id.clone(),
            motif: "TPE en panne".to_owned(),
            responsable: None,
        }),
        Err(ErreurNoyau::Habilitation(_))
    ));
    assert!(p.valider(&[esp(500)]).is_err());
    let r = p
        .action_tpe(ActionTpe::ForcerInconnue {
            transaction_id: v.transaction_id,
            motif: "TPE en panne, relevé à contrôler".to_owned(),
            responsable: accord(),
        })
        .unwrap();
    assert!(r.tentatives.is_empty());
    // La caisse n'est pas bloquée : autre moyen de paiement.
    p.valider(&[esp(500)]).unwrap();
    p.arreter().unwrap();
    drop(p);
    let ts = tentatives(&b);
    assert_eq!(ts.last().unwrap().phase, PhaseTentative::Inconnue);
    assert!(ts.last().unwrap().motif.is_some());
    let rec: Vec<_> = jets(&b.relire(POSTE))
        .into_iter()
        .filter(|e| e.code == CodeJet::ReconciliationPaiement)
        .collect();
    assert_eq!(rec[0].responsable.as_ref().unwrap().id, "RESP-1");
}

#[test]
fn formation_tpe_simule_jamais_le_tpe_reel() {
    let b = Banc::nouveau();
    let (p, tpe) = poste_avec_tpe(&b);
    p.entrer_formation("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Accepte);
    let etat = p.action_tpe(ActionTpe::Etat).unwrap();
    assert!(etat.terminal.mode_test);
    p.valider(&[cb_ref(500, &v.reference_reglement.unwrap())])
        .unwrap();
    assert!(
        tpe.debits().is_empty(),
        "le TPE réel n'est jamais sollicité en formation"
    );
    p.arreter().unwrap();
    drop(p);
    assert!(tentatives(&b).is_empty());
    let formation: Vec<_> = b
        .relire(FORMATION)
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::PAIEMENT_TENTATIVE)
        .map(|e| PaiementTentativeCanonV1::depuis_enregistrement(e).unwrap())
        .collect();
    assert_eq!(formation.len(), 2);
    assert!(formation.iter().all(|t| t.terminal.mode_test));
}

#[test]
fn sans_tpe_integre_tpe_autonome() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    assert!(matches!(
        p.payer_carte(500, None, false),
        Err(ErreurNoyau::Configuration(_))
    ));
    // D-TPE-01 : règlement CB saisi, référence facultative.
    p.valider(&[cb(500)]).unwrap();
    // Requête IPC : terminal non intégré.
    match p
        .traiter(Requete::Tpe {
            action: ActionTpe::Etat,
        })
        .unwrap()
    {
        Reponse::Tpe(v) => assert!(!v.terminal.integre),
        autre => panic!("{autre:?}"),
    }
}
