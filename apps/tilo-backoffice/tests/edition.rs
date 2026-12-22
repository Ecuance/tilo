// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue par les pages du back-office : changement programmé conservé (TECH-CAT-04,
//! I-CAT-06), saisie périmée refusée, promotion corrigée puis arrêtée (LEG-INALT-01), proposition
//! ancienne toujours décidable. Registre propre au processus, chaîne `SRV-E01`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;
#[path = "commun/signe.rs"]
mod signe;

use app::models::{Compte, DecisionProposition, Proposition};
use app::services::registre::{Registre, maintenant};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use signe::app_signee;
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::modele::Contenu;

fn dans(ms: i64) -> String {
    Horodatage::depuis_ms_unix(maintenant().unwrap().ms_unix() + ms)
        .unwrap()
        .en_rfc3339()
}

const JOUR_MS: i64 = 86_400_000;

async fn identifiant(choisir: impl Fn(&Contenu) -> bool) -> String {
    let registre = laravel::resolve::<Registre>().await.unwrap();
    let versions = registre
        .depot()
        .versions_catalogue_completes()
        .await
        .unwrap();
    versions
        .iter()
        .find(|v| choisir(&v.version.contenu))
        .unwrap()
        .version
        .id
        .clone()
}

#[laravel::test(app = app_signee)]
async fn edition_sans_perte(app: Application) -> laravel::Result<()> {
    let a = Compte::factory().gestionnaire().create().await?;
    let b = Compte::factory().gestionnaire().create().await?;
    let poster = |compte: &Compte, route: String, corps: Value| {
        app.post(route)
            .acting_as(compte)
            .with_session(commun::session_verifiee(compte))
            .json(corps)
    };
    poster(
        &a,
        "/catalogue/import".to_owned(),
        json!({ "catalogue": tilo_referentiel::exemple::CATALOGUE_TEST_JSON }),
    )
    .await
    .assert_redirect_to("/catalogue/propositions");
    let fichier = Proposition::query()
        .filter(Proposition::compte_id.eq(a.id))
        .first()
        .await?
        .unwrap();

    // Cent propositions plus récentes, toutes décidées, ne cachent pas celle qui attend.
    for n in 0..101 {
        let p = laravel::model::create!(Proposition {
            nature: "CLASSE_FISCALE",
            resume: format!("Essai {n}"),
            versions: "[]",
            empreinte: format!("{n:0128}"),
            auteur: &a.identifiant,
            compte_id: a.id,
        })
        .await?;
        laravel::model::create!(DecisionProposition {
            proposition_id: p.id,
            compte_id: b.id,
            decision: "REFUSEE",
            validateur: &b.identifiant,
            motif: Some("essai"),
        })
        .await?;
    }
    app.get("/catalogue/propositions")
        .acting_as(&b)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("lots", move |v: Vec<Value>| {
            v.iter().any(|l| l["ids"] == json!([fichier.id]))
        });
    poster(
        &b,
        format!("/catalogue/propositions/{}/validation", fichier.id),
        json!({}),
    )
    .await
    .assert_redirect_to("/catalogue/propositions");

    let categorie = identifiant(|c| matches!(c, Contenu::Categorie(_))).await;
    let classe = identifiant(|c| matches!(c, Contenu::ClasseFiscale(k) if k.actif)).await;
    let cafe = identifiant(|c| matches!(c, Contenu::Article(x) if x.code == "CAFE")).await;
    let base = identifiant(|c| matches!(c, Contenu::ListePrix(l) if l.code == "BASE")).await;
    let article = |libelle: &str, unite: &str| {
        json!({
            "code": "THE", "libelle": libelle, "categorie": categorie, "classe_fiscale": classe,
            "nature": "STANDARD", "nature_operation": "BIEN", "unite": unite,
            "mode_quantite": if unite == "KG" { "PESEE" } else { "ENTIERE" },
        })
    };
    let mut creation = article("Thé", "PIECE");
    creation["liste"] = json!(base);
    creation["prix"] = json!("2,50");
    poster(&a, "/catalogue/articles".to_owned(), creation)
        .await
        .assert_redirect();
    let the = identifiant(|c| matches!(c, Contenu::Article(x) if x.code == "THE")).await;
    let page = format!("/catalogue/articles/{the}");

    // Libellé programmé dans dix jours, puis unité changée aujourd'hui.
    let mut futur = article("Thé vert", "PIECE");
    futur["effet"] = json!(dans(10 * JOUR_MS)[..10]);
    futur["version"] = json!(1);
    futur["derniere"] = json!(1);
    poster(&a, page.clone(), futur).await.assert_redirect();
    let mut immediat = article("Thé", "KG");
    immediat["version"] = json!(1);
    immediat["derniere"] = json!(1);
    // Affichée avant le changement programmé : saisie périmée.
    poster(&b, page.clone(), immediat.clone())
        .await
        .assert_invalid(&["formulaire"]);
    immediat["derniere"] = json!(2);
    poster(&b, page.clone(), immediat).await.assert_redirect();
    app.get(&page)
        .acting_as(&a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("article.libelle", "Thé")
        .equals("article.unite", "KG")
        .has_count("programmes", 1);
    app.get(format!("{page}?au={}", &dans(11 * JOUR_MS)[..10]))
        .acting_as(&a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("article.libelle", "Thé vert")
        .equals("article.unite", "KG");

    // Promotion sans fin, corrigée avant son début puis annulée ; la saisie périmée est refusée.
    let promo = |valeur: &str, version: Option<u32>| {
        json!({ "code": "PR", "libelle": "Remise", "type_valeur": "REMISE_POURCENT",
            "valeur": valeur, "debut": dans(JOUR_MS), "articles": [cafe], "version": version })
    };
    poster(&a, "/catalogue/promotions".to_owned(), promo("50", None))
        .await
        .assert_redirect_to("/catalogue/promotions");
    let id = identifiant(|c| matches!(c, Contenu::ReglePrix(r) if r.code == "PR")).await;
    let route = format!("/catalogue/promotions/{id}");
    poster(&a, route.clone(), promo("5", Some(1)))
        .await
        .assert_redirect_to("/catalogue/promotions");
    poster(&a, route.clone(), promo("7", Some(1)))
        .await
        .assert_invalid(&["formulaire"]);
    poster(&a, format!("{route}/arret"), json!({ "version": 2 }))
        .await
        .assert_redirect_to("/catalogue/promotions");
    app.get("/catalogue/promotions")
        .acting_as(&a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("promotions", |v: Vec<Value>| {
            v.iter()
                .any(|p| p["code"] == "PR" && p["etat"] == "ANNULEE" && p["version"] == 3)
        });
    app.post("/catalogue/publications")
        .acting_as(&a)
        .with_session(commun::session_verifiee(&a))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals("etablissement", "E01")
        .has("publication.jeu");
    Ok(())
}
