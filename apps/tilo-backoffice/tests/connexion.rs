// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Connexion au back-office : Argon2id, refus, invités redirigés.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod commun;

use app::models::Compte;
use laravel::model::create;
use laravel::testing::prelude::*;

const MOT_DE_PASSE: &str = "motdepasse-de-test";

#[laravel::test(app = commun::app)]
async fn un_invite_est_redirige_vers_la_connexion(app: Application) {
    app.get("/").await.assert_redirect_to("/connexion");
    app.get("/tickets").await.assert_redirect_to("/connexion");
}

#[laravel::test(app = commun::app)]
async fn la_page_de_connexion_s_affiche(app: Application) {
    app.get("/connexion")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Connexion");
}

#[laravel::test(app = commun::app)]
async fn un_compte_se_connecte_avec_son_mot_de_passe_argon2id(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    assert!(
        compte
            .password
            .as_str()
            .starts_with("$argon2id$v=19$m=65536,t=3,p=4$")
    );

    let reponse = app
        .post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE),
        ])
        .await;
    reponse
        .assert_redirect_to("/")
        .assert_authenticated_as(&compte);

    app.get("/")
        .with_cookies_from(&reponse)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tableau");
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_mauvais_mot_de_passe_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", "faux-mot-de-passe"),
        ])
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_compte_inactif_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().inactif().create().await?;
    app.post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE),
        ])
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn une_empreinte_bcrypt_n_est_jamais_acceptee(app: Application) -> laravel::Result<()> {
    let bcrypt = laravel::hash::make(MOT_DE_PASSE).await?;
    let compte = create!(Compte {
        identifiant: "ancien-bcrypt",
        nom: "Ancien",
        role: "LECTEUR",
        actif: true,
        password: bcrypt,
    })
    .await?;
    app.post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE),
        ])
        .await
        .assert_guest();
    Ok(())
}
