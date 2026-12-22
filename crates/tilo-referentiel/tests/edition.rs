// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue : chronologie des prix (I-CAT-06), codes-barres GS1, prix de référence
//! 30 jours des promotions annoncées (LEG-CAT-11, TECH-CAT-11, I-CAT-23).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_fiscal::temps::DateMetier;
use tilo_referentiel::edition::{
    chronologie_prix, chronologie_taux, prix_reference_30j, prochaine_version,
    verifier_codes_barres_uniques,
};
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::modele::{
    CategorieUntdid, Contenu, Domaine, PeriodePrix, PeriodeTaux, VersionCatalogue,
    code_barres_valide, instant_ms,
};
use tilo_referentiel::{JeuCatalogue, VersionScellee};

const CAFE: &str = "00000000-0000-4000-8000-000000000401";
const CROISSANT: &str = "00000000-0000-4000-8000-000000000403";
const MUG: &str = "00000000-0000-4000-8000-000000000404";

fn versions() -> Vec<VersionScellee> {
    catalogue_test().unwrap().versions_scellees().unwrap()
}

fn jeu() -> JeuCatalogue {
    JeuCatalogue::construire(versions()).unwrap()
}

fn ms(t: &str) -> i64 {
    instant_ms(t).unwrap()
}

fn periode(debut: &str, fin: Option<&str>, montant: i64) -> PeriodePrix {
    PeriodePrix {
        palier_milli: 0,
        debut: debut.to_owned(),
        fin: fin.map(str::to_owned),
        montant,
    }
}

#[test]
fn codes_barres_gs1() {
    for bon in [
        "4006381333931",
        "96385074",
        "036000291452",
        "10614141000415",
    ] {
        assert!(code_barres_valide(bon), "{bon}");
    }
    for mauvais in [
        "4006381333932",
        "1234567",
        "40063813339a1",
        "",
        "123456789012345",
    ] {
        assert!(!code_barres_valide(mauvais), "{mauvais}");
    }
}

#[test]
fn un_code_barres_invalide_ou_en_double_est_refuse_au_canon() {
    let mut v = versions()
        .into_iter()
        .find(|v| v.version.id == CAFE)
        .unwrap()
        .version;
    let Contenu::Article(a) = &mut v.contenu else {
        panic!()
    };
    a.codes_barres = vec!["4006381333931".to_owned()];
    let canon = v.canon().unwrap();
    assert!(String::from_utf8_lossy(&canon).contains("codes_barres"));
    assert_eq!(VersionCatalogue::depuis_canon(&canon).unwrap(), v);
    let Contenu::Article(a) = &mut v.contenu else {
        panic!()
    };
    a.codes_barres = vec!["4006381333932".to_owned()];
    assert!(v.canon().is_err());
    let Contenu::Article(a) = &mut v.contenu else {
        panic!()
    };
    a.codes_barres = vec!["96385074".to_owned(), "96385074".to_owned()];
    assert!(v.canon().is_err());
}

#[test]
fn les_champs_ajoutes_ne_changent_pas_les_canons_existants() {
    // Les versions du catalogue de test (sans codes-barres ni annonce) gardent leur canon.
    for v in versions() {
        let canon = String::from_utf8(v.canon.clone()).unwrap();
        assert!(!canon.contains("codes_barres"));
        assert!(!canon.contains("annonce_reduction"));
        assert!(!canon.contains("prix_reference"));
    }
}

#[test]
fn unicite_des_codes_barres_parmi_les_articles_actifs() {
    let mut vs = versions();
    let mut mug = vs
        .iter()
        .find(|v| v.version.id == MUG)
        .unwrap()
        .version
        .clone();
    mug.version = 2;
    let Contenu::Article(a) = &mut mug.contenu else {
        panic!()
    };
    a.codes_barres = vec!["4006381333931".to_owned()];
    vs.push(VersionScellee::nouvelle(mug).unwrap());
    let code = ["4006381333931".to_owned()];
    assert!(verifier_codes_barres_uniques(&vs, CAFE, &code).is_err());
    assert!(verifier_codes_barres_uniques(&vs, MUG, &code).is_ok());
    assert_eq!(prochaine_version(&vs, Domaine::Article, MUG).unwrap(), 3);
    assert_eq!(
        prochaine_version(
            &vs,
            Domaine::Article,
            "00000000-0000-4000-8000-0000000009ff"
        )
        .unwrap(),
        1
    );
}

#[test]
fn chronologie_non_retroactive_et_reprise_apres_la_fin() {
    let maintenant = ms("2027-01-10T08:00:00.000Z");
    let existantes = [periode("2026-12-01T00:00:00.000Z", None, 180)];
    let nouvelle = periode(
        "2027-02-01T00:00:00.000Z",
        Some("2027-02-10T00:00:00.000Z"),
        200,
    );
    let c = chronologie_prix(&existantes, &nouvelle, maintenant).unwrap();
    assert_eq!(
        c,
        vec![
            periode(
                "2027-01-10T08:00:00.000Z",
                Some("2027-02-01T00:00:00.000Z"),
                180
            ),
            nouvelle.clone(),
            periode("2027-02-10T00:00:00.000Z", None, 180),
        ]
    );
    // Sans fin : le nouveau prix remplace définitivement.
    let definitive = periode("2027-02-01T00:00:00.000Z", None, 200);
    let c = chronologie_prix(&existantes, &definitive, maintenant).unwrap();
    assert_eq!(c.len(), 2);
    assert_eq!(c[1], definitive);
    // Rétroactivité refusée (I-CAT-06).
    let passe = periode("2027-01-01T00:00:00.000Z", None, 200);
    assert!(chronologie_prix(&existantes, &passe, maintenant).is_err());
}

fn taux(debut: &str, fin: Option<&str>, bp: u16) -> PeriodeTaux {
    PeriodeTaux {
        debut: debut.to_owned(),
        fin: fin.map(str::to_owned),
        taux_bp: bp,
        categorie: CategorieUntdid::S,
        vatex: None,
        mention: None,
    }
}

#[test]
fn chronologie_des_taux_non_retroactive() {
    let effet = DateMetier::depuis_texte("2027-01-10").unwrap();
    let existantes = [taux("2014-01-01", None, 1000)];
    let c = chronologie_taux(&existantes, &taux("2027-03-01", None, 1200), effet).unwrap();
    assert_eq!(
        c,
        vec![
            taux("2027-01-10", Some("2027-03-01"), 1000),
            taux("2027-03-01", None, 1200)
        ]
    );
    let temporaire = taux("2027-03-01", Some("2027-04-01"), 550);
    let c = chronologie_taux(&existantes, &temporaire, effet).unwrap();
    assert_eq!(c.len(), 3);
    assert_eq!(c[2], taux("2027-04-01", None, 1000));
    assert!(chronologie_taux(&existantes, &taux("2027-01-01", None, 1200), effet).is_err());
}

#[test]
fn prix_de_reference_plus_bas_des_30_jours() {
    let jeu = jeu();
    let e01 = ["E01".to_owned()];
    let e02 = ["E02".to_owned()];
    let tous = ["E01".to_owned(), "E02".to_owned()];
    // Café : 1,80 € jusqu'au 28/02 23 h UTC puis 1,90 € ; réduction au 15/03 : 1,80 €.
    assert_eq!(
        prix_reference_30j(&jeu, CAFE, &e01, ms("2027-03-15T00:00:00.000Z")).unwrap(),
        180
    );
    // Réduction au 15/04 : la fenêtre ne voit plus que 1,90 €.
    assert_eq!(
        prix_reference_30j(&jeu, CAFE, &e01, ms("2027-04-15T00:00:00.000Z")).unwrap(),
        190
    );
    // Croissant : 1,20 € moins la promotion de 0,20 € déjà pratiquée à E01.
    assert_eq!(
        prix_reference_30j(&jeu, CROISSANT, &e01, ms("2027-01-20T00:00:00.000Z")).unwrap(),
        100
    );
    assert_eq!(
        prix_reference_30j(&jeu, CROISSANT, &e02, ms("2027-01-20T00:00:00.000Z")).unwrap(),
        120
    );
    // Mug : liste d'établissement (10 € à E01, 9 € à E02) ; plusieurs établissements : le plus bas.
    assert_eq!(
        prix_reference_30j(&jeu, MUG, &e01, ms("2027-01-20T00:00:00.000Z")).unwrap(),
        1000
    );
    assert_eq!(
        prix_reference_30j(&jeu, MUG, &tous, ms("2027-01-20T00:00:00.000Z")).unwrap(),
        900
    );
    // Avant toute vente : aucun prix pratiqué, référence impossible.
    assert!(prix_reference_30j(&jeu, CAFE, &e01, ms("2026-12-01T00:00:00.000Z")).is_err());
    assert!(
        prix_reference_30j(
            &jeu,
            "00000000-0000-4000-8000-0000000009ff",
            &e01,
            ms("2027-01-20T00:00:00.000Z")
        )
        .is_err()
    );
}

/// LEG-CAT-11 : le prix de référence ne dépend ni du territoire de TVA ni du régime de
/// consommation ; un catalogue sans règle `METROPOLE` (Corse, outre-mer) donne le même prix.
#[test]
fn prix_de_reference_hors_metropole() {
    let json = tilo_referentiel::exemple::CATALOGUE_TEST_JSON.replace("METROPOLE", "CORSE");
    let corse = JeuCatalogue::construire(
        tilo_referentiel::import::FichierCatalogue::depuis_json(json.as_bytes())
            .unwrap()
            .versions_scellees()
            .unwrap(),
    )
    .unwrap();
    let e01 = ["E01".to_owned()];
    for (article, debut) in [
        (CAFE, "2027-03-15T00:00:00.000Z"),
        (CROISSANT, "2027-01-20T00:00:00.000Z"),
        (MUG, "2027-01-20T00:00:00.000Z"),
    ] {
        assert_eq!(
            prix_reference_30j(&corse, article, &e01, ms(debut)).unwrap(),
            prix_reference_30j(&jeu(), article, &e01, ms(debut)).unwrap(),
        );
    }
}
