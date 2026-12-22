// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Portée d'établissements des articles (D-CAT-31) : règle normative unique (`portee_vise`),
//! jeu publié de l'établissement (articles réservés ailleurs et leurs prix écartés), article
//! vendable à une date (réservation programmée appliquée hors ligne), refus à la résolution
//! (`HorsPortee`, et `NonDiffuse` de `tilo-domain` sur la même donnée), canon strict.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use proptest::prelude::*;
use tilo_domain::catalogue::{Canal, DemandeLigne, RegimeConsommation, SaisiePrix, TerritoireTva};
use tilo_domain::erreurs::ErreurResolution;
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_referentiel::instantane::{contexte, instant_ligne, resoudre};
use tilo_referentiel::modele::{normaliser_portee, portee_vise};
use tilo_referentiel::{Contenu, ErreurCatalogue, JeuCatalogue, ParametresVente, VersionScellee};

const ETABS: [&str; 5] = ["E01", "E02", "E03", "EPIC", "PIZZ"];

fn ms(t: &str) -> i64 {
    Horodatage::depuis_rfc3339(t).unwrap().ms_unix()
}

fn jour(t: &str) -> DateMetier {
    DateMetier::depuis_texte(t).unwrap()
}

fn params(etab: &str) -> ParametresVente {
    ParametresVente {
        etablissement: etab.to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal: Canal::Caisse,
    }
}

/// Catalogue de test dont la version 1 du café a la portée `portee` ; `v2` : version 2 du
/// café (même contenu, portée `v2.1`) publiée le 2027-01-01 avec effet `v2.0`.
fn catalogue(portee: &[&str], v2: Option<(&str, &[&str])>) -> JeuCatalogue {
    let mut json: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
    let versions = json["versions"].as_array_mut().unwrap();
    let i = versions
        .iter()
        .position(|v| v["contenu"]["article"]["code"] == "CAFE")
        .unwrap();
    let portee_json = |p: &[&str]| serde_json::Value::from(p.to_vec());
    if !portee.is_empty() {
        versions[i]["contenu"]["article"]["etablissements"] = portee_json(portee);
    }
    if let Some((effet, p)) = v2 {
        let mut suivante = versions[i].clone();
        suivante["version"] = 2.into();
        suivante["valide_depuis"] = "2027-01-01T00:00:00.000Z".into();
        suivante["effet"] = effet.into();
        let article = suivante["contenu"]["article"].as_object_mut().unwrap();
        article.remove("etablissements");
        if !p.is_empty() {
            article.insert("etablissements".to_owned(), portee_json(p));
        }
        versions.push(suivante);
    }
    let fichier = FichierCatalogue::depuis_json(json.to_string().as_bytes()).unwrap();
    JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap()
}

fn articles_du_jeu(jeu: &JeuCatalogue) -> Vec<String> {
    jeu.versions()
        .iter()
        .filter_map(|v| match &v.version.contenu {
            Contenu::Article(a) => Some(a.code.clone()),
            _ => None,
        })
        .collect()
}

fn id_cafe(jeu: &JeuCatalogue) -> String {
    jeu.versions()
        .iter()
        .find(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == "CAFE"))
        .map(|v| v.version.id.clone())
        .unwrap()
}

#[test]
fn regle_normative() {
    assert!(portee_vise(&[], "PIZZ"));
    let epic = vec!["EPIC".to_owned()];
    assert!(portee_vise(&epic, "EPIC"));
    assert!(!portee_vise(&epic, "PIZZ"));
    assert_eq!(
        normaliser_portee(&[" PIZZ".to_owned(), "EPIC".to_owned(), "PIZZ".to_owned()]).unwrap(),
        ["EPIC", "PIZZ"]
    );
    assert!(normaliser_portee(&["epic".to_owned()]).is_err());
    assert!(normaliser_portee(&["X".repeat(17)]).is_err());
}

#[test]
fn canon_inchange_sans_portee_et_portee_canonique_exigee() {
    // Sans portée, le canon d'un article ne change pas (champ omis) : les jeux déjà publiés
    // restent identiques.
    let sans = catalogue(&[], None);
    let base = JeuCatalogue::construire(
        tilo_referentiel::exemple::catalogue_test()
            .unwrap()
            .versions_scellees()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(sans.jeu_hash(), base.jeu_hash());
    // Portée présente : dans le canon (contenu signé), donc dans le hash.
    let avec = catalogue(&["EPIC"], None);
    assert_ne!(avec.jeu_hash(), base.jeu_hash());
    let v = avec
        .versions()
        .iter()
        .find(|v| v.version.id == id_cafe(&avec))
        .unwrap();
    assert!(
        String::from_utf8(v.canon.clone())
            .unwrap()
            .contains("\"etablissements\":[\"EPIC\"]")
    );
    // Portée non triée ou en double : refusée (un seul canon par portée).
    let mut version = v.version.clone();
    if let Contenu::Article(a) = &mut version.contenu {
        a.etablissements = vec!["PIZZ".to_owned(), "EPIC".to_owned()];
    }
    assert!(VersionScellee::nouvelle(version.clone()).is_err());
    if let Contenu::Article(a) = &mut version.contenu {
        a.etablissements = vec!["EPIC".to_owned(), "EPIC".to_owned()];
    }
    assert!(VersionScellee::nouvelle(version).is_err());
}

#[test]
fn jeu_publie_sans_les_articles_reserves_ailleurs() {
    let jeu = catalogue(&["EPIC"], None);
    let (t, d) = (ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"));
    let pizz = jeu.pour_etablissement("PIZZ", t, d).unwrap();
    assert!(!articles_du_jeu(&pizz).contains(&"CAFE".to_owned()));
    // Ses séries de prix ne sont pas publiées non plus.
    let id = id_cafe(&jeu);
    assert!(
        !pizz
            .versions()
            .iter()
            .any(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == id))
    );
    pizz.verifier_coherence("PIZZ", t, d).unwrap();
    let epic = jeu.pour_etablissement("EPIC", t, d).unwrap();
    assert!(articles_du_jeu(&epic).contains(&"CAFE".to_owned()));
    epic.verifier_coherence("EPIC", t, d).unwrap();
}

#[test]
fn reservation_programmee_appliquee_a_sa_date() {
    // Café vendu partout, réservé à EPIC à partir du 2027-02-01 (version 2 publiée le 01/01).
    let jeu = catalogue(&[], Some(("2027-02-01", &["EPIC"])));
    let (t, d) = (ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"));
    // Le jeu de PIZZ garde le café jusqu'à la bascule (v1 en vigueur et v2 future).
    let pizz = jeu.pour_etablissement("PIZZ", t, d).unwrap();
    assert!(articles_du_jeu(&pizz).contains(&"CAFE".to_owned()));
    pizz.verifier_coherence("PIZZ", t, d).unwrap();
    assert_eq!(pizz.article_vendable("CAFE", "PIZZ", t, d), Ok(()));
    let (t2, d2) = (ms("2027-02-01T09:00:00.000Z"), jour("2027-02-01"));
    assert_eq!(
        pizz.article_vendable("CAFE", "PIZZ", t2, d2),
        Err(ErreurCatalogue::HorsPortee {
            article: "CAFE".to_owned(),
            etablissement: "PIZZ".to_owned()
        })
    );
    // Hors ligne, à la date de bascule : la saisie est refusée par la résolution.
    let calc = pizz.instantane(&pizz.selection(t2, d2), "PIZZ").unwrap();
    assert!(!calc.dans_portee("CAFE", "PIZZ"));
    assert!(matches!(
        resoudre(
            &calc,
            &params("PIZZ"),
            "CAFE",
            Quantite::UNE,
            instant_ligne(t2, 60, d2).unwrap()
        ),
        Err(ErreurCatalogue::HorsPortee { .. })
    ));
    // Après la bascule, un nouveau jeu de PIZZ ne contient plus le café.
    let apres = jeu.pour_etablissement("PIZZ", t2, d2).unwrap();
    assert!(!articles_du_jeu(&apres).contains(&"CAFE".to_owned()));
    assert_eq!(
        apres.article_vendable("CAFE", "PIZZ", t2, d2),
        Err(ErreurCatalogue::ArticleInconnu("CAFE".to_owned()))
    );
}

/// Catalogue de test où l'objet `code` (liste ou promotion) reçoit une version 2, publiée le
/// 2027-01-01 avec effet au 2027-02-01, de portée `portee`.
fn portee_v2(domaine: &str, code: &str, portee: &[&str]) -> JeuCatalogue {
    let mut json: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
    let versions = json["versions"].as_array_mut().unwrap();
    let mut v2 = versions
        .iter()
        .find(|v| v["contenu"][domaine]["code"] == code)
        .unwrap()
        .clone();
    v2["version"] = 2.into();
    v2["valide_depuis"] = "2027-01-01T00:00:00.000Z".into();
    v2["effet"] = "2027-02-01".into();
    v2["contenu"][domaine]["etablissements"] = serde_json::Value::from(portee.to_vec());
    versions.push(v2);
    let fichier = FichierCatalogue::depuis_json(json.to_string().as_bytes()).unwrap();
    JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap()
}

/// Net d'une unité, promotions déduites, dans le jeu **publié** le 2027-01-10 pour `etab`.
fn net_publie(jeu: &JeuCatalogue, etab: &str, article: &str, le: &str) -> i64 {
    let publie = jeu
        .pour_etablissement(etab, ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"))
        .unwrap();
    let (t, d) = (ms(&format!("{le}T09:00:00.000Z")), jour(le));
    publie.verifier_coherence(etab, t, d).unwrap();
    let calc = publie.instantane(&publie.selection(t, d), etab).unwrap();
    let l = resoudre(
        &calc,
        &params(etab),
        article,
        Quantite::UNE,
        instant_ligne(t, 60, d).unwrap(),
    )
    .unwrap();
    l.prix.pu.centimes() - l.remises.iter().map(|r| r.montant.centimes()).sum::<i64>()
}

/// CAT § 6.3 : une liste ou une promotion dont une version **future** change la portée reste
/// publiée et appliquée jusqu'à son effet, puis bascule hors ligne à sa date.
#[test]
fn portee_future_d_une_liste_ou_d_une_promotion() {
    // Mug : 10,00 € par la liste ETAB-E01, 12,00 € par la liste BASE.
    let retiree = portee_v2("liste_prix", "ETAB-E01", &["E03"]);
    assert_eq!(net_publie(&retiree, "E01", "MUG", "2027-01-10"), 1000);
    assert_eq!(net_publie(&retiree, "E01", "MUG", "2027-02-01"), 1200);
    assert_eq!(net_publie(&retiree, "E03", "MUG", "2027-01-10"), 1200);
    assert_eq!(net_publie(&retiree, "E03", "MUG", "2027-02-01"), 1000);
    // Croissant : 1,20 €, promotion de 0,20 € à E01.
    let promo = portee_v2("regle_prix", "PROMO-CROISSANT", &["E03"]);
    assert_eq!(net_publie(&promo, "E01", "CROISSANT", "2027-01-10"), 100);
    assert_eq!(net_publie(&promo, "E01", "CROISSANT", "2027-02-01"), 120);
    assert_eq!(net_publie(&promo, "E03", "CROISSANT", "2027-01-10"), 120);
    assert_eq!(net_publie(&promo, "E03", "CROISSANT", "2027-02-01"), 100);
    // Aucune version retenue ne vise E02 : ni la liste, ni ses prix ne sont publiés.
    let e02 = retiree
        .pour_etablissement("E02", ms("2027-01-10T09:00:00.000Z"), jour("2027-01-10"))
        .unwrap();
    assert!(
        !e02.versions()
            .iter()
            .any(|v| matches!(&v.version.contenu, Contenu::ListePrix(l) if l.code == "ETAB-E01"))
    );
}

proptest! {
    /// La résolution (tilo-referentiel et tilo-domain), `article_vendable` et le jeu publié
    /// appliquent tous la règle `portee_vise`, pour toute portée et tout établissement.
    #[test]
    fn resolution_conforme_a_la_regle(masque in 0u8..32, choix in 0usize..5) {
        let portee: Vec<&str> = ETABS
            .iter()
            .enumerate()
            .filter(|(i, _)| masque & (1 << i) != 0)
            .map(|(_, e)| *e)
            .collect();
        let etab = ETABS[choix];
        let attendu = portee_vise(
            &portee.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>(),
            etab,
        );
        let jeu = catalogue(&portee, None);
        let (t, d) = (ms("2027-01-15T09:00:00.000Z"), jour("2027-01-15"));
        prop_assert_eq!(jeu.article_vendable("CAFE", etab, t, d).is_ok(), attendu);
        let calc = jeu.instantane(&jeu.selection(t, d), etab).unwrap();
        prop_assert_eq!(calc.dans_portee("CAFE", etab), attendu);
        let ligne = instant_ligne(t, 60, d).unwrap();
        let r = resoudre(&calc, &params(etab), "CAFE", Quantite::UNE, ligne);
        prop_assert_eq!(r.is_ok(), attendu, "{:?}", r);
        // tilo-domain, sur la même donnée traduite (Diffusion) : même décision.
        let dom = tilo_domain::catalogue::resoudre_ligne(
            &calc.instantane,
            &contexte(&params(etab)),
            &DemandeLigne {
                article: calc.par_code["CAFE"],
                quantite: Quantite::UNE,
                instant: ligne,
                regime_ligne: None,
                saisie: SaisiePrix::Catalogue,
            },
        );
        prop_assert_eq!(dom.is_ok(), attendu);
        if !attendu {
            prop_assert!(matches!(dom, Err(ErreurResolution::NonDiffuse(_))));
        }
        let publie = jeu.pour_etablissement(etab, t, d).unwrap();
        prop_assert_eq!(articles_du_jeu(&publie).contains(&"CAFE".to_owned()), attendu);
        publie.verifier_coherence(etab, t, d).unwrap();
    }
}
