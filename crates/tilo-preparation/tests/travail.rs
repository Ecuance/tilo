// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Construction des tâches de la cuisine (F-RES-07, F-WEB-03) : états, annulations, tâches
//! d'avance et heure promise, communs à l'écran de cuisine et aux créneaux du site.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;

use tilo_domain::commandes_table::EtatCommandeTable;
use tilo_domain::fuseau::Fuseau;
use tilo_domain::restauration::{EtatBon, LigneBon, NatureBon, PlanSalle};
use tilo_preparation::travail::{
    Bon, CommandeBorne, CommandeSite, EtatConnu, EtatSite, LigneTravail, Reservations, Routage,
    Sources, TacheAvance, Travail, jours_d_avance,
};
use tilo_preparation::{
    CapacitePoste, EtatTache, ParametresPreparation, TempsPreparation, planifier,
    promesses_tenables,
};

const MIN: i64 = 60_000;
/// 2027-01-04T11:00Z : midi à Paris.
const MIDI: i64 = 1_799_060_400_000;

fn lignes(l: &[(u32, &str, i64)]) -> Vec<LigneBon> {
    l.iter()
        .map(|(num, code, q)| LigneBon {
            num: *num,
            code_article: (*code).to_owned(),
            libelle: (*code).to_owned(),
            quantite_milli: q * 1000,
        })
        .collect()
}

fn bon<'a>(bon_id: &'a str, nature: NatureBon, rang: u32, lignes: &'a [LigneBon]) -> Bon<'a> {
    Bon {
        bon_id,
        source: "E01-P1",
        commande: "C1",
        table: Some("T4"),
        poste: "FOUR",
        nature,
        rang,
        lignes,
        emis_ms: MIDI - 10 * MIN + i64::from(rang),
        etat: EtatBon::Recu,
    }
}

fn site<'a>(id: &'a str, etat: EtatSite, lignes: &'a [LigneBon]) -> CommandeSite<'a> {
    CommandeSite {
        commande_id: id,
        lignes,
        recue_ms: MIDI - 5 * MIN,
        creneau_debut_ms: MIDI + 30 * MIN,
        etat,
    }
}

fn plan() -> PlanSalle {
    let json = r#"{"zones":[],"tables":[],"postes_preparation":[
        {"code":"FOUR","libelle":"Four","categories":["PLATS"]},
        {"code":"BAR","libelle":"Bar","defaut":true}]}"#;
    serde_json::from_str(json).unwrap()
}

fn categories() -> BTreeMap<String, String> {
    BTreeMap::from([("PIZZA".to_owned(), "PLATS".to_owned())])
}

fn etats(e: &[(&str, EtatTache)]) -> BTreeMap<String, EtatConnu> {
    e.iter()
        .map(|(id, etat)| {
            let connu = EtatConnu {
                etat: *etat,
                depuis_ms: Some(MIDI - 2 * MIN),
            };
            ((*id).to_owned(), connu)
        })
        .collect()
}

fn travail(s: &Sources<'_>, e: &[(&str, EtatTache)]) -> Travail {
    let (plan, categories) = (plan(), categories());
    let routage = Routage {
        plan: Some(&plan),
        categories: Some(&categories),
    };
    s.rassembler(&routage, Fuseau::Paris, MIDI)
        .avec_etats(&etats(e))
}

fn ligne<'a>(t: &'a Travail, id: &str) -> &'a LigneTravail {
    t.lignes.iter().find(|l| l.id == id).unwrap()
}

/// `(identifiant, quantité en unités)` des tâches qui occupent la cuisine.
fn occupation(t: &Travail, r: Reservations) -> Vec<(String, i64)> {
    t.taches(&ParametresPreparation::default(), r)
        .into_iter()
        .map(|t| (t.id, t.quantite_milli / 1000))
        .collect()
}

#[test]
fn commande_du_site_promise_au_debut_du_creneau_et_routee() {
    let l = lignes(&[(1, "PIZZA", 2), (2, "COCA", 1)]);
    let s = Sources {
        site: vec![site("W1", EtatSite::APreparer, &l)],
        ..Sources::default()
    };
    let t = travail(&s, &[]);
    let taches = t.taches(&ParametresPreparation::default(), Reservations::Ignorees);
    assert_eq!(taches.len(), 2);
    for x in &taches {
        assert_eq!(x.promise_ms, Some(MIDI + 30 * MIN));
        assert_eq!(x.commande.as_deref(), Some("W1"));
    }
    assert_eq!(
        (taches[0].id.as_str(), taches[0].poste.as_str()),
        ("WEB:W1:1", "FOUR")
    );
    assert_eq!(taches[1].poste, "BAR");
}

/// SB-15 : une ligne terminée d'une commande en préparation n'occupe plus la cuisine.
#[test]
fn ligne_terminee_ne_compte_plus() {
    let l = lignes(&[(1, "PIZZA", 2), (2, "COCA", 1), (3, "PIZZA", 1)]);
    let s = Sources {
        site: vec![site("W1", EtatSite::APreparer, &l)],
        ..Sources::default()
    };
    let releve = s.rassembler(&Routage::default(), Fuseau::Paris, MIDI);
    assert_eq!(
        releve.ids().collect::<Vec<_>>(),
        ["WEB:W1:1", "WEB:W1:2", "WEB:W1:3"]
    );
    let e = [
        ("WEB:W1:1", EtatTache::Terminee),
        ("WEB:W1:2", EtatTache::EnCours),
    ];
    let t = travail(&s, &e);
    let vues = occupation(&t, Reservations::Comptees);
    assert_eq!(
        vues,
        [("WEB:W1:2".to_owned(), 1), ("WEB:W1:3".to_owned(), 1)]
    );
    let taches = t.taches(&ParametresPreparation::default(), Reservations::Comptees);
    assert_eq!(taches[0].commencee_ms, Some(MIDI - 2 * MIN));
}

#[test]
fn situations_d_une_commande_du_site() {
    let l = lignes(&[(1, "PIZZA", 1)]);
    let s = Sources {
        site: vec![
            site("RES", EtatSite::Reservee, &l),
            site("CLOSE", EtatSite::Close, &l),
            site("ANN", EtatSite::Annulee, &l),
        ],
        ..Sources::default()
    };
    // Réservée : place prise pour les créneaux, rien à l'écran de cuisine.
    let t = travail(&s, &[]);
    assert_eq!(
        occupation(&t, Reservations::Comptees),
        [("WEB:RES:1".to_owned(), 1)]
    );
    assert!(occupation(&t, Reservations::Ignorees).is_empty());
    assert!(t.lignes.iter().all(|l| !l.affichee()));
    // Annulée pendant sa préparation : signalée à l'écran, sans occuper le planning.
    let t = travail(&s, &[("WEB:ANN:1", EtatTache::EnCours)]);
    assert!(ligne(&t, "WEB:ANN:1").affichee() && ligne(&t, "WEB:ANN:1").annulee());
    assert!(occupation(&t, Reservations::Ignorees).is_empty());
}

/// DOM-05 : une annulation libère la cuisine, d'abord de ce qui n'est pas commencé.
#[test]
fn annulations_deduites() {
    let (un, deux, moins) = (
        lignes(&[(1, "PIZZA", 2)]),
        lignes(&[(1, "PIZZA", 1)]),
        lignes(&[(1, "PIZZA", 2)]),
    );
    let s = Sources {
        bons: vec![
            bon("B1", NatureBon::Envoi, 1, &un),
            bon("B2", NatureBon::Envoi, 2, &deux),
            bon("A3", NatureBon::Annulation, 3, &moins),
        ],
        ..Sources::default()
    };
    let t = travail(&s, &[("BON:B1:1", EtatTache::EnCours)]);
    assert!(
        ligne(&t, "BON:B2:1").annulee(),
        "pas commencée : annulée d'abord"
    );
    assert_eq!(
        occupation(&t, Reservations::Comptees),
        [("BON:B1:1".to_owned(), 1)]
    );
    assert!(t.annulations_sans_tache.is_empty());
    // Un envoi postérieur à l'annulation n'est pas touché ; une autre commande non plus.
    let mut s2 = s.clone();
    s2.bons[1].rang = 4;
    let t = travail(&s2, &[]);
    assert_eq!(
        occupation(&t, Reservations::Comptees),
        [("BON:B2:1".to_owned(), 1)]
    );
    s2.bons[2].commande = "C2";
    let t = travail(&s2, &[]);
    assert_eq!(occupation(&t, Reservations::Comptees).len(), 2);
    assert_eq!(t.annulations_sans_tache[0].quantite_milli, 2000);
    assert_eq!(t.annulations_sans_tache[0].bon_id, "A3");
}

/// DOM-09 : après un changement de plan, l'annulation vise le poste qui la reçoit.
#[test]
fn annulation_au_poste_qui_la_recoit() {
    let l = lignes(&[(1, "PIZZA", 1)]);
    let s = Sources {
        bons: vec![
            bon("B1", NatureBon::Envoi, 1, &l),
            Bon {
                poste: "BAR",
                ..bon("B2", NatureBon::Envoi, 2, &l)
            },
            bon("A3", NatureBon::Annulation, 3, &l),
        ],
        ..Sources::default()
    };
    let t = travail(&s, &[]);
    assert_eq!(
        occupation(&t, Reservations::Comptees),
        [("BON:B2:1".to_owned(), 1)]
    );
}

#[test]
fn annulation_d_une_commande_de_borne_reprise_en_caisse() {
    let (l, moins) = (lignes(&[(2, "PIZZA", 3)]), lignes(&[(7, "PIZZA", 1)]));
    let borne = CommandeBorne {
        commande_id: "K1",
        table: "T4",
        lignes: &l,
        recue_ms: MIDI - 20 * MIN,
        etat: EtatCommandeTable::PriseEnCharge,
    };
    let s = |borne| Sources {
        bornes: vec![borne],
        bons: vec![bon("A1", NatureBon::Annulation, 1, &moins)],
        ..Sources::default()
    };
    let t = travail(&s(borne), &[]);
    assert_eq!(
        occupation(&t, Reservations::Comptees),
        [("BORNE:K1:2".to_owned(), 2)]
    );
    for autre in [
        CommandeBorne {
            table: "T5",
            ..borne
        },
        CommandeBorne {
            recue_ms: MIDI,
            ..borne
        },
    ] {
        let t = travail(&s(autre), &[]);
        assert_eq!(occupation(&t, Reservations::Comptees)[0].1, 3);
        assert_eq!(t.annulations_sans_tache.len(), 1);
    }
    for etat in [EtatCommandeTable::Servie, EtatCommandeTable::Annulee] {
        let t = travail(&s(CommandeBorne { etat, ..borne }), &[]);
        assert!(occupation(&t, Reservations::Comptees).is_empty());
    }
}

/// Sans carte, les commandes s'affichent partout ; un bon garde le poste de sa caisse.
#[test]
fn carte_indisponible() {
    let l = lignes(&[(1, "PIZZA", 1)]);
    let s = Sources {
        site: vec![site("W1", EtatSite::APreparer, &l)],
        bons: vec![bon("B1", NatureBon::Envoi, 1, &l)],
        ..Sources::default()
    };
    let t = s
        .rassembler(&Routage::default(), Fuseau::Paris, MIDI)
        .avec_etats(&BTreeMap::new());
    assert!(!ligne(&t, "WEB:W1:1").routee);
    assert!(ligne(&t, "BON:B1:1").routee);
    assert_eq!(ligne(&t, "BON:B1:1").poste, "FOUR");
}

/// DOM-05 : échéance de 17:00 les jours de changement d'heure, et service de nuit.
#[test]
fn taches_d_avance_et_changement_d_heure() {
    // (instant de lecture, 17:00 locale) : 28/03/2027 à 01:30, 31/10/2027 à 01:30, jour ordinaire.
    for (maintenant, attendu, jour) in [
        (1_806_193_800_000, 1_806_246_000_000, "2027-03-28"),
        (1_824_939_000_000, 1_824_998_400_000, "2027-10-31"),
        (MIDI, MIDI + 300 * MIN, "2027-01-04"),
    ] {
        let jours = jours_d_avance(Fuseau::Paris, maintenant).unwrap();
        assert_eq!(jours[1].date().to_string(), jour);
        let tache = |id, jour, etat| TacheAvance {
            id,
            jour,
            libelle: "Pâte",
            quantite_milli: 1000,
            poste: "FOUR",
            duree_s: Some(600),
            echeance_min: 17 * 60,
            creee_ms: maintenant - 86_400_000,
            etat: EtatConnu {
                etat,
                depuis_ms: None,
            },
        };
        let s = Sources {
            avance: vec![
                tache("AVANCE:a:veille", jours[0], EtatTache::AFaire),
                tache("AVANCE:b:veille", jours[0], EtatTache::EnCours),
                tache("AVANCE:a:jour", jours[1], EtatTache::AFaire),
            ],
            ..Sources::default()
        };
        let releve = s.rassembler(&Routage::default(), Fuseau::Paris, maintenant);
        assert_eq!(releve.ids().count(), 0);
        let t = releve.avec_etats(&BTreeMap::new());
        let taches = t.taches(&ParametresPreparation::default(), Reservations::Comptees);
        let ids: Vec<&str> = taches.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["AVANCE:b:veille", "AVANCE:a:jour"], "{jour}");
        assert_eq!(taches[1].promise_ms, Some(attendu), "{jour}");
        assert_eq!((taches[1].duree_s, &taches[1].commande), (Some(600), &None));
    }
}

/// SB-07 : un créneau déclaré tenable n'est pas en retard sur l'écran de cuisine une fois
/// la commande passée.
#[test]
fn creneau_tenable_jamais_en_retard_en_cuisine() {
    let parametres = ParametresPreparation {
        articles: BTreeMap::from([(
            "PIZZA".to_owned(),
            TempsPreparation {
                fixe_s: 600,
                par_unite_s: 0,
            },
        )]),
        postes: BTreeMap::from([("FOUR".to_owned(), CapacitePoste::PAR_DEFAUT)]),
        ..ParametresPreparation::default()
    };
    let capacites = parametres.capacites().unwrap();
    let l = lignes(&[(1, "PIZZA", 1)]);
    // Four pris jusqu'à 12:20 par deux bons : une pizza de plus finit au plus tôt à 12:30.
    let (b1, b2) = (
        bon("B1", NatureBon::Envoi, 1, &l),
        bon("B2", NatureBon::Envoi, 2, &l),
    );
    let mut s = Sources {
        bons: vec![b1, b2],
        ..Sources::default()
    };
    let commande = |debut| CommandeSite {
        creneau_debut_ms: debut,
        recue_ms: MIDI,
        ..site("NEUVE", EtatSite::APreparer, &l)
    };
    let seule = Sources {
        site: vec![commande(MIDI)],
        ..Sources::default()
    };
    let type_ = travail(&seule, &[]).taches(&parametres, Reservations::Comptees);
    let debuts: Vec<i64> = (0..5).map(|i| MIDI + 15 * i * MIN).collect();
    let taches = travail(&s, &[]).taches(&parametres, Reservations::Comptees);
    let tenables = promesses_tenables(&taches, &type_, &debuts, &capacites, MIDI);
    assert_eq!(tenables, [false, false, true, true, true]);
    for (debut, tenable) in debuts.into_iter().zip(tenables) {
        s.site = vec![commande(debut)];
        let cuisine = travail(&s, &[]).taches(&parametres, Reservations::Ignorees);
        let retard = planifier(&cuisine, &capacites, MIDI)
            .taches
            .iter()
            .any(|t| t.retard_ms > 0);
        assert_eq!(retard, !tenable);
    }
}
