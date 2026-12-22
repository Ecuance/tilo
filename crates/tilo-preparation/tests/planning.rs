// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Planning de préparation (F-RES-07) : exemples et propriétés du calcul à rebours.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

mod ancien;

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use tilo_preparation::{
    CapacitePoste, Capacites, ErreurPreparation, EtatTache, ParametresPreparation, Planning, Tache,
    TachePlanifiee, TempsPreparation, nom_preparateur, planifier, promesses_tenables,
};

const MIN: i64 = 60_000;
/// Midi : les instants des exemples sont en minutes depuis midi.
const MIDI: i64 = 1_800_014_400_000;

fn h(minutes: i64) -> i64 {
    MIDI + minutes * MIN
}

fn temps(fixe_s: u32, par_unite_s: u32) -> TempsPreparation {
    TempsPreparation {
        fixe_s,
        par_unite_s,
    }
}

fn capacites(postes: &[(&str, u16)]) -> Capacites {
    Capacites::nouvelles(postes.iter().map(|(p, c)| {
        (
            (*p).to_owned(),
            CapacitePoste {
                capacite: *c,
                temps: temps(300, 0),
            },
        )
    }))
    .unwrap()
}

fn tache(id: &str, poste: &str, duree_min: u64, promise: Option<i64>, recue: i64) -> Tache {
    Tache {
        id: id.to_owned(),
        commande: None,
        poste: poste.to_owned(),
        libelle: id.to_owned(),
        quantite_milli: 1000,
        duree_s: Some(duree_min * 60),
        promise_ms: promise.map(h),
        recue_ms: h(recue),
        etat: EtatTache::AFaire,
        commencee_ms: None,
        preparateur: None,
    }
}

fn en_cours(mut t: Tache, depuis: i64) -> Tache {
    t.etat = EtatTache::EnCours;
    t.commencee_ms = Some(h(depuis));
    t
}

fn de<'a>(p: &'a Planning, id: &str) -> &'a TachePlanifiee {
    p.taches.iter().find(|t| t.tache.id == id).unwrap()
}

/// Début et fin en minutes depuis midi.
fn creneau(p: &Planning, id: &str) -> (i64, i64) {
    let t = de(p, id);
    ((t.debut_ms - MIDI) / MIN, (t.fin_ms - MIDI) / MIN)
}

fn ordre(p: &Planning) -> Vec<&str> {
    p.taches.iter().map(|t| t.tache.id.as_str()).collect()
}

#[test]
fn debut_au_plus_tard_depuis_l_heure_promise() {
    let p = planifier(
        &[tache("pizza", "FOUR", 10, Some(30), 0)],
        &capacites(&[("FOUR", 1)]),
        h(0),
    );
    assert_eq!(creneau(&p, "pizza"), (20, 30));
    assert_eq!(de(&p, "pizza").debut_au_plus_tard_ms, Some(h(20)));
    assert_eq!(de(&p, "pizza").retard_ms, 0);
}

#[test]
fn sans_heure_promise_des_reception() {
    let p = planifier(
        &[tache("lasagnes", "FOUR", 10, None, -3)],
        &capacites(&[("FOUR", 1)]),
        h(0),
    );
    assert_eq!(creneau(&p, "lasagnes"), (0, 10));
    assert_eq!(de(&p, "lasagnes").debut_au_plus_tard_ms, None);
    assert_eq!(de(&p, "lasagnes").retard_ms, 0);
}

#[test]
fn capacite_du_poste_respectee() {
    let taches = [
        tache("a", "FOUR", 10, Some(30), 0),
        tache("b", "FOUR", 10, Some(30), 1),
        tache("c", "FOUR", 10, Some(30), 2),
    ];
    // Une seule à la fois : l'attente avance les débuts, personne n'est en retard.
    let p = planifier(&taches, &capacites(&[("FOUR", 1)]), h(0));
    assert_eq!(creneau(&p, "a"), (0, 10));
    assert_eq!(creneau(&p, "b"), (10, 20));
    assert_eq!(creneau(&p, "c"), (20, 30));
    // Deux de front.
    let p = planifier(&taches, &capacites(&[("FOUR", 2)]), h(0));
    assert_eq!(creneau(&p, "a"), (10, 20));
    assert_eq!(creneau(&p, "b"), (20, 30));
    assert_eq!(creneau(&p, "c"), (20, 30));
    assert!(p.taches.iter().all(|t| t.retard_ms == 0));
}

#[test]
fn urgence_puis_anciennete() {
    let taches = [
        tache("tard", "FOUR", 10, Some(60), -30),
        tache("recente", "FOUR", 10, Some(20), -1),
        tache("ancienne", "FOUR", 10, Some(20), -5),
        tache("salle", "FOUR", 5, None, -2),
    ];
    let p = planifier(&taches, &capacites(&[("FOUR", 1)]), h(-5));
    assert_eq!(ordre(&p), ["salle", "ancienne", "recente", "tard"]);
    assert_eq!(creneau(&p, "ancienne"), (0, 10));
    assert_eq!(creneau(&p, "recente"), (10, 20));
    assert_eq!(creneau(&p, "tard"), (50, 60));
    // Échéance proche d'abord, même si la tâche longue devrait commencer plus tôt : personne
    // n'est en retard.
    let p = planifier(
        &[
            tache("longue", "FOUR", 30, Some(40), 0),
            tache("courte", "FOUR", 5, Some(16), 0),
        ],
        &capacites(&[("FOUR", 1)]),
        h(0),
    );
    assert_eq!(ordre(&p), ["courte", "longue"]);
    assert!(p.taches.iter().all(|t| t.retard_ms == 0));
}

#[test]
fn lignes_d_une_commande_finissent_ensemble() {
    let ligne = |id, poste, duree| Tache {
        commande: Some("site-41".to_owned()),
        ..tache(id, poste, duree, Some(30), 0)
    };
    let lignes = [
        ligne("pizza", "FOUR", 12),
        ligne("salade", "FROID", 3),
        ligne("cafe", "BAR", 1),
    ];
    let c = capacites(&[("FOUR", 1), ("FROID", 1), ("BAR", 1)]);
    let p = planifier(&lignes, &c, h(0));
    assert_eq!(creneau(&p, "pizza"), (18, 30));
    assert_eq!(creneau(&p, "salade"), (27, 30));
    assert_eq!(creneau(&p, "cafe"), (29, 30));
    // Heure promise intenable pour la pizza : la commande entière vise sa fin réelle.
    let p = planifier(&lignes, &c, h(25));
    assert_eq!(creneau(&p, "pizza"), (25, 37));
    assert_eq!(creneau(&p, "salade"), (34, 37));
    assert_eq!(creneau(&p, "cafe"), (36, 37));
    assert!(p.taches.iter().all(|t| t.retard_ms == 7 * MIN));
}

#[test]
fn retard_signale() {
    let c = capacites(&[("FOUR", 1)]);
    // Heure promise déjà passée.
    let p = planifier(&[tache("a", "FOUR", 10, Some(-5), -20)], &c, h(0));
    assert_eq!(creneau(&p, "a"), (0, 10));
    assert_eq!(de(&p, "a").retard_ms, 15 * MIN);
    // Retard dû à la seule capacité du poste.
    let p = planifier(
        &[
            tache("a", "FOUR", 10, Some(12), 0),
            tache("b", "FOUR", 10, Some(12), 1),
        ],
        &c,
        h(0),
    );
    assert_eq!(de(&p, "a").retard_ms, 0);
    assert_eq!(creneau(&p, "b"), (10, 20));
    assert_eq!(de(&p, "b").retard_ms, 8 * MIN);
}

#[test]
fn place_libre_avant_utilisee_plutot_qu_un_retard() {
    // Deux de front, une place prise jusqu'à 20 : « b » tient dans l'autre avant « a ».
    let p = planifier(
        &[
            tache("salle", "FOUR", 20, None, 0),
            tache("a", "FOUR", 5, Some(20), 0),
            tache("b", "FOUR", 5, Some(20), 1),
        ],
        &capacites(&[("FOUR", 2)]),
        h(0),
    );
    assert_eq!(p.taches.len(), 3);
    assert!(p.taches.iter().all(|t| t.retard_ms == 0), "{p:?}");
}

#[test]
fn commande_promise_urgente_passe_avant_la_salle() {
    let c = capacites(&[("FOUR", 1)]);
    // Salle reçue à 0, classée à 15 ; promesses à 10 et 12, plus urgentes et tenables.
    let salle = tache("salle", "FOUR", 8, None, 0);
    let p = planifier(
        &[
            salle.clone(),
            tache("a", "FOUR", 5, Some(10), 1),
            tache("b", "FOUR", 2, Some(12), 1),
        ],
        &c,
        h(1),
    );
    assert_eq!(ordre(&p), ["a", "b", "salle"]);
    assert!(p.taches.iter().all(|t| t.retard_ms == 0));
    // Le poste n'attend pas : les promesses sont avancées pour libérer la place au plus tôt.
    assert_eq!(creneau(&p, "salle"), (8, 16));
    // Une commande déjà en retard reste la plus urgente, même si sa fin possible est lointaine.
    let retard = Tache {
        commande: Some("c".to_owned()),
        ..tache("retard", "FOUR", 20, Some(-1), -30)
    };
    let p = planifier(&[salle, retard], &c, h(0));
    assert_eq!(ordre(&p), ["retard", "salle"]);
}

#[test]
fn tache_de_salle_ancienne_passe_avant_une_promesse_lointaine() {
    let c = capacites(&[("FOUR", 1)]);
    let promise = tache("promise", "FOUR", 10, Some(12), -20);
    // Reçue il y a 10 min : classée à 5, avant la promesse à 12, qui sera en retard.
    let p = planifier(
        &[promise.clone(), tache("salle", "FOUR", 10, None, -10)],
        &c,
        h(0),
    );
    assert_eq!(ordre(&p), ["salle", "promise"]);
    assert_eq!(creneau(&p, "salle"), (0, 10));
    assert_eq!(de(&p, "salle").retard_ms, 0);
    assert_eq!(de(&p, "promise").retard_ms, 8 * MIN);
    // Reçue à l'instant : classée à 15, elle laisse passer la promesse.
    let neuve = tache("salle", "FOUR", 10, None, 0);
    let p = planifier(&[promise.clone(), neuve.clone()], &c, h(0));
    assert_eq!(ordre(&p), ["promise", "salle"]);
    assert_eq!(de(&p, "promise").retard_ms, 0);
    // Délai visé plus court : elle repasse devant.
    let c = c.avec_delai_sans_promesse_s(600).unwrap();
    let p = planifier(&[promise, neuve], &c, h(0));
    assert_eq!(ordre(&p), ["salle", "promise"]);
}

#[test]
fn poste_libre_commence_tout_de_suite() {
    let c = capacites(&[("FOUR", 1)]);
    let salle = tache("salle", "FOUR", 5, None, 0);
    let p = planifier(std::slice::from_ref(&salle), &c, h(0));
    assert_eq!(creneau(&p, "salle"), (0, 5));
    // Une promesse plus urgente mais encore loin de son début ne retient pas le poste.
    let p = planifier(
        &[tache("promise", "FOUR", 5, Some(12), -5), salle],
        &c,
        h(0),
    );
    assert_eq!(creneau(&p, "salle"), (0, 5));
    assert_eq!(creneau(&p, "promise"), (7, 12));
}

#[test]
fn sans_duree_connue_temps_du_poste() {
    let c = Capacites::nouvelles([(
        "FOUR".to_owned(),
        CapacitePoste {
            capacite: 1,
            temps: temps(120, 90),
        },
    )])
    .unwrap();
    let mut t = tache("a", "FOUR", 0, Some(30), 0);
    t.duree_s = None;
    t.quantite_milli = 2500;
    // 120 + 90 × 2,5 = 345 s.
    assert_eq!(planifier(&[t.clone()], &c, h(0)).taches[0].duree_s, 345);
    // Poste non paramétré : temps par défaut.
    t.poste = "AUTRE".to_owned();
    assert_eq!(planifier(&[t], &c, h(0)).taches[0].duree_s, 300);
}

#[test]
fn tache_en_cours_occupe_son_poste() {
    let c = capacites(&[("FOUR", 1)]);
    let encours = en_cours(tache("prise", "FOUR", 10, Some(8), -10), -4);
    let p = planifier(&[tache("a", "FOUR", 5, None, -9), encours], &c, h(0));
    assert_eq!(creneau(&p, "prise"), (-4, 6));
    assert_eq!(creneau(&p, "a"), (6, 11));
    // Durée dépassée : elle occupe encore le poste.
    let encours = en_cours(tache("prise", "FOUR", 10, None, -40), -30);
    let p = planifier(&[tache("a", "FOUR", 5, None, -9), encours], &c, h(0));
    assert_eq!(creneau(&p, "prise"), (-30, 1));
    assert_eq!(creneau(&p, "a"), (1, 6));
}

#[test]
fn taches_closes_absentes_et_planning_vide() {
    let c = capacites(&[("FOUR", 1)]);
    assert!(planifier(&[], &c, h(0)).taches.is_empty());
    let clos = [EtatTache::Terminee, EtatTache::Annulee].map(|etat| Tache {
        etat,
        ..tache("x", "FOUR", 10, None, 0)
    });
    assert!(planifier(&clos, &c, h(0)).taches.is_empty());
}

#[test]
fn capacite_nulle_refusee() {
    let poste = |capacite| {
        Capacites::nouvelles([(
            "FOUR".to_owned(),
            CapacitePoste {
                capacite,
                temps: temps(60, 0),
            },
        )])
    };
    assert!(matches!(
        poste(0),
        Err(ErreurPreparation::Capacite { capacite: 0, .. })
    ));
    assert!(poste(100).is_err());
    assert!(poste(99).is_ok());
}

#[test]
fn duree_arrondie_au_dessus() {
    assert_eq!(temps(0, 10).duree_s(1001), 11);
    assert_eq!(temps(0, 10).duree_s(1000), 10);
    assert_eq!(temps(30, 1).duree_s(1), 31);
    assert_eq!(temps(30, 10).duree_s(-5000), 30);
    assert_eq!(
        temps(u32::MAX, u32::MAX).duree_s(i64::MAX),
        // Aucun débordement : valeur exacte, sur 128 bits, ramenée à u64.
        u64::try_from(
            u128::from(u32::MAX)
                + (u128::from(u32::MAX) * u128::from(i64::MAX.unsigned_abs())).div_ceil(1000)
        )
        .unwrap_or(u64::MAX)
    );
}

#[test]
fn parametres_controles() {
    let mut p = ParametresPreparation {
        postes: BTreeMap::from([(
            "FOUR".to_owned(),
            CapacitePoste {
                capacite: 2,
                temps: temps(300, 0),
            },
        )]),
        articles: BTreeMap::from([("PIZZA".to_owned(), temps(60, 120))]),
        ..ParametresPreparation::default()
    };
    p.valider().unwrap();
    assert_eq!(p.duree_article_s("PIZZA", 3000), Some(420));
    assert_eq!(p.duree_article_s("INCONNU", 3000), None);
    p.articles.insert("NUL".to_owned(), temps(0, 0));
    assert!(matches!(p.valider(), Err(ErreurPreparation::Temps { .. })));
    p.articles.insert("NUL".to_owned(), temps(86_401, 0));
    assert!(p.valider().is_err());
    p.articles.clear();
    assert_eq!(p.delai_sans_promesse_s, 900);
    p.delai_sans_promesse_s = 0;
    assert!(p.valider().is_err());
    p.delai_sans_promesse_s = 900;
    p.valider().unwrap();
    p.postes
        .insert("four".to_owned(), CapacitePoste::PAR_DEFAUT);
    assert!(p.valider().is_err());
}

#[test]
fn nom_de_preparateur_borne() {
    assert_eq!(nom_preparateur("  Sam ").unwrap(), "Sam");
    assert!(nom_preparateur(&"é".repeat(24)).is_ok());
    assert!(nom_preparateur(&"é".repeat(25)).is_err());
    assert!(nom_preparateur("   ").is_err());
    assert!(nom_preparateur("a\nb").is_err());
}

#[test]
fn transitions_des_etats() {
    use EtatTache::{AFaire, Annulee, EnCours, Terminee};
    let tous = [AFaire, EnCours, Terminee, Annulee];
    let permises: Vec<_> = tous
        .iter()
        .flat_map(|a| tous.iter().map(move |b| (*a, *b)))
        .filter(|(a, b)| a.peut_passer_a(*b))
        .collect();
    assert_eq!(
        permises,
        [
            (AFaire, EnCours),
            (AFaire, Annulee),
            (EnCours, AFaire),
            (EnCours, Terminee),
            (EnCours, Annulee),
        ]
    );
    assert!(
        tous.iter()
            .all(|e| EtatTache::depuis_code(e.code()) == Some(*e))
    );
}

const POSTES: [&str; 3] = ["FOUR", "BAR", "NON_PARAMETRE"];

/// Tâches quelconques ; `extremes` : instants et durées de tout le domaine.
fn taches(extremes: bool) -> impl Strategy<Value = Vec<Tache>> {
    let instant = move || {
        if extremes {
            prop_oneof![any::<i64>(), Just(i64::MIN), Just(i64::MAX), -90_i64..90].boxed()
        } else {
            (-90_i64..90).prop_map(h).boxed()
        }
    };
    let duree = if extremes {
        prop_oneof![any::<u64>(), Just(0), Just(u64::MAX)].boxed()
    } else {
        (0_u64..3000).boxed()
    };
    let une = (
        0_usize..3,
        proptest::option::of(0_u8..4),
        proptest::option::of(duree),
        proptest::option::of(instant()),
        instant(),
        0_u8..6,
        proptest::option::of(instant()),
        any::<i64>(),
    );
    proptest::collection::vec(une, 0..25).prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(
                |(i, (poste, cmd, duree_s, promise_ms, recue_ms, etat, debut, q))| Tache {
                    id: format!("t{i:02}"),
                    commande: cmd.map(|c| format!("c{c}")),
                    poste: POSTES[poste].to_owned(),
                    libelle: String::new(),
                    quantite_milli: q,
                    duree_s,
                    promise_ms,
                    recue_ms,
                    etat: match etat {
                        0 => EtatTache::EnCours,
                        1 => EtatTache::Terminee,
                        2 => EtatTache::Annulee,
                        _ => EtatTache::AFaire,
                    },
                    commencee_ms: debut,
                    preparateur: None,
                },
            )
            .collect()
    })
}

/// Aucune tâche perdue ni doublée ; capacité respectée au début de chaque tâche conseillée.
fn verifier(entree: &[Tache], c: &Capacites, maintenant: i64) -> Result<(), TestCaseError> {
    let p = planifier(entree, c, maintenant);
    let mut attendues: Vec<&Tache> = entree
        .iter()
        .filter(|t| matches!(t.etat, EtatTache::AFaire | EtatTache::EnCours))
        .collect();
    let mut rendues: Vec<&Tache> = p.taches.iter().map(|t| &t.tache).collect();
    attendues.sort_by(|a, b| a.id.cmp(&b.id));
    rendues.sort_by(|a, b| a.id.cmp(&b.id));
    prop_assert_eq!(rendues, attendues);
    for t in &p.taches {
        prop_assert!(t.debut_ms <= t.fin_ms);
        if t.tache.etat == EtatTache::EnCours {
            continue;
        }
        prop_assert!(t.debut_ms >= maintenant);
        // L'occupation n'augmente qu'à un début : le contrôler là suffit.
        let de_front = p
            .taches
            .iter()
            .filter(|x| {
                x.tache.poste == t.tache.poste && x.debut_ms <= t.debut_ms && t.debut_ms < x.fin_ms
            })
            .count();
        prop_assert!(
            de_front <= usize::from(c.poste(&t.tache.poste).capacite),
            "{} tâches de front : {:?}",
            de_front,
            p
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn deterministe_quel_que_soit_l_ordre_d_entree(
        (entree, melangee) in taches(false)
            .prop_flat_map(|v| (Just(v.clone()), Just(v).prop_shuffle())),
        four in 1_u16..4,
    ) {
        let c = capacites(&[("FOUR", four), ("BAR", 1)]);
        let p = planifier(&entree, &c, h(0));
        prop_assert_eq!(&p, &planifier(&entree, &c, h(0)));
        prop_assert_eq!(&p, &planifier(&melangee, &c, h(0)));
    }

    #[test]
    fn rien_de_perdu_capacite_jamais_depassee(
        entree in taches(false), four in 1_u16..4, bar in 1_u16..4,
    ) {
        verifier(&entree, &capacites(&[("FOUR", four), ("BAR", bar)]), h(0))?;
    }

    #[test]
    fn entrees_extremes_sans_panique(entree in taches(true), maintenant in any::<i64>()) {
        verifier(&entree, &capacites(&[("FOUR", 2)]), maintenant)?;
    }

    #[test]
    fn retard_exact(entree in taches(false)) {
        let p = planifier(&entree, &capacites(&[("FOUR", 2)]), h(0));
        for t in &p.taches {
            let attendu = t.tache.promise_ms.map_or(0, |x| (t.fin_ms - x).max(0));
            prop_assert_eq!(t.retard_ms, attendu);
        }
    }

    /// Les tâches sans heure promise ne mettent en retard aucune promesse plus urgente qu'elles.
    #[test]
    fn salle_sans_effet_sur_les_promesses_plus_urgentes(
        entree in taches(false), four in 1_u16..4,
    ) {
        let c = capacites(&[("FOUR", four)]);
        let (salle, promises): (Vec<Tache>, Vec<Tache>) = entree
            .iter()
            .cloned()
            .partition(|t| t.promise_ms.is_none() && t.etat == EtatTache::AFaire);
        let premiere = salle.iter().map(|t| t.recue_ms.min(h(0)) + 15 * MIN).min();
        let sans = planifier(&promises, &c, h(0));
        let avec = planifier(&entree, &c, h(0));
        for t in &sans.taches {
            if t.retard_ms == 0 && t.tache.promise_ms.is_some() && t.tache.promise_ms < premiere {
                prop_assert_eq!(de(&avec, &t.tache.id).retard_ms, 0);
            }
        }
    }

    /// Sans contrainte de capacité, toute commande tenable finit exactement à l'heure promise.
    #[test]
    fn commande_tenable_a_l_heure(durees in proptest::collection::vec(1_u64..30, 1..8)) {
        let entree: Vec<Tache> = durees.iter().enumerate().map(|(i, d)| Tache {
            commande: Some("c".to_owned()),
            ..tache(&format!("t{i}"), POSTES[i % 2], *d, Some(30), 0)
        }).collect();
        let p = planifier(&entree, &capacites(&[("FOUR", 9), ("BAR", 9)]), h(0));
        prop_assert_eq!(p.taches.len(), durees.len());
        prop_assert!(p.taches.iter().all(|t| t.fin_ms == h(30) && t.retard_ms == 0));
    }
}

/// Poste très chargé : nombreuses tâches serrées, promises ou non, durées variées.
fn service_charge() -> impl Strategy<Value = Vec<Tache>> {
    let une = (
        0_usize..2,
        proptest::option::of(0_u8..12),
        1_u64..25,
        proptest::option::weighted(0.8, 0_i64..90),
        -30_i64..1,
        0_u8..12,
    );
    proptest::collection::vec(une, 0..90).prop_map(|v| {
        v.into_iter()
            .enumerate()
            .map(|(i, (poste, cmd, duree, promise, recue, etat))| {
                let t = Tache {
                    commande: cmd.map(|c| format!("c{c}")),
                    ..tache(&format!("t{i:02}"), POSTES[poste], duree, promise, recue)
                };
                if etat == 0 { en_cours(t, recue) } else { t }
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, failure_persistence: None, ..ProptestConfig::default() })]

    /// DOM-08 : même planning que le calcul d'origine, au millième de seconde.
    #[test]
    fn identique_au_calcul_d_origine(
        entree in prop_oneof![taches(false), taches(true), service_charge()],
        four in 1_u16..5, bar in 1_u16..3, maintenant in prop_oneof![Just(h(0)), any::<i64>()],
    ) {
        let c = capacites(&[("FOUR", four), ("BAR", bar)]);
        for instant in [h(0), maintenant] {
            prop_assert_eq!(
                planifier(&entree, &c, instant),
                ancien::planifier(&entree, &c, instant)
            );
        }
    }

    /// DOM-08 : le calcul groupé des créneaux rend la réponse du calcul d'origine, refait en
    /// entier pour chaque créneau.
    #[test]
    fn creneaux_identiques_au_calcul_d_origine(
        entree in prop_oneof![taches(false), service_charge()],
        lignes in proptest::collection::vec((0_usize..3, 1_u64..30), 1..4),
        promesses in proptest::collection::vec(-20_i64..180, 0..6),
        four in 1_u16..4,
    ) {
        let c = capacites(&[("FOUR", four), ("BAR", 1)]);
        let ajoutee: Vec<Tache> = lignes.iter().enumerate().map(|(i, (p, d))| Tache {
            commande: Some("TYPE".to_owned()),
            ..tache(&format!("TYPE:{i}"), POSTES[*p], *d, None, 0)
        }).collect();
        let en_retard = |taches: &[Tache]| -> BTreeSet<String> {
            ancien::planifier(taches, &c, h(0)).taches.into_iter()
                .filter(|t| t.retard_ms > 0).map(|t| t.tache.id).collect()
        };
        let deja = en_retard(&entree);
        let attendu: Vec<bool> = promesses.iter().map(|p| {
            let mut toutes = entree.clone();
            toutes.extend(ajoutee.iter().cloned().map(|t| Tache { promise_ms: Some(h(*p)), ..t }));
            en_retard(&toutes).is_subset(&deja)
        }).collect();
        let instants: Vec<i64> = promesses.iter().map(|p| h(*p)).collect();
        prop_assert_eq!(promesses_tenables(&entree, &ajoutee, &instants, &c, h(0)), attendu);
    }
}
