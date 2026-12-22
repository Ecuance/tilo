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
    chronologie_prix, chronologie_taux, etablissements_connus, prix_reference_30j,
    prochaine_version, references_en_baisse, verifier_codes_barres_uniques,
    verifier_reduction_annoncee,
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

const PROMO: &str = "00000000-0000-4000-8000-000000000921";
const DEBUT: &str = "2027-01-10T00:00:00.000Z";

fn version(id: &str, numero: u32, publiee: &str, contenu: serde_json::Value) -> VersionScellee {
    let v = serde_json::json!({"id": id, "version": numero, "valide_depuis": publiee,
        "effet": &publiee[..10], "contenu": contenu});
    VersionScellee::nouvelle(serde_json::from_value(v).unwrap()).unwrap()
}

fn uuid(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// Promotion sur un article, annoncée si `reference` est donnée.
fn promotion(
    (id, numero): (&str, u32),
    article: &str,
    valeur: serde_json::Value,
    (debut, fin): (&str, Option<&str>),
    reference: Option<i64>,
) -> VersionScellee {
    let mut c = serde_json::json!({"code": format!("P{}", &id[33..]), "libelle": "Promotion",
        "valeur": valeur, "debut": debut, "cibles": [{"article": article}],
        "quantite_min_milli": 1000, "cumulable": false, "priorite": 99, "actif": true});
    if let Some(f) = fin {
        c["fin"] = f.into();
    }
    if let Some(r) = reference {
        c["annonce_reduction"] = true.into();
        c["prix_reference"] = serde_json::json!([{"article": article, "montant": r,
            "methode": "PLUS_BAS_30J", "fenetre_debut": "2026-12-11T00:00:00.000Z",
            "fenetre_fin": debut}]);
    }
    version(
        id,
        numero,
        "2026-12-01T00:00:00.000Z",
        serde_json::json!({"regle_prix": c}),
    )
}

/// Catalogue de test et une liste du site (`WEB`) : café à 1,60 € (1,80 € au poste).
fn versions_avec_site() -> Vec<VersionScellee> {
    let mut v = versions();
    let publiee = "2026-12-01T00:00:00.000Z";
    v.push(version(
        &uuid(910),
        1,
        publiee,
        serde_json::json!({"liste_prix": {
        "code": "WEB", "type_liste": "CANAL", "base_prix": "TTC", "priorite": 50, "actif": true}}),
    ));
    v.push(version(
        &uuid(911),
        1,
        publiee,
        serde_json::json!({"prix": {
        "liste": uuid(910), "article": CAFE, "actif": true,
        "periodes": [{"palier_milli": 0, "debut": publiee, "montant": 160}]}}),
    ));
    v
}

/// DOM-02 : la référence est le plus bas prix du poste **et** du site.
#[test]
fn prix_de_reference_au_plus_bas_du_poste_et_du_site() {
    let jeu = JeuCatalogue::construire(versions_avec_site()).unwrap();
    let e01 = ["E01".to_owned()];
    assert_eq!(
        prix_reference_30j(&jeu, CAFE, &e01, ms(DEBUT)).unwrap(),
        160
    );
}

#[test]
fn etablissement_cite_par_un_seul_article_connu() {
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
    a.etablissements = vec!["E09".to_owned()];
    vs.push(VersionScellee::nouvelle(mug).unwrap());
    let connus = etablissements_connus(&vs, Some("E08"));
    assert_eq!(connus, ["E01", "E02", "E08", "E09"]);
}

/// DOM-01 : −10 % annoncé après une promotion de 50 % : 9,00 € contre une référence de 5,00 €.
#[test]
fn reduction_annoncee_au_dessus_de_la_reference_refusee() {
    let demi = promotion(
        (&uuid(920), 1),
        MUG,
        serde_json::json!({"remise_pourcent": 5000}),
        ("2026-12-20T00:00:00.000Z", Some("2026-12-31T00:00:00.000Z")),
        None,
    );
    let e01 = ["E01".to_owned()];
    let controle = |valeur: serde_json::Value, reference: i64| {
        let mut vs = versions();
        vs.push(demi.clone());
        vs.push(promotion(
            (PROMO, 1),
            MUG,
            valeur,
            (DEBUT, None),
            Some(reference),
        ));
        let jeu = JeuCatalogue::construire(vs).unwrap();
        let calculee = prix_reference_30j(&jeu, MUG, &e01, ms(DEBUT)).unwrap();
        (calculee, verifier_reduction_annoncee(&jeu, PROMO, &e01))
    };
    let (calculee, issue) = controle(serde_json::json!({"remise_pourcent": 1000}), 500);
    assert_eq!(calculee, 500);
    let message = issue.unwrap_err().to_string();
    assert!(
        message.contains("MUG") && message.contains("9,00 €") && message.contains("5,00 €"),
        "{message}"
    );
    // Prix égal à la référence, ou promotion qui ne réduit rien : aucune réduction.
    assert!(
        controle(serde_json::json!({"prix_fixe": 500}), 500)
            .1
            .is_err()
    );
    assert!(
        controle(serde_json::json!({"prix_fixe": 1200}), 1000)
            .1
            .is_err()
    );
    // Vraie réduction.
    controle(serde_json::json!({"prix_fixe": 499}), 500)
        .1
        .unwrap();
    let jeu = jeu();
    assert!(
        verifier_reduction_annoncee(&jeu, PROMO, &e01).is_err(),
        "inconnue"
    );
}

/// Le contrôle porte aussi sur le site : 5 % sur la caisse (1,71 €) ne suffisent pas si la
/// référence est le prix du site.
#[test]
fn reduction_annoncee_controlee_sur_chaque_canal() {
    let mut vs = versions_avec_site();
    let remise = serde_json::json!({"remise_pourcent": 500});
    vs.push(promotion(
        (PROMO, 1),
        CAFE,
        remise,
        (DEBUT, None),
        Some(160),
    ));
    let jeu = JeuCatalogue::construire(vs).unwrap();
    let e01 = ["E01".to_owned()];
    let m = verifier_reduction_annoncee(&jeu, PROMO, &e01)
        .unwrap_err()
        .to_string();
    assert!(m.contains("1,71 €") && m.contains("1,60 €"), "{m}");
}

/// DOM-06 : le prix baisse entre la saisie d'une réduction annoncée et son début.
#[test]
fn reference_en_baisse_avant_le_debut_signalee() {
    let debut = "2027-01-20T00:00:00.000Z";
    let valeur = serde_json::json!({"remise_pourcent": 2000});
    let e01 = ["E01".to_owned()];
    let mut vs = versions();
    vs.push(promotion(
        (PROMO, 1),
        MUG,
        valeur.clone(),
        (debut, None),
        Some(1000),
    ));
    let baisses = |vs: &[VersionScellee], maintenant: &str| {
        let jeu = JeuCatalogue::construire(vs.to_vec()).unwrap();
        references_en_baisse(&jeu, &e01, ms(maintenant)).unwrap()
    };
    let le_5 = "2027-01-05T00:00:00.000Z";
    assert!(baisses(&vs, le_5).is_empty());
    // Le 5, le mug passe de 10 € à 8 € dans la liste de E01.
    let prix = vs
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == MUG))
        .find(|v| {
            let Contenu::Prix(p) = &v.version.contenu else {
                return false;
            };
            p.periodes[0].montant == 1000
        })
        .unwrap()
        .version
        .clone();
    let Contenu::Prix(p) = &prix.contenu else {
        panic!()
    };
    let nouveau = |montant: i64| {
        let mut v = prix.clone();
        v.version += 1;
        v.valide_depuis = le_5.to_owned();
        v.effet = "2027-01-05".to_owned();
        v.contenu = Contenu::Prix(tilo_referentiel::modele::ContenuPrix {
            periodes: vec![periode(le_5, None, montant)],
            ..p.clone()
        });
        VersionScellee::nouvelle(v).unwrap()
    };
    let mut hausse = vs.clone();
    hausse.push(nouveau(1200));
    assert!(
        baisses(&hausse, le_5).is_empty(),
        "une hausse reste prudente"
    );
    vs.push(nouveau(800));
    let b = baisses(&vs, le_5);
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].figee, b[0].recalculee, b[0].version), (1000, 800, 1));
    assert_eq!(
        (b[0].promotion_id.as_str(), b[0].article.as_str()),
        (PROMO, MUG)
    );
    assert!(b[0].to_string().contains("de 10,00 € à 8,00 €"), "{}", b[0]);
    // Commencée : la référence reste figée.
    assert!(baisses(&vs, debut).is_empty());
    // Une nouvelle version à la bonne référence remplace la première.
    vs.push(promotion((PROMO, 2), MUG, valeur, (debut, None), Some(800)));
    assert!(baisses(&vs, le_5).is_empty());
}
