// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tests des calculs normatifs (MET § 4) : arrondi, TVA, plus fort reste, menus.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use crate::commun;

use commun::*;
use proptest::prelude::*;
use rust_decimal::Decimal;
use tilo_domain::calcul::*;
use tilo_domain::valeurs::*;

#[test]
fn arrondi_demi_s_eloigne_de_zero() {
    // D-MET-21 a : symétrique.
    assert_eq!(arrondir(Decimal::new(25, 1)).unwrap(), m(3));
    assert_eq!(arrondir(Decimal::new(-25, 1)).unwrap(), m(-3));
    assert_eq!(arrondir(Decimal::new(24, 1)).unwrap(), m(2));
    assert_eq!(arrondir(Decimal::new(-24, 1)).unwrap(), m(-2));
}

#[test]
fn tva_base_ttc_et_ht() {
    // 2,50 € TTC à 5,5 % : HT = arrondir(250 × 10000 / 10550) = 237.
    let l = montants_depuis_ttc(m(250), taux(550)).unwrap();
    assert_eq!((l.ht, l.tva, l.ttc), (m(237), m(13), m(250)));
    // 10,00 € HT à 20 % : TVA = 200.
    let l = montants_depuis_ht(m(1000), taux(2000)).unwrap();
    assert_eq!((l.ht, l.tva, l.ttc), (m(1000), m(200), m(1200)));
    // Franchise : taux 0.
    let l = montants_depuis_ttc(m(999), TauxTva::ZERO).unwrap();
    assert_eq!((l.ht, l.tva), (m(999), m(0)));
}

#[test]
fn plus_fort_reste_exemples() {
    assert_eq!(plus_fort_reste(100, &[1, 1, 1]).unwrap(), vec![34, 33, 33]);
    assert_eq!(plus_fort_reste(1200, &[650, 250]).unwrap(), vec![867, 333]);
    assert_eq!(plus_fort_reste(0, &[5, 0]).unwrap(), vec![0, 0]);
    assert!(plus_fort_reste(10, &[0, 0]).is_err());
    assert!(plus_fort_reste(-1, &[1]).is_err());
    assert!(plus_fort_reste(10, &[-1, 3]).is_err());
}

#[test]
fn analyse_et_affichage() {
    assert_eq!(Montant::analyser("12,34").unwrap(), m(1234));
    assert_eq!(Montant::analyser("-0.5").unwrap(), m(-50));
    assert!(Montant::analyser("1,234").is_err());
    assert!(Montant::analyser("1e3").is_err());
    assert_eq!(Quantite::analyser("1,5").unwrap(), q(1500));
    assert_eq!(m(-1234).to_string(), "-12,34");
    assert_eq!(q(250).to_string(), "0,250");
    assert_eq!(taux(550).to_string(), "5,5 %");
    assert_eq!(taux(2000).to_string(), "20 %");
    assert!(Montant::depuis_centimes(BORNE_CANONIQUE + 1).is_err());
    assert!(m(BORNE_CANONIQUE).checked_add(m(1)).is_err());
    assert_eq!(Libelle::nouveau("  Cafe\u{301} ").unwrap().as_str(), "Café");
    assert!(Libelle::nouveau("a\u{7}b").is_err());
    assert!(Code::nouveau("cafe").is_err());
}

#[test]
fn prix_reference_trente_jours() {
    let hist = vec![
        (dc(2027, 2, 1), m(399)),
        (dc(2027, 2, 20), m(349)),
        (dc(2027, 3, 1), m(299)),
    ];
    // Fenêtre [2027-01-30, 2027-03-01) : le prix du jour de la réduction n'entre pas.
    assert_eq!(prix_reference_30_jours(&hist, dc(2027, 3, 1)), Some(m(349)));
    assert_eq!(prix_reference_30_jours(&hist, dc(2026, 1, 1)), None);
}

fn decimal_centimes() -> impl Strategy<Value = Decimal> {
    (-1_000_000_000_000_i64..1_000_000_000_000, 0_u32..5).prop_map(|(n, s)| Decimal::new(n, s))
}

proptest! {
    /// I-VEN-13 : arrondir(-x) == -arrondir(x).
    #[test]
    fn arrondi_symetrique(x in decimal_centimes()) {
        prop_assert_eq!(arrondir(-x).unwrap(), -arrondir(x).unwrap());
    }

    /// I-VEN-01 : HT + TVA = TTC pour toute ligne, dans les deux bases, et symétrie du signe.
    #[test]
    fn ht_plus_tva_egale_ttc(net in -10_000_000_i64..10_000_000, bp in 0_u16..=10_000) {
        let t = taux(bp);
        for base in [BasePrix::Ttc, BasePrix::Ht] {
            let l = montants_ligne(m(net), t, base).unwrap();
            prop_assert!(l.est_coherent());
            prop_assert_eq!(montants_ligne(m(-net), t, base).unwrap(), -l);
        }
    }

    /// I-VEN-11 : la répartition au plus fort reste conserve le total, chaque part ≤ poids si r ≤ P,
    /// et elle est déterministe.
    #[test]
    fn plus_fort_reste_conserve(r in 0_i64..10_000_000, poids in prop::collection::vec(0_i64..1_000_000, 1..12)) {
        prop_assume!(poids.iter().sum::<i64>() > 0);
        let parts = plus_fort_reste(r, &poids).unwrap();
        prop_assert_eq!(parts.iter().sum::<i64>(), r);
        prop_assert_eq!(parts.len(), poids.len());
        let total: i64 = poids.iter().sum();
        for (p, w) in parts.iter().zip(&poids) {
            prop_assert!(*p >= 0);
            if *w == 0 { prop_assert_eq!(*p, 0); }
            if r <= total { prop_assert!(p <= w); }
        }
        prop_assert_eq!(plus_fort_reste(r, &poids).unwrap(), parts);
    }

    /// P-05 / I-VEN-10 : Σ parts du menu = prix du menu ; aucune part nulle si prix ≥ nb composants.
    #[test]
    fn ventilation_menu(p in 0_i64..100_000, poids in prop::collection::vec(1_i64..5_000, 1..6)) {
        let parts = ventiler_menu(m(p), &poids).unwrap();
        prop_assert_eq!(Montant::somme(parts.iter().copied()).unwrap(), m(p));
        prop_assert!(parts.iter().all(|x| !x.est_negatif()));
    }
}
