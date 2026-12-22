// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Recoupement des tentatives de paiement avec leur initiale, leurs issues et les règlements
//! (TECH-PAI-01, MS § 6.4, INV-11, LEG-CHAMP-04) : un historique que les applications produisent
//! légitimement (coupure, acceptation tardive, annulation, remboursement) n'est jamais « altéré ».
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;

use commun::*;
use tilo_domain::reglement::ReglementSaisi;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::controle::{
    BilanControle, ChaineControlee, EntreeControle, GraviteControle, controler,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::RefOperateur;
use tilo_fiscal::numerotation::Seq;
use tilo_fiscal::paiement::{
    PaiementTentativeCanonV1, PhaseTentative, SensPaiement, TerminalRef, reference_tentative,
};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::RefDocument;
use tilo_scellement::moteur::Reel;

use PhaseTentative::{Abandonnee, Acceptee, Annulee, Inconnue, Initiee, Refusee};

type B = Banc<Reel>;

fn banc() -> B {
    B::nouveau("P-E01-P01", d(2027, 1, 4))
}

fn canon(b: &B, phase: PhaseTentative, tx: &str, montant: i64) -> PaiementTentativeCanonV1 {
    let date = d(2027, 1, 4);
    PaiementTentativeCanonV1 {
        mode: Mode::Reel,
        etablissement: etablissement(),
        poste: b.source.clone(),
        libelle_poste: "Caisse 1".to_owned(),
        operateur: RefOperateur {
            id: "OP-1".to_owned(),
            nom_affiche: "Alice".to_owned(),
        },
        horodatage: h(date, 10),
        tz_min: 60,
        date_metier: date,
        phase,
        sens: SensPaiement::Debit,
        moyen: "CB".to_owned(),
        montant,
        terminal: TerminalRef {
            code: "TPE1".to_owned(),
            protocole: "SIMULE".to_owned(),
            mode_test: false,
        },
        transaction_id: tx.to_owned(),
        commande: None,
        initiale: None,
        autorisation: (phase == Acceptee).then(|| "A1".to_owned()),
        code_reponse: None,
        carte: None,
        motif: matches!(phase, Inconnue | Abandonnee).then(|| "TPE injoignable".to_owned()),
        version_logicielle: version(),
    }
}

fn sceller(b: &mut B, c: &PaiementTentativeCanonV1) -> EnregistrementScelle {
    let enr = c.sceller(&b.etat, &b.politique, &b.signataires()).unwrap();
    b.valider(enr)
}

fn initiee(b: &mut B, tx: &str, montant: i64) -> RefDocument {
    let c = canon(b, Initiee, tx, montant);
    reference_tentative(&sceller(b, &c))
}

/// Issue conforme de la tentative `i`.
fn issue(b: &mut B, i: &RefDocument, phase: PhaseTentative, tx: &str, montant: i64) {
    let c = PaiementTentativeCanonV1 {
        initiale: Some(i.clone()),
        ..canon(b, phase, tx, montant)
    };
    sceller(b, &c);
}

/// Ticket réglé par carte ; `tentative` : tentative citée par le règlement.
fn vendre(b: &mut B, montant: i64, tentative: Option<&RefDocument>) {
    vendre_le(b, d(2027, 1, 4), montant, tentative);
}

fn vendre_le(b: &mut B, date: DateMetier, montant: i64, tentative: Option<&RefDocument>) {
    let r = ReglementSaisi {
        ref_externe: tentative.map(|t| format!("AUT:A1 TENT:{}", t.numero)),
        ..reglement("CB", montant)
    };
    let ctx = b.contexte(date, None);
    b.vendre(
        &vente(vec![article("BIERE", montant, 1000, 2000)], &[r]),
        &ctx,
    );
}

fn controle_depuis(b: &B, debut: usize) -> BilanControle {
    let entree = EntreeControle {
        chaines: BTreeMap::from([(
            b.source.clone(),
            ChaineControlee {
                enregistrements: &b.enregistrements[debut..],
                depuis_genese: debut == 0,
            },
        )]),
        ..EntreeControle::default()
    };
    let mut bilan = controler(&entree);
    // Le banc n'écrit pas les miroirs JET.
    bilan.anomalies.retain(|a| a.code != "MIROIR_ABSENT");
    bilan
}

fn controle(b: &B) -> BilanControle {
    controle_depuis(b, 0)
}

fn sain(b: &B) {
    let c = controle(b);
    assert!(c.anomalies.is_empty(), "{:?}", c.anomalies);
    assert!(c.avertissements.is_empty(), "{:?}", c.avertissements);
}

fn altere(b: &B, extrait: &str) {
    let c = controle(b);
    assert!(
        c.anomalies.iter().any(|a| a.code == "PAIEMENT_INCOHERENT"
            && a.gravite == GraviteControle::Integrite
            && a.detail.contains(extrait)),
        "{extrait} : {:?}",
        c.anomalies
    );
}

fn averti(b: &B, extrait: &str) {
    let c = controle(b);
    assert!(c.anomalies.is_empty(), "{:?}", c.anomalies);
    assert_eq!(
        c.avertissements
            .iter()
            .filter(|a| a.contains(extrait))
            .count(),
        1,
        "{extrait} : {:?}",
        c.avertissements
    );
}

/// Historiques légitimes : aucun constat.
#[test]
fn historiques_sains_sans_constat() {
    let mut b = banc();
    // Paiement ordinaire.
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Acceptee, "TX1", 500);
    vendre(&mut b, 500, Some(&i));
    // Acceptation tardive après une issue inconnue (D-FON-16), puis vente.
    let i = initiee(&mut b, "TX2", 700);
    issue(&mut b, &i, Inconnue, "TX2", 700);
    issue(&mut b, &i, Acceptee, "TX2", 700);
    vendre(&mut b, 700, Some(&i));
    // Acceptation tardive après un refus (poste virtuel).
    let i = initiee(&mut b, "TX3", 300);
    issue(&mut b, &i, Refusee, "TX3", 300);
    issue(&mut b, &i, Acceptee, "TX3", 300);
    vendre(&mut b, 300, Some(&i));
    // Annulation d'une acceptée, refus, abandon, issue restée inconnue.
    let i = initiee(&mut b, "TX4", 900);
    issue(&mut b, &i, Acceptee, "TX4", 900);
    issue(&mut b, &i, Annulee, "TX4", 900);
    for (tx, phase) in [("TX5", Refusee), ("TX6", Abandonnee), ("TX7", Inconnue)] {
        let i = initiee(&mut b, tx, 100);
        issue(&mut b, &i, phase, tx, 100);
    }
    b.z(d(2027, 1, 4));
    sain(&b);
}

/// Débit accepté sans vente, remboursé ensuite (`<transaction>-R<n>`) : rien à signaler.
#[test]
fn debit_sans_vente_rembourse() {
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Acceptee, "TX1", 500);
    averti(&b, "ni cité par un règlement ni remboursé");
    let r = PaiementTentativeCanonV1 {
        sens: SensPaiement::Remboursement,
        ..canon(&b, Initiee, "TX1-R1", 500)
    };
    let ri = reference_tentative(&sceller(&mut b, &r));
    let ra = PaiementTentativeCanonV1 {
        sens: SensPaiement::Remboursement,
        initiale: Some(ri),
        ..canon(&b, Acceptee, "TX1-R1", 500)
    };
    sceller(&mut b, &ra);
    sain(&b);
}

/// Un débit accepté sans règlement qui le cite est visible, sans être une altération.
#[test]
fn debit_accepte_sans_vente_averti() {
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 5000);
    issue(&mut b, &i, Acceptee, "TX1", 5000);
    vendre(&mut b, 5000, None);
    averti(&b, "ni cité par un règlement ni remboursé");
}

/// Une tentative sans issue au moment du Z est signalée une seule fois (INV-11).
#[test]
fn initiee_sans_issue_avant_un_z_avertie() {
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 700);
    // Avant tout Z : la réconciliation peut encore avoir lieu.
    sain(&b);
    b.z(d(2027, 1, 4));
    averti(&b, "sans issue");
    vendre_le(&mut b, d(2027, 1, 5), 200, None);
    b.z(d(2027, 1, 5));
    averti(&b, "sans issue");
    issue(&mut b, &i, Refusee, "TX1", 700);
    averti(&b, "sans issue");
}

/// Initiale citée absente, de hash, de montant, de sens ou de transaction différents.
#[test]
fn issue_sans_initiale_conforme_alteree() {
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    let absente = RefDocument {
        seq: Seq::depuis_lecture(99).unwrap(),
        ..i.clone()
    };
    issue(&mut b, &absente, Refusee, "TX1", 500);
    altere(&b, "absente");

    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    let hash = RefDocument {
        hash: tilo_fiscal::hachage::sha512(b"autre"),
        ..i.clone()
    };
    issue(&mut b, &hash, Refusee, "TX1", 500);
    altere(&b, "hash");

    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Refusee, "TX1", 9900);
    altere(&b, "montant");

    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Refusee, "TX2", 500);
    altere(&b, "transaction");

    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    let c = PaiementTentativeCanonV1 {
        sens: SensPaiement::Remboursement,
        initiale: Some(i),
        ..canon(&b, Refusee, "TX1", 500)
    };
    sceller(&mut b, &c);
    altere(&b, "sens");

    // L'initiale citée est elle-même une issue.
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Refusee, "TX1", 500);
    let fausse = reference_tentative(b.enregistrements.last().unwrap());
    issue(&mut b, &fausse, Refusee, "TX1", 500);
    altere(&b, "INITIEE");
}

/// Issues incompatibles : une acceptée ne peut plus qu'être annulée.
#[test]
fn issues_incompatibles_alterees() {
    for suite in [
        &[Acceptee, Refusee][..],
        &[Acceptee, Inconnue],
        &[Acceptee, Abandonnee],
        &[Acceptee, Annulee, Acceptee],
    ] {
        let mut b = banc();
        let i = initiee(&mut b, "TX1", 500);
        for phase in suite {
            issue(&mut b, &i, *phase, "TX1", 500);
        }
        altere(&b, "incompatible");
    }
}

/// Segment repris (archive d'exercice suivante) : une initiale antérieure n'est pas une altération.
#[test]
fn initiale_anterieure_au_segment() {
    let mut b = banc();
    let i = initiee(&mut b, "TX1", 500);
    issue(&mut b, &i, Inconnue, "TX1", 500);
    let c = controle_depuis(&b, 1);
    assert!(c.anomalies.is_empty(), "{:?}", c.anomalies);
    assert_eq!(c.avertissements.len(), 1, "{:?}", c.avertissements);
    assert!(c.avertissements[0].contains("antérieure au segment"));
}
