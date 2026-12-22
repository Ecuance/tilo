// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios fiscaux de bout en bout (MS § 13.5, CL § 17.3) : vente → scellement → Z → M →
//! exercice ; annulation et retour ; correction de règlement (annulation + ré-émission) ;
//! isolation du mode formation ; falsification détectée par le recalcul du Z.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_domain::valeurs::Quantite;
use tilo_domain::vente::{CumulRetours, DemandeRetour};
use tilo_fiscal::chaine::hash_enregistrement;
use tilo_fiscal::cloture::{
    ClotureScellee, Declenchement, Exercice, IncoherenceCloture, Niveau,
    verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::ticket::{NatureTicket, RefDocument, TypeCorrection};
use tilo_scellement::Erreur;
use tilo_scellement::moteur::{Formation, MoteurCloture, Reel};

fn invariants(v: &[IncoherenceCloture]) -> Vec<&'static str> {
    v.iter().map(|i| i.invariant).collect()
}

#[test]
fn de_la_vente_a_la_cloture_d_exercice() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));

    // J1 : deux ventes multi-taux, espèces avec rendu et CB.
    let j1 = d(2027, 1, 4);
    let v1 = vente_demo(&[reglement("ESPECES", 2000)]);
    let (c1, e1) = b.vendre(&v1, &b.contexte(j1, None));
    insta::assert_snapshot!(
        "ticket_vente_demo_canon",
        String::from_utf8(e1.canon.clone()).unwrap()
    );
    assert_eq!(c1.totaux.ttc, 1524);
    assert_eq!(c1.reglements[0].rendu, 476);
    let v2 = vente(
        vec![article("BIERE", 500, 1000, 2000)],
        &[reglement("CB", 500)],
    );
    b.vendre(&v2, &b.contexte(j1, None));
    let z1 = b.z(j1);
    assert_eq!(z1.cloture.numero_niveau, 1);
    assert_eq!(z1.cloture.agregats.ca.ttc, 2024);

    // Une vente datée d'une journée close est refusée (LEG-CLOT-05).
    let refus = b.moteur.sceller_vente(
        &b.etat,
        &v2,
        &b.contexte(j1, None),
        &b.politique,
        &b.signataires(),
    );
    assert!(matches!(refus, Err(Erreur::PeriodeClose { .. })));

    // J2 : une vente, annulation du ticket de la veille (période close).
    let j2 = d(2027, 1, 5);
    let v3 = vente(
        vec![
            article("CAFE", 250, 2000, 1000),
            article("BIERE", 500, 1000, 2000),
        ],
        &[reglement("CB", 1000)],
    );
    let (_, e3) = b.vendre(&v3, &b.contexte(j2, None));
    let r1 = RefDocument::depuis_enregistrement(&e1);
    let a1 = v1.annulation(reference_domaine(&r1)).unwrap();
    let ctx = b.contexte(
        j2,
        Some(correction(TypeCorrection::AnnulationTotale, r1, true)),
    );
    let (ca1, _) = b.vendre(&a1, &ctx);
    assert_eq!(ca1.nature, NatureTicket::Annulation);
    assert_eq!(ca1.totaux.ttc, -1524);
    let z2 = b.z(j2);
    assert_eq!(z2.cloture.agregats.ca.ttc, -524);
    assert_eq!(
        z2.cloture
            .agregats
            .compteurs
            .corrections_periodes_anterieures,
        1
    );

    // J3 : retour partiel d'un café remboursé en espèces, puis une vente.
    let j3 = d(2027, 1, 29);
    let r3 = RefDocument::depuis_enregistrement(&e3);
    let retour = v3
        .retour(
            reference_domaine(&r3),
            &[DemandeRetour {
                num: 1,
                quantite: Quantite::depuis_milliemes(1000).unwrap(),
            }],
            &CumulRetours::nouveau(),
            &[reglement("ESPECES", -250)],
            &moyens(),
        )
        .unwrap();
    let ctx = b.contexte(
        j3,
        Some(correction(TypeCorrection::RetourPartiel, r3, true)),
    );
    let (cr, _) = b.vendre(&retour, &ctx);
    assert_eq!((cr.nature, cr.totaux.ttc), (NatureTicket::Retour, -250));
    b.vendre(&vente_demo(&[reglement("CB", 1524)]), &b.contexte(j3, None));
    let z3 = b.z(j3);

    // Cascade : M de janvier juste après le dernier Z du mois.
    let m1 = b.m(j3);
    assert_eq!(m1.cloture.agregats.ca.ttc, 2024 - 524 + 1274);
    assert_eq!(b.moteur.date_close(), Some(d(2027, 1, 31)));
    let refus = b.moteur.controler_date(d(2027, 1, 30));
    assert!(matches!(refus, Err(Erreur::PeriodeClose { .. })));

    // J4 : correction de règlement (CB saisie au lieu d'espèces) = annulation + ré-émission.
    let j4 = d(2027, 2, 1);
    let v5 = vente(
        vec![article("CAFE", 250, 1000, 1000)],
        &[reglement("CB", 250)],
    );
    let (_, e5) = b.vendre(&v5, &b.contexte(j4, None));
    let r5 = RefDocument::depuis_enregistrement(&e5);
    let a5 = v5.annulation(reference_domaine(&r5)).unwrap();
    let ctx = b.contexte(
        j4,
        Some(correction(TypeCorrection::CorrectionReglement, r5, false)),
    );
    let (_, ea5) = b.vendre(&a5, &ctx);
    let v5b = vente(
        vec![article("CAFE", 250, 1000, 1000)],
        &[reglement("ESPECES", 250)],
    );
    let ctx = b.contexte(
        j4,
        Some(correction(
            TypeCorrection::Reemission,
            RefDocument::depuis_enregistrement(&ea5),
            false,
        )),
    );
    b.vendre(&v5b, &ctx);
    let z4 = b.z(j4);
    let ag = &z4.cloture.agregats;
    assert_eq!(
        ag.ca.ttc, 250,
        "CA net inchangé par la correction de règlement"
    );
    assert_eq!(ag.reglements["CB"].net, 0);
    assert_eq!(ag.reglements["ESPECES"].net, 250);
    assert_eq!(
        ag.compteurs.corrections_par_type[&TypeCorrection::CorrectionReglement].nb,
        1
    );
    assert_eq!(
        ag.compteurs.corrections_par_type[&TypeCorrection::Reemission].nb,
        1
    );
    assert_eq!(
        z4.cloture.cumuls_a_date.mois.unwrap().ttc,
        250,
        "nouveau mois"
    );
    assert_eq!(z4.cloture.cumuls_a_date.exercice.unwrap().ttc, 3024);

    // M de février, puis clôture d'exercice.
    let m2 = b.m(d(2027, 2, 28));
    let a = b.a(d(2027, 2, 28));
    assert_eq!(a.cloture.niveau, Niveau::A);

    // Grand total perpétuel : jamais remis à zéro, égal à la somme des Z, identique à tous les niveaux.
    let zs = [&z1, &z2, &z3, &z4];
    let somme_gt: i64 = zs.iter().map(|z| z.cloture.gt_periode.ttc).sum();
    assert_eq!(somme_gt, 3024);
    assert_eq!(z4.cloture.perpetuel, m2.cloture.perpetuel);
    assert_eq!(m2.cloture.perpetuel, a.cloture.perpetuel);
    assert_eq!(a.cloture.perpetuel.ttc, 3024);
    assert_eq!(a.cloture.perpetuel.abs_ttc, 2024 + 2524 + 1774 + 750);
    for paire in zs.windows(2) {
        assert!(paire[1].cloture.perpetuel.abs_ttc >= paire[0].cloture.perpetuel.abs_ttc);
    }

    // Recalcul normatif (code de tilo-verify) : aucun écart.
    let mut precedent: Option<&ClotureScellee> = None;
    for z in zs {
        assert_eq!(verifier_z(z, &b.couverts(z), precedent), vec![]);
        precedent = Some(z);
    }
    assert_eq!(
        verifier_cloture_superieure(&m1, &[z1.clone(), z2.clone(), z3.clone()], None),
        vec![]
    );
    assert_eq!(
        verifier_cloture_superieure(&m2, std::slice::from_ref(&z4), Some(&m1)),
        vec![]
    );
    assert_eq!(
        verifier_cloture_superieure(&a, &[m1.clone(), m2.clone()], None),
        vec![]
    );
    // Une M qui omet un Z est détectée (INV-CLO-07/08).
    let omis = verifier_cloture_superieure(&m1, &[z1.clone(), z3.clone()], None);
    assert!(invariants(&omis).contains(&"INV-CLO-08"));
    let rapport = b.verifier_chaine(&b.enregistrements);
    assert!(rapport.est_valide(), "{:?}", rapport.anomalies);

    // Après l'exercice : nouvelle journée refusée tant que l'exercice suivant n'est pas ouvert.
    assert!(b.moteur.controler_date(d(2027, 3, 1)).is_err());
    b.moteur
        .ouvrir_exercice(Exercice {
            id: "2028".to_owned(),
            debut: d(2027, 3, 1),
            fin: d(2028, 2, 29),
        })
        .unwrap();
    b.moteur.controler_date(d(2027, 3, 1)).unwrap();
    assert!(matches!(
        b.moteur.controler_date(d(2027, 2, 28)),
        Err(Erreur::PeriodeClose { .. })
    ));
}

// TECH-CLOT-01, LEG-CLOT-01 : ordre J, M, A imposé.
#[test]
fn regles_de_cloture() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let ctx = b.ctx_cloture(j1, Declenchement::Manuel);
    assert!(matches!(
        b.moteur.preparer_z(&b.etat, j1, &ctx),
        Err(Erreur::AucuneActivite)
    ));
    b.vendre(&vente_demo(&[reglement("CB", 1524)]), &b.contexte(j1, None));
    // Z du lendemain alors que la veille n'est pas clôturée : refusé.
    assert!(matches!(
        b.moteur.preparer_z(&b.etat, d(2027, 1, 5), &ctx),
        Err(Erreur::JourneeEnRetard { .. })
    ));
    // M avant le Z (cascade non immédiate) : refusée.
    assert!(matches!(
        b.moteur.preparer_m(&b.etat, &ctx),
        Err(Erreur::CascadeNonImmediate)
    ));
    b.z(j1);
    // Vente de février sans M de janvier : refusée (LEG-CLOT-01).
    let refus = b.moteur.controler_date(d(2027, 2, 2));
    assert!(matches!(refus, Err(Erreur::InferieureManquante(_))));
    // Clôture d'exercice sans toutes les M : refusée.
    assert!(matches!(
        b.moteur.preparer_a(&b.etat, &ctx),
        Err(Erreur::InferieureManquante(_))
    ));
    b.m(d(2027, 1, 31));
    // M « vide » de février (aucune activité), puis A.
    let m2 = b.m(d(2027, 2, 28));
    assert_eq!(m2.cloture.agregats.ca.ttc, 0);
    assert_eq!(m2.cloture.inclusions.as_ref().unwrap().0.len(), 0);
    assert_eq!(m2.cloture.perpetuel.ttc, 1524, "perpétuel reporté");
    b.a(d(2027, 2, 28));
    // Chaîne désynchronisée : l'état ne correspond plus au moteur.
    let autre = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    assert!(matches!(
        b.moteur.preparer_m(&autre.etat, &ctx),
        Err(Erreur::ChaineDesynchronisee)
    ));
}

#[test]
fn falsification_d_un_ticket_detectee_par_le_recalcul_du_z() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    b.vendre(
        &vente_demo(&[reglement("ESPECES", 2000)]),
        &b.contexte(j1, None),
    );
    let v2 = vente(
        vec![article("BIERE", 500, 1000, 2000)],
        &[reglement("CB", 500)],
    );
    b.vendre(&v2, &b.contexte(j1, None));
    let z = b.z(j1);
    let couverts = b.couverts(&z);
    assert_eq!(verifier_z(&z, &couverts, None), vec![]);

    // (a) Canon remplacé par un ticket cohérent mais moins cher, hash laissé tel quel.
    let faux = vente(
        vec![article("BIERE", 300, 1000, 2000)],
        &[reglement("CB", 300)],
    );
    let faux_canon = tilo_scellement::conversion::ticket_canon(&faux, &b.contexte(j1, None))
        .unwrap()
        .canoniser()
        .unwrap();
    let mut altere = couverts.clone();
    altere[1].canon = faux_canon.clone();
    let ecarts = invariants(&verifier_z(&z, &altere, None));
    assert!(ecarts.contains(&"INV-CLO-01"), "{ecarts:?}");
    let mut chaine = b.enregistrements.clone();
    chaine[1].canon = faux_canon;
    assert!(!b.verifier_chaine(&chaine).est_valide());

    // (b) Le faussaire recalcule aussi le hash : la racine de Merkle et hash_fin du Z trahissent.
    altere[1].hash = hash_enregistrement(&altere[1].en_tete, &altere[1].canon).unwrap();
    let ecarts = invariants(&verifier_z(&z, &altere, None));
    assert!(ecarts.contains(&"INV-CLO-03"), "{ecarts:?}");
    assert!(ecarts.contains(&"INV-CLO-01"), "{ecarts:?}");

    // (c) Ticket supprimé de l'intervalle : couverture incohérente.
    let ecarts = invariants(&verifier_z(&z, &couverts[..1], None));
    assert!(ecarts.contains(&"INV-CLO-02"), "{ecarts:?}");

    // (d) Z altéré : perpétuel remis à zéro, total modifié.
    let mut zf = z.clone();
    zf.cloture.perpetuel.ttc = 0;
    assert!(invariants(&verifier_z(&zf, &couverts, None)).contains(&"INV-CLO-04"));
    let mut zf = z.clone();
    zf.cloture.agregats.ca.ttc += 100;
    assert!(invariants(&verifier_z(&zf, &couverts, None)).contains(&"INV-CLO-01"));
}

#[test]
fn isolation_du_mode_formation() {
    let j1 = d(2027, 1, 4);
    let mut reel = Banc::<Reel>::nouveau("P-E01-P01", j1);
    let mut formation = Banc::<Formation>::nouveau("F-E01-P01", j1);
    let mut temoin = Banc::<Reel>::nouveau("P-E01-P02", j1);

    // Le mode est un paramètre de type : un moteur réel refuse une source F-* et réciproquement.
    let params = |b: &Banc<Reel>| b.moteur.exercice().clone();
    let _ = params(&reel);
    assert!(matches!(
        MoteurCloture::<Reel>::nouveau(formation.source.clone(), parametres()),
        Err(Erreur::ModeIncompatible(_))
    ));
    assert!(matches!(
        MoteurCloture::<Formation>::nouveau(reel.source.clone(), parametres()),
        Err(Erreur::ModeIncompatible(_))
    ));

    let v = vente_demo(&[reglement("CB", 1524)]);
    reel.vendre(&v, &reel.contexte(j1, None));
    temoin.vendre(&v, &temoin.contexte(j1, None));
    let (cf, ef) = formation.vendre(
        &vente_demo(&[reglement("ESPECES", 5000)]),
        &formation.contexte(j1, None),
    );
    formation.vendre(&v, &formation.contexte(j1, None));
    assert_eq!(cf.mode, Mode::Formation);

    // Un ticket de formation ne peut être ni scellé dans la chaîne réelle ni observé par son moteur.
    let ctx_f = formation.contexte(j1, None);
    assert!(
        reel.moteur
            .sceller_vente(&reel.etat, &v, &ctx_f, &reel.politique, &reel.signataires())
            .is_err()
    );
    assert!(reel.moteur.observer(&ef).is_err());

    let zr = reel.z(j1);
    let zt = temoin.z(j1);
    let zf = formation.z(j1);
    assert_eq!(zf.cloture.mode, Mode::Formation);
    assert_eq!(zf.cloture.agregats.ca.ttc, 1524 * 2);
    // Totaux réels identiques à ceux d'un poste sans aucune activité de formation.
    assert_eq!(zr.cloture.agregats, zt.cloture.agregats);
    assert_eq!(zr.cloture.perpetuel.ttc, 1524);

    // Un enregistrement de formation injecté dans la couverture d'un Z réel est détecté.
    let mut couverts = reel.couverts(&zr);
    couverts.push(ef);
    let ecarts = invariants(&verifier_z(&zr, &couverts, None));
    assert!(ecarts.contains(&"INV-CLO-02"), "{ecarts:?}");
    // Une clôture de formation présentée comme réelle est refusée (mode ≠ source).
    let mut usurpee = zf.clone();
    usurpee.cloture.mode = Mode::Reel;
    let ecarts = invariants(&verifier_z(&usurpee, &formation.couverts(&zf), None));
    assert!(ecarts.contains(&"INV-CLO-13"), "{ecarts:?}");
    assert_eq!(verifier_z(&zf, &formation.couverts(&zf), None), vec![]);
    assert!(
        formation
            .verifier_chaine(&formation.enregistrements)
            .est_valide()
    );
}

fn parametres() -> tilo_scellement::moteur::ParametresMoteur {
    tilo_scellement::moteur::ParametresMoteur {
        etablissement: etablissement(),
        exercice: exercice(),
        mise_en_service: d(2027, 1, 4),
        parametres: tilo_fiscal::cloture::ParametresCloture {
            fuseau: "Europe/Paris".to_owned(),
            heure_coupure: "04:00".to_owned(),
            version_param: 1,
        },
    }
}
