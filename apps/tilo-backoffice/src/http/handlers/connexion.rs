// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Connexion et déconnexion des comptes back-office. Vérification Argon2id par
//! `services::mots_de_passe` (jamais le bcrypt par défaut de Laravel). Un compte qui a une clé
//! WebAuthn passe ensuite par l'étape du second facteur (D-REF-06). Chaque accès est inscrit au
//! JET par `services::journal_acces` (TECH-JET-01).

use std::net::IpAddr;
use std::time::Duration;

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::models::Compte;
use crate::services::journal_acces::{self, Methode, SEUIL_ECHECS};
use crate::services::registre::Registre;
use crate::services::{mots_de_passe, second_facteur};

/// Essais par minute depuis une même adresse, tous identifiants confondus.
const ESSAIS_PAR_ADRESSE: u32 = 20;

/// Durée minimale d'un refus : l'inscription au JET (ou son agrégation) ne doit pas révéler par
/// sa durée si le compte existe.
const DUREE_REFUS: Duration = Duration::from_millis(400);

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

fn limite_identifiant() -> Limit {
    Limit::per(SEUIL_ECHECS, 15.minutes())
}

fn cle_identifiant(identifiant: &str, ip: IpAddr) -> String {
    format!("connexion:{}|{ip}", identifiant.to_lowercase())
}

/// Inscrit le verrouillage si l'essai qui vient d'échouer a épuisé ceux de `cle`.
pub(crate) async fn signaler_verrou(
    registre: &Registre,
    compte: &Compte,
    cle: &str,
    limite: Limit,
) -> laravel::Result<()> {
    if let Err(e) = rate_limit::check(cle, limite).await? {
        let duree_s = i64::try_from(e.retry_after().as_secs().max(1)).unwrap_or(i64::MAX);
        journal_acces::verrouillage(registre, compte, duree_s).await?;
    }
    Ok(())
}

/// Connexion : 5 essais par identifiant et adresse IP (un essai rendu toutes les 3 minutes) et
/// 20 par minute et par adresse IP. Le verrou porte sur l'adresse : un tiers ne peut pas bloquer
/// le compte d'autrui.
pub async fn store(
    auth: Auth<Compte>,
    session: Session,
    registre: Inject<Registre>,
    connexion: ValidRequest<Connexion>,
) -> laravel::Result<Redirect> {
    let ip = connexion.request().ip();
    rate_limit::attempt(
        &format!("connexion-adresse:{ip}"),
        Limit::per_minute(ESSAIS_PAR_ADRESSE),
    )
    .await??;
    let cle = cle_identifiant(&connexion.identifiant, ip);
    rate_limit::attempt(&cle, limite_identifiant()).await??;

    let debut = tokio::time::Instant::now();
    let compte = Compte::query()
        .filter(Compte::identifiant.eq(&connexion.identifiant))
        .first()
        .await?;
    let valide = mots_de_passe::verifier(
        connexion.mot_de_passe.as_str(),
        compte.as_ref().map(|c| c.password.as_str()),
    )
    .await;
    let compte = match compte {
        Some(c) if valide && c.actif => c,
        refuse => {
            tracing::info!("échec de connexion au back-office");
            journal_acces::echec(&registre, refuse.as_ref(), Methode::MotDePasse).await?;
            if let Some(c) = &refuse {
                signaler_verrou(&registre, c, &cle, limite_identifiant()).await?;
            }
            tokio::time::sleep_until(debut + DUREE_REFUS).await;
            invalid!(identifiant => "Identifiant ou mot de passe incorrect.");
        }
    };

    rate_limit::clear(&cle).await?;
    // D-REF-06 : un compte qui a une clé WebAuthn la présente avant d'être connecté.
    if !second_facteur::cles(&compte).await?.is_empty() {
        crate::http::handlers::securite::mettre_en_attente(&session, &compte)?;
        return Ok(Redirect::to("/connexion/second-facteur"));
    }
    // Trace d'abord : pas de session si le JET n'a pas pu l'inscrire.
    journal_acces::connexion(&registre, &compte, Methode::MotDePasse).await?;
    auth.login(&compte).await?;
    Ok(Redirect::intended(crate::http::handlers::tableau::show, ()))
}

/// Déconnexion. La session est toujours fermée, même si le JET est indisponible.
pub async fn destroy(
    auth: Auth<Compte>,
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    inertia: Inertia,
) -> laravel::Result<Redirect> {
    auth.logout().await?;
    if let Err(e) = journal_acces::deconnexion(&registre, &compte).await {
        tracing::error!(compte = compte.id, erreur = %e, "DECONNEXION non inscrite au JET");
    }
    inertia.clear_history();
    Ok(Redirect::to("/connexion"))
}
