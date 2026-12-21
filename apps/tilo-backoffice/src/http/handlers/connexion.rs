// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Connexion et déconnexion des comptes back-office. Vérification Argon2id par
//! `services::mots_de_passe` (jamais le bcrypt par défaut de Laravel), tentatives limitées.
//! Un compte qui a une clé WebAuthn passe ensuite par l'étape du second facteur (D-REF-06).

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::models::Compte;
use crate::services::{mots_de_passe, second_facteur};

/// Formulaire de connexion.
#[laravel::input]
#[validate(anyone)]
pub struct Connexion {
    /// Identifiant.
    #[validate(required, max_length(100))]
    identifiant: String,
    /// Mot de passe.
    #[validate(required)]
    mot_de_passe: Password,
}

/// Page de connexion.
#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("Connexion", props! {})
}

/// Connexion : 5 tentatives par minute et par identifiant + adresse IP.
pub async fn store(
    auth: Auth<Compte>,
    session: Session,
    connexion: ValidRequest<Connexion>,
) -> laravel::Result<Redirect> {
    let cle = format!(
        "connexion:{}|{}",
        connexion.identifiant.to_lowercase(),
        connexion.request().ip()
    );
    rate_limit::attempt(&cle, Limit::per_minute(5)).await??;

    let compte = Compte::query()
        .filter(Compte::identifiant.eq(&connexion.identifiant))
        .first()
        .await?;
    let valide = mots_de_passe::verifier(
        connexion.mot_de_passe.as_str(),
        compte.as_ref().map(|c| c.password.as_str()),
    )
    .await;
    let Some(compte) = compte.filter(|c| valide && c.actif) else {
        tracing::info!("échec de connexion au back-office");
        invalid!(identifiant => "Identifiant ou mot de passe incorrect.");
    };

    rate_limit::clear(&cle).await?;
    // D-REF-06 : un compte qui a une clé WebAuthn la présente avant d'être connecté.
    if !second_facteur::cles(&compte).await?.is_empty() {
        crate::http::handlers::securite::mettre_en_attente(&session, &compte)?;
        return Ok(Redirect::to("/connexion/second-facteur"));
    }
    auth.login(&compte).await?;
    Ok(Redirect::intended(crate::http::handlers::tableau::show, ()))
}

/// Déconnexion.
pub async fn destroy(auth: Auth<Compte>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();
    Ok(Redirect::to("/connexion"))
}
