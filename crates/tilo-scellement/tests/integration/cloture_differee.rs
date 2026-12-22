// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clôtures mensuelles et d'exercice **différées** (CL § 4.4, § 6.3) : M émise après coup quand
//! le dernier jour du mois n'a pas de Z, rattrapage de plusieurs mois (M « vides »), exercice
//! clôturé tard, vente refusée dans une période close (LEG-CLOT-05, INV-CLO-12), recalcul
//! normatif de chaque clôture (code de `tilo-verify`) et chaîne vérifiée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::cloture::{Exercice, Niveau};
use tilo_fiscal::jet::verifier_journal;
use tilo_scellement::Erreur;
use tilo_scellement::moteur::Reel;

const SOURCE: &str = "P-E01-P07";

fn vendre_ce_jour(b: &mut Banc<Reel>, date: tilo_fiscal::temps::DateMetier, pu: i64) {
    let t = vente(
        vec![article("CAFE", pu, 1000, 1000)],
        &[reglement("CB", pu)],
    );
    let ctx = b.contexte(date, None);
    b.vendre(&t, &ctx);
}

/// Émet toutes les clôtures dues avant une écriture datée de `date` (déclencheur du poste).
fn rattraper(b: &mut Banc<Reel>, date: tilo_fiscal::temps::DateMetier) -> Vec<Niveau> {
    let mut emises = Vec::new();
    while let Some(niveau) = b.moteur.cloture_due(date).unwrap() {
        match niveau {
            Niveau::M => {
                b.m(date);
            }
            Niveau::A => {
                b.a(date);
            }
            Niveau::J => unreachable!("un Z n'est jamais rattrapé automatiquement"),
        }
        emises.push(niveau);
    }
    emises
}

fn controles_finaux(b: &Banc<Reel>) {
    b.verifier_clotures();
    let rapport = b.verifier_chaine(&b.enregistrements);
    assert!(rapport.est_valide(), "{:?}", rapport.anomalies);
    assert_eq!(verifier_journal(&b.enregistrements, 120_000), vec![]);
}

#[test]
fn mois_sans_z_le_dernier_jour_m_differee() {
    let mut b = Banc::<Reel>::nouveau(SOURCE, d(2027, 1, 4));
    vendre_ce_jour(&mut b, d(2027, 1, 29), 250);
    // Opérations non clôturées : aucune M possible (ni due, ni forcée).
    assert_eq!(b.moteur.cloture_due(d(2027, 2, 1)).unwrap(), None);
    assert_eq!(b.moteur.journee_a_clore().unwrap(), Some(d(2027, 1, 29)));
    let ctx = b.ctx_cloture(d(2027, 2, 1), tilo_fiscal::cloture::Declenchement::Cascade);
    assert!(matches!(
        b.moteur.preparer_m(&b.etat, &ctx),
        Err(Erreur::CascadeNonImmediate)
    ));
    let z29 = b.z(d(2027, 1, 29));
    assert_eq!(b.moteur.journee_a_clore().unwrap(), None);
    // 30 et 31 janvier sans activité : la M n'est pas due avant la fin du mois…
    assert_eq!(b.moteur.cloture_due(d(2027, 1, 31)).unwrap(), None);
    // …un événement JET du 31 (connexion sans vente) puis du 1er février ne la bloquent pas.
    b.jet(d(2027, 1, 31));
    b.jet(d(2027, 2, 1));
    // Vente de février refusée tant que la M de janvier manque (LEG-CLOT-01).
    let t = vente(
        vec![article("CAFE", 250, 1000, 1000)],
        &[reglement("CB", 250)],
    );
    assert!(matches!(
        b.moteur.sceller_vente(
            &b.etat,
            &t,
            &b.contexte(d(2027, 2, 1), None),
            &b.politique,
            &b.signataires()
        ),
        Err(Erreur::InferieureManquante(_))
    ));
    assert_eq!(
        b.moteur.cloture_due(d(2027, 2, 1)).unwrap(),
        Some(Niveau::M)
    );
    assert_eq!(rattraper(&mut b, d(2027, 2, 1)), [Niveau::M]);
    let m1 = b.moteur.derniere(Niveau::M).unwrap().clone();
    assert_eq!(
        (m1.cloture.date_debut, m1.cloture.date_fin),
        (d(2027, 1, 1), d(2027, 1, 31))
    );
    assert_eq!(m1.cloture.gt_periode.ttc, 250);
    assert_eq!(
        m1.cloture.inclusions.as_ref().unwrap().0,
        vec![z29.inclusion()]
    );
    // Période close : le 31 janvier (sans Z) est clos par la M ; vente datée du 31 refusée.
    assert_eq!(b.moteur.date_close(), Some(d(2027, 1, 31)));
    assert!(matches!(
        b.moteur.sceller_vente(
            &b.etat,
            &t,
            &b.contexte(d(2027, 1, 31), None),
            &b.politique,
            &b.signataires()
        ),
        Err(Erreur::PeriodeClose { .. })
    ));
    // Février continue ; son premier Z couvre les JET et la M intercalés (INV-CLO-02).
    vendre_ce_jour(&mut b, d(2027, 2, 1), 300);
    let z1 = b.z(d(2027, 2, 1));
    let couverts = b.couverts(&z1);
    assert_eq!(
        couverts.first().unwrap().en_tete.seq.get(),
        z29.reference.seq.get() + 1,
        "couverture contiguë depuis le Z précédent"
    );
    assert!(couverts.iter().any(|e| e.hash == m1.reference.hash));
    assert_eq!(z1.cloture.perpetuel.ttc, 550);
    controles_finaux(&b);
}

#[test]
fn rattrapage_de_plusieurs_mois_sans_activite() {
    let exercice = Exercice {
        id: "2027".to_owned(),
        debut: d(2027, 1, 1),
        fin: d(2027, 6, 30),
    };
    let mut b = Banc::<Reel>::avec_exercice(SOURCE, d(2027, 1, 4), exercice);
    vendre_ce_jour(&mut b, d(2027, 1, 10), 400);
    b.z(d(2027, 1, 10));
    // Poste éteint jusqu'au 5 avril : M de janvier, puis M « vides » de février et mars.
    b.jet(d(2027, 4, 5));
    assert_eq!(
        rattraper(&mut b, d(2027, 4, 5)),
        [Niveau::M, Niveau::M, Niveau::M]
    );
    let ms: Vec<_> = b
        .enregistrements
        .iter()
        .filter_map(|e| tilo_fiscal::cloture::ClotureScellee::depuis_enregistrement(e).ok())
        .filter(|c| c.cloture.niveau == Niveau::M)
        .collect();
    assert_eq!(
        ms.iter()
            .map(|m| (
                m.cloture.numero_niveau,
                m.cloture.date_fin,
                m.cloture.gt_periode.ttc
            ))
            .collect::<Vec<_>>(),
        [
            (1, d(2027, 1, 31), 400),
            (2, d(2027, 2, 28), 0),
            (3, d(2027, 3, 31), 0)
        ]
    );
    assert!(ms[1].cloture.inclusions.as_ref().unwrap().0.is_empty());
    assert_eq!(
        ms[2].cloture.perpetuel.ttc, 400,
        "perpétuel reporté sur les M vides"
    );
    assert_eq!(b.moteur.cloture_due(d(2027, 4, 5)).unwrap(), None);
    assert_eq!(b.moteur.date_close(), Some(d(2027, 3, 31)));
    vendre_ce_jour(&mut b, d(2027, 4, 5), 100);
    b.z(d(2027, 4, 5));
    controles_finaux(&b);
}

#[test]
fn exercice_cloture_tard() {
    // Exercice de janvier à février 2027 ; aucune activité le 28 février.
    let mut b = Banc::<Reel>::nouveau(SOURCE, d(2027, 1, 4));
    vendre_ce_jour(&mut b, d(2027, 1, 20), 200);
    b.z(d(2027, 1, 20));
    assert_eq!(rattraper(&mut b, d(2027, 2, 10)), [Niveau::M]);
    vendre_ce_jour(&mut b, d(2027, 2, 10), 300);
    b.z(d(2027, 2, 10));
    // L'exercice n'est clos qu'à la première action de mars : M de février puis A.
    assert_eq!(b.moteur.cloture_due(d(2027, 2, 28)).unwrap(), None);
    b.jet(d(2027, 3, 3));
    assert_eq!(rattraper(&mut b, d(2027, 3, 3)), [Niveau::M, Niveau::A]);
    let a = b.moteur.derniere(Niveau::A).unwrap().clone();
    assert_eq!(a.cloture.gt_periode.ttc, 500);
    assert_eq!(a.cloture.inclusions.as_ref().unwrap().0.len(), 2);
    // Sans exercice suivant ouvert, mars reste hors exercice ; puis ouverture et vente.
    assert_eq!(b.moteur.cloture_due(d(2027, 3, 3)).unwrap(), None);
    let t = vente(
        vec![article("CAFE", 250, 1000, 1000)],
        &[reglement("CB", 250)],
    );
    assert!(matches!(
        b.moteur.sceller_vente(
            &b.etat,
            &t,
            &b.contexte(d(2027, 3, 3), None),
            &b.politique,
            &b.signataires()
        ),
        Err(Erreur::InferieureManquante(_))
    ));
    b.moteur
        .ouvrir_exercice(Exercice {
            id: "2027-2028".to_owned(),
            debut: d(2027, 3, 1),
            fin: d(2028, 2, 29),
        })
        .unwrap();
    assert_eq!(b.moteur.cloture_due(d(2027, 3, 3)).unwrap(), None);
    vendre_ce_jour(&mut b, d(2027, 3, 3), 250);
    let z = b.z(d(2027, 3, 3));
    assert_eq!(
        z.cloture.perpetuel.ttc, 750,
        "perpétuel jamais remis à zéro"
    );
    assert_eq!(
        z.cloture.cumuls_a_date.exercice.as_ref().map(|c| c.ttc),
        Some(250),
        "cumul d'exercice repart de zéro"
    );
    controles_finaux(&b);
}
