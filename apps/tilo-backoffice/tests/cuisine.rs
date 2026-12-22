// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Page « Cuisine » (F-RES-07, F-WEB-03) et liste de prix du site (F-WEB-01) : droits, second
//! facteur, refus, écritures tracées au JET (TECH-JET-01). Registre propre au processus.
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

use app::models::Compte;
use app::services::registre::{Registre, maintenant};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use signe::{app_signee, evenements};
use tilo_domain::restauration::{PlanSalle, PostePreparation, SortiePreparation};
use tilo_fiscal::jet::CodeJet;

fn poste(code: &str, libelle: &str, defaut: bool) -> PostePreparation {
    PostePreparation {
        code: code.to_owned(),
        libelle: libelle.to_owned(),
        categories: Vec::new(),
        articles: Vec::new(),
        sortie: SortiePreparation::Ecran,
        defaut,
    }
}

/// Catalogue de test et plan (CUISINE par défaut, BAR) inscrits au registre.
async fn amorcer(compte: &Compte) -> laravel::Result<()> {
    let registre = laravel::resolve::<Registre>().await?;
    let serveur = registre.serveur()?;
    let depot = registre.depot();
    let auteur = app::services::auteur::auteur(compte, true)?;
    depot.enroler_serveur(serveur).await?;
    let versions = tilo_referentiel::exemple::catalogue_test()?.versions_scellees()?;
    let validateurs = ["un".to_owned(), "deux".to_owned()];
    depot
        .importer_catalogue(serveur, &versions, &auteur, &validateurs, maintenant()?)
        .await?;
    let plan = PlanSalle {
        postes_preparation: vec![
            poste("CUISINE", "Cuisine", true),
            poste("BAR", "Bar", false),
        ],
        ..PlanSalle::default()
    };
    depot
        .definir_plan_salle(serveur, "E01", &plan, &auteur, maintenant()?)
        .await?;
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn droit_et_second_facteur_exiges(app: Application) -> laravel::Result<()> {
    let lecteur = Compte::factory().create().await?;
    let gestionnaire = Compte::factory().gestionnaire().create().await?;
    for page in ["/cuisine", "/catalogue/listes"] {
        app.get(page).acting_as(&lecteur).await.assert_forbidden();
    }
    let id = "00000000-0000-4000-8000-000000000001";
    let etab = json!({ "etablissement": "E01" });
    for (route, corps) in [
        (
            "/cuisine/temps".to_owned(),
            json!({ "etablissement": "E01", "version": 0, "delai": "15", "postes": [], "articles": [] }),
        ),
        (
            "/cuisine/preparateurs".to_owned(),
            json!({ "etablissement": "E01", "nom": "Zoé" }),
        ),
        (
            format!("/cuisine/preparateurs/{id}"),
            json!({ "etablissement": "E01", "nom": "Zoé", "actif": true }),
        ),
        (format!("/cuisine/preparateurs/{id}/effacement"), etab),
        (
            "/catalogue/listes".to_owned(),
            json!({ "code": "WEB", "libelle": "Site" }),
        ),
    ] {
        // Lecteur au second facteur vérifié, puis gestionnaire sans second facteur (D-REF-06).
        app.post(&route)
            .acting_as(&lecteur)
            .with_session(commun::session_verifiee(&lecteur))
            .json(corps.clone())
            .await
            .assert_forbidden();
        app.post(&route)
            .acting_as(&gestionnaire)
            .json(corps)
            .await
            .assert_invalid(&["second_facteur"]);
    }
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn sans_chaine_serveur_la_page_reste_lisible(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.get("/cuisine")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Cuisine/Index")
        .equals("ecriture_possible", false);
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn temps_preparateurs_et_liste_du_site(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    amorcer(&compte).await?;
    let poster = |route: String, corps: Value| {
        app.post(route)
            .acting_as(&compte)
            .with_session(commun::session_verifiee(&compte))
            .json(corps)
    };

    // Postes du plan, avec leurs valeurs par défaut.
    app.get("/cuisine")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Cuisine/Index")
        .equals("cuisine.etablissement", "E01")
        .equals("cuisine.version", 0)
        .equals("cuisine.delai", "15")
        .has_count("cuisine.postes", 2)
        .equals("cuisine.postes.0.code", "CUISINE")
        .equals("cuisine.postes.0.fixe", "5")
        .equals("cuisine.postes.0.parametre", false);
    app.get("/cuisine?etablissement=E99")
        .acting_as(&compte)
        .await
        .assert_not_found();

    let temps = |version: u32, capacite: &str, article: &str, delai: &str| {
        json!({ "etablissement": "E01", "version": version, "delai": delai,
            "postes": [
                { "code": "CUISINE", "capacite": capacite, "fixe": "2", "par_unite": "0:30" },
                { "code": "BAR", "capacite": "2", "fixe": "1:30", "par_unite": "" },
            ],
            "articles": [{ "code": article, "fixe": "0:45", "par_unite": "0" }] })
    };
    for (corps, motif) in [
        (temps(0, "0", "CAFE", "10"), "capacité nulle"),
        (temps(0, "trois", "CAFE", "10"), "capacité illisible"),
        (temps(0, "3", "INCONNU", "10"), "article inconnu"),
        (temps(0, "3", "CAFE", "1:75"), "durée illisible"),
        (temps(4, "3", "CAFE", "10"), "version dépassée"),
    ] {
        eprintln!("refus attendu : {motif}");
        poster("/cuisine/temps".to_owned(), corps)
            .await
            .assert_invalid(&["formulaire"]);
    }
    poster("/cuisine/temps".to_owned(), temps(0, "3", "CAFE", "10"))
        .await
        .assert_redirect_to("/cuisine?etablissement=E01");
    app.get("/cuisine?etablissement=E01")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("cuisine.version", 1)
        .equals("cuisine.delai", "10")
        .equals("cuisine.postes.0.capacite", "3")
        .equals("cuisine.postes.0.par_unite", "0:30")
        .equals("cuisine.postes.1.fixe", "1:30")
        .equals("cuisine.postes.1.par_unite", "0")
        .equals("cuisine.articles.0.code", "CAFE")
        .equals("cuisine.articles.0.fixe", "0:45");

    // Préparateurs : créer, refuser l'homonyme, désactiver, effacer.
    let zoe = || json!({ "etablissement": "E01", "nom": "Zoé" });
    poster("/cuisine/preparateurs".to_owned(), zoe())
        .await
        .assert_redirect_to("/cuisine?etablissement=E01");
    poster("/cuisine/preparateurs".to_owned(), zoe())
        .await
        .assert_invalid(&["formulaire"]);
    let registre = laravel::resolve::<Registre>().await?;
    let id = registre.depot().preparateurs("E01").await?[0]
        .preparateur_id
        .clone();
    poster(
        format!("/cuisine/preparateurs/{id}"),
        json!({ "etablissement": "E01", "nom": "Zoé B.", "actif": false }),
    )
    .await
    .assert_redirect_to("/cuisine?etablissement=E01");
    let lu = registre.depot().preparateurs("E01").await?;
    assert_eq!((lu[0].nom.as_deref(), lu[0].actif), (Some("Zoé B."), false));
    poster(
        format!("/cuisine/preparateurs/{id}/effacement"),
        json!({ "etablissement": "E01" }),
    )
    .await
    .assert_redirect_to("/cuisine?etablissement=E01");
    assert_eq!(registre.depot().preparateurs("E01").await?[0].nom, None);

    // Liste de prix du site.
    let liste = |code: &str, etabs: Value| json!({ "code": code, "libelle": "Prix en ligne", "etablissements": etabs });
    for (code, etabs) in [
        ("TERRASSE", json!(["E01"])),
        ("WEB-LYON", json!([])),
        ("WEB", json!(["E99"])),
    ] {
        poster("/catalogue/listes".to_owned(), liste(code, etabs))
            .await
            .assert_invalid(&["formulaire"]);
    }
    poster("/catalogue/listes".to_owned(), liste("WEB", json!([])))
        .await
        .assert_redirect_to("/catalogue/listes");
    let page = app.get("/catalogue/listes").acting_as(&compte).await;
    page.assert_ok()
        .assert_inertia()
        .component("Catalogue/Listes")
        .has_count("listes", 4);

    // Auteur au JET, jamais le prénom.
    let traces = evenements(CodeJet::ParamModifie).await;
    for table in [
        "preparation.temps",
        "preparation.preparateur",
        "liste_prix_version",
    ] {
        assert!(
            traces
                .iter()
                .map(|e| format!("{e:?}"))
                .any(|t| t.contains(table) && t.contains(&compte.identifiant)),
            "{table}"
        );
    }
    assert!(traces.iter().all(|e| !format!("{e:?}").contains("Zoé")));
    Ok(())
}
