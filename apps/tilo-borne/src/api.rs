// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! API JSON de la PWA de borne (`/api/*`) et routeur complet (fichiers statiques de la PWA en
//! repli). Chaque appel est authentifié par le **jeton de borne** (`Authorization: Bearer`) :
//! la borne et sa table sont déduites du jeton, jamais d'un paramètre du navigateur.
//!
//! | Route | Rôle |
//! |---|---|
//! | `GET /api/borne` | borne, établissement, table, mentions |
//! | `GET /api/carte` | catégories et articles (prix TTC sur place, `tilo-domain`) |
//! | `POST /api/panier` | panier calculé (affichage) |
//! | `POST /api/commandes` | envoi de la commande : **recalculée** ici, puis conservée (ajout seul) |
//! | `GET /api/commandes` | suivi des commandes de la table (reçue, en préparation, servie…) |
//! | `POST /api/demandes` | appel du serveur ou demande d'addition |
//! | `GET /sante` | vivacité |
//!
//! Aucune réponse n'est mise en cache (`Cache-Control: no-store`) ; les erreurs sont typées
//! (`{code, message}`) sans détail technique.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, middleware};
use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::{
    LigneDemandeeDto, MENTION_NON_JUSTIFICATIF, NatureDemandeTable,
};
use tilo_domain::catalogue::TerritoireTva;
use tilo_store_pg::DepotPg;
use tilo_store_pg::borne::Borne;

use crate::calcul::{ErreurCalcul, InstantBorne, MENTION_ALLERGENES};
use crate::catalogue::{Catalogues, ErreurChargement};
use crate::statique::Statique;

/// Corps maximal d'une requête de la borne (une commande de 60 lignes tient en quelques Ko).
pub const TAILLE_MAX_CORPS: usize = 64 * 1024;

/// Horloge de la borne (injectable pour les tests).
pub trait Horloge: Send + Sync + core::fmt::Debug {
    /// Millisecondes Unix.
    fn ms_unix(&self) -> i64;
}

/// Horloge système (NTP).
#[derive(Debug, Default)]
pub struct HorlogeSysteme;

impl Horloge for HorlogeSysteme {
    fn ms_unix(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0)
    }
}

/// Horloge fixe (tests, démonstrations).
#[derive(Debug)]
pub struct HorlogeFixe(pub std::sync::atomic::AtomicI64);

impl HorlogeFixe {
    /// Horloge arrêtée à `ms`.
    #[must_use]
    pub fn nouvelle(ms: i64) -> Self {
        HorlogeFixe(std::sync::atomic::AtomicI64::new(ms))
    }

    /// Règle l'horloge.
    pub fn regler(&self, ms: i64) {
        self.0.store(ms, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Horloge for HorlogeFixe {
    fn ms_unix(&self) -> i64 {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Configuration de la borne.
#[derive(Clone, Debug)]
pub struct ConfigBorne {
    /// Territoire de TVA des établissements servis.
    pub territoire: TerritoireTva,
    /// Décalage local en minutes (journée commerciale, bascules datées).
    pub tz_min: i16,
}

impl Default for ConfigBorne {
    fn default() -> Self {
        ConfigBorne {
            territoire: TerritoireTva::Metropole,
            tz_min: 60,
        }
    }
}

/// État partagé du backend.
#[derive(Clone)]
pub struct EtatBorne {
    /// Registre du serveur (bornes, commandes, référentiel publié).
    pub depot: Arc<DepotPg>,
    /// Configuration.
    pub config: ConfigBorne,
    /// Horloge.
    pub horloge: Arc<dyn Horloge>,
    /// Catalogues par établissement.
    pub catalogues: Arc<Catalogues>,
}

impl EtatBorne {
    /// État d'un backend.
    #[must_use]
    pub fn nouveau(depot: Arc<DepotPg>, config: ConfigBorne, horloge: Arc<dyn Horloge>) -> Self {
        let catalogues = Arc::new(Catalogues::nouveau(config.territoire));
        EtatBorne {
            depot,
            config,
            horloge,
            catalogues,
        }
    }

    fn instant(&self) -> InstantBorne {
        InstantBorne {
            ms_unix: self.horloge.ms_unix(),
            tz_min: self.config.tz_min,
        }
    }
}

/// Erreur rendue au navigateur.
#[derive(Debug, Serialize)]
pub struct ErreurApi {
    /// Code stable (`JETON`, `SAISIE`, `CATALOGUE`, `INDISPONIBLE`).
    pub code: &'static str,
    /// Message en français.
    pub message: String,
}

pub(crate) fn erreur(
    statut: StatusCode,
    code: &'static str,
    message: impl Into<String>,
) -> Response {
    (
        statut,
        Json(ErreurApi {
            code,
            message: message.into(),
        }),
    )
        .into_response()
}

pub(crate) fn indisponible(e: &dyn core::fmt::Display) -> Response {
    tracing::error!(erreur = %e, "borne : erreur interne");
    erreur(
        StatusCode::SERVICE_UNAVAILABLE,
        "INDISPONIBLE",
        "service momentanément indisponible : appelez le personnel",
    )
}

fn erreur_calcul(e: &ErreurCalcul) -> Response {
    match e {
        ErreurCalcul::Saisie(m) => erreur(StatusCode::UNPROCESSABLE_ENTITY, "SAISIE", m.clone()),
        ErreurCalcul::Catalogue(_) => indisponible(e),
    }
}

fn erreur_chargement(e: &ErreurChargement) -> Response {
    match e {
        ErreurChargement::Absent(_) => erreur(
            StatusCode::SERVICE_UNAVAILABLE,
            "CATALOGUE",
            "carte non publiée : appelez le personnel",
        ),
        autre => indisponible(autre),
    }
}

/// Borne authentifiée par l'en-tête `Authorization: Bearer <jeton>`.
async fn borne(etat: &EtatBorne, entetes: &HeaderMap) -> Result<Borne, Response> {
    let jeton = entetes
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let refus = || {
        erreur(
            StatusCode::UNAUTHORIZED,
            "JETON",
            "borne non reconnue ou révoquée : scannez à nouveau le QR code de la table",
        )
    };
    let Some(jeton) = jeton else {
        return Err(refus());
    };
    match etat.depot.authentifier_borne(jeton).await {
        Ok(Some(b)) => Ok(b),
        Ok(None) => Err(refus()),
        Err(e) => Err(indisponible(&e)),
    }
}

/// Description de la borne.
#[derive(Debug, Serialize)]
pub struct VueBorne {
    /// Identifiant.
    pub borne_id: String,
    /// Établissement.
    pub etablissement: String,
    /// Table.
    pub table: String,
    /// Libellé.
    pub libelle: String,
    /// Mention « NOTE NON VALANT TICKET ».
    pub mention: String,
    /// Mention des allergènes.
    pub mention_allergenes: String,
}

async fn vue_borne(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    match borne(&etat, &entetes).await {
        Ok(b) => Json(VueBorne {
            borne_id: b.borne_id,
            etablissement: b.etablissement,
            table: b.table,
            libelle: b.libelle,
            mention: MENTION_NON_JUSTIFICATIF.to_owned(),
            mention_allergenes: MENTION_ALLERGENES.to_owned(),
        })
        .into_response(),
        Err(r) => r,
    }
}

async fn carte(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let catalogue = match etat.catalogues.courant(&etat.depot, &b.etablissement).await {
        Ok(c) => c,
        Err(e) => return erreur_chargement(&e),
    };
    match catalogue.carte(etat.instant()) {
        Ok(c) => Json(c).into_response(),
        Err(e) => erreur_calcul(&e),
    }
}

/// Panier demandé par la borne.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandePanier {
    /// Lignes (article et quantité).
    pub lignes: Vec<LigneDemandeeDto>,
}

async fn panier(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Json(demande): Json<DemandePanier>,
) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let catalogue = match etat.catalogues.courant(&etat.depot, &b.etablissement).await {
        Ok(c) => c,
        Err(e) => return erreur_chargement(&e),
    };
    match catalogue.calculer(&demande.lignes, etat.instant()) {
        Ok(p) => Json(p).into_response(),
        Err(e) => erreur_calcul(&e),
    }
}

async fn envoyer_commande(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Json(demande): Json<DemandePanier>,
) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let catalogue = match etat.catalogues.courant(&etat.depot, &b.etablissement).await {
        Ok(c) => c,
        Err(e) => return erreur_chargement(&e),
    };
    let instant = etat.instant();
    // Recalcul côté serveur : aucune valeur du navigateur n'est reprise (TECH-RES-03).
    let calcule = match catalogue.calculer(&demande.lignes, instant) {
        Ok(p) => p,
        Err(e) => return erreur_calcul(&e),
    };
    let horodatage = match instant.horodatage() {
        Ok(h) => h,
        Err(e) => return indisponible(&e),
    };
    match etat
        .depot
        .enregistrer_commande_table(
            &b,
            &calcule.lignes,
            calcule.total_ttc,
            &calcule.jeu_hash,
            horodatage,
        )
        .await
    {
        Ok(c) => {
            tracing::info!(etablissement = %b.etablissement, table = %b.table,
                numero = c.numero, "commande à table reçue");
            (StatusCode::CREATED, Json(c)).into_response()
        }
        Err(tilo_store_pg::ErreurDepot::Borne(m)) => {
            erreur(StatusCode::UNPROCESSABLE_ENTITY, "SAISIE", m)
        }
        Err(e) => indisponible(&e),
    }
}

async fn commandes(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let horodatage = match etat.instant().horodatage() {
        Ok(h) => h,
        Err(e) => return indisponible(&e),
    };
    match etat.depot.commandes_de_borne(&b, horodatage).await {
        Ok(c) => Json(c).into_response(),
        Err(e) => indisponible(&e),
    }
}

/// Demande faite depuis la table.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeTable {
    /// `APPEL_SERVEUR` ou `ADDITION`.
    pub nature: NatureDemandeTable,
}

async fn demander(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Json(demande): Json<DemandeTable>,
) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let horodatage = match etat.instant().horodatage() {
        Ok(h) => h,
        Err(e) => return indisponible(&e),
    };
    match etat
        .depot
        .demander_table(&b, demande.nature, horodatage)
        .await
    {
        Ok(d) => (StatusCode::CREATED, Json(d)).into_response(),
        Err(e) => indisponible(&e),
    }
}

async fn sante(State(etat): State<EtatBorne>) -> Response {
    match etat.depot.verifier_connexion().await {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(e) => indisponible(&e),
    }
}

/// En-têtes de sécurité de toutes les réponses ; `no-store` pour l'API.
async fn entetes_securite(requete: axum::extract::Request, suivant: middleware::Next) -> Response {
    let api = requete.uri().path().starts_with("/api/");
    let mut reponse = suivant.run(requete).await;
    let h = reponse.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; \
             connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    );
    if api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    reponse
}

/// Routeur de la borne ; `statique` : répertoire de la PWA construite (`ui/dist`), facultatif.
pub fn routeur(etat: EtatBorne, statique: Option<Statique>) -> Router {
    let r = Router::new()
        .route("/sante", get(sante))
        .route("/api/borne", get(vue_borne))
        .route("/api/carte", get(carte))
        .route("/api/panier", post(panier))
        .route("/api/commandes", get(commandes).post(envoyer_commande))
        .route("/api/demandes", post(demander));
    // Écran de cuisine (F-RES-07) : bons des postes et commandes des bornes.
    let mut r = crate::cuisine::routes(r).with_state(etat);
    if let Some(s) = statique {
        r = r.fallback(move |uri: axum::http::Uri| {
            let s = s.clone();
            async move { s.servir(uri.path()).await }
        });
    }
    r.layer(axum::extract::DefaultBodyLimit::max(TAILLE_MAX_CORPS))
        .layer(middleware::from_fn(entetes_securite))
}
