// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Garde contre le recul d'horloge du poste (INV-INALT-09, TECH-HORO-01, INA T-12) : une
//! écriture fiscale datée avant le dernier enregistrement de la chaîne (au-delà de la tolérance
//! de la politique, 120 s) est refusée (`HORLOGE_RECULEE`), inscrite une fois au JET
//! (`HORLOGE_ANOMALIE {reference: CHAINE, action: BLOCAGE}`), et la caisse reste bloquée jusqu'à
//! ce que l'horloge dépasse de nouveau le dernier horodatage. Aucune date n'est corrigée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::chaine::chronologie::{horodatage_canon, verifier_chronologie};
use tilo_fiscal::jet::{CodeJet, EvenementJet, verifier_journal};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_poste_noyau::ErreurNoyau;

fn anomalies_horloge(enrs: &[EnregistrementScelle]) -> Vec<EvenementJet> {
    enrs.iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::JET)
        .map(|e| EvenementJet::depuis_canon(&e.canon).unwrap())
        .filter(|e| e.code == CodeJet::HorlogeAnomalie)
        .collect()
}

fn est_recul(e: &ErreurNoyau) -> bool {
    matches!(e, ErreurNoyau::HorlogeReculee(_)) && e.code() == "HORLOGE_RECULEE"
}

#[test]
fn horloge_reculee_apres_un_z_bloque_puis_reprise() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    b.regler(d(2027, 1, 4), 9, 0);
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    b.regler(d(2027, 1, 4), 18, 0);
    p.cloture_z(None).unwrap();

    // Recul d'une minute : dans la tolérance de la politique (120 s), admis.
    b.horloge
        .regler(instant_ms(instant(d(2027, 1, 4), 18, 0), -60_000))
        .unwrap();
    p.etat().unwrap();

    // Recul d'une journée (avant le dernier Z) : refusé, quelle que soit l'opération.
    b.regler(d(2027, 1, 3), 10, 0);
    let e = p.ouvrir_session(fond()).unwrap_err();
    assert!(est_recul(&e), "{e:?}");
    assert!(e.to_string().contains("remise à l'heure"), "{e}");
    let e = p.ouvrir_session(fond()).unwrap_err();
    assert!(est_recul(&e), "{e:?}");
    // Recul d'une heure seulement (même journée que le Z) : refusé aussi (horodatage, pas
    // seulement la date métier).
    b.regler(d(2027, 1, 4), 17, 0);
    let e = p.ouvrir_session(fond()).unwrap_err();
    assert!(est_recul(&e), "{e:?}");

    // L'horloge revient au-delà du dernier horodatage : reprise normale.
    b.regler(d(2027, 1, 5), 9, 0);
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    // Un seul HORLOGE_ANOMALIE pour l'épisode, daté du dernier horodatage de la chaîne.
    let anomalies = anomalies_horloge(&enrs);
    assert_eq!(anomalies.len(), 1, "{anomalies:#?}");
    let a = &anomalies[0];
    assert_eq!(
        a.details.get("reference"),
        Some(&ValeurCanonique::chaine("CHAINE"))
    );
    assert_eq!(
        a.details.get("action"),
        Some(&ValeurCanonique::chaine("BLOCAGE"))
    );
    let fin_z = instant(d(2027, 1, 4), 18, 0).horodatage.ms_unix();
    let constate = instant(d(2027, 1, 3), 10, 0).horodatage.ms_unix();
    assert_eq!(
        a.details.get("ecart_ms"),
        Some(&ValeurCanonique::Entier(constate - fin_z))
    );
    assert_eq!(a.horodatage.ms_unix(), fin_z);

    // Aucun enregistrement daté de l'heure reculée : la chaîne reste chronologique (tolérance
    // comprise) et tilo-verify n'y voit aucune anomalie.
    let recule_1h = instant(d(2027, 1, 4), 17, 0).horodatage.ms_unix();
    assert!(
        enrs.iter()
            .filter_map(horodatage_canon)
            .all(|h| h.ms_unix() != constate && h.ms_unix() != recule_1h),
    );
    assert_eq!(verifier_chronologie(None, &enrs, 120_000), vec![]);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    verifier_miroirs(&enrs);
}

#[test]
fn demarrage_refuse_tant_que_l_horloge_est_reculee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    b.regler(d(2027, 1, 6), 9, 0);
    p.ouvrir_session(fond()).unwrap();
    p.arreter().unwrap();
    drop(p);

    // Redémarrage avec une horloge revenue au 2027-01-05 : DEMARRAGE refusé (état bloquant).
    b.regler(d(2027, 1, 5), 9, 0);
    let e = tilo_poste_noyau::PosteNoyau::demarrer(b.config(), b.services()).unwrap_err();
    assert!(est_recul(&e), "{e:?}");

    // Horloge remise à l'heure : démarrage normal ; l'anomalie est tracée.
    b.regler(d(2027, 1, 6), 10, 0);
    let p = b.demarrer();
    p.arreter().unwrap();
    drop(p);
    let enrs = b.relire(POSTE);
    assert_eq!(anomalies_horloge(&enrs).len(), 1);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

/// Instant décalé de `delta_ms`.
fn instant_ms(i: tilo_poste_noyau::InstantPoste, delta_ms: i64) -> tilo_poste_noyau::InstantPoste {
    tilo_poste_noyau::InstantPoste {
        horodatage: tilo_fiscal::temps::Horodatage::depuis_ms_unix(
            i.horodatage.ms_unix() + delta_ms,
        )
        .unwrap(),
        ..i
    }
}
