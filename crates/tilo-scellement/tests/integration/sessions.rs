// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios des sessions de caisse et des espèces (CL § 3.4, § 17.3 ; INV-CLO-14) et du cumul
//! des corrections sur l'original (INV-INALT-06) : ouverture avec fond → ventes espèces / CB →
//! prélèvement et dépense → fermeture avec écart → Z et M cohérents ; Z refusé avec une session
//! ouverte puis fermeture forcée ; retour au-delà de l'original et double annulation refusés ;
//! falsification d'un mouvement d'espèces détectée par le recalcul du Z.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;

use commun::*;
use tilo_domain::valeurs::Quantite;
use tilo_domain::vente::{CumulRetours, DemandeRetour};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, verifier_cloture_superieure, verifier_z};
use tilo_fiscal::cumul::ErreurCumul;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{RefOperateur, RefSession};
use tilo_fiscal::session::{
    Comptage, ContexteSession, ErreurSession, MotifFermeture, MouvementEspecesCanonV1,
    NatureMouvement, SEUIL_ECART_DEFAUT, SessionOuvertureCanonV1,
};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{RefDocument, TypeCorrection};
use tilo_scellement::Erreur;
use tilo_scellement::moteur::Reel;

fn ctx_session(b: &Banc<Reel>, date: DateMetier, hh: u8) -> ContexteSession {
    ContexteSession {
        mode: Mode::Reel,
        etablissement: etablissement(),
        poste: b.source.clone(),
        libelle_poste: "Caisse 1".to_owned(),
        operateur: Some(RefOperateur {
            id: "OP-1".to_owned(),
            nom_affiche: "Alice".to_owned(),
        }),
        horodatage: h(date, hh),
        tz_min: 60,
        date_metier: date,
        version_logicielle: version(),
    }
}

fn coupures(c: &[(u32, u32)]) -> Comptage {
    Comptage {
        coupures: c.iter().copied().collect(),
        autres: BTreeMap::new(),
    }
}

/// Ouvre une session avec un fond de 100 € (5 billets de 20 €) et rend sa référence.
fn ouvrir(b: &mut Banc<Reel>, date: DateMetier) -> RefSession {
    let o = SessionOuvertureCanonV1 {
        contexte: ctx_session(b, date, 8),
        fond: coupures(&[(2000, 5)]),
        ntp_synchronise: true,
        referentiel_hash: None,
    };
    let enr = b
        .moteur
        .sceller_ouverture(&b.etat, &o, &b.politique, &b.signataires())
        .unwrap();
    let enr = b.valider(enr);
    RefSession {
        source_id: enr.en_tete.source_id.clone(),
        seq: enr.en_tete.seq,
    }
}

fn mouvement(
    b: &Banc<Reel>,
    date: DateMetier,
    session: &RefSession,
    nature: NatureMouvement,
    montant: i64,
    motif_code: &str,
) -> MouvementEspecesCanonV1 {
    MouvementEspecesCanonV1 {
        contexte: ctx_session(b, date, 15),
        session: session.clone(),
        nature,
        sens: None,
        montant,
        motif_code: motif_code.to_owned(),
        motif: None,
        justificatif: Some("PIECE-42".to_owned()),
        session_cible: None,
        correction_de: None,
        responsable: None,
    }
}

fn sceller_mouvement(b: &mut Banc<Reel>, m: &MouvementEspecesCanonV1) -> EnregistrementScelle {
    let enr = b
        .moteur
        .sceller_mouvement(&b.etat, m, &b.politique, &b.signataires())
        .unwrap();
    b.valider(enr)
}

fn invariants(v: &[tilo_fiscal::cloture::IncoherenceCloture]) -> Vec<&'static str> {
    v.iter().map(|i| i.invariant).collect()
}

#[test]
fn session_complete_jusqu_au_z_et_a_la_m() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let s = ouvrir(&mut b, j1);
    assert_eq!(b.moteur.session_ouverte().unwrap().reference, s);

    // Ventes rattachées à la session : espèces avec rendu (net 15,24 €), CB 5,00 €.
    let mut ctx = b.contexte(j1, None);
    ctx.session = Some(s.clone());
    let (c1, _) = b.vendre(&vente_demo(&[reglement("ESPECES", 2000)]), &ctx);
    assert_eq!((c1.totaux.ttc, c1.reglements[0].rendu), (1524, 476));
    b.vendre(
        &vente(
            vec![article("BIERE", 500, 1000, 2000)],
            &[reglement("CB", 500)],
        ),
        &ctx,
    );

    // Retrait vers le coffre (50 €) et sortie de caisse (3 €) avec motif.
    let p = mouvement(&b, j1, &s, NatureMouvement::Prelevement, 5000, "COFFRE");
    sceller_mouvement(&mut b, &p);
    let dep = mouvement(&b, j1, &s, NatureMouvement::Depense, 300, "FOURNITURES");
    sceller_mouvement(&mut b, &dep);
    let en_cours = b.moteur.session_ouverte().unwrap();
    assert_eq!(en_cours.especes.attendu, 10_000 + 1524 - 5000 - 300);
    assert_eq!(en_cours.nets["CB"], 500);

    // Fermeture : 62,00 € comptés pour 62,24 € attendus (écart −0,24 €), CB conforme.
    let mut compte = coupures(&[(2000, 3), (200, 1)]);
    compte.autres.insert("CB".to_owned(), 500);
    let f = b
        .moteur
        .preparer_fermeture(
            ctx_session(&b, j1, 21),
            MotifFermeture::Operateur,
            Some(compte.clone()),
            SEUIL_ECART_DEFAUT,
            None,
        )
        .unwrap();
    assert_eq!(f.especes.attendu, 6224);
    assert_eq!((f.especes.compte, f.especes.ecart), (Some(6200), Some(-24)));
    assert_eq!(f.autres_moyens[0].ecart, Some(0));
    assert_eq!(f.nb_tickets, 2);
    let ef = b
        .moteur
        .sceller_fermeture(&b.etat, &f, &b.politique, &b.signataires())
        .unwrap();
    insta::assert_snapshot!(
        "session_fermeture_canon",
        String::from_utf8(ef.canon.clone()).unwrap()
    );
    b.valider(ef);
    assert!(b.moteur.session_ouverte().is_none());

    // Écart au-delà du seuil sans motif : refusé à la préparation (D-INA-06).
    // (vérifié sur une session suivante, avant le Z)
    let s2 = ouvrir(&mut b, j1);
    let refus = b.moteur.preparer_fermeture(
        ctx_session(&b, j1, 21),
        MotifFermeture::Operateur,
        Some(coupures(&[(2000, 4)])),
        SEUIL_ECART_DEFAUT,
        None,
    );
    assert!(matches!(
        refus,
        Err(Erreur::Session(ErreurSession::Incoherence {
            invariant: "D-INA-06",
            ..
        }))
    ));
    let f2 = b
        .moteur
        .preparer_fermeture(
            ctx_session(&b, j1, 21),
            MotifFermeture::Operateur,
            Some(coupures(&[(2000, 4)])),
            SEUIL_ECART_DEFAUT,
            Some("billet de 20 € remis au coffre sans prélèvement saisi".to_owned()),
        )
        .unwrap();
    assert_eq!(f2.especes.ecart, Some(-2000));
    let ef2 = b
        .moteur
        .sceller_fermeture(&b.etat, &f2, &b.politique, &b.signataires())
        .unwrap();
    b.valider(ef2);
    assert_ne!(s, s2);

    // Z : rubrique espèces séparée du CA, sessions listées, recalcul normatif sans écart.
    let z = b.z(j1);
    let e = z.cloture.especes.unwrap();
    assert_eq!(
        z.cloture.agregats.ca.ttc, 2024,
        "les espèces n'entrent pas dans le CA"
    );
    assert_eq!(e.especes.fond_ouverture, 20_000);
    assert_eq!(e.especes.encaisse_net, 1524);
    assert_eq!((e.especes.prelevements, e.especes.depenses), (5000, 300));
    assert_eq!(e.especes.attendu, 20_000 + 1524 - 5300);
    assert_eq!(e.especes.compte, Some(6200 + 8000));
    assert_eq!(e.especes.ecart, Some(-24 - 2000));
    assert_eq!(
        (e.nb_sessions, e.nb_sessions_forcees, e.nb_mouvements),
        (2, 0, 2)
    );
    let sessions = z.cloture.sessions.clone().unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].ouverture_seq, s.seq);
    assert_eq!(verifier_z(&z, &b.couverts(&z), None), vec![]);
    assert!(b.verifier_chaine(&b.enregistrements).est_valide());

    // M de janvier : rubrique espèces = Σ des Z ; sessions[] réservé au Z.
    let j2 = d(2027, 1, 29);
    b.vendre(
        &vente(
            vec![article("CAFE", 250, 1000, 1000)],
            &[reglement("CB", 250)],
        ),
        &b.contexte(j2, None),
    );
    let z2 = b.z(j2);
    assert!(z2.cloture.especes.is_none(), "journée sans session");
    let m = b.m(j2);
    assert_eq!(m.cloture.especes, z.cloture.especes);
    assert!(m.cloture.sessions.is_none());
    assert_eq!(
        verifier_cloture_superieure(&m, &[z.clone(), z2.clone()], None),
        vec![]
    );
}

#[test]
fn z_refuse_avec_session_ouverte_puis_fermeture_forcee() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let s = ouvrir(&mut b, j1);
    let mut ctx = b.contexte(j1, None);
    ctx.session = Some(s.clone());
    b.vendre(&vente_demo(&[reglement("ESPECES", 1524)]), &ctx);
    let ctx_z = b.ctx_cloture(j1, tilo_fiscal::cloture::Declenchement::AutoHeureFixe);
    assert!(matches!(
        b.moteur.preparer_z(&b.etat, j1, &ctx_z),
        Err(Erreur::SessionOuverte)
    ));

    // Fermeture d'office par le Z automatique : sans opérateur ni comptage (CL § 4.2).
    let mut ctx_f = ctx_session(&b, j1, 22);
    ctx_f.operateur = None;
    let refus = b.moteur.preparer_fermeture(
        ctx_f.clone(),
        MotifFermeture::Z,
        Some(coupures(&[(2000, 5)])),
        SEUIL_ECART_DEFAUT,
        None,
    );
    assert!(refus.is_err(), "pas de comptage sur une fermeture forcée");
    let f = b
        .moteur
        .preparer_fermeture(ctx_f, MotifFermeture::Z, None, SEUIL_ECART_DEFAUT, None)
        .unwrap();
    assert!(!f.comptage_effectue());
    let ef = b
        .moteur
        .sceller_fermeture(&b.etat, &f, &b.politique, &b.signataires())
        .unwrap();
    b.valider(ef);
    let z = b.z(j1);
    let e = z.cloture.especes.unwrap();
    assert_eq!(e.especes.attendu, 10_000 + 1524);
    assert_eq!((e.especes.compte, e.especes.ecart), (None, None));
    assert_eq!((e.nb_sessions, e.nb_sessions_forcees), (1, 1));
    assert!(z.cloture.sessions.unwrap()[0].forcee);

    // Un ticket ne peut pas citer une session close.
    let j2 = d(2027, 1, 5);
    let mut ctx = b.contexte(j2, None);
    ctx.session = Some(s);
    let refus = b.moteur.sceller_vente(
        &b.etat,
        &vente_demo(&[reglement("CB", 1524)]),
        &ctx,
        &b.politique,
        &b.signataires(),
    );
    assert!(matches!(refus, Err(Erreur::Session(_))));
}

#[test]
fn retour_au_dela_de_l_original_refuse() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let v = vente_demo(&[reglement("CB", 1524)]);
    let (_, e) = b.vendre(&v, &b.contexte(j1, None));
    let r = RefDocument::depuis_enregistrement(&e);
    // Le cumul métier est volontairement vide : le registre fiscal est le dernier rempart.
    let retour_un_cafe = || {
        v.retour(
            reference_domaine(&r),
            &[DemandeRetour {
                num: 1,
                quantite: Quantite::depuis_milliemes(1000).unwrap(),
            }],
            &CumulRetours::nouveau(),
            &[reglement("CB", -250)],
            &moyens(),
        )
        .unwrap()
    };
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::RetourPartiel, r.clone(), false)),
    );
    b.vendre(&retour_un_cafe(), &ctx);
    b.vendre(&retour_un_cafe(), &ctx);
    // Troisième café : 2 vendus seulement.
    let refus = b.moteur.sceller_vente(
        &b.etat,
        &retour_un_cafe(),
        &ctx,
        &b.politique,
        &b.signataires(),
    );
    assert!(
        matches!(
            refus,
            Err(Erreur::Cumul(ErreurCumul::Incoherence {
                invariant: "INV-INALT-06",
                ..
            }))
        ),
        "{refus:?}"
    );
    // Annulation totale d'un original déjà partiellement rendu : refusée.
    let a = v.annulation(reference_domaine(&r)).unwrap();
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::AnnulationTotale, r, false)),
    );
    let refus = b
        .moteur
        .sceller_vente(&b.etat, &a, &ctx, &b.politique, &b.signataires());
    assert!(matches!(refus, Err(Erreur::Cumul(_))), "{refus:?}");
}

#[test]
fn double_annulation_refusee() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let v = vente_demo(&[reglement("CB", 1524)]);
    let (_, e) = b.vendre(&v, &b.contexte(j1, None));
    let r = RefDocument::depuis_enregistrement(&e);
    let a = v.annulation(reference_domaine(&r)).unwrap();
    let ctx = b.contexte(
        j1,
        Some(correction(
            TypeCorrection::AnnulationTotale,
            r.clone(),
            false,
        )),
    );
    let (_, ea) = b.vendre(&a, &ctx);
    let refus = b
        .moteur
        .sceller_vente(&b.etat, &a, &ctx, &b.politique, &b.signataires());
    assert!(
        matches!(
            refus,
            Err(Erreur::Cumul(ErreurCumul::Incoherence {
                invariant: "INV-INALT-06",
                ..
            }))
        ),
        "{refus:?}"
    );
    // Correction de règlement du même original : également une annulation, refusée.
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::CorrectionReglement, r, false)),
    );
    assert!(
        b.moteur
            .sceller_vente(&b.etat, &a, &ctx, &b.politique, &b.signataires())
            .is_err()
    );
    // Annulation d'une annulation : pas de correction de correction (INV-INALT-06).
    let ra = RefDocument::depuis_enregistrement(&ea);
    let ctx = b.contexte(
        j1,
        Some(correction(TypeCorrection::AnnulationTotale, ra, false)),
    );
    assert!(
        b.moteur
            .sceller_vente(&b.etat, &a, &ctx, &b.politique, &b.signataires())
            .is_err()
    );
}

#[test]
fn falsification_d_un_mouvement_d_especes_detectee_par_le_recalcul() {
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    let j1 = d(2027, 1, 4);
    let s = ouvrir(&mut b, j1);
    let p = mouvement(&b, j1, &s, NatureMouvement::Prelevement, 5000, "COFFRE");
    let ep = sceller_mouvement(&mut b, &p);
    let f = b
        .moteur
        .preparer_fermeture(
            ctx_session(&b, j1, 21),
            MotifFermeture::Operateur,
            Some(coupures(&[(2000, 2), (1000, 1)])),
            SEUIL_ECART_DEFAUT,
            None,
        )
        .unwrap();
    let ef = b
        .moteur
        .sceller_fermeture(&b.etat, &f, &b.politique, &b.signataires())
        .unwrap();
    b.valider(ef);
    let z: ClotureScellee = b.z(j1);
    assert_eq!(verifier_z(&z, &b.couverts(&z), None), vec![]);

    // Prélèvement de 50 € réécrit en 5 € dans la base (canon modifié, hash conservé).
    let mut couverts = b.couverts(&z);
    let falsifie = String::from_utf8(ep.canon.clone())
        .unwrap()
        .replace("\"montant\":5000", "\"montant\":500");
    assert_ne!(falsifie.as_bytes(), ep.canon.as_slice());
    for e in &mut couverts {
        if e.en_tete.seq == ep.en_tete.seq {
            e.canon = falsifie.clone().into_bytes();
        }
    }
    let ecarts = verifier_z(&z, &couverts, None);
    assert!(invariants(&ecarts).contains(&"INV-CLO-14"), "{ecarts:?}");
    // La vérification de chaîne détecte aussi l'altération (hash recalculé ≠ stocké).
    let mut tous = b.enregistrements.clone();
    for e in &mut tous {
        if e.en_tete.seq == ep.en_tete.seq {
            e.canon = falsifie.clone().into_bytes();
        }
    }
    assert!(!b.verifier_chaine(&tous).est_valide());
}
