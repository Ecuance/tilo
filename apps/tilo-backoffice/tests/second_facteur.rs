// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Second facteur WebAuthn (D-REF-06, tranchée le 2026-12-19) : enrôlement ES384 (préférée) ou
//! ES256 (tolérée pour l'ouverture de session), refus d'EdDSA et de RS256, défi à usage unique,
//! compteur de signatures, connexion en deux étapes, codes de secours (Argon2id, usage unique).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;

use std::sync::{Arc, Mutex};

use app::models::{CleWebauthn, Compte, MOT_DE_PASSE_TEST};
use app::services::second_facteur as sf;
use commun::authentificateur::Authentificateur;
use commun::{options_defi, session_defi, session_verifiee};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const RP: &str = "localhost";
const ORIGINE: &str = "http://localhost:8000";

fn defi() -> Vec<u8> {
    app::services::webauthn::aleatoire::<32>().unwrap().to_vec()
}

/// Enrôle une clé pour le compte (défi semé en session) et rend les codes de secours affichés.
async fn enroler(app: &Application, compte: &Compte, cle: &mut Authentificateur) -> Vec<String> {
    let d = defi();
    let reponse = cle.inscrire(&options_defi(&d));
    let codes = Arc::new(Mutex::new(Vec::new()));
    let c = codes.clone();
    app.post("/compte/securite/cles")
        .acting_as(compte)
        .with_session(session_defi(compte, "inscription", &d, false))
        .form([
            ("nom", "Clé de test"),
            ("reponse", serde_json::to_string(&reponse).unwrap().as_str()),
        ])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Compte/Securite")
        .has_count("cles", 1)
        .equals("verifie", true)
        .satisfies("codes", move |v: Vec<String>| {
            *c.lock().unwrap() = v.clone();
            v.len() == 10
        });
    codes.lock().unwrap().clone()
}

#[laravel::test(app = commun::app)]
async fn la_page_propose_es384_puis_es256(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.get("/compte/securite")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Compte/Securite")
        .has_count("options.pubKeyCredParams", 2)
        .equals("options.pubKeyCredParams.0.alg", -35)
        .equals("options.pubKeyCredParams.1.alg", -7)
        .equals("options.attestation", "none")
        .equals("verifie", false)
        .equals("politique", "DROITS_FISCAUX");
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn enrolement_puis_connexion_en_deux_etapes(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    enroler(&app, &compte, &mut cle).await;

    // Mot de passe correct : connexion suspendue, page du second facteur.
    let options = Arc::new(Mutex::new(Value::Null));
    let o = options.clone();
    let etape = app
        .post("/connexion")
        .form([
            ("identifiant", compte.identifiant.as_str()),
            ("mot_de_passe", MOT_DE_PASSE_TEST),
        ])
        .follow_redirects()
        .await;
    etape
        .assert_ok()
        .assert_inertia()
        .component("SecondFacteur")
        .satisfies("options", move |v: Value| {
            *o.lock().unwrap() = v;
            true
        });
    // Pas encore connecté.
    app.get("/catalogue")
        .with_cookies_from(&etape)
        .await
        .assert_redirect_to("/connexion");

    let options = options.lock().unwrap().clone();
    assert_eq!(
        options["allowCredentials"].as_array().map(Vec::len),
        Some(1)
    );
    let reponse = cle.authentifier(&options);
    let fin = app
        .post("/connexion/second-facteur")
        .with_cookies_from(&etape)
        .form([("reponse", serde_json::to_string(&reponse).unwrap().as_str())])
        .follow_redirects()
        .await;
    fin.assert_ok()
        .assert_inertia()
        .component("Catalogue/Index")
        .equals("auth.second_facteur", true);
    // Compteur mis à jour.
    let stockee = CleWebauthn::query()
        .filter(CleWebauthn::compte_id.eq(compte.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(stockee.compteur, 1);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn une_cle_es256_integree_est_toleree(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau_es256(RP, ORIGINE);
    enroler(&app, &compte, &mut cle).await;
    let stockee = CleWebauthn::query()
        .filter(CleWebauthn::compte_id.eq(compte.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(stockee.alg, -7);
    assert_eq!(stockee.cle_publique.len(), 65);
    app.get("/compte/securite")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("cles.0.algorithme", "ES256");
    // Vérification en cours de session par la clé ES256.
    let d = defi();
    let reponse = cle.authentifier(&options_defi(&d));
    app.post("/compte/securite/verification")
        .from("/compte/securite")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "authentification", &d, false))
        .form([("reponse", serde_json::to_string(&reponse).unwrap().as_str())])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals("verifie", true);
    Ok(())
}

/// Tente un enrôlement et vérifie qu'il est refusé sans rien stocker.
async fn enrolement_refuse(app: &Application, cle: &mut Authentificateur) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let d = defi();
    let reponse = cle.inscrire(&options_defi(&d));
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &d, false))
        .form([
            ("nom", "refusée"),
            ("reponse", serde_json::to_string(&reponse).unwrap().as_str()),
        ])
        .await
        .assert_invalid(&["reponse"]);
    assert_eq!(
        CleWebauthn::query()
            .filter(CleWebauthn::compte_id.eq(compte.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn eddsa_et_rs256_restent_refuses(app: Application) -> laravel::Result<()> {
    for alg in [-8, -257] {
        let mut cle = Authentificateur::nouveau(RP, ORIGINE);
        cle.alg = alg;
        enrolement_refuse(&app, &mut cle).await?;
    }
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_algorithme_incoherent_avec_la_courbe_est_refuse(
    app: Application,
) -> laravel::Result<()> {
    // ES256 annoncé sur une clé P-384, puis ES384 annoncé sur une clé P-256.
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    cle.alg = -7;
    enrolement_refuse(&app, &mut cle).await?;
    let mut cle = Authentificateur::nouveau_es256(RP, ORIGINE);
    cle.alg = -35;
    enrolement_refuse(&app, &mut cle).await
}

#[laravel::test(app = commun::app)]
async fn un_defi_absent_ou_different_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    let reponse = cle.inscrire(&options_defi(&defi()));
    let corps = json!({ "nom": "x", "reponse": serde_json::to_string(&reponse).unwrap() });
    // Aucun défi en session (rejeu) : refus.
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .json(corps.clone())
        .await
        .assert_status(422);
    // Un autre défi en session : refus.
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &defi(), false))
        .json(corps)
        .await
        .assert_invalid(&["reponse"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn une_seconde_cle_exige_le_second_facteur(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    enroler(&app, &compte, &mut cle).await;
    let mut autre = Authentificateur::nouveau(RP, ORIGINE);
    let d = defi();
    let reponse = autre.inscrire(&options_defi(&d));
    let corps = json!({ "nom": "autre", "reponse": serde_json::to_string(&reponse).unwrap() });
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &d, false))
        .json(corps.clone())
        .await
        .assert_invalid(&["second_facteur"]);
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &d, true))
        .json(corps)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cles", 2);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_compteur_non_croissant_est_refuse(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    enroler(&app, &compte, &mut cle).await;
    let d = defi();
    let reponse = cle.authentifier(&options_defi(&d));
    app.post("/compte/securite/verification")
        .from("/compte/securite")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "authentification", &d, false))
        .form([("reponse", serde_json::to_string(&reponse).unwrap().as_str())])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals("verifie", true);
    // Clone de l'authentificateur : même compteur rejoué.
    cle.compteur = 0;
    let d = defi();
    let reponse = cle.authentifier(&options_defi(&d));
    app.post("/compte/securite/verification")
        .from("/compte/securite")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "authentification", &d, false))
        .form([("reponse", serde_json::to_string(&reponse).unwrap().as_str())])
        .await
        .assert_invalid(&["reponse"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn codes_de_secours_a_usage_unique(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut cle = Authentificateur::nouveau(RP, ORIGINE);
    let codes = enroler(&app, &compte, &mut cle).await;
    assert_eq!(codes.len(), 10);
    // Les codes sont stockés hachés en Argon2id, jamais en clair.
    let stockes = app::models::CodeSecours::query()
        .filter(app::models::CodeSecours::compte_id.eq(compte.id))
        .get()
        .await?;
    assert_eq!(stockes.len(), 10);
    assert!(
        stockes
            .iter()
            .all(|c| c.empreinte.starts_with("$argon2id$"))
    );
    assert!(stockes.iter().all(|c| !codes.contains(&c.empreinte)));

    let connexion = || {
        app.post("/connexion")
            .form([
                ("identifiant", compte.identifiant.as_str()),
                ("mot_de_passe", MOT_DE_PASSE_TEST),
            ])
            .follow_redirects()
    };
    let etape = connexion().await;
    etape
        .assert_ok()
        .assert_inertia()
        .component("SecondFacteur");
    app.post("/connexion/secours")
        .with_cookies_from(&etape)
        .form([("code", codes[0].to_lowercase().as_str())])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tableau")
        .equals("auth.second_facteur", true);

    let etape = connexion().await;
    app.post("/connexion/secours")
        .with_cookies_from(&etape)
        .form([("code", codes[0].as_str())])
        .await
        .assert_invalid(&["code"]);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn le_drapeau_d_un_autre_compte_ne_vaut_rien(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let autre = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/publications")
        .acting_as(&compte)
        .with_session(session_verifiee(&autre))
        .await
        .assert_invalid(&["second_facteur"]);
    Ok(())
}

/// Usage unique même en concurrence : deux présentations simultanées du même code de secours
/// n'ouvrent qu'une session (ADR 0001 addendum 1).
#[laravel::test(app = commun::app)]
async fn un_code_de_secours_ne_sert_qu_une_fois_en_concurrence(
    app: Application,
) -> laravel::Result<()> {
    use app::services::second_facteur as sf;
    let _ = &app;
    let compte = Compte::factory().gestionnaire().create().await?;
    let codes = sf::regenerer_codes(&compte).await?;
    for code in &codes[..4] {
        let (a, b, c) = tokio::join!(
            sf::utiliser_code(&compte, code),
            sf::utiliser_code(&compte, code),
            sf::utiliser_code(&compte, code)
        );
        let acceptes = [a?, b?, c?].into_iter().filter(|x| *x).count();
        assert_eq!(acceptes, 1);
    }
    Ok(())
}

/// Une clé perdue se retire, datée et jamais effacée ; elle n'ouvre plus rien, ne se réenrôle pas,
/// et la dernière clé en service ne se retire pas (D-REF-06, TECH-JET-01).
#[laravel::test(app = commun::app)]
async fn une_cle_perdue_se_retire_sans_s_effacer(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let mut perdue = Authentificateur::nouveau(RP, ORIGINE);
    enroler(&app, &compte, &mut perdue).await;
    let premiere = sf::cles(&compte).await?[0].id;
    let retirer = |id: u64, verifiee: bool| {
        let requete = app
            .post(format!("/compte/securite/cles/{id}/retrait"))
            .acting_as(&compte);
        if verifiee {
            requete.with_session(session_verifiee(&compte))
        } else {
            requete
        }
    };
    retirer(premiere, true).await.assert_invalid(&["cle"]);
    let mut neuve = Authentificateur::nouveau(RP, ORIGINE);
    let d = defi();
    let reponse = neuve.inscrire(&options_defi(&d));
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &d, true))
        .json(json!({ "nom": "neuve", "reponse": serde_json::to_string(&reponse).unwrap() }))
        .await
        .assert_redirect_to("/compte/securite");
    retirer(premiere, false)
        .await
        .assert_invalid(&["second_facteur"]);
    retirer(premiere, true)
        .await
        .assert_redirect_to("/compte/securite");
    retirer(premiere, true).await.assert_invalid(&["cle"]);
    let seconde = sf::cles(&compte).await?[0].id;
    retirer(seconde, true).await.assert_invalid(&["cle"]);
    // La ligne reste, datée ; une clé d'un autre compte ne se retire pas.
    assert_eq!(sf::toutes_les_cles(&compte).await?.len(), 2);
    let autre = Compte::factory().gestionnaire().create().await?;
    assert!(
        sf::revoquer_cle(None, &autre, seconde, None)
            .await?
            .is_err()
    );

    let d = defi();
    let reponse = perdue.authentifier(&options_defi(&d));
    app.post("/compte/securite/verification")
        .from("/compte/securite")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "authentification", &d, false))
        .form([("reponse", serde_json::to_string(&reponse).unwrap().as_str())])
        .await
        .assert_invalid(&["reponse"]);
    let d = defi();
    let reponse = perdue.inscrire(&options_defi(&d));
    app.post("/compte/securite/cles")
        .acting_as(&compte)
        .with_session(session_defi(&compte, "inscription", &d, true))
        .json(json!({ "nom": "retour", "reponse": serde_json::to_string(&reponse).unwrap() }))
        .await
        .assert_invalid(&["reponse"]);
    Ok(())
}

/// Deux clés retirées au même instant : une seule l'est, le compte garde une clé.
#[laravel::test(app = commun::app)]
async fn deux_retraits_simultanes_laissent_une_cle(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for n in 0_u8..8 {
        let compte = Compte::factory().gestionnaire().create().await?;
        for rang in 0_u8..2 {
            laravel::model::create!(app::models::CleWebauthn {
                compte_id: compte.id,
                poignee: &vec![n; 32],
                identifiant: &vec![n, rang],
                cle_publique: &vec![4; 97],
                alg: -35,
                aaguid: &vec![0; 16],
                nom: "clé",
                compteur: 0_i64,
                uv: true,
            })
            .await?;
        }
        let cles = sf::cles(&compte).await?;
        let (a, b) = tokio::join!(
            sf::revoquer_cle(None, &compte, cles[0].id, None),
            sf::revoquer_cle(None, &compte, cles[1].id, None),
        );
        assert_eq!([a?, b?].iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(sf::cles(&compte).await?.len(), 1);
    }
    Ok(())
}
