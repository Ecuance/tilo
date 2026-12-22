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
//! | `POST /api/commandes` | envoi de la commande : **recalculée** ici, puis conservée (ajout seul) ; `cle` facultative : renvoi sans doublon ; `total_affiche` : refus si le total a changé |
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
use tilo_store_pg::borne::{Borne, CleCommande, ReceptionCommande};
use tilo_store_pg::{DepotPg, ErreurDepot};

use crate::calcul::{ErreurCalcul, InstantBorne, MENTION_ALLERGENES};
use crate::catalogue::{Catalogues, ErreurChargement};
use crate::fuseau::Fuseau;
use crate::statique::Statique;

/// Corps maximal d'une requête de la borne (une commande de 60 lignes tient en quelques Ko).
pub const TAILLE_MAX_CORPS: usize = 64 * 1024;

/// Durée maximale d'une requête, lecture du corps comprise.
pub const DELAI_REQUETE: std::time::Duration = std::time::Duration::from_secs(20);

/// Chemin de l'écran du planning de préparation.
const PLANNING: &str = "/cuisine/planning";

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
    /// Heure locale (journée commerciale, bascules datées, D-BOR-05).
    pub fuseau: Fuseau,
}

impl Default for ConfigBorne {
    fn default() -> Self {
        ConfigBorne {
            territoire: TerritoireTva::Metropole,
            fuseau: Fuseau::Paris,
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

    pub(crate) fn instant(&self) -> InstantBorne {
        let ms_unix = self.horloge.ms_unix();
        InstantBorne {
            ms_unix,
            tz_min: self.config.fuseau.decalage_min(ms_unix),
        }
    }
}

/// Erreur rendue au navigateur.
#[derive(Debug, Serialize)]
pub struct ErreurApi {
    /// Code stable (`JETON`, `SAISIE`, `CATALOGUE`, `CARTE_CHANGEE`, `CLE_REUTILISEE`,
    /// `LIMITE`, `INDISPONIBLE`).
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

/// Commande envoyée par la borne.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeCommande {
    /// Lignes (article et quantité).
    pub lignes: Vec<LigneDemandeeDto>,
    /// UUID tiré pour ce panier et conservé jusqu'à la réponse (renvoi sans doublon).
    #[serde(default)]
    pub cle: Option<String>,
    /// Total TTC montré au client (centimes) : comparé au total recalculé, jamais facturé
    /// (TECH-RES-03). S'il diffère, la commande est refusée (`CARTE_CHANGEE`).
    #[serde(default)]
    pub total_affiche: Option<i64>,
}

impl DemandeCommande {
    fn cle_commande(&self) -> Result<Option<CleCommande>, ErreurDepot> {
        let Some(cle) = &self.cle else {
            return Ok(None);
        };
        let contenu = serde_json::to_vec(&self.lignes)
            .map_err(|e| ErreurDepot::Borne(format!("lignes illisibles : {e}")))?;
        CleCommande::nouvelle(cle, &contenu).map(Some)
    }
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
    Json(demande): Json<DemandeCommande>,
) -> Response {
    let b = match borne(&etat, &entetes).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let cle = match demande.cle_commande() {
        Ok(c) => c,
        Err(e) => return erreur_commande(&e),
    };
    // Renvoi après une réponse perdue : la commande déjà reçue est rendue telle quelle.
    if let Some(c) = &cle {
        match etat.depot.commande_deja_recue(&b, c).await {
            Ok(Some(r)) => return reception(&b, r),
            Ok(None) => {}
            Err(e) => return erreur_commande(&e),
        }
    }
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
    // Prix programmé ou plage horaire passée depuis l'affichage : le client confirme d'abord.
    if demande
        .total_affiche
        .is_some_and(|t| t != calcule.total_ttc)
    {
        return erreur(
            StatusCode::CONFLICT,
            tilo_api_types::web::codes::CARTE_CHANGEE,
            "un prix a changé : vérifiez le nouveau total avant d'envoyer",
        );
    }
    let horodatage = match instant.horodatage() {
        Ok(h) => h,
        Err(e) => return indisponible(&e),
    };
    match etat
        .depot
        .recevoir_commande_table(
            &b,
            cle.as_ref(),
            &calcule.lignes,
            calcule.total_ttc,
            &calcule.jeu_hash,
            horodatage,
        )
        .await
    {
        Ok(r) => reception(&b, r),
        Err(e) => erreur_commande(&e),
    }
}

fn erreur_commande(e: &ErreurDepot) -> Response {
    match e {
        ErreurDepot::Borne(m) => erreur(StatusCode::UNPROCESSABLE_ENTITY, "SAISIE", m.clone()),
        autre => indisponible(autre),
    }
}

/// 201 : commande enregistrée ; 200 : renvoi d'une commande déjà reçue ; 409 : clé réemployée
/// pour un autre panier ; 429 : limite de la table.
fn reception(b: &Borne, r: ReceptionCommande) -> Response {
    match r {
        ReceptionCommande::Nouvelle(c) => {
            tracing::info!(etablissement = %b.etablissement, table = %b.table,
                numero = c.numero, "commande à table reçue");
            (StatusCode::CREATED, Json(c)).into_response()
        }
        ReceptionCommande::DejaRecue(c) => {
            tracing::info!(etablissement = %b.etablissement, table = %b.table,
                numero = c.numero, "commande à table déjà reçue : renvoi reconnu");
            (StatusCode::OK, Json(c)).into_response()
        }
        ReceptionCommande::CleReutilisee => erreur(
            StatusCode::CONFLICT,
            "CLE_REUTILISEE",
            "une commande différente a déjà été envoyée : vérifiez vos commandes puis recommencez",
        ),
        ReceptionCommande::Limite => erreur(
            StatusCode::TOO_MANY_REQUESTS,
            "LIMITE",
            "trop de commandes envoyées depuis cette table : appelez le personnel",
        ),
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

/// Abandonne une requête trop longue (corps envoyé au compte-gouttes, base bloquée).
async fn delai(requete: axum::extract::Request, suivant: middleware::Next) -> Response {
    match tokio::time::timeout(DELAI_REQUETE, suivant.run(requete)).await {
        Ok(r) => r,
        Err(_) => erreur(
            StatusCode::REQUEST_TIMEOUT,
            "INDISPONIBLE",
            "délai dépassé : réessayez dans un instant",
        ),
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
    routeur_avec_planning(etat, statique, None)
}

/// Routeur de la borne avec l'écran du planning de préparation (`planning` : `ui-cuisine/dist`)
/// servi sous `/cuisine/planning`.
pub fn routeur_avec_planning(
    etat: EtatBorne,
    statique: Option<Statique>,
    planning: Option<Statique>,
) -> Router {
    let r = Router::new()
        .route("/sante", get(sante))
        .route("/api/borne", get(vue_borne))
        .route("/api/carte", get(carte))
        .route("/api/panier", post(panier))
        .route("/api/commandes", get(commandes).post(envoyer_commande))
        .route("/api/demandes", post(demander));
    // Écran de cuisine (F-RES-07) : bons des postes et commandes des bornes.
    let r = crate::planning::routes(crate::cuisine::routes(r)).with_state(etat);
    // Sans front construit, un 404 clair plutôt que la PWA de commande du repli.
    let ecran_planning = move |uri: axum::http::Uri| {
        let planning = planning.clone();
        async move {
            match planning {
                Some(s) => s.servir(uri.path().trim_start_matches(PLANNING)).await,
                None => (StatusCode::NOT_FOUND, "écran du planning non installé").into_response(),
            }
        }
    };
    let mut r = r
        .route(PLANNING, get(ecran_planning.clone()))
        .route("/cuisine/planning/{*fichier}", get(ecran_planning.clone()))
        .route("/cuisine/planning/", get(ecran_planning));
    if let Some(s) = statique {
        r = r.fallback(move |uri: axum::http::Uri| {
            let s = s.clone();
            async move { s.servir(uri.path()).await }
        });
    }
    r.layer(axum::extract::DefaultBodyLimit::max(TAILLE_MAX_CORPS))
        .layer(middleware::from_fn(delai))
        .layer(middleware::from_fn(entetes_securite))
}
