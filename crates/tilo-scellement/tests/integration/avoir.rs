// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénario d'avoir (IN § 4.2, CL § 3.2) : une vente scellée est corrigée par un ticket de
//! **retour** réglé par un bon `AVOIR_EMIS`, qui la référence (source, séquence, numéro et
//! empreinte) sans jamais la modifier (contre-passation, LEG-INALT-02, TECH-STO-02) ; le bon est
//! ensuite utilisé (`AVOIR_UTILISE`) sur une nouvelle vente. Totaux du Z, compteurs de
//! corrections, grand total perpétuel et chaînage sont vérifiés par le code normatif.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_domain::catalogue::LigneResolue;
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement, ReglementSaisi};
use tilo_domain::valeurs::{BasePrix, Libelle, Quantite};
use tilo_domain::vente::{CumulRetours, DemandeRetour, Panier, TicketValide};
use tilo_fiscal::cloture::verifier_z;
use tilo_fiscal::ticket::{NatureTicket, RefDocument, TypeCorrection};
use tilo_scellement::Erreur;
use tilo_scellement::moteur::Reel;

/// Moyens du banc, plus le bon d'avoir émis (retour) et utilisé (vente).
fn moyens_avoir() -> MoyensPaiement {
    let mp = |c: &str, famille: FamilleMoyen, rendu: bool| MoyenPaiement {
        code: code(c),
        libelle: Libelle::nouveau(c).unwrap(),
        famille,
        rendu_autorise: rendu,
        remboursement_autorise: true,
        actif: true,
    };
    MoyensPaiement::nouveau(vec![
        mp("ESPECES", FamilleMoyen::Especes, true),
        mp("CB", FamilleMoyen::Electronique, false),
        mp("AVOIR_EMIS", FamilleMoyen::Bon, false),
        mp("AVOIR_UTILISE", FamilleMoyen::Bon, false),
    ])
    .unwrap()
}

fn vente_avoir(lignes: Vec<LigneResolue>, reglements: &[ReglementSaisi]) -> TicketValide {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    for l in lignes {
        p.ajouter(l).unwrap();
    }
    p.valider(reglements, &moyens_avoir()).unwrap()
}

fn retour_biere(v: &TicketValide, r: &RefDocument, cumul: &CumulRetours) -> TicketValide {
    v.retour(
        reference_domaine(r),
        &[DemandeRetour {
            num: 2,
            quantite: Quantite::depuis_milliemes(1000).unwrap(),
        }],
        cumul,
        &[reglement("AVOIR_EMIS", -500)],
        &moyens_avoir(),
    )
    .unwrap()
}

#[test]
fn vente_puis_avoir_qui_la_reference() {
    let j1 = d(2027, 1, 4);
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", j1);

    // Vente : 2 cafés (10 %) + 1 bière (20 %) = 10,00 € TTC, réglée par CB.
    let v1 = vente_avoir(
        vec![
            article("CAFE", 250, 2000, 1000),
            article("BIERE", 500, 1000, 2000),
        ],
        &[reglement("CB", 1000)],
    );
    let (c1, e1) = b.vendre(&v1, &b.contexte(j1, None));
    assert_eq!((c1.nature, c1.totaux.ttc), (NatureTicket::Vente, 1000));
    let e1_avant = e1.clone();

    // Avoir : retour de la bière, réglé par un bon d'avoir (règlement négatif).
    let r1 = RefDocument::depuis_enregistrement(&e1);
    let avoir = retour_biere(&v1, &r1, &CumulRetours::nouveau());
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::RetourPartiel, r1.clone(), false)),
    );
    let (ca, ea) = b.vendre(&avoir, &ctx);
    assert_eq!((ca.nature, ca.totaux.ttc), (NatureTicket::Retour, -500));
    assert_eq!(ca.reglements.len(), 1);
    assert_eq!(
        (ca.reglements[0].moyen.as_str(), ca.reglements[0].montant),
        ("AVOIR_EMIS", -500)
    );
    // La correction référence l'original par sa source, sa séquence et son empreinte.
    let origine = &ca.correction.as_ref().unwrap().origine;
    assert_eq!(origine, &r1);
    assert_eq!(origine.hash, e1.hash);
    // Lignes liées à l'original (ref_num), quantités négatives, PU et taux recopiés.
    assert_eq!(ca.lignes.len(), 1);
    assert_eq!(ca.lignes[0].ref_num, Some(2));
    assert!(ca.lignes[0].quantite_milli < 0);
    assert_eq!(ca.lignes[0].pu, c1.lignes[1].pu);
    // L'original n'est jamais modifié (ajout seul, LEG-INALT-01) : seule la chaîne avance.
    assert_eq!(b.enregistrements[0], e1_avant);
    assert_eq!(ea.en_tete.seq, e1.en_tete.seq.succ().unwrap());

    // Un retour n'est pas annulable (seule une vente s'annule) et l'original ne peut pas être
    // rendu deux fois : la contre-passation au-delà du vendu est refusée au scellement
    // (INV-INALT-06).
    assert!(avoir.annulation(reference_domaine(&r1)).is_err());
    let doublon = retour_biere(&v1, &r1, &CumulRetours::nouveau());
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::RetourPartiel, r1.clone(), false)),
    );
    assert!(matches!(
        b.moteur
            .sceller_vente(&b.etat, &doublon, &ctx, &b.politique, &b.signataires()),
        Err(Erreur::Cumul(_))
    ));
    // Une référence dont l'empreinte ne correspond pas à l'original est refusée (INV-INALT-05).
    let mut faux = r1.clone();
    faux.hash = ea.hash;
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::RetourPartiel, faux, false)),
    );
    let avoir2 = v1
        .retour(
            reference_domaine(&r1),
            &[DemandeRetour {
                num: 1,
                quantite: Quantite::depuis_milliemes(1000).unwrap(),
            }],
            &CumulRetours::nouveau(),
            &[reglement("AVOIR_EMIS", -250)],
            &moyens_avoir(),
        )
        .unwrap();
    assert!(matches!(
        b.moteur
            .sceller_vente(&b.etat, &avoir2, &ctx, &b.politique, &b.signataires()),
        Err(Erreur::Cumul(_))
    ));

    // Utilisation du bon : nouvelle vente de 7,50 € réglée par l'avoir (5,00 €) et CB.
    let v2 = vente_avoir(
        vec![
            article("BIERE", 500, 1000, 2000),
            article("CAFE", 250, 1000, 1000),
        ],
        &[reglement("AVOIR_UTILISE", 500), reglement("CB", 250)],
    );
    let (c2, _) = b.vendre(&v2, &b.contexte(j1, None));
    assert_eq!(c2.totaux.ttc, 750);

    // Z : CA net, natures, moyens et compteurs de corrections cohérents.
    let z = b.z(j1);
    let ag = &z.cloture.agregats;
    assert_eq!(ag.ca.ttc, 1000 - 500 + 750);
    assert_eq!(ag.natures[&NatureTicket::Vente].nb, 2);
    assert_eq!(ag.natures[&NatureTicket::Vente].montants.ttc, 1750);
    assert_eq!(ag.natures[&NatureTicket::Retour].nb, 1);
    assert_eq!(ag.natures[&NatureTicket::Retour].montants.ttc, -500);
    assert_eq!(ag.natures[&NatureTicket::Annulation].nb, 0);
    assert_eq!(ag.reglements["CB"].net, 1250);
    assert_eq!(ag.reglements["AVOIR_EMIS"].net, -500);
    assert_eq!(ag.reglements["AVOIR_UTILISE"].net, 500);
    let somme_moyens: i64 = ag.reglements.values().map(|r| r.net).sum();
    assert_eq!(somme_moyens, ag.ca.ttc, "Σ moyens = CA");
    let rp = ag.compteurs.corrections_par_type[&TypeCorrection::RetourPartiel];
    assert_eq!((rp.nb, rp.ttc), (1, -500));
    assert_eq!(ag.compteurs.corrections_periodes_anterieures, 0);
    // TVA : la bière retournée sort de la base à 20 %.
    let tva20 = &ag.tva[&2000];
    let tva10 = &ag.tva[&1000];
    assert_eq!(tva20.ttc, 500);
    assert_eq!(tva10.ttc, 750);
    assert_eq!(tva20.ttc + tva10.ttc, ag.ca.ttc);

    // Grand total perpétuel : signé (net des corrections), valeurs absolues non décroissantes.
    assert_eq!(z.cloture.perpetuel.ttc, 1250);
    assert_eq!(z.cloture.perpetuel.abs_ttc, 1000 + 500 + 750);
    assert_eq!(z.cloture.gt_periode.ttc, 1250);

    // Recalcul normatif (code de tilo-verify) et chaînage : aucun écart.
    assert_eq!(verifier_z(&z, &b.couverts(&z), None), vec![]);
    b.verifier_clotures();
    let rapport = b.verifier_chaine(&b.enregistrements);
    assert!(rapport.est_valide(), "{:?}", rapport.anomalies);

    // Falsification de l'avoir (montant du bon) : chaîne invalide.
    let mut chaine = b.enregistrements.clone();
    let faux_avoir = tilo_scellement::conversion::ticket_canon(
        &v1.retour(
            reference_domaine(&r1),
            &[DemandeRetour {
                num: 1,
                quantite: Quantite::depuis_milliemes(1000).unwrap(),
            }],
            &CumulRetours::nouveau(),
            &[reglement("AVOIR_EMIS", -250)],
            &moyens_avoir(),
        )
        .unwrap(),
        &b.contexte(
            j1,
            Some(correction(TypeCorrection::RetourPartiel, r1, false)),
        ),
    )
    .unwrap()
    .canoniser()
    .unwrap();
    chaine[1].canon = faux_avoir;
    assert!(!b.verifier_chaine(&chaine).est_valide());
}
