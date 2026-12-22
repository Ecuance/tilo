// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Jeu de catalogue : import, filtre d'établissement, manifeste, réception vérifiée, sélection
//! dans le temps (bascule programmée hors ligne), résolution du prix et du taux, refus d'un jeu
//! altéré ou incomplet (I-CAT-25, D-CAT-20).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use tilo_domain::catalogue::{Canal, OriginePrix, RegimeConsommation, TerritoireTva};
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::instantane::{instant_ligne, resoudre};
use tilo_referentiel::{ErreurCatalogue, JeuCatalogue, ParametresVente, VersionScellee};

fn ms(t: &str) -> i64 {
    Horodatage::depuis_rfc3339(t).unwrap().ms_unix()
}

fn jour(t: &str) -> DateMetier {
    DateMetier::depuis_texte(t).unwrap()
}

fn jeu_e01() -> JeuCatalogue {
    let complet =
        JeuCatalogue::construire(catalogue_test().unwrap().versions_scellees().unwrap()).unwrap();
    complet
        .pour_etablissement("E01", ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"))
        .unwrap()
}

fn params(regime: RegimeConsommation) -> ParametresVente {
    ParametresVente {
        etablissement: "E01".to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: regime,
        canal: Canal::Caisse,
    }
}

/// (prix unitaire, taux en bp, remise totale) d'un article à un instant.
fn resolu(
    jeu: &JeuCatalogue,
    code: &str,
    instant: &str,
    regime: RegimeConsommation,
) -> (i64, u16, i64) {
    let t = ms(instant);
    let d = jour(&instant[..10]);
    let calc = jeu.instantane(&jeu.selection(t, d), "E01").unwrap();
    let l = resoudre(
        &calc,
        &params(regime),
        code,
        Quantite::unites(1).unwrap(),
        instant_ligne(t, 60, d).unwrap(),
    )
    .unwrap();
    let remise: i64 = l.remises.iter().map(|r| r.montant.centimes()).sum();
    (
        l.prix.pu.centimes(),
        l.taux.unwrap().taux.points_de_base(),
        remise,
    )
}

#[test]
fn jeu_filtre_pour_l_etablissement() {
    let jeu = jeu_e01();
    let codes: Vec<String> = jeu
        .versions()
        .iter()
        .filter_map(|v| match &v.version.contenu {
            tilo_referentiel::Contenu::ListePrix(l) => Some(l.code.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        codes,
        ["BASE", "ETAB-E01"],
        "liste d'un autre établissement exclue"
    );
    // Le prix programmé du café (v2, effet 2027-03-01) fait partie du jeu.
    assert!(jeu.versions().iter().any(|v| v.version.version == 2));
    let (bascules, nb) = jeu.bascules_futures(ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"));
    assert_eq!(nb, 1);
    assert_eq!(bascules[0].effet, "2027-03-01");
    jeu.verifier_coherence("E01", ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"))
        .unwrap();
}

// LEG-CAT-05, TECH-CAT-01 : taux selon la classe et le mode de consommation.
#[test]
fn prix_et_taux_resolus_bascule_programmee_hors_ligne() {
    let jeu = jeu_e01();
    // Café sur place : 1,80 €, taux intermédiaire 10 %.
    assert_eq!(
        resolu(
            &jeu,
            "CAFE",
            "2027-01-15T09:00:00.000Z",
            RegimeConsommation::SurPlace
        ),
        (180, 1000, 0)
    );
    // À emporter : taux réduit 5,5 % (matrice classe × régime).
    assert_eq!(
        resolu(
            &jeu,
            "CAFE",
            "2027-01-15T09:00:00.000Z",
            RegimeConsommation::AEmporter
        ),
        (180, 550, 0)
    );
    // Veille de la bascule, puis bascule appliquée seule, sans nouveau jeu.
    assert_eq!(
        resolu(
            &jeu,
            "CAFE",
            "2027-02-28T12:00:00.000Z",
            RegimeConsommation::SurPlace
        )
        .0,
        180
    );
    assert_eq!(
        resolu(
            &jeu,
            "CAFE",
            "2027-03-01T09:00:00.000Z",
            RegimeConsommation::SurPlace
        )
        .0,
        190
    );
    // Liste d'établissement prioritaire sur la liste BASE.
    assert_eq!(
        resolu(
            &jeu,
            "MUG",
            "2027-01-15T09:00:00.000Z",
            RegimeConsommation::SurPlace
        ),
        (1000, 2000, 0)
    );
    // Bière : taux normal ; croissant : promotion de 0,20 €.
    assert_eq!(
        resolu(
            &jeu,
            "BIERE",
            "2027-01-15T09:00:00.000Z",
            RegimeConsommation::SurPlace
        ),
        (500, 2000, 0)
    );
    assert_eq!(
        resolu(
            &jeu,
            "CROISSANT",
            "2027-01-15T09:00:00.000Z",
            RegimeConsommation::SurPlace
        ),
        (120, 1000, 20)
    );
}

#[test]
fn origine_du_prix_recopiee() {
    let jeu = jeu_e01();
    let t = ms("2027-03-02T09:00:00.000Z");
    let d = jour("2027-03-02");
    let calc = jeu.instantane(&jeu.selection(t, d), "E01").unwrap();
    let l = resoudre(
        &calc,
        &params(RegimeConsommation::SurPlace),
        "CAFE",
        Quantite::unites(2).unwrap(),
        instant_ligne(t, 60, d).unwrap(),
    )
    .unwrap();
    match l.prix.origine {
        OriginePrix::Liste {
            liste,
            version_prix,
            ..
        } => {
            assert_eq!(liste.as_str(), "BASE");
            assert_eq!(version_prix, 2);
        }
        autre => panic!("origine inattendue : {autre:?}"),
    }
}

// LEG-SECU-02 : prix et taux servant aux justificatifs protégés contre l'altération.
#[test]
fn reception_verifiee_et_jeu_altere_refuse() {
    let jeu = jeu_e01();
    let manifeste = jeu.manifeste().unwrap();
    let hash = jeu.jeu_hash();
    let canons = jeu.canons();
    let recu = JeuCatalogue::recu(&manifeste, &hash, &canons).unwrap();
    assert_eq!(recu, jeu);

    // Version altérée : prix du café modifié dans le canon transporté.
    let mut alteres = canons.clone();
    let cle = alteres
        .keys()
        .find(|(d, _, _)| d == "PRIX")
        .cloned()
        .unwrap();
    let texte = String::from_utf8(alteres[&cle].clone()).unwrap();
    alteres.insert(
        cle.clone(),
        texte
            .replacen("\"montant\":", "\"montant\":9", 1)
            .into_bytes(),
    );
    assert!(matches!(
        JeuCatalogue::recu(&manifeste, &hash, &alteres),
        Err(ErreurCatalogue::Integrite(_))
    ));

    // Jeu incomplet : une version manquante.
    let mut incomplet = canons.clone();
    incomplet.remove(&cle);
    assert!(JeuCatalogue::recu(&manifeste, &hash, &incomplet).is_err());

    // Racine publiée différente.
    let autre = JeuCatalogue::construire(jeu.versions()[1..].to_vec())
        .unwrap()
        .jeu_hash();
    assert!(JeuCatalogue::recu(&manifeste, &autre, &canons).is_err());
}

#[test]
fn jeu_incoherent_refuse() {
    // Sans listes de prix, les séries de prix citent des listes absentes : le jeu est refusé dès
    // sa réception plutôt qu'au moment de la vente (fail closed).
    let versions: Vec<VersionScellee> = jeu_e01()
        .versions()
        .iter()
        .filter(|v| {
            v.version.domaine() != tilo_referentiel::Domaine::ListePrix || v.version.version > 1
        })
        .cloned()
        .collect();
    let jeu = JeuCatalogue::construire(versions).unwrap();
    assert!(matches!(
        jeu.verifier_coherence("E01", ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10")),
        Err(ErreurCatalogue::Incoherent(_))
    ));
}

#[test]
fn canon_strict() {
    let v = &catalogue_test().unwrap().versions[0];
    let s = VersionScellee::nouvelle(v.clone()).unwrap();
    assert_eq!(VersionScellee::depuis_canon(&s.canon).unwrap(), s);
    // Champ inconnu refusé.
    let mut json: serde_json::Value = serde_json::to_value(v).unwrap();
    json["inconnu"] = serde_json::Value::from(1);
    assert!(serde_json::from_value::<tilo_referentiel::VersionCatalogue>(json).is_err());
    // Flottant refusé dans un fichier.
    let flottant = tilo_referentiel::exemple::CATALOGUE_TEST_JSON.replacen(
        "\"montant\": 180",
        "\"montant\": 1.8",
        1,
    );
    assert!(tilo_referentiel::import::FichierCatalogue::depuis_json(flottant.as_bytes()).is_err());
}

proptest! {
    /// La racine ne dépend pas de l'ordre de chargement des versions.
    #[test]
    fn racine_independante_de_l_ordre(graine in any::<u64>()) {
        let mut versions = catalogue_test().unwrap().versions_scellees().unwrap();
        let n = versions.len();
        let mut g = graine;
        for i in (1..n).rev() {
            g = g.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let j = usize::try_from(g >> 33).unwrap() % (i + 1);
            versions.swap(i, j);
        }
        let a = JeuCatalogue::construire(versions).unwrap();
        let b = JeuCatalogue::construire(catalogue_test().unwrap().versions_scellees().unwrap()).unwrap();
        prop_assert_eq!(a.jeu_hash(), b.jeu_hash());
        let canons: BTreeMap<_, _> = a.canons();
        prop_assert_eq!(canons.len(), n);
    }
}
