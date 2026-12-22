// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clôtures différées vues du poste (CL § 4.4, § 6.1, § 6.3) : la M d'un mois dont le dernier
//! jour n'a pas de Z est émise à la première action du mois suivant (sans `cascade_mensuelle`) ;
//! rattrapage de plusieurs mois et clôture d'exercice tardive au redémarrage ; Z d'une journée
//! en retard ; écritures refusées dans une période close (LEG-CLOT-05) ; recalcul normatif de
//! chaque clôture et miroirs vérifiés.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::temps::Horodatage;
use tilo_poste_noyau::ipc::VueCloture;
use tilo_poste_noyau::{ErreurNoyau, InstantPoste, PosteNoyau};

fn niveaux(c: &[VueCloture]) -> Vec<String> {
    c.iter()
        .map(|c| format!("{}:{}", c.niveau, c.date_fin))
        .collect()
}

fn vente_du_jour(b: &Banc, p: &PosteNoyau, date: tilo_fiscal::temps::DateMetier) {
    b.regler(date, 9, 0);
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
}

fn controles(b: &Banc) -> Vec<tilo_fiscal::jet::EvenementJet> {
    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    jets(&enrs)
}

#[test]
fn m_differee_quand_le_dernier_jour_du_mois_n_a_pas_de_z() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    vente_du_jour(&b, &p, d(2027, 1, 29));
    b.regler(d(2027, 1, 29), 20, 0);
    assert_eq!(
        niveaux(&p.cloture_z(None).unwrap()),
        ["J:2027-01-29"],
        "pas de M forcée"
    );
    // 30 et 31 janvier sans activité. Le 1er février, l'ouverture de session émet d'abord la M.
    b.regler(d(2027, 2, 1), 8, 0);
    let s = p.ouvrir_session(fond()).unwrap();
    assert!(s.fond > 0);
    let etat = p.etat().unwrap();
    assert_eq!(etat.reel.date_close.as_deref(), Some("2027-01-31"));
    let m = etat
        .reel
        .dernieres_clotures
        .iter()
        .find(|c| c.niveau == "M")
        .unwrap();
    assert_eq!(
        (m.date_debut.as_str(), m.date_fin.as_str(), m.ca.ttc),
        ("2027-01-01", "2027-01-31", 250)
    );
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    // Période close : une écriture rattachée au 31 janvier (avant l'heure de coupure) est refusée.
    p.fermer_session(fond(), Some("TEST".to_owned())).unwrap();
    b.horloge
        .regler(InstantPoste {
            horodatage: Horodatage::depuis_rfc3339("2027-02-01T09:30:00.000Z").unwrap(),
            tz_min: 60,
            date_metier: d(2027, 1, 31),
        })
        .unwrap();
    let tete = p.etat().unwrap().reel.tete.seq;
    assert!(matches!(
        p.ouvrir_session(fond()),
        Err(ErreurNoyau::Fiscal(_))
    ));
    assert_eq!(p.etat().unwrap().reel.tete.seq, tete, "rien d'écrit");
    b.regler(d(2027, 2, 1), 20, 0);
    let z = p.cloture_z(None).unwrap();
    assert_eq!(niveaux(&z), ["J:2027-02-01"]);
    assert_eq!(z[0].perpetuel_ttc, 500);
    p.arreter().unwrap();
    drop(p);
    let ev = controles(&b);
    let cascade = ev
        .iter()
        .find(|e| {
            e.code.nom() == "CLOTURE_EFFECTUEE"
                && e.details.get("declenchement") == Some(&ValeurCanonique::chaine("CASCADE"))
        })
        .unwrap();
    assert_eq!(
        cascade.details.get("clotures"),
        Some(&ValeurCanonique::Tableau(vec![ValeurCanonique::chaine(
            "M-1"
        )]))
    );
}

#[test]
fn rattrapage_de_plusieurs_mois_et_exercice_clos_au_redemarrage() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    vente_du_jour(&b, &p, d(2027, 1, 10));
    b.regler(d(2027, 1, 10), 20, 0);
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);

    // Poste éteint jusqu'au 5 avril : M de janvier, M vide de février, A de l'exercice 2027
    // (janvier-février), ouverture de 2027-2028, M vide de mars ; un seul lot au démarrage.
    b.regler(d(2027, 4, 5), 8, 0);
    let p = b.demarrer();
    let etat = p.etat().unwrap();
    assert_eq!(etat.reel.exercice, "2027-2028");
    assert_eq!(etat.reel.date_close.as_deref(), Some("2027-03-31"));
    let a = etat
        .reel
        .dernieres_clotures
        .iter()
        .find(|c| c.niveau == "A")
        .unwrap();
    assert_eq!(
        (a.date_fin.as_str(), a.ca.ttc, a.perpetuel_ttc),
        ("2027-02-28", 250, 250)
    );
    p.connecter("OP-1", "1234").unwrap();
    vente_du_jour(&b, &p, d(2027, 4, 5));
    b.regler(d(2027, 4, 5), 20, 0);
    let z = p.cloture_z(None).unwrap();
    assert_eq!(z[0].perpetuel_ttc, 500, "perpétuel jamais remis à zéro");
    p.arreter().unwrap();
    drop(p);
    let ev = controles(&b);
    let cascade = ev
        .iter()
        .find(|e| {
            e.code.nom() == "CLOTURE_EFFECTUEE"
                && e.details.get("declenchement") == Some(&ValeurCanonique::chaine("CASCADE"))
        })
        .unwrap();
    assert_eq!(
        cascade.details.get("clotures"),
        Some(&ValeurCanonique::Tableau(
            ["M-1", "M-2", "A-1", "M-3"]
                .iter()
                .map(|s| ValeurCanonique::chaine(s))
                .collect()
        ))
    );
    // Ordre au redémarrage : DEMARRAGE, puis la cascade de rattrapage.
    let codes: Vec<&str> = ev.iter().map(|e| e.code.nom()).collect();
    let i = codes.iter().rposition(|c| *c == "DEMARRAGE").unwrap();
    assert_eq!(codes[i + 1], "CLOTURE_EFFECTUEE");
}

#[test]
fn z_d_une_journee_en_retard_puis_m_differee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    vente_du_jour(&b, &p, d(2027, 1, 30));
    // Pas de Z le 30. Le 1er février : vente refusée (journée en retard, M de janvier due).
    b.regler(d(2027, 2, 1), 9, 0);
    p.ajouter_ligne("CAFE", 1000).unwrap();
    assert!(matches!(p.valider(&[cb(250)]), Err(ErreurNoyau::Fiscal(_))));
    p.abandonner_panier("JOURNEE_EN_RETARD").unwrap();
    // Le Z porte la journée en retard (session fermée d'office ce jour-là), puis la M suit.
    let c = p.cloture_z(None).unwrap();
    assert_eq!(niveaux(&c), ["J:2027-01-30", "M:2027-01-31"]);
    assert_eq!(c[0].ca.ttc, 250);
    vente_du_jour(&b, &p, d(2027, 2, 1));
    b.regler(d(2027, 2, 1), 20, 0);
    assert_eq!(niveaux(&p.cloture_z(None).unwrap()), ["J:2027-02-01"]);
    p.arreter().unwrap();
    drop(p);
    controles(&b);
}
