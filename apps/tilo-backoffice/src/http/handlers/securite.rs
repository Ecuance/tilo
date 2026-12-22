// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Second facteur WebAuthn (D-REF-06) : étape de connexion (clé ou code de secours) et page
//! « Sécurité du compte » (enrôlement des clés ES384 ou ES256, codes de secours).
//!
//! Les réponses du navigateur (`PublicKeyCredential.toJSON()`) arrivent en chaîne JSON dans le
//! champ `reponse` et sont vérifiées en Rust (`services::webauthn`). Les défis sont à usage
//! unique, liés au compte et valables 5 minutes. Tentatives limitées à 5 par minute et par compte.
//! Échecs, connexions, enrôlements et nouveaux codes sont inscrits au JET (`journal_acces`).

use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::http::handlers::connexion::signaler_verrou;
use crate::models::{CleWebauthn, Compte};
use crate::services::journal_acces::{self, Methode, SEUIL_ECHECS};
use crate::services::registre::Registre;
use crate::services::second_facteur::{self as sf, SESSION_ATTENTE, SecondFacteur};
use crate::services::webauthn;

/// Durée de validité d'une connexion en attente du second facteur (ms).
const DUREE_ATTENTE_MS: i64 = 300_000;
/// Clé de session des codes de secours à afficher une fois.
const SESSION_CODES: &str = "codes_secours_affichage";

/// Connexion en attente du second facteur (mot de passe déjà vérifié).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attente {
    /// Compte.
    pub compte: u64,
    /// Expiration (ms Unix).
    pub expire: i64,
}

/// Met la connexion en attente du second facteur.
pub fn mettre_en_attente(session: &Session, compte: &Compte) -> laravel::Result<()> {
    session.put(
        SESSION_ATTENTE,
        Attente {
            compte: compte.id,
            expire: sf::maintenant_ms()?.saturating_add(DUREE_ATTENTE_MS),
        },
    );
    Ok(())
}

async fn compte_en_attente(session: &Session) -> laravel::Result<Option<Compte>> {
    let Some(attente) = session.get::<Attente>(SESSION_ATTENTE) else {
        return Ok(None);
    };
    if attente.expire < sf::maintenant_ms()? {
        session.forget(SESSION_ATTENTE);
        return Ok(None);
    }
    Ok(Compte::find(attente.compte).await?.filter(|c| c.actif))
}

fn cle_limite(compte: &Compte) -> String {
    format!("second_facteur:{}", compte.id)
}

fn limite() -> Limit {
    Limit::per_minute(SEUIL_ECHECS)
}

async fn limiter(compte: &Compte) -> laravel::Result<()> {
    rate_limit::attempt(&cle_limite(compte), limite()).await??;
    Ok(())
}

async fn refus(registre: &Registre, compte: &Compte, methode: Methode) -> laravel::Result<()> {
    journal_acces::echec(registre, Some(compte), methode).await?;
    signaler_verrou(registre, compte, &cle_limite(compte), limite()).await
}

/// Assertion WebAuthn.
#[laravel::input]
#[validate(anyone)]
pub struct Assertion {
    /// `PublicKeyCredential.toJSON()` sérialisé.
    #[validate(required, max_length(20_000))]
    reponse: String,
}

/// Code de secours.
#[laravel::input]
#[validate(anyone)]
pub struct Secours {
    /// Code `XXXX-XXXX-XXXX`.
    #[validate(required, max_length(40))]
    code: String,
}

/// Étape du second facteur à la connexion.
pub async fn create(session: Session, service: Inject<SecondFacteur>) -> laravel::Result<Response> {
    let Some(compte) = compte_en_attente(&session).await? else {
        return Ok(Redirect::to("/connexion").into_response());
    };
    let cles = sf::cles(&compte).await?;
    let defi = sf::nouveau_defi(&session, "authentification", compte.id)?;
    let identifiants: Vec<Vec<u8>> = cles.iter().map(|c| c.identifiant.clone()).collect();
    let options = webauthn::options_authentification(&service.rp, &defi, &identifiants);
    let identifiant = compte.identifiant;
    Ok(inertia::render("SecondFacteur", props! { options, identifiant }).into_response())
}

/// Vérifie l'assertion et termine la connexion.
pub async fn store(
    auth: Auth<Compte>,
    session: Session,
    service: Inject<SecondFacteur>,
    registre: Inject<Registre>,
    Valid(form): Valid<Assertion>,
) -> laravel::Result<Redirect> {
    let Some(compte) = compte_en_attente(&session).await? else {
        return Ok(Redirect::to("/connexion"));
    };
    limiter(&compte).await?;
    if let Err(e) = sf::verifier_assertion(&service, &session, &compte, &form.reponse).await {
        tracing::info!(erreur = %e, "second facteur refusé");
        refus(&registre, &compte, Methode::Webauthn).await?;
        invalid!(reponse => "Clé de sécurité refusée. Réessayez.");
    }
    terminer(auth, &session, &registre, &compte, Methode::Webauthn).await
}

/// Connexion par code de secours (usage unique).
pub async fn secours(
    auth: Auth<Compte>,
    session: Session,
    registre: Inject<Registre>,
    Valid(form): Valid<Secours>,
) -> laravel::Result<Redirect> {
    let Some(compte) = compte_en_attente(&session).await? else {
        return Ok(Redirect::to("/connexion"));
    };
    limiter(&compte).await?;
    if !sf::utiliser_code(&compte, &form.code).await? {
        refus(&registre, &compte, Methode::CodeSecours).await?;
        invalid!(code => "Code de secours invalide ou déjà utilisé.");
    }
    tracing::warn!(compte = compte.id, "connexion par code de secours");
    terminer(auth, &session, &registre, &compte, Methode::CodeSecours).await
}

async fn terminer(
    auth: Auth<Compte>,
    session: &Session,
    registre: &Registre,
    compte: &Compte,
    methode: Methode,
) -> laravel::Result<Redirect> {
    rate_limit::clear(&cle_limite(compte)).await?;
    // Trace d'abord : pas de session si le JET n'a pas pu l'inscrire.
    journal_acces::connexion(registre, compte, methode).await?;
    session.forget(SESSION_ATTENTE);
    auth.login(compte).await?;
    sf::marquer_verifie(session, compte);
    Ok(Redirect::intended(crate::http::handlers::tableau::show, ()))
}

/// Clé affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueCle {
    /// Clé.
    pub id: u64,
    /// Nom.
    pub nom: String,
    /// Enrôlement.
    pub enrolee: String,
    /// Dernière utilisation.
    pub utilisee: String,
    /// Vérification de l'utilisateur à l'enrôlement.
    pub uv: bool,
    /// Algorithme (`ES384`, `ES256`).
    pub algorithme: String,
    /// Retirée le ; `None` : en service.
    pub retiree: Option<String>,
}

/// Page « Sécurité du compte ».
pub async fn edit(
    session: Session,
    service: Inject<SecondFacteur>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    let toutes = sf::toutes_les_cles(&compte).await?;
    let cles = sf::cles(&compte).await?;
    let verifie = sf::est_verifie(&session, &compte);
    let peut_enroler = cles.is_empty() || verifie;
    let options = if peut_enroler {
        let defi = sf::nouveau_defi(&session, "inscription", compte.id)?;
        let exclues: Vec<Vec<u8>> = toutes.iter().map(|c| c.identifiant.clone()).collect();
        Some(webauthn::options_inscription(
            &service.rp,
            &defi,
            &sf::poignee(&cles)?,
            &compte.identifiant,
            &compte.nom,
            &exclues,
        ))
    } else {
        None
    };
    let vues: Vec<VueCle> = toutes
        .iter()
        .map(|c| VueCle {
            id: c.id,
            nom: c.nom.clone(),
            enrolee: c.created_at.to_string(),
            utilisee: c.updated_at.to_string(),
            uv: c.uv,
            algorithme: webauthn::AlgorithmeCle::depuis_cose(i64::from(c.alg))
                .map_or_else(|| format!("COSE {}", c.alg), |a| a.nom().to_owned()),
            retiree: c.revoquee_le.map(|t| t.to_string()),
        })
        .collect();
    let codes_restants = sf::codes_restants(&compte).await?;
    let codes: Option<Vec<String>> = session.pull(SESSION_CODES);
    let politique = match service.politique {
        sf::Politique::DroitsFiscaux => "DROITS_FISCAUX",
        sf::Politique::Aucun => "AUCUN",
    };
    Ok(inertia::render(
        "Compte/Securite",
        props! { cles => vues, verifie, options, codes_restants, codes, politique },
    ))
}

/// Enrôlement d'une clé.
#[laravel::input]
#[validate(authenticated)]
pub struct Enrolement {
    /// Nom de la clé.
    #[validate(required, max_length(100))]
    nom: String,
    /// `PublicKeyCredential.toJSON()` sérialisé.
    #[validate(required, max_length(20_000))]
    reponse: String,
}

/// Enrôle une clé ES384 ou ES256 (la première avec le seul mot de passe, les suivantes après
/// vérification du second facteur dans la session).
pub async fn enroler(
    session: Session,
    service: Inject<SecondFacteur>,
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<Enrolement>,
) -> laravel::Result<Redirect> {
    let cles = sf::cles(&compte).await?;
    if !cles.is_empty() && !sf::est_verifie(&session, &compte) {
        return Err(sf::requis().into());
    }
    let defi = sf::consommer_defi(&session, "inscription", compte.id)?;
    let reponse: webauthn::ReponseInscription = match serde_json::from_str(&form.reponse) {
        Ok(r) => r,
        Err(_) => invalid!(reponse => "Réponse de la clé illisible."),
    };
    let cle = match webauthn::verifier_inscription(&service.rp, &defi, &reponse) {
        Ok(c) => c,
        Err(e) => invalid!(reponse => format!("Clé refusée : {e}")),
    };
    let connue = CleWebauthn::query()
        .filter(CleWebauthn::identifiant.eq(&cle.identifiant))
        .first()
        .await?;
    if let Some(c) = connue {
        invalid!(reponse => if c.revoquee_le.is_some() {
            "Cette clé a été retirée : elle ne peut plus être enrôlée."
        } else {
            "Cette clé est déjà enrôlée."
        });
    }
    let poignee = sf::poignee(&cles)?;
    journal_acces::secret_modifie(&registre, &compte, "CLE_WEBAUTHN", None).await?;
    create!(CleWebauthn {
        compte_id: compte.id,
        poignee: &poignee,
        identifiant: &cle.identifiant,
        cle_publique: &cle.point,
        alg: i32::try_from(cle.alg.cose()).unwrap_or(-35),
        aaguid: &cle.aaguid.to_vec(),
        nom: form.nom.trim(),
        compteur: i64::from(cle.compteur),
        uv: cle.uv,
    })
    .await?;
    if cle.alg == webauthn::AlgorithmeCle::Es256 {
        // Toléré pour l'ouverture de session seulement (D-REF-06) : tracé, sans valeur probante.
        tracing::info!(
            compte = compte.id,
            "clé WebAuthn ES256 enrôlée (tolérée, D-REF-06)"
        );
    }
    sf::marquer_verifie(&session, &compte);
    if sf::codes_restants(&compte).await? == 0 {
        journal_acces::secret_modifie(&registre, &compte, "CODES_SECOURS", None).await?;
        let codes = sf::regenerer_codes(&compte).await?;
        session.put(SESSION_CODES, codes);
    }
    inertia::flash("succes", "Clé de sécurité enrôlée.")?;
    Ok(Redirect::to("/compte/securite"))
}

/// Retire une clé du compte (perdue ou volée), après vérification du second facteur.
pub async fn retirer(
    session: Session,
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<u64>,
) -> laravel::Result<Redirect> {
    if !sf::est_verifie(&session, &compte) {
        return Err(sf::requis().into());
    }
    if let Err(motif) = sf::revoquer_cle(Some(&registre), &compte, id, None).await? {
        invalid!(cle => motif);
    }
    inertia::flash(
        "succes",
        "Clé retirée : elle n'ouvre plus rien. Si elle a été volée, changez aussi le mot de passe : \
         les sessions ouvertes sont alors fermées.",
    )?;
    Ok(Redirect::to("/compte/securite"))
}

/// Régénère les codes de secours (les anciens deviennent inutilisables).
pub async fn regenerer_codes(
    session: Session,
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Redirect> {
    let cles = sf::cles(&compte).await?;
    if cles.is_empty() {
        inertia::flash("erreur", "Enrôlez d'abord une clé de sécurité.")?;
        return Ok(Redirect::to("/compte/securite"));
    }
    if !sf::est_verifie(&session, &compte) {
        return Err(sf::requis().into());
    }
    journal_acces::secret_modifie(&registre, &compte, "CODES_SECOURS", None).await?;
    let codes = sf::regenerer_codes(&compte).await?;
    session.put(SESSION_CODES, codes);
    inertia::flash(
        "succes",
        "Nouveaux codes de secours générés : notez-les maintenant.",
    )?;
    Ok(Redirect::to("/compte/securite"))
}

/// Vérifie le second facteur dans une session déjà ouverte (avant une écriture fiscale).
pub async fn verifier(
    session: Session,
    service: Inject<SecondFacteur>,
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<Assertion>,
) -> laravel::Result<Redirect> {
    limiter(&compte).await?;
    if let Err(e) = sf::verifier_assertion(&service, &session, &compte, &form.reponse).await {
        tracing::info!(erreur = %e, "second facteur refusé");
        refus(&registre, &compte, Methode::Webauthn).await?;
        invalid!(reponse => "Clé de sécurité refusée. Réessayez.");
    }
    sf::marquer_verifie(&session, &compte);
    inertia::flash("succes", "Second facteur vérifié.")?;
    // La vérification se fait depuis toute page : on y reste, avec sa saisie.
    Ok(Redirect::back())
}

/// Options d'authentification pour une vérification en cours de session (JSON).
pub async fn options_verification(
    session: Session,
    service: Inject<SecondFacteur>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Json<serde_json::Value>> {
    let cles = sf::cles(&compte).await?;
    let defi = sf::nouveau_defi(&session, "authentification", compte.id)?;
    let identifiants: Vec<Vec<u8>> = cles.iter().map(|c| c.identifiant.clone()).collect();
    Ok(Json(webauthn::options_authentification(
        &service.rp,
        &defi,
        &identifiants,
    )))
}
