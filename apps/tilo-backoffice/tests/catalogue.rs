//! Catalogue : droits, double validation, écriture impossible sans chaîne serveur.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod commun;

use app::models::Compte;
use laravel::testing::prelude::*;

#[laravel::test(app = commun::app)]
async fn le_catalogue_s_affiche_en_lecture_seule_sans_cles(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/catalogue")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Index")
        .has("articles")
        .equals("ecriture_possible", false);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_lecteur_ne_peut_ni_importer_ni_publier(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/catalogue/import")
        .acting_as(&compte)
        .await
        .assert_forbidden();
    app.post("/catalogue/import")
        .acting_as(&compte)
        .form([("catalogue", "{}")])
        .await
        .assert_forbidden();
    app.post("/catalogue/publications")
        .acting_as(&compte)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn le_second_validateur_doit_etre_un_autre_compte(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/import")
        .acting_as(&compte)
        .form([
            ("catalogue", tilo_referentiel::exemple::CATALOGUE_TEST_JSON),
            ("second_validateur", compte.identifiant.as_str()),
            ("mot_de_passe_validateur", "motdepasse-de-test"),
        ])
        .await
        .assert_invalid(&["second_validateur"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_second_validateur_lecteur_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let lecteur = Compte::factory().create().await?;
    app.post("/catalogue/import")
        .acting_as(&compte)
        .form([
            ("catalogue", tilo_referentiel::exemple::CATALOGUE_TEST_JSON),
            ("second_validateur", lecteur.identifiant.as_str()),
            ("mot_de_passe_validateur", "motdepasse-de-test"),
        ])
        .await
        .assert_invalid(&["second_validateur"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_fichier_invalide_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/import")
        .acting_as(&compte)
        .form([("catalogue", "pas du json")])
        .await
        .assert_invalid(&["catalogue"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn sans_chaine_serveur_la_publication_est_indisponible(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/publications")
        .acting_as(&compte)
        .await
        .assert_status(503);
    Ok(())
}
