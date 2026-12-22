// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Impression ESC/POS, enregistrement `IMPRESSION` et tiroir-caisse branchés sur le noyau
//! (MS § 3.4.5, INA § 8 et § 9.1, D-MET-14, LEG-TICKET-04, TECH-TICKET-01, D-12) :
//! original puis refus d'un second original, duplicatas chaînés avec leur miroir JET dans la
//! même transaction (rang contigu, y compris après redémarrage), échec tracé, mentions de
//! formation, tiroir après un encaissement en espèces (réel seulement, pilote branché).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::impression::{ImpressionCanonV1, NatureImpression};
use tilo_fiscal::jet::{EvenementJet, Gravite, RoleRef, verifier_journal};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_poste_noyau::ipc::{AutorisationDto, NatureMouvementDto, ReglementDto, Reponse, Requete};
use tilo_poste_noyau::pilotes::config::ConfigPeripheriques;
use tilo_poste_noyau::pilotes::transport::{CaptureSimulee, TransportSimule};
use tilo_poste_noyau::{ErreurNoyau, Peripheriques, PosteNoyau};

const TIROIR: [u8; 2] = [0x1B, b'p'];

/// Accord du responsable du banc (D-INA-06).
fn resp() -> Option<AutorisationDto> {
    Some(AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "9999".to_owned(),
    })
}

/// « FORMATION - NE PAS ENCAISSER » en double largeur, coupé sur deux lignes (58 / 80 mm).
fn formation(octets: &[u8]) -> bool {
    contient(octets, b"FORMATION - NE PAS") && contient(octets, b"ENCAISSER")
}

fn contient(octets: &[u8], motif: &[u8]) -> bool {
    octets.windows(motif.len()).any(|w| w == motif)
}

fn envois(c: &CaptureSimulee) -> Vec<Vec<u8>> {
    c.envois().unwrap()
}

fn tiroirs(c: &CaptureSimulee) -> usize {
    envois(c).iter().filter(|e| contient(e, &TIROIR)).count()
}

fn vendre(p: &PosteNoyau, reglement: ReglementDto) -> String {
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[reglement]).unwrap().numero
}

/// Périphériques simulés branchés (tiroir actif), avec ou sans impression automatique.
fn brancher(p: &PosteNoyau, imprimer_apres_vente: bool) -> CaptureSimulee {
    let (t, c) = TransportSimule::nouveau();
    let config = ConfigPeripheriques {
        imprimer_apres_vente,
        ..ConfigPeripheriques::default()
    };
    p.brancher_peripheriques(Peripheriques::avec_transport(config, Box::new(t)).unwrap())
        .unwrap();
    c
}

fn impressions(enrs: &[EnregistrementScelle]) -> Vec<(usize, ImpressionCanonV1)> {
    enrs.iter()
        .enumerate()
        .filter(|(_, e)| e.en_tete.type_enr == TypeEnr::IMPRESSION)
        .map(|(i, e)| (i, ImpressionCanonV1::depuis_enregistrement(e).unwrap()))
        .collect()
}

/// Miroir JET qui suit immédiatement l'enregistrement `IMPRESSION` d'indice `i`.
fn miroir(enrs: &[EnregistrementScelle], i: usize) -> EvenementJet {
    let imp = &enrs[i];
    let suivant = &enrs[i + 1];
    assert_eq!(suivant.en_tete.type_enr, TypeEnr::JET);
    assert_eq!(suivant.en_tete.seq.get(), imp.en_tete.seq.get() + 1);
    let ev = EvenementJet::depuis_canon(&suivant.canon).unwrap();
    assert!(ev.refs.iter().any(|r| r.role == RoleRef::MiroirDe
        && r.reference.seq == imp.en_tete.seq
        && r.reference.hash == imp.hash));
    ev
}

// LEG-TICKET-01 : pas d'impression systématique, original remis à la demande.
#[test]
fn original_puis_duplicatas_chaines_avec_leur_miroir() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let capture = p.capture_impression().unwrap().unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let n = vendre(&p, cb(250));
    assert!(
        envois(&capture).is_empty(),
        "pas d'impression automatique par défaut"
    );

    // Original (IPC), puis refus d'un second original : le ticket est remis.
    let Reponse::Impression(v) = p.traiter(Requete::Imprimer { numero: n.clone() }).unwrap() else {
        panic!("réponse inattendue")
    };
    assert!(v.imprime);
    assert_eq!(v.nature, "ORIGINAL");
    assert!(v.identifiant.starts_with("P-E01-P01-I"));
    assert!(v.apercu.iter().any(|l| l.contains("Épicerie du Port")));
    let e = p.imprimer(&n).unwrap_err();
    assert!(matches!(e, ErreurNoyau::Interdit(_)), "{e}");

    // Duplicatas : rang contigu, marquage, mention imprimée.
    assert_eq!(
        p.duplicata(&n, "CLIENT").unwrap().marquages,
        vec!["DUPLICATA 1"]
    );
    // D-INA-06 : dès le 2e duplicata, accord d'un responsable (PIN) exigé.
    let e = p.duplicata(&n, "perte du ticket").unwrap_err();
    assert_eq!(e.code(), "HABILITATION", "{e}");
    let mauvais = Some(AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "0000".to_owned(),
    });
    assert!(
        p.duplicata_autorise(&n, "perte du ticket", mauvais)
            .is_err()
    );
    let caissier = Some(AutorisationDto {
        responsable_id: "OP-1".to_owned(),
        pin: "1234".to_owned(),
    });
    assert_eq!(
        p.duplicata_autorise(&n, "perte du ticket", caissier)
            .unwrap_err()
            .code(),
        "HABILITATION"
    );
    assert_eq!(
        p.duplicata_autorise(&n, "perte du ticket", resp())
            .unwrap()
            .marquages,
        vec!["DUPLICATA 2"]
    );
    let liste = envois(&capture);
    assert_eq!(liste.len(), 3);
    assert!(!contient(&liste[0], b"DUPLICATA"));
    assert!(contient(&liste[1], b"DUPLICATA n"));
    assert!(contient(&liste[2], b"DUPLICATA n"));
    assert_eq!(tiroirs(&capture), 0, "tiroir non piloté par défaut");
    assert!(p.duplicata(&n, "  ").is_err(), "motif obligatoire");
    p.arreter().unwrap();
    drop(p);

    // Rang et remise reconstruits au redémarrage.
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    assert_eq!(
        p.duplicata_autorise(&n, "CLIENT", resp())
            .unwrap()
            .marquages,
        vec!["DUPLICATA 3"]
    );
    assert!(matches!(p.imprimer(&n), Err(ErreurNoyau::Interdit(_))));
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    let imps = impressions(&enrs);
    let natures: Vec<_> = imps
        .iter()
        .map(|(_, c)| (c.nature, c.rang_duplicata))
        .collect();
    assert_eq!(
        natures,
        vec![
            (NatureImpression::Original, None),
            (NatureImpression::Duplicata, Some(1)),
            (NatureImpression::Duplicata, Some(2)),
            (NatureImpression::Duplicata, Some(3)),
        ]
    );
    for (i, c) in &imps {
        assert_eq!(c.document.numero, n);
        assert_eq!(c.gabarit.id, "TILO-TICKET-ESCPOS-80");
        if c.nature == NatureImpression::Duplicata {
            let ev = miroir(&enrs, *i);
            assert_eq!(ev.code.nom(), "DUPLICATA");
            assert!(ev.refs.iter().any(|r| r.role == RoleRef::Document));
            // Responsable tracé dans IMPRESSION et dans le miroir JET dès le rang 2.
            let attendu = (c.rang_duplicata >= Some(2)).then_some("RESP-1");
            assert_eq!(c.responsable.as_ref().map(|r| r.id.as_str()), attendu);
            assert_eq!(ev.responsable.as_ref().map(|r| r.id.as_str()), attendu);
        }
    }
    let (_, d2) = &imps[2];
    assert_eq!(d2.motif_code.as_deref(), Some("AUTRE"));
    assert_eq!(d2.motif.as_deref(), Some("perte du ticket"));
}

#[test]
fn echec_d_impression_trace_et_duplicata_compte() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let capture = p.capture_impression().unwrap().unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let n = vendre(&p, cb(250));

    capture.panne(Some("papier épuisé")).unwrap();
    let v = p.imprimer(&n).unwrap();
    assert!(!v.imprime);
    assert_eq!(v.nature, "ECHEC_IMPRESSION");
    assert_eq!(
        v.erreur.as_deref(),
        Some("périphérique simulé en panne : papier épuisé")
    );
    capture.panne(None).unwrap();
    // L'échec n'est pas une remise : l'original reste imprimable.
    assert!(p.imprimer(&n).unwrap().imprime);

    capture.panne(Some("papier épuisé")).unwrap();
    let e = p.duplicata(&n, "CLIENT").unwrap_err();
    assert_eq!(e.code(), "PERIPHERIQUE");
    capture.panne(None).unwrap();
    // Le duplicata en échec reste compté : la nouvelle tentative prend le rang 2 (D-INA-07),
    // donc l'accord d'un responsable (D-INA-06).
    assert_eq!(
        p.duplicata(&n, "CLIENT").unwrap_err().code(),
        "HABILITATION"
    );
    assert_eq!(
        p.duplicata_autorise(&n, "CLIENT", resp())
            .unwrap()
            .marquages,
        vec!["DUPLICATA 2"]
    );
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let imps = impressions(&enrs);
    let natures: Vec<_> = imps.iter().map(|(_, c)| c.nature).collect();
    assert_eq!(
        natures,
        vec![
            NatureImpression::EchecImpression,
            NatureImpression::Original,
            NatureImpression::Duplicata,
            NatureImpression::EchecImpression,
            NatureImpression::Duplicata,
        ]
    );
    for (i, c) in &imps {
        if c.nature == NatureImpression::EchecImpression {
            assert_eq!(
                c.erreur.as_deref(),
                Some("périphérique simulé en panne : papier épuisé")
            );
            let ev = miroir(&enrs, *i);
            assert_eq!(ev.code.nom(), "ECHEC_IMPRESSION");
            assert_eq!(ev.gravite, Gravite::Alerte);
        }
    }
}

#[test]
fn tiroir_apres_especes_en_reel_seulement_et_si_branche() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let defaut = p.capture_impression().unwrap().unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, esp(500));
    assert_eq!(tiroirs(&defaut), 0, "pas de pilote branché par défaut");

    let c = brancher(&p, false);
    vendre(&p, esp(500));
    assert_eq!(tiroirs(&c), 1);
    vendre(&p, cb(250));
    assert_eq!(tiroirs(&c), 1, "pas de tiroir pour une carte");
    p.mouvement_especes(NatureMouvementDto::Apport, 1000, "MONNAIE", None, None)
        .unwrap();
    assert_eq!(tiroirs(&c), 2);
    let envoi = envois(&c).last().cloned().unwrap();
    assert_eq!(envoi, vec![0x1B, b'p', 0, 50, 250]);

    // Formation : jamais d'impulsion (D-12).
    p.entrer_formation("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, esp(500));
    p.mouvement_especes(NatureMouvementDto::Apport, 1000, "MONNAIE", None, None)
        .unwrap();
    assert_eq!(tiroirs(&c), 2);
}

#[test]
fn impression_automatique_et_mentions_de_formation() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let c = brancher(&p, true);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let n = vendre(&p, cb(250));
    assert_eq!(envois(&c).len(), 1);
    assert!(!contient(&envois(&c)[0], b"FORMATION"));
    assert!(matches!(p.imprimer(&n), Err(ErreurNoyau::Interdit(_))));

    p.entrer_formation("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let nf = vendre(&p, esp(500));
    let liste = envois(&c);
    assert_eq!(liste.len(), 2, "ticket imprimé, sans tiroir en formation");
    assert!(formation(&liste[1]));
    let vue = p.duplicata(&nf, "CLIENT").unwrap();
    assert!(vue.marquages.iter().any(|m| m == "DUPLICATA 1"));
    let dernier = envois(&c).last().cloned().unwrap();
    assert!(formation(&dernier));
    assert!(contient(&dernier, b"DUPLICATA n"));
    p.sortir_formation().unwrap();
    p.arreter().unwrap();
    drop(p);

    // Les remises de formation restent dans la base de formation (CLAUDE.md règle 4).
    let reel = impressions(&b.relire(POSTE));
    assert_eq!(reel.len(), 1);
    let formation = b.relire(FORMATION);
    assert_eq!(verifier_journal(&formation, 120_000), vec![]);
    let f = impressions(&formation);
    assert_eq!(f.len(), 2);
    assert!(f.iter().all(|(_, c)| c.document.numero == nf));
}
