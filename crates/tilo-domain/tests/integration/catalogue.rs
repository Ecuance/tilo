// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests de l'instantané de catalogue et de la résolution du prix et du taux (catalogue § 7, I-CAT).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use crate::commun;

use commun::*;
use proptest::prelude::*;
use tilo_domain::catalogue::*;
use tilo_domain::erreurs::{ErreurInstantane, ErreurResolution};
use tilo_domain::valeurs::*;

#[test]
fn prix_et_taux_de_base() {
    let cat = catalogue();
    let l = resoudre_ligne(
        &cat,
        &contexte(),
        &demande(CAFE, 2000, instant(2027, 3, 15, 10, 0)),
    )
    .unwrap();
    assert_eq!(l.prix.pu, m(250));
    let t = l.taux.unwrap();
    assert_eq!(t.taux, taux(550));
    assert_eq!(t.code_taux, CodeTaux::Reduit);
    assert_eq!(t.regime, RegimeConsommation::AEmporter);
    assert_eq!(t.classe.as_str(), "ALIMENTAIRE");
    assert!(
        matches!(l.prix.origine, OriginePrix::Liste { ref liste, .. } if liste.as_str() == "BASE")
    );
}

#[test]
fn regime_de_ligne_prioritaire() {
    let cat = catalogue();
    let mut d = demande(CAFE, 1000, instant(2027, 3, 15, 10, 0));
    d.regime_ligne = Some(RegimeConsommation::SurPlace);
    let l = resoudre_ligne(&cat, &contexte(), &d).unwrap();
    assert_eq!(l.taux.unwrap().taux, taux(1000));
}

#[test]
fn ordre_de_specificite_des_listes() {
    let cat = catalogue();
    let mut ctx = contexte();
    ctx.etablissement = ETAB_PARIS;
    let d = demande(CAFE, 1000, instant(2027, 3, 15, 10, 0));
    assert_eq!(resoudre_ligne(&cat, &ctx, &d).unwrap().prix.pu, m(280));
    // Le groupe de clients (niveau 6) l'emporte sur l'établissement (niveau 2).
    ctx.groupes_client = vec![GROUPE_ADH];
    assert_eq!(resoudre_ligne(&cat, &ctx, &d).unwrap().prix.pu, m(200));
    // Une liste sans prix pour l'article est sautée.
    let d = demande(BIERE, 1000, instant(2027, 3, 15, 10, 0));
    assert_eq!(resoudre_ligne(&cat, &ctx, &d).unwrap().prix.pu, m(500));
}

#[test]
fn base_ht_sans_liste_refusee() {
    let cat = catalogue();
    let mut ctx = contexte();
    ctx.base_ticket = BasePrix::Ht;
    let r = resoudre_ligne(
        &cat,
        &ctx,
        &demande(CAFE, 1000, instant(2027, 3, 15, 10, 0)),
    );
    assert_eq!(r, Err(ErreurResolution::ArticleSansPrix(CAFE)));
}

#[test]
fn aucune_resolution_sans_entree_de_matrice() {
    let cat = catalogue();
    let mut ctx = contexte();
    ctx.regle_tva_speciale = Some(code("FRANCHISE"));
    // Couvert : alimentaire sur place.
    let mut d = demande(CAFE, 1000, instant(2027, 3, 15, 10, 0));
    d.regime_ligne = Some(RegimeConsommation::SurPlace);
    let t = resoudre_ligne(&cat, &ctx, &d).unwrap().taux.unwrap();
    assert_eq!(t.taux, TauxTva::ZERO);
    assert!(t.mention.is_some());
    // Non couvert : alcool → refus, jamais de repli sur la règle du territoire.
    let r = resoudre_ligne(
        &cat,
        &ctx,
        &demande(BIERE, 1000, instant(2027, 3, 15, 10, 0)),
    );
    assert!(matches!(r, Err(ErreurResolution::TauxIndetermine { .. })));
    // Avant l'effet de la matrice : refus.
    let r = resoudre_ligne(
        &catalogue(),
        &contexte(),
        &demande(CAFE, 1000, instant(2025, 12, 31, 10, 0)),
    );
    assert!(matches!(
        r,
        Err(ErreurResolution::TauxIndetermine { .. }) | Err(ErreurResolution::ArticleSansPrix(_))
    ));
}

#[test]
fn quantites_et_saisies() {
    let cat = catalogue();
    let ctx = contexte();
    let i = instant(2027, 3, 15, 10, 0);
    assert_eq!(
        resoudre_ligne(&cat, &ctx, &demande(CAFE, 1500, i)),
        Err(ErreurResolution::QuantiteInvalide)
    );
    assert_eq!(
        resoudre_ligne(&cat, &ctx, &demande(CAFE, 0, i)),
        Err(ErreurResolution::QuantiteInvalide)
    );
    assert!(resoudre_ligne(&cat, &ctx, &demande(POMMES, 1234, i)).is_ok());
    let mut d = demande(DIVERS, 1000, i);
    d.saisie = SaisiePrix::PrixLibre(m(777));
    assert_eq!(resoudre_ligne(&cat, &ctx, &d).unwrap().prix.pu, m(777));
    let mut d = demande(CAFE, 1000, i);
    d.saisie = SaisiePrix::PrixLibre(m(1));
    assert_eq!(
        resoudre_ligne(&cat, &ctx, &d),
        Err(ErreurResolution::SaisieIncompatible)
    );
    assert_eq!(
        resoudre_ligne(&cat, &ctx, &demande(MENU, 1000, i)),
        Err(ErreurResolution::NatureNonVendable(MENU))
    );
}

#[test]
fn happy_hour_sur_creneau() {
    let cat = catalogue();
    let ctx = contexte();
    // Lundi 15 mars 2027, 18 h 30 : -50 %.
    let l = resoudre_ligne(
        &cat,
        &ctx,
        &demande(BIERE, 1000, instant(2027, 3, 15, 18, 30)),
    )
    .unwrap();
    assert_eq!(l.remises.len(), 1);
    assert_eq!(l.remises[0].montant, m(250));
    // 20 h 00 : fin exclue.
    let l = resoudre_ligne(
        &cat,
        &ctx,
        &demande(BIERE, 1000, instant(2027, 3, 15, 20, 0)),
    )
    .unwrap();
    assert!(l.remises.is_empty());
    // Samedi : hors créneau.
    let l = resoudre_ligne(
        &cat,
        &ctx,
        &demande(BIERE, 1000, instant(2027, 3, 20, 18, 30)),
    )
    .unwrap();
    assert!(l.remises.is_empty());
}

#[test]
fn promotion_annoncee_avec_prix_barre() {
    let cat = catalogue();
    let l = resoudre_ligne(
        &cat,
        &contexte(),
        &demande(POMMES, 1500, instant(2027, 3, 15, 10, 0)),
    )
    .unwrap();
    // brut = arrondir(349 × 1,5) = 524 ; cible = arrondir(299 × 1,5) = 449 ; remise 75.
    assert_eq!(l.remises[0].montant, m(75));
    assert_eq!(l.prix_barre, Some(m(349)));
    insta::assert_json_snapshot!("ligne_pommes_promo", l);
}

/// LEG-CAT-11, I-CAT-23 : un prix de référence qui ne dépasse pas le prix demandé n'est pas
/// barré ; la remise, elle, reste accordée.
#[test]
fn reference_non_superieure_au_prix_jamais_barree() {
    for (reference, barre) in [(298, None), (299, None), (300, Some(m(300)))] {
        let mut d = donnees();
        d.regles_prix[1].prix_reference[0].montant = m(reference);
        let cat = InstantaneCatalogue::construire(d).unwrap();
        for milli in [1000, 2000] {
            let i = instant(2027, 3, 10, 12, 0);
            let l = resoudre_ligne(&cat, &contexte(), &demande(POMMES, milli, i)).unwrap();
            assert_eq!(l.prix_barre, barre, "référence {reference}");
            assert_eq!(l.remises.len(), 1);
        }
    }
}

proptest! {
    /// Tout prix barré dépasse strictement le prix unitaire net, promotions cumulées comprises ;
    /// une référence supérieure est toujours montrée (LEG-CAT-11).
    #[test]
    fn prix_barre_toujours_superieur_au_prix_net(
        prix in 1_i64..5_000, reference in 1_i64..5_000, bp in 1_u16..=10_000,
        cumul in proptest::option::of(1_u16..=10_000), milli in 1_i64..20_000,
    ) {
        let mut d = donnees();
        let serie = d.prix.iter_mut().find(|s| s.article == POMMES).unwrap();
        serie.versions[0].contenu.periodes[0].montant = m(prix);
        d.regles_prix[1].valeur = ValeurRegle::RemisePourcent(bp);
        d.regles_prix[1].prix_reference[0].montant = m(reference);
        if let Some(bp) = cumul {
            let mut autre = d.regles_prix[1].clone();
            autre.id = tilo_domain::identifiants::ReglePrixId::depuis_u128(502);
            autre.code = code("CUMUL");
            autre.valeur = ValeurRegle::RemisePourcent(bp);
            autre.cumulable = true;
            autre.annonce_reduction = false;
            autre.prix_reference = vec![];
            d.regles_prix.push(autre);
        }
        let cat = InstantaneCatalogue::construire(d).unwrap();
        let i = instant(2027, 3, 10, 12, 0);
        let l = resoudre_ligne(&cat, &contexte(), &demande(POMMES, milli, i)).unwrap();
        let brut = tilo_domain::calcul::brut(l.prix.pu, l.quantite).unwrap().centimes();
        let net = brut - l.remises.iter().map(|r| r.montant.centimes()).sum::<i64>();
        let superieure = i128::from(reference) * i128::from(milli) > i128::from(net) * 1000;
        let annoncee = l.remises.iter().any(|r| matches!(
            &r.origine, OrigineRemise::Promotion { code, .. } if code.as_str() == "PROMO_EPICERIE"
        ));
        prop_assert_eq!(l.prix_barre, (annoncee && superieure).then(|| m(reference)));
    }
}

// LEG-CAT-06, TECH-CAT-06 : ventilation du menu par composant.
#[test]
fn menu_ventile_au_prorata() {
    let cat = catalogue();
    let choix = [
        ChoixSaisi {
            groupe: code("PLAT"),
            article: SANDWICH,
        },
        ChoixSaisi {
            groupe: code("BOISSON"),
            article: BIERE,
        },
    ];
    let c = resoudre_composition(
        &cat,
        &contexte(),
        &demande(MENU, 1000, instant(2027, 3, 15, 12, 0)),
        &choix,
    )
    .unwrap();
    assert_eq!(c.menu.role, RoleLigne::Composition);
    assert_eq!(c.menu.pu_affiche, Some(m(1200)));
    assert_eq!(c.composants[0].prix.pu, m(678));
    assert_eq!(c.composants[1].prix.pu, m(622)); // 522 + supplément 100
    assert_eq!(c.composants[0].taux.as_ref().unwrap().taux, taux(550));
    assert_eq!(c.composants[1].taux.as_ref().unwrap().taux, taux(2000));
    // Choix manquant : refus.
    let r = resoudre_composition(
        &cat,
        &contexte(),
        &demande(MENU, 1000, instant(2027, 3, 15, 12, 0)),
        &choix[..1],
    );
    assert!(matches!(r, Err(ErreurResolution::CompositionInvalide(_))));
}

// LEG-CAT-01, TECH-CAT-03 : taux versionnés par date d'effet.
#[test]
fn taux_programme_et_annule_avant_effet() {
    // Exemple du catalogue § 2.3 (valeurs fictives) : hausse programmée puis annulée.
    let mut d = donnees();
    let normal = d
        .taux
        .iter_mut()
        .find(|s| s.code == CodeTaux::Normal)
        .unwrap();
    normal.versions.push(Version {
        version: 2,
        valide_depuis: h(2027, 11, 20, 9, 0),
        effet: dm(2027, 11, 21),
        contenu: vec![
            PeriodeTaux {
                intervalle: Intervalle::nouveau(dc(2027, 11, 21), Some(dc(2028, 1, 1))),
                ..periode_taux(2000, CategorieTvaUntdid::S)
            },
            PeriodeTaux {
                intervalle: Intervalle::depuis(dc(2028, 1, 1)),
                ..periode_taux(2100, CategorieTvaUntdid::S)
            },
        ],
    });
    let cat_v2 = InstantaneCatalogue::construire(d.clone()).unwrap();
    let biere = |c: &InstantaneCatalogue| {
        resoudre_ligne(
            c,
            &contexte(),
            &demande(BIERE, 1000, instant(2028, 1, 5, 10, 0)),
        )
        .unwrap()
        .taux
        .unwrap()
    };
    assert_eq!(biere(&cat_v2).taux, taux(2100));
    let normal = d
        .taux
        .iter_mut()
        .find(|s| s.code == CodeTaux::Normal)
        .unwrap();
    normal.versions.push(Version {
        version: 3,
        valide_depuis: h(2027, 12, 10, 9, 0),
        effet: dm(2027, 12, 11),
        contenu: vec![PeriodeTaux {
            intervalle: Intervalle::depuis(dc(2027, 12, 11)),
            ..periode_taux(2000, CategorieTvaUntdid::S)
        }],
    });
    let cat_v3 = InstantaneCatalogue::construire(d).unwrap();
    let t = biere(&cat_v3);
    assert_eq!((t.taux, t.version_taux), (taux(2000), 3));
}

// TECH-CAT-02 : matrice de TVA incomplète refusée.
#[test]
fn instantane_refuse_les_jeux_invalides() {
    // Retroactivité (I-CAT-06).
    let mut d = donnees();
    d.prix[0].versions[0].contenu.periodes[0].intervalle = Intervalle::depuis(h(2025, 1, 1, 0, 0));
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::Retroactivite(_))
    ));
    // Deux listes BASE (I-CAT-20).
    let mut d = donnees();
    d.listes[1].type_liste = TypeListe::Base;
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::ListeBase(_))
    ));
    // Matrice incomplète (I-CAT-17).
    let mut d = donnees();
    d.regles_tva[0].versions[0].contenu.entrees.pop();
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::MatriceIncomplete(_))
    ));
    // Taux > 0 sur un code à taux nul (I-CAT-19).
    let mut d = donnees();
    d.taux.push(serie_taux(CodeTaux::Exonere, 550));
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::TauxIncoherent(_))
    ));
    // Promotion annoncée sans prix de référence (I-CAT-23).
    let mut d = donnees();
    d.regles_prix[1].prix_reference.clear();
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::Promotion(_))
    ));
    // Nature hors CA active (D-CLO-04).
    let mut d = donnees();
    d.articles[0].nature = NatureArticle::Recharge;
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::Article(_))
    ));
    // Cycle de catégories (I-CAT-10).
    let mut d = donnees();
    d.categories[0].parent = Some(CAT_FROID);
    d.categories[1].parent = Some(CAT_BOISSONS);
    assert!(matches!(
        InstantaneCatalogue::construire(d),
        Err(ErreurInstantane::Categories(_))
    ));
}

fn intervalles() -> impl Strategy<Value = Vec<(i64, Option<i64>)>> {
    prop::collection::vec((0_i64..100, prop::option::of(1_i64..30)), 1..6)
        .prop_map(|v| v.into_iter().map(|(d, l)| (d, l.map(|l| d + l))).collect())
}

fn chevauche(a: (i64, Option<i64>), b: (i64, Option<i64>)) -> bool {
    a.1.is_none_or(|f| b.0 < f) && b.1.is_none_or(|f| a.0 < f)
}

proptest! {
    /// I-CAT-08 : un instantané n'est accepté que si aucune période d'une même clé ne chevauche.
    #[test]
    fn aucun_chevauchement_accepte(iv in intervalles()) {
        let jour = |n: i64| tilo_domain::temps::Horodatage::depuis_micros(h(2026, 1, 1, 0, 0).micros() + n * 86_400_000_000);
        let mut d = donnees();
        d.prix[0].versions[0].contenu.periodes = iv
            .iter()
            .map(|&(a, b)| PeriodePrix { palier: Quantite::ZERO, intervalle: Intervalle::nouveau(jour(a), b.map(jour)), montant: m(100) })
            .collect();
        let oracle = iv.iter().enumerate().any(|(i, a)| iv.iter().skip(i + 1).any(|b| chevauche(*a, *b)));
        let r = InstantaneCatalogue::construire(d);
        if oracle {
            prop_assert!(matches!(r, Err(ErreurInstantane::Chevauchement(_))));
        } else {
            prop_assert!(r.is_ok());
        }
    }

    /// P-06 : toute matrice de territoire acceptée résout toute (classe, régime, date ≥ effet) ;
    /// toute matrice incomplète est refusée.
    #[test]
    fn totalite_de_la_matrice(masque in prop::collection::vec(any::<bool>(), 8), jours in 0_i64..2000) {
        let mut d = donnees();
        let toutes = entrees_metropole();
        let gardees: Vec<EntreeRegleTva> = toutes.iter().zip(&masque).filter(|x| *x.1).map(|x| x.0.clone()).collect();
        let complete = gardees.len() == toutes.len();
        d.regles_tva[0].versions[0].contenu.entrees = gardees;
        match InstantaneCatalogue::construire(d) {
            Ok(cat) => {
                prop_assert!(complete);
                let date = dc(2026, 1, 1).decaler(jours).unwrap();
                let i = tilo_domain::temps::InstantLigne {
                    horodatage: tilo_domain::temps::Horodatage::depuis_micros(h(2026, 1, 1, 12, 0).micros() + jours * 86_400_000_000),
                    date_metier: tilo_domain::temps::DateMetier::depuis_amj(2026, 1, 1).unwrap().decaler(jours).unwrap(),
                    date_civile: date,
                    heure: tilo_domain::temps::HeureLocale::depuis_hm(12, 0).unwrap(),
                };
                for art in [CAFE, BIERE] {
                    for r in RegimeConsommation::TOUS {
                        let mut dem = demande(art, 1000, i);
                        dem.regime_ligne = Some(r);
                        prop_assert!(resoudre_ligne(&cat, &contexte(), &dem).is_ok());
                    }
                }
            }
            Err(e) => {
                prop_assert!(!complete);
                prop_assert!(matches!(e, ErreurInstantane::MatriceIncomplete(_)));
            }
        }
    }

    /// P-03 / I-CAT-26 : la résolution ne dépend pas de l'ordre de chargement.
    #[test]
    fn resolution_independante_de_l_ordre(rot in 0_usize..8) {
        let mut d = donnees();
        let (nl, np, nr) = (d.listes.len(), d.prix.len(), d.regles_prix.len());
        d.listes.rotate_left(rot % nl);
        d.prix.rotate_left(rot % np);
        d.regles_prix.rotate_left(rot % nr);
        let cat = InstantaneCatalogue::construire(d).unwrap();
        let mut ctx = contexte();
        ctx.etablissement = ETAB_PARIS;
        ctx.groupes_client = vec![GROUPE_ADH];
        let i = instant(2027, 3, 15, 18, 30);
        for a in [CAFE, BIERE, POMMES] {
            prop_assert_eq!(resoudre_ligne(&cat, &ctx, &demande(a, 1000, i)), resoudre_ligne(&catalogue(), &ctx, &demande(a, 1000, i)));
        }
    }
}
