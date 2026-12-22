// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue : droits, double validation, écriture impossible sans chaîne serveur.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod commun;

use app::models::{Compte, Proposition};
use app::services::catalogue::{Decideur, valider_lot};
use app::services::registre::Registre;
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

/// Le mot de passe d'un collègue saisi dans le formulaire ne vaut plus validation : il permettait
/// de l'essayer sans limite et contournait son second facteur (D-REF-06, REF § 1.5).
#[laravel::test(app = commun::app)]
async fn le_mot_de_passe_d_un_tiers_ne_valide_pas_un_import(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let second = Compte::factory().gestionnaire().create().await?;
    for mot_de_passe in ["faux", "motdepasse-de-test"] {
        let r = app
            .post("/catalogue/import")
            .acting_as(&compte)
            .with_session(commun::session_verifiee(&compte))
            .form([
                ("catalogue", tilo_referentiel::exemple::CATALOGUE_TEST_JSON),
                ("second_validateur", second.identifiant.as_str()),
                ("mot_de_passe_validateur", mot_de_passe),
            ])
            .await;
        // Même réponse que le mot de passe soit bon ou faux.
        r.assert_redirect_to("/catalogue/propositions");
    }
    Ok(())
}

/// Importe le catalogue de test (données fiscales) et rend la proposition créée.
async fn proposer_fichier(app: &Application, compte: &Compte) -> laravel::Result<Proposition> {
    app.post("/catalogue/import")
        .acting_as(compte)
        .with_session(commun::session_verifiee(compte))
        .form([("catalogue", tilo_referentiel::exemple::CATALOGUE_TEST_JSON)])
        .await
        .assert_redirect_to("/catalogue/propositions");
    let p = Proposition::query()
        .filter(Proposition::compte_id.eq(compte.id))
        .first()
        .await?
        .expect("proposition");
    assert_eq!(p.nature, "FICHIER");
    Ok(p)
}

#[laravel::test(app = commun::app)]
async fn le_second_validateur_doit_etre_un_autre_compte(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let p = proposer_fichier(&app, &compte).await?;
    let registre = laravel::resolve::<Registre>().await?;
    let decideur = Decideur::Humain {
        compte_id: compte.id,
        identifiant: compte.identifiant.clone(),
    };
    let auteur = app::services::auteur::auteur(&compte, true)?;
    let refus = valider_lot(&registre, &[p], &decideur, &auteur).await?;
    assert!(refus.unwrap_err().contains("double validation"));
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_second_validateur_lecteur_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let lecteur = Compte::factory().create().await?;
    let p = proposer_fichier(&app, &compte).await?;
    app.post(format!("/catalogue/propositions/{}/validation", p.id))
        .acting_as(&lecteur)
        .with_session(commun::session_verifiee(&lecteur))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_fichier_invalide_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/import")
        .acting_as(&compte)
        .with_session(commun::session_verifiee(&compte))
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
        .with_session(commun::session_verifiee(&compte))
        .await
        .assert_status(503);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn sans_second_facteur_aucune_ecriture_fiscale(app: Application) -> laravel::Result<()> {
    // D-REF-06, politique DROITS_FISCAUX : refus avant tout autre contrôle, en erreur de
    // formulaire pour que la saisie reste à l'écran.
    let compte = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/publications")
        .acting_as(&compte)
        .await
        .assert_invalid(&["second_facteur"]);
    app.post("/catalogue/import")
        .acting_as(&compte)
        .form([("catalogue", "{}")])
        .await
        .assert_invalid(&["second_facteur"]);
    app.post("/catalogue/propositions/classes")
        .acting_as(&compte)
        .json(serde_json::json!({ "code": "X" }))
        .await
        .assert_invalid(&["second_facteur"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_lecteur_n_accede_pas_a_l_edition(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    for page in [
        "/catalogue/articles/nouveau",
        "/catalogue/promotions",
        "/catalogue/propositions",
        "/catalogue/apercu",
    ] {
        app.get(page).acting_as(&compte).await.assert_forbidden();
    }
    Ok(())
}
