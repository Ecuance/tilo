// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Grille d'articles, rapport X, impression des clôtures scellées et erreurs de périphérique
//! branchés sur le noyau : grille résolue en Rust (catégories, recherche), rapport X non fiscal
//! tracé au JET `RAPPORT_X` (même moteur que le Z, INV-CLO-16), original puis duplicatas d'une
//! clôture (D-INA-06 : responsable dès le 2e), `PERIPHERIQUE_ERREUR` sans blocage de la vente.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::impression::{ImpressionCanonV1, NatureImpression};
use tilo_fiscal::jet::{Gravite, verifier_journal};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_poste_noyau::ipc::{AutorisationDto, ReglementDto, Reponse, Requete};
use tilo_poste_noyau::pilotes::config::ConfigPeripheriques;
use tilo_poste_noyau::pilotes::transport::{CaptureSimulee, TransportSimule};
use tilo_poste_noyau::{Peripheriques, PosteNoyau};

fn resp() -> Option<AutorisationDto> {
    Some(AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "9999".to_owned(),
    })
}

fn contient(octets: &[u8], motif: &[u8]) -> bool {
    octets.windows(motif.len()).any(|w| w == motif)
}

fn vendre(p: &PosteNoyau, code: &str, reglement: ReglementDto) -> String {
    p.ajouter_ligne(code, 1000).unwrap();
    p.valider(&[reglement]).unwrap().numero
}

fn brancher(p: &PosteNoyau) -> CaptureSimulee {
    let (t, c) = TransportSimule::nouveau();
    p.brancher_peripheriques(
        Peripheriques::avec_transport(ConfigPeripheriques::default(), Box::new(t)).unwrap(),
    )
    .unwrap();
    c
}

fn clore_journee(b: &Banc, p: &PosteNoyau) -> Vec<tilo_poste_noyau::ipc::VueCloture> {
    b.regler(d(2027, 1, 4), 20, 0);
    p.fermer_session(fond(), Some("TEST".to_owned())).unwrap();
    p.cloture_z(None).unwrap()
}

#[test]
fn grille_resolue_en_rust_avec_categories_et_recherche() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();

    let g = p.articles(None, None).unwrap();
    assert_eq!(g.total, 3);
    assert_eq!(g.categories, vec!["DIVERS"]);
    let codes: Vec<_> = g.articles.iter().map(|a| a.code.as_str()).collect();
    assert_eq!(codes, vec!["BIERE", "CAFE", "POMMES"], "tri par libellé");
    let cafe = &g.articles[1];
    assert_eq!(
        (cafe.pu, cafe.taux_bp, cafe.promotion),
        (250, Some(1000), false)
    );

    // Recherche insensible à la casse et aux accents ; filtre de catégorie.
    let g = p.articles(None, Some("Café")).unwrap();
    assert_eq!(g.articles.len(), 1);
    assert_eq!(g.articles[0].code, "CAFE");
    let g = p.articles(Some("AUTRE"), None).unwrap();
    assert!(g.articles.is_empty());
    assert_eq!(g.total, 3);
    let Reponse::Articles(g) = p
        .traiter(Requete::Articles {
            categorie: Some("DIVERS".to_owned()),
            recherche: Some("pom".to_owned()),
        })
        .unwrap()
    else {
        panic!("réponse inattendue")
    };
    assert_eq!(g.articles.len(), 1);
    assert_eq!(g.articles[0].code, "POMMES");

    // Catalogue sans régimes proposés : aucun choix possible à l'écran.
    let panier = p.panier().unwrap();
    assert!(panier.regimes.is_empty());
    assert!(p.choisir_regime("A_EMPORTER").is_err());
}

#[test]
fn rapport_x_non_fiscal_trace_au_jet_et_egal_au_z() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let capture = p.capture_impression().unwrap().unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", cb(250));
    vendre(&p, "BIERE", esp(500));

    let x = p.rapport_x(false).unwrap();
    assert_eq!(x.ca.ttc, 750);
    assert!(!x.imprime);
    assert!(x.erreur_impression.is_none());
    assert_eq!(x.sha512_contenu.len(), 128);
    assert!(x.apercu.iter().any(|l| l.contains("RAPPORT X")));
    assert!(x.especes.is_some(), "espèces de la session ouverte");
    assert!(capture.envois().unwrap().is_empty());

    let x = p.rapport_x(true).unwrap();
    assert!(x.imprime);
    let envoi = capture.envois().unwrap().last().cloned().unwrap();
    assert!(contient(&envoi, b"RAPPORT X"));

    // Imprimante en panne : le X reste affiché, l'erreur est tracée et la vente continue.
    capture.panne(Some("capot ouvert")).unwrap();
    let x = p.rapport_x(true).unwrap();
    assert!(!x.imprime);
    assert!(
        x.erreur_impression
            .as_deref()
            .unwrap()
            .contains("capot ouvert")
    );
    capture.panne(None).unwrap();
    vendre(&p, "CAFE", cb(250));

    // Même moteur que le Z (INV-CLO-16) : le X juste avant la clôture vaut le Z.
    let x = p.rapport_x(false).unwrap();
    assert_eq!(x.ca.ttc, 1000);
    let z = clore_journee(&b, &p);
    let zj = z.iter().find(|c| c.niveau == "J").unwrap();
    assert_eq!(zj.ca.ttc, x.ca.ttc);
    // Aucune remise à zéro par le X ; après le Z, plus rien à couvrir.
    assert_eq!(p.rapport_x(false).unwrap().ca.ttc, 0);
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    verifier_clotures(&enrs);
    let nb_tickets = enrs
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .count();
    assert_eq!(nb_tickets, 3, "le X ne crée aucun enregistrement fiscal");
    let evs = jets(&enrs);
    let x: Vec<_> = evs.iter().filter(|e| e.code.nom() == "RAPPORT_X").collect();
    assert_eq!(x.len(), 5);
    assert_eq!(x[0].gravite, Gravite::Info);
    assert_eq!(
        x[0].details.get("ca_ttc"),
        Some(&ValeurCanonique::Entier(750))
    );
    assert_eq!(
        x[3].details.get("ca_ttc"),
        Some(&ValeurCanonique::Entier(1000))
    );
    assert!(
        x.iter().all(|e| e.details.contains_key("seq_fin_couvert")
            && e.details.contains_key("sha512_contenu"))
    );
    let pannes: Vec<_> = evs
        .iter()
        .filter(|e| e.code.nom() == "PERIPHERIQUE_ERREUR")
        .collect();
    assert_eq!(pannes.len(), 1);
    assert_eq!(pannes[0].gravite, Gravite::Alerte);
    assert_eq!(
        pannes[0].details.get("bloquant"),
        Some(&ValeurCanonique::Booleen(false))
    );
}

#[test]
fn cloture_imprimee_depuis_le_canon_original_puis_duplicatas() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let capture = p.capture_impression().unwrap().unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let n = vendre(&p, "CAFE", cb(250));
    clore_journee(&b, &p);

    let liste = p.clotures(None).unwrap();
    let z = liste.iter().find(|c| c.niveau == "J").unwrap().clone();
    assert!(!z.remise);
    let v = p.imprimer_cloture(z.seq, None, None).unwrap();
    assert_eq!(v.nature, "ORIGINAL");
    assert!(v.imprime);
    assert!(v.apercu.iter().any(|l| l.contains("E01-P01-Z00000001")));
    assert!(v.apercu.iter().any(|l| l.contains("T I C K E T   Z")));
    assert!(contient(
        &capture.envois().unwrap().last().cloned().unwrap(),
        b"E01-P01-Z00000001"
    ));
    assert!(
        p.clotures(None)
            .unwrap()
            .iter()
            .any(|c| c.seq == z.seq && c.remise)
    );

    // Duplicatas : motif obligatoire, responsable dès le 2e (D-INA-06).
    assert!(p.imprimer_cloture(z.seq, None, None).is_err());
    let v = p.imprimer_cloture(z.seq, Some("CONTROLE"), None).unwrap();
    assert_eq!((v.nature.as_str(), v.rang), ("DUPLICATA", Some(1)));
    let e = p
        .imprimer_cloture(z.seq, Some("CONTROLE"), None)
        .unwrap_err();
    assert_eq!(e.code(), "HABILITATION");
    let v = p.imprimer_cloture(z.seq, Some("CONTROLE"), resp()).unwrap();
    assert_eq!(v.rang, Some(2));
    // Clés distinctes : le ticket de même numéro de document reste à remettre.
    assert_eq!(p.imprimer(&n).unwrap().nature, "ORIGINAL");
    assert!(p.imprimer_cloture(9_999, None, None).is_err());
    p.arreter().unwrap();
    drop(p);

    // Rang reconstruit au redémarrage.
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let v = p.imprimer_cloture(z.seq, Some("CONTROLE"), resp()).unwrap();
    assert_eq!(v.rang, Some(3));
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    verifier_miroirs(&enrs);
    let imps: Vec<_> = enrs
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::IMPRESSION)
        .map(|e| ImpressionCanonV1::depuis_enregistrement(e).unwrap())
        .filter(|c| c.type_document == "CLOTURE")
        .collect();
    let natures: Vec<_> = imps.iter().map(|c| (c.nature, c.rang_duplicata)).collect();
    assert_eq!(
        natures,
        vec![
            (NatureImpression::Original, None),
            (NatureImpression::Duplicata, Some(1)),
            (NatureImpression::Duplicata, Some(2)),
            (NatureImpression::Duplicata, Some(3)),
        ]
    );
    assert!(
        imps.iter()
            .all(|c| c.gabarit.id == "TILO-CLOTURE-ESCPOS-80")
    );
    assert!(imps[1].responsable.is_none());
    assert_eq!(imps[2].responsable.as_ref().unwrap().id, "RESP-1");
}

#[test]
fn panne_du_tiroir_tracee_sans_bloquer_la_vente() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let c = brancher(&p);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    c.panne(Some("tiroir bloqué")).unwrap();
    let n = vendre(&p, "CAFE", esp(500));
    assert!(!n.is_empty(), "la vente aboutit malgré la panne");
    c.panne(None).unwrap();
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let pannes: Vec<_> = jets(&enrs)
        .into_iter()
        .filter(|e| e.code.nom() == "PERIPHERIQUE_ERREUR")
        .collect();
    assert_eq!(pannes.len(), 1);
    assert_eq!(
        pannes[0].details.get("peripherique"),
        Some(&ValeurCanonique::chaine("TIROIR"))
    );
    assert_eq!(pannes[0].gravite, Gravite::Alerte);
}
