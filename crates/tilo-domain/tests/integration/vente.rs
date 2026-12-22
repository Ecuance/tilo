// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests du panier, du ticket validé, des corrections et du rendu (MET § 2.6 à 2.8, § 4).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use crate::commun;

use commun::*;
use proptest::prelude::*;
use tilo_domain::calcul::MontantsLigne;
use tilo_domain::catalogue::*;
use tilo_domain::erreurs::{ErreurReglement, ErreurVente};
use tilo_domain::identifiants::ArticleId;
use tilo_domain::valeurs::*;
use tilo_domain::vente::*;

fn ligne(a: ArticleId, milli: i64) -> LigneResolue {
    resoudre_ligne(
        &catalogue(),
        &contexte(),
        &demande(a, milli, instant(2027, 3, 15, 18, 30)),
    )
    .unwrap()
}

fn reference() -> ReferenceDocument {
    ReferenceDocument("E01-P01-000042".to_owned())
}

/// Panier de démonstration : 2 cafés, 1 bière en happy hour, 1,5 kg de pommes en promotion,
/// un menu, remise de ligne 10 % sur les cafés, remise de ticket de 1,00 €.
fn panier_demo() -> Panier {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let cafe = p.ajouter(ligne(CAFE, 2000)).unwrap();
    p.ajouter(ligne(BIERE, 1000)).unwrap();
    p.ajouter(ligne(POMMES, 1500)).unwrap();
    let choix = [
        ChoixSaisi {
            groupe: code("PLAT"),
            article: SANDWICH,
        },
        ChoixSaisi {
            groupe: code("BOISSON"),
            article: CAFE,
        },
    ];
    let menu = resoudre_composition(
        &catalogue(),
        &contexte(),
        &demande(MENU, 1000, instant(2027, 3, 15, 18, 30)),
        &choix,
    )
    .unwrap();
    p.ajouter_composition(menu).unwrap();
    p.remise_ligne(
        cafe,
        RemiseManuelle {
            type_remise: TypeRemiseLigne::Pourcent(1000),
            libelle: lib("Fidélité"),
            motif: None,
        },
    )
    .unwrap();
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Montant(m(100)),
        libelle: lib("Geste"),
        motif: Some(code("GESTE_COMMERCIAL")),
    })
    .unwrap();
    p
}

#[test]
fn ticket_de_demonstration() {
    let p = panier_demo();
    let total = p.totaux().unwrap().ttc;
    // 500 - 50 (cafés) + 250 (bière) + 449 (pommes) + 1200 (menu) - 100 (ticket) = 2249.
    assert_eq!(total, m(2249));
    let t = p
        .valider(
            &[reglement("CB", 1000), reglement("ESPECES", 1500)],
            &moyens(),
        )
        .unwrap();
    assert_eq!(t.reglements()[1].rendu, m(251));
    assert_eq!(t.nature(), NatureTicket::Vente);
    let parts: i64 = t
        .lignes()
        .iter()
        .map(|l| l.part_remise_ticket.centimes())
        .sum();
    assert_eq!(parts, 100);
    insta::assert_json_snapshot!("ticket_demo", t);
}

#[test]
fn annulation_inverse_exact() {
    let t = panier_demo()
        .valider(&[reglement("ESPECES", 3000)], &moyens())
        .unwrap();
    let a = t.annulation(reference()).unwrap();
    assert_eq!(a.totaux(), -t.totaux());
    assert_eq!(a.reglements()[0].montant, m(-2249));
    assert_eq!(a.reglements()[0].rendu, Montant::ZERO);
    assert!(a.annulation(reference()).is_err());
}

#[test]
fn retours_partiels_successifs_puis_solde() {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let n = p.ajouter(ligne(CAFE, 3000)).unwrap();
    p.ajouter(ligne(BIERE, 1000)).unwrap();
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Pourcent(333),
        libelle: lib("Remise"),
        motif: None,
    })
    .unwrap();
    let t = p.valider(&[reglement("ESPECES", 2000)], &moyens()).unwrap();
    let mut cumul = CumulRetours::nouveau();
    let mut rembourse = Montant::ZERO;
    for _ in 0..3 {
        let a_rendre = {
            let essai = t.retour(
                reference(),
                &[DemandeRetour {
                    num: n,
                    quantite: q(1000),
                }],
                &cumul,
                &[],
                &moyens(),
            );
            match essai {
                Err(ErreurVente::Reglement(ErreurReglement::RemboursementInexact(e))) => -e,
                autre => panic!("{autre:?}"),
            }
        };
        let r = t
            .retour(
                reference(),
                &[DemandeRetour {
                    num: n,
                    quantite: q(1000),
                }],
                &cumul,
                &[reglement("CB", a_rendre.centimes())],
                &moyens(),
            )
            .unwrap();
        rembourse = rembourse.checked_add(r.totaux().ttc).unwrap();
        cumul.enregistrer(&r).unwrap();
    }
    let ligne_cafe = &t.lignes()[0];
    assert_eq!(rembourse, -ligne_cafe.montants_nets.ttc);
    // Plus rien à retourner.
    assert!(
        t.retour(
            reference(),
            &[DemandeRetour {
                num: n,
                quantite: q(1000)
            }],
            &cumul,
            &[],
            &moyens()
        )
        .is_err()
    );
}

#[test]
fn rendu_et_reglements() {
    let mk = || {
        let mut p = Panier::nouveau(BasePrix::Ttc);
        p.ajouter(ligne(SANDWICH, 1000)).unwrap();
        p
    };
    // Reste à payer.
    assert!(matches!(
        mk().valider(&[reglement("CB", 600)], &moyens()),
        Err(ErreurVente::Reglement(ErreurReglement::ResteAPayer(_)))
    ));
    // Surplus en titre-restaurant refusé (D-MET-10 a).
    assert!(matches!(
        mk().valider(&[reglement("TITRE_RESTAURANT", 800)], &moyens()),
        Err(ErreurVente::Reglement(ErreurReglement::SurplusNonRendable(
            _
        )))
    ));
    // Titre-restaurant + espèces : rendu sur les espèces seulement.
    let t = mk()
        .valider(
            &[
                reglement("TITRE_RESTAURANT", 500),
                reglement("ESPECES", 200),
            ],
            &moyens(),
        )
        .unwrap();
    assert_eq!(t.reglements()[1].rendu, m(50));
    // Moyen inconnu.
    assert!(
        mk().valider(&[reglement("BITCOIN", 650)], &moyens())
            .is_err()
    );
    // Rendu hors espèces interdit au référentiel.
    let r = tilo_domain::reglement::MoyensPaiement::nouveau(vec![
        tilo_domain::reglement::MoyenPaiement {
            code: code("CB"),
            libelle: lib("CB"),
            famille: tilo_domain::reglement::FamilleMoyen::Electronique,
            rendu_autorise: true,
            remboursement_autorise: true,
            actif: true,
        },
    ]);
    assert!(r.is_err());
}

#[test]
fn panier_operations() {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let c = p.ajouter(ligne(CAFE, 1000)).unwrap();
    let o = p.ajouter_option(c, ligne(SIROP, 1000)).unwrap();
    let o2 = p.ajouter_option(o, ligne(SIROP, 1000)).unwrap();
    let o3 = p.ajouter_option(o2, ligne(SIROP, 1000)).unwrap();
    assert_eq!(
        p.ajouter_option(o3, ligne(SIROP, 1000)),
        Err(ErreurVente::ProfondeurOptions)
    );
    assert!(
        p.remise_ligne(
            c,
            RemiseManuelle {
                type_remise: TypeRemiseLigne::Montant(m(251)),
                libelle: lib("Trop"),
                motif: None
            }
        )
        .is_err()
    );
    p.modifier_prix(c, m(100), code("PRIX_MODIFIE")).unwrap();
    assert_eq!(p.totaux().unwrap().ttc, m(250));
    p.supprimer(o, Some(code("ERREUR_SAISIE"))).unwrap();
    assert_eq!(p.lignes().len(), 1);
    assert!(p.ajouter(ligne(SIROP, 1000)).is_err()); // une option n'est pas une ligne simple
    let t = p.valider(&[reglement("ESPECES", 100)], &moyens()).unwrap();
    assert_eq!(t.evenements().len(), 4); // 1 prix modifié + 3 lignes supprimées
    assert!(
        Panier::nouveau(BasePrix::Ttc)
            .valider(&[], &moyens())
            .is_err()
    );
}

#[test]
fn ticket_en_base_ht() {
    let mut d = donnees();
    d.listes.push(ListePrix {
        id: tilo_domain::identifiants::ListePrixId::depuis_u128(103),
        code: code("PRO_HT"),
        type_liste: TypeListe::GroupeClient,
        base_prix: BasePrix::Ht,
        priorite: 0,
        actif: true,
        portees: vec![Portee {
            groupe_client: Some(GROUPE_ADH),
            ..Portee::default()
        }],
    });
    d.prix.push(serie_prix(
        tilo_domain::identifiants::ListePrixId::depuis_u128(103),
        BIERE,
        1000,
    ));
    let cat = InstantaneCatalogue::construire(d).unwrap();
    let mut ctx = contexte();
    ctx.base_ticket = BasePrix::Ht;
    ctx.groupes_client = vec![GROUPE_ADH];
    let l = resoudre_ligne(
        &cat,
        &ctx,
        &demande(BIERE, 3000, instant(2027, 3, 15, 10, 0)),
    )
    .unwrap();
    let mut p = Panier::nouveau(BasePrix::Ht);
    // Une ligne en base TTC est refusée dans un ticket HT.
    assert_eq!(
        p.ajouter(ligne(CAFE, 1000)),
        Err(ErreurVente::BaseIncompatible)
    );
    p.ajouter(l).unwrap();
    let t = p.valider(&[reglement("CB", 3600)], &moyens()).unwrap();
    assert_eq!(
        (t.totaux().ht, t.totaux().tva, t.totaux().ttc),
        (m(3000), m(600), m(3600))
    );
}

#[derive(Debug, Clone)]
struct LigneGen {
    article: usize,
    quantite: i64,
    remise_bp: Option<u16>,
}

fn lignes_gen() -> impl Strategy<Value = Vec<LigneGen>> {
    prop::collection::vec(
        (0_usize..4, 1_i64..20, prop::option::of(0_u16..=10_000)).prop_map(
            |(article, quantite, remise_bp)| LigneGen {
                article,
                quantite,
                remise_bp,
            },
        ),
        1..8,
    )
}

fn construire(lignes: &[LigneGen], remise_ticket: Option<u16>, heure: u8) -> Panier {
    let cat = catalogue();
    let mut p = Panier::nouveau(BasePrix::Ttc);
    for l in lignes {
        let (a, milli) = match l.article {
            0 => (CAFE, l.quantite * 1000),
            1 => (BIERE, l.quantite * 1000),
            2 => (SANDWICH, l.quantite * 1000),
            _ => (POMMES, l.quantite * 137),
        };
        let mut d = demande(a, milli, instant(2027, 3, 15, heure, 0));
        if l.quantite % 2 == 0 {
            d.regime_ligne = Some(RegimeConsommation::SurPlace);
        }
        let n = p
            .ajouter(resoudre_ligne(&cat, &contexte(), &d).unwrap())
            .unwrap();
        if let Some(bp) = l.remise_bp {
            p.remise_ligne(
                n,
                RemiseManuelle {
                    type_remise: TypeRemiseLigne::Pourcent(bp),
                    libelle: lib("R"),
                    motif: None,
                },
            )
            .unwrap();
        }
    }
    if let Some(bp) = remise_ticket {
        let _ = p.ajouter_remise_ticket(RemiseTicket {
            type_remise: TypeRemiseTicket::Pourcent(bp),
            libelle: lib("T"),
            motif: None,
        });
    }
    p
}

fn payer(p: Panier) -> TicketValide {
    let total = p.totaux().unwrap().ttc;
    p.valider(&[reglement("ESPECES", total.centimes() + 1234)], &moyens())
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// I-VEN-01, 04, 05 : HT + TVA = TTC par ligne, par taux et au total ; Σ tva[] = totaux.
    #[test]
    fn ht_tva_ttc_par_taux_et_total(lignes in lignes_gen(), rt in prop::option::of(0_u16..=10_000), heure in 8_u8..22) {
        let t = payer(construire(&lignes, rt, heure));
        let mut somme = MontantsLigne::ZERO;
        for v in t.tva() {
            prop_assert!(v.montants.est_coherent());
            somme = somme.checked_add(v.montants).unwrap();
        }
        prop_assert_eq!(somme, t.totaux());
        prop_assert!(t.totaux().est_coherent());
        for l in t.lignes() {
            prop_assert!(l.montants.est_coherent() && l.montants_nets.est_coherent());
        }
        let encaisse: i64 = t.reglements().iter().map(|r| r.montant.centimes() - r.rendu.centimes()).sum();
        prop_assert_eq!(encaisse, t.totaux().ttc.centimes());
    }

    /// I-VEN-12 / I-VEN-13 : annulation = négatif exact ; retour total = −calcul(vente).
    #[test]
    fn annulation_et_retour_total_negatifs_exacts(lignes in lignes_gen(), rt in prop::option::of(0_u16..=10_000)) {
        let t = payer(construire(&lignes, rt, 12));
        let a = t.annulation(reference()).unwrap();
        prop_assert_eq!(a.totaux(), -t.totaux());
        prop_assert_eq!(a.tva().len(), t.tva().len());
        for (x, y) in a.tva().iter().zip(t.tva()) {
            prop_assert_eq!(x.taux, y.taux);
            prop_assert_eq!(x.montants, -y.montants);
        }
        for (x, y) in a.lignes().iter().zip(t.lignes()) {
            prop_assert_eq!(x.quantite, -y.quantite);
            prop_assert_eq!(x.montants_nets, -y.montants_nets);
            prop_assert_eq!(x.description.pu, y.description.pu);
        }
        let demandes: Vec<DemandeRetour> = t.lignes().iter().map(|l| DemandeRetour { num: l.num, quantite: l.quantite }).collect();
        let remboursement: Vec<_> = if t.totaux().ttc.est_positif() {
            vec![reglement("ESPECES", -t.totaux().ttc.centimes())]
        } else {
            vec![]
        };
        let r = t
            .retour(reference(), &demandes, &CumulRetours::nouveau(), &remboursement, &moyens())
            .unwrap();
        prop_assert_eq!(r.totaux(), -t.totaux());
        for (x, y) in r.tva().iter().zip(t.tva()) {
            prop_assert_eq!(x.montants, -y.montants);
        }
    }

    /// I-VEN-11 : la remise de ticket répartie conserve son montant et ne rend aucune ligne négative.
    #[test]
    fn remise_ticket_conservee(lignes in lignes_gen(), rt in 0_u16..=10_000) {
        let t = payer(construire(&lignes, Some(rt), 10));
        for r in t.remises() {
            let parts: i64 = t.lignes().iter().map(|l| l.part_remise_ticket.centimes()).sum();
            prop_assert_eq!(parts, r.montant.centimes());
            let vent: i64 = r.ventilation.iter().map(|v| v.montants.ttc.centimes()).sum();
            prop_assert_eq!(vent, r.montant.centimes());
        }
        prop_assert!(t.lignes().iter().all(|l| !l.montants_nets.ttc.est_negatif()));
    }
}

/// Retourne la ligne `num` par lots de `lots` unités ; rend le net de chaque retour (≤ 0).
fn retours_successifs(t: &TicketValide, num: u32, lots: &[i64]) -> Vec<i64> {
    let mut cumul = CumulRetours::nouveau();
    lots.iter()
        .map(|n| {
            let d = [DemandeRetour {
                num,
                quantite: q(n * 1000),
            }];
            let a_rendre = t.montants_retour(&d, &cumul).unwrap().ttc.centimes();
            let regle = if a_rendre == 0 {
                vec![]
            } else {
                vec![reglement("ESPECES", a_rendre)]
            };
            let r = t
                .retour(reference(), &d, &cumul, &regle, &moyens())
                .unwrap();
            cumul.enregistrer(&r).unwrap();
            a_rendre
        })
        .collect()
}

/// Ticket d'une ligne de `quantite` cafés au prix `pu`, remises (points de base) de ligne puis de
/// ticket.
fn ticket_remise(pu: i64, quantite: i64, ligne_bp: u16, ticket_bp: &[u16]) -> TicketValide {
    let mut l = ligne(CAFE, quantite * 1000);
    l.prix.pu = m(pu);
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let n = p.ajouter(l).unwrap();
    p.remise_ligne(
        n,
        RemiseManuelle {
            type_remise: TypeRemiseLigne::Pourcent(ligne_bp),
            libelle: lib("R"),
            motif: None,
        },
    )
    .unwrap();
    for bp in ticket_bp {
        p.ajouter_remise_ticket(RemiseTicket {
            type_remise: TypeRemiseTicket::Pourcent(*bp),
            libelle: lib("T"),
            motif: None,
        })
        .unwrap();
    }
    let total = p.totaux().unwrap().ttc.centimes();
    let regle = if total == 0 {
        vec![]
    } else {
        vec![reglement("ESPECES", total)]
    };
    p.valider(&regle, &moyens()).unwrap()
}

/// F-COR-02, INV-INALT-06 : 2 × 5,05 €, −10 % (101) puis −100 % sur le ticket (909), net nul.
/// Retour d'une unité : brut 505, remises 51 + 455 = 506, plafonnées au brut.
#[test]
fn retour_partiel_d_une_ligne_nette_a_zero() {
    let t = ticket_remise(505, 2, 1000, &[10_000]);
    assert_eq!(t.totaux().ttc, Montant::ZERO);
    assert_eq!(retours_successifs(&t, 1, &[1, 1]), [0, 0]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// F-COR-02, INV-INALT-06 : quelles que soient les remises, les retours successifs d'une
    /// ligne aboutissent tous, ne remboursent jamais plus que le net, et le soldent exactement.
    #[test]
    fn retours_successifs_soldent_exactement(
        pu in 1_i64..2000,
        lots in prop::collection::vec(1_i64..5, 1..6),
        ligne_bp in 0_u16..=10_000,
        ticket_bp in prop::collection::vec(prop_oneof![0_u16..=10_000, Just(10_000_u16)], 0..4),
    ) {
        let t = ticket_remise(pu, lots.iter().sum(), ligne_bp, &ticket_bp);
        let rendus = retours_successifs(&t, 1, &lots);
        prop_assert!(rendus.iter().all(|r| *r <= 0));
        prop_assert_eq!(rendus.iter().sum::<i64>(), -t.totaux().ttc.centimes());
    }
}

/// `montants_retour` donne exactement le remboursement exigé par `retour` (prorata, cumul
/// des retours antérieurs, INV-INALT-06), et un retour partiel puis le solde remboursent le net.
#[test]
fn montants_retour_identiques_au_retour_valide() {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let n = p.ajouter(ligne(CAFE, 3000)).unwrap();
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Pourcent(333),
        libelle: lib("Remise"),
        motif: None,
    })
    .unwrap();
    let t = p.valider(&[reglement("ESPECES", 2000)], &moyens()).unwrap();
    let mut cumul = CumulRetours::nouveau();
    let mut rembourse = Montant::ZERO;
    for milli in [1500, 1500] {
        let d = [DemandeRetour {
            num: n,
            quantite: q(milli),
        }];
        let m = t.montants_retour(&d, &cumul).unwrap();
        assert!(m.ttc.est_negatif());
        let r = t
            .retour(
                reference(),
                &d,
                &cumul,
                &[reglement("CB", m.ttc.centimes())],
                &moyens(),
            )
            .unwrap();
        assert_eq!(r.totaux(), m);
        rembourse = rembourse.checked_add(m.ttc).unwrap();
        cumul.enregistrer(&r).unwrap();
    }
    assert_eq!(rembourse, -t.lignes()[0].montants_nets.ttc);
    assert!(
        t.montants_retour(
            &[DemandeRetour {
                num: n,
                quantite: q(1)
            }],
            &cumul
        )
        .is_err()
    );
}

/// Retrait d'une remise manuelle de ligne et d'une remise de ticket (panier non validé).
#[test]
fn retrait_des_remises_du_panier() {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let n = p.ajouter(ligne(CAFE, 2000)).unwrap();
    let sans = p.totaux().unwrap();
    p.remise_ligne(
        n,
        RemiseManuelle {
            type_remise: TypeRemiseLigne::Offert,
            libelle: lib("Offert"),
            motif: None,
        },
    )
    .unwrap();
    assert!(p.totaux().unwrap().ttc.est_nul());
    p.retirer_remise_ligne(n).unwrap();
    assert_eq!(p.totaux().unwrap(), sans);
    assert!(p.retirer_remise_ligne(n).is_err());
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Pourcent(1000),
        libelle: lib("Dix"),
        motif: None,
    })
    .unwrap();
    assert!(p.retirer_remise_ticket(1).is_err());
    p.retirer_remise_ticket(0).unwrap();
    assert!(p.remises_ticket().is_empty());
    assert_eq!(p.totaux().unwrap(), sans);
}

/// F-ENC-09, TECH-STO-05 : une opération qui rendrait la remise de ticket déjà saisie
/// incalculable (remise de ligne, prix ramené à 0) est refusée et annulée ; le panier reste
/// calculable, donc validable et rejouable à l'identique.
#[test]
fn operation_rendant_la_remise_de_ticket_incalculable_refusee() {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    let c = p.ajouter(ligne(CAFE, 1000)).unwrap();
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Montant(m(100)),
        libelle: lib("Fidélité"),
        motif: None,
    })
    .unwrap();
    let avant = p.clone();
    // Remise de ligne de 90 % : net 0,25 € < remise de ticket 1,00 €.
    assert_eq!(
        p.remise_ligne(
            c,
            RemiseManuelle {
                type_remise: TypeRemiseLigne::Pourcent(9000),
                libelle: lib("Remise"),
                motif: None,
            },
        ),
        Err(ErreurVente::RemiseTicketImpossible)
    );
    assert_eq!(p, avant);
    // Prix ramené à 0 : assiette nulle, remise de ticket impossible.
    assert_eq!(
        p.modifier_prix(c, m(0), code("GESTE")),
        Err(ErreurVente::RemiseTicketImpossible)
    );
    assert_eq!(
        p, avant,
        "aucun événement PRIX_MODIFIE ni changement de ligne"
    );
    // Une remise compatible reste acceptée.
    p.remise_ligne(
        c,
        RemiseManuelle {
            type_remise: TypeRemiseLigne::Pourcent(5000),
            libelle: lib("Remise"),
            motif: None,
        },
    )
    .unwrap();
    assert_eq!(p.totaux().unwrap().ttc, m(25));
    let total = p.totaux().unwrap().ttc;
    p.valider(&[reglement("ESPECES", total.centimes())], &moyens())
        .unwrap();
}

/// Opération aléatoire de saisie.
#[derive(Clone, Debug)]
enum OpPanier {
    Ajouter(usize, i64),
    Supprimer(u32),
    Prix(u32, i64),
    RemiseLigne(u32, u16),
    RemiseTicket(i64),
    RemiseTicketPourcent(u16),
    Exclure(u32),
    RetirerRemiseLigne(u32),
    RetirerRemiseTicket(usize),
}

fn op_panier() -> impl Strategy<Value = OpPanier> {
    prop_oneof![
        4 => (0_usize..3, 1_i64..5_000).prop_map(|(a, q)| OpPanier::Ajouter(a, q)),
        1 => (1_u32..8).prop_map(OpPanier::Supprimer),
        1 => (1_u32..8, 0_i64..1_000).prop_map(|(n, p)| OpPanier::Prix(n, p)),
        1 => (1_u32..8, 0_u16..=10_000).prop_map(|(n, b)| OpPanier::RemiseLigne(n, b)),
        1 => (0_i64..500).prop_map(OpPanier::RemiseTicket),
        1 => (0_u16..=10_000).prop_map(OpPanier::RemiseTicketPourcent),
        1 => (1_u32..8).prop_map(OpPanier::Exclure),
        1 => (1_u32..8).prop_map(OpPanier::RetirerRemiseLigne),
        1 => (0_usize..3).prop_map(OpPanier::RetirerRemiseTicket),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// F-ENC-09 : après toute séquence d'opérations (acceptées ou refusées), le panier non vide
    /// reste calculable et validable ; une opération refusée laisse le panier inchangé.
    #[test]
    fn panier_toujours_calculable(ops in prop::collection::vec(op_panier(), 1..25)) {
        let mut p = Panier::nouveau(BasePrix::Ttc);
        for o in ops {
            let avant = p.clone();
            let r = match o {
                OpPanier::Ajouter(a, q) => {
                    // Articles à la pièce en quantités entières, pommes au poids.
                    let (art, milli) = [(CAFE, (q % 5 + 1) * 1000), (BIERE, (q % 3 + 1) * 1000), (POMMES, q)][a];
                    p.ajouter(ligne(art, milli)).map(|_| ())
                }
                OpPanier::Supprimer(n) => p.supprimer(n, None),
                OpPanier::Prix(n, pu) => p.modifier_prix(n, m(pu), code("GESTE")),
                OpPanier::RemiseLigne(n, bp) => p.remise_ligne(
                    n,
                    RemiseManuelle {
                        type_remise: TypeRemiseLigne::Pourcent(bp),
                        libelle: lib("R"),
                        motif: None,
                    },
                ),
                OpPanier::RemiseTicket(c) => p.ajouter_remise_ticket(RemiseTicket {
                    type_remise: TypeRemiseTicket::Montant(m(c)),
                    libelle: lib("T"),
                    motif: None,
                }),
                OpPanier::RemiseTicketPourcent(bp) => p.ajouter_remise_ticket(RemiseTicket {
                    type_remise: TypeRemiseTicket::Pourcent(bp),
                    libelle: lib("T"),
                    motif: None,
                }),
                OpPanier::Exclure(n) => p.eligibilite_remise_ticket(n, false),
                OpPanier::RetirerRemiseLigne(n) => p.retirer_remise_ligne(n),
                OpPanier::RetirerRemiseTicket(i) => p.retirer_remise_ticket(i),
            };
            if r.is_err() {
                prop_assert_eq!(&p, &avant);
            }
            if !p.lignes().is_empty() {
                prop_assert!(p.totaux().is_ok(), "panier incalculable après {:?}", r);
            }
        }
        if !p.lignes().is_empty() {
            let total = p.totaux().unwrap().ttc;
            // Total nul (offert, remise de 100 %) : aucun règlement.
            let reglements = if total.est_nul() {
                vec![]
            } else {
                vec![reglement("ESPECES", total.centimes())]
            };
            let v = p.valider(&reglements, &moyens());
            prop_assert!(v.is_ok(), "{:?}", v.err());
        }
    }
}
