// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-serveur — API de synchronisation (MS § 7.2)
//!
//! - `GET  /sante` : vivacité et accès à la base ;
//! - `GET  /v1/sources/{source_id}/tete` : tête connue du serveur ;
//! - référentiel (catalogue) servi aux postes de l'établissement : voir
//!   [`tilo_api_types::referentiel`] ;
//! - commandes à table (borne de table, F-RES-12) consultées et alimentées par les postes de
//!   l'établissement : voir [`commandes_table`] ;
//! - vente en ligne (F-WEB-01 à F-WEB-04), réservée aux certificats `WEB-<site>` : voir [`web`] ;
//! - `POST /v1/sources/{source_id}/lots` : ingestion d'un lot (200 accusé signé, 409 trou, 422
//!   invalide ou fork en quarantaine, 423 source bloquée, 404 source inconnue, 403 identité TLS
//!   différente de la source).
//!
//! Transport ([`tls`]) : TLS 1.3 avec authentification mutuelle, échange de clés ML-KEM-1024
//! (ADR 0001) ; le poste est identifié par son certificat client (CN = `source_id`), qui doit
//! correspondre à la source de l'URL (MS § 7.2 étape 1).
//!
//! À l'acceptation d'un lot, le serveur renvoie l'accusé `ACCUSE_RECEPTION` de sa chaîne
//! (`SRV-<etab>`), doublement signé ; refus, trous, forks et blocages sont inscrits à son JET
//! (`tilo-store-pg`).

pub mod commandes_table;
pub mod demarrage;
mod referentiel;
pub mod tls;
pub mod web;

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use tilo_api_types::{
    AccuseDto, CODE_LECTURE_SEULE, CODE_OCCUPE, EnregistrementDto, LotDto, RefusDto, TeteDto,
};
use tilo_fiscal::numerotation::{NatureSource, SourceId};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg, ErreurDepot, IssueLot, ResultatLot};

/// Taille maximale d'un lot (MS § 7.2 : 8 Mo, plus la marge du base64 et du JSON).
pub const TAILLE_MAX_CORPS: usize = 12 * 1024 * 1024;

/// Durée maximale de réception du corps d'une requête (un lot de 12 Mo à 1 Mbit/s).
const DELAI_CORPS: Duration = Duration::from_secs(120);

/// Identité du client établie par mTLS (CN du certificat client vérifié), insérée dans chaque
/// requête de la connexion par [`tls::servir`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentiteClient(pub SourceId);

/// État partagé du serveur.
#[derive(Clone)]
pub struct EtatServeur {
    /// Registre fiscal.
    pub depot: Arc<DepotPg>,
    /// Chaîne du serveur (accusés, JET serveur).
    pub serveur: Arc<ChaineServeur>,
    /// Exige l'identité mTLS (production). `false` seulement pour les tests sans TLS.
    pub exiger_mtls: bool,
}

/// Construit le routeur de l'API.
pub fn routeur(etat: EtatServeur) -> Router {
    Router::new()
        .route("/sante", get(sante))
        .route("/v1/sources/{source_id}/tete", get(tete))
        .route("/v1/sources/{source_id}/lots", post(lots))
        .route(
            "/v1/etablissements/{etab}/referentiel/tete",
            get(referentiel::tete),
        )
        .route(
            "/v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/manifeste",
            get(referentiel::manifeste),
        )
        .route(
            "/v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/versions",
            post(referentiel::versions),
        )
        .route(
            "/v1/etablissements/{etab}/commandes-table",
            get(commandes_table::file),
        )
        .route(
            "/v1/etablissements/{etab}/commandes-table/{commande_id}/etats",
            post(commandes_table::changer_etat),
        )
        .route(
            "/v1/etablissements/{etab}/commandes-retrait",
            get(commandes_table::file_retraits),
        )
        .route(
            "/v1/etablissements/{etab}/commandes-retrait/{commande_id}/actions",
            post(commandes_table::agir_sur_retrait),
        )
        .route(
            "/v1/etablissements/{etab}/demandes-table/{demande_id}/traitee",
            post(commandes_table::traiter_demande),
        )
        .route(
            "/v1/etablissements/{etab}/bons-preparation",
            post(commandes_table::bons_preparation),
        )
        .layer(middleware::from_fn(|r, suite| {
            borner_lecture_du_corps(r, suite, TAILLE_MAX_CORPS)
        }))
        .layer(DefaultBodyLimit::max(TAILLE_MAX_CORPS))
        .with_state(etat)
}

/// Serveur en **lecture seule**, après une anomalie d'intégrité relevée au démarrage (INA § 3.2
/// règle 3) : consultations et référentiel restent servis, toute écriture et la vente en ligne sont
/// refusées en 503. Les postes continuent d'encaisser hors ligne et renverront leurs lots.
pub fn lecture_seule(app: Router) -> Router {
    app.layer(middleware::from_fn(
        async |requete: Request, suite: Next| -> Response {
            let chemin = requete.uri().path();
            // Lecture malgré sa méthode : la liste des versions demandées est dans le corps.
            let versions = chemin.contains("/referentiel/jeux/") && chemin.ends_with("/versions");
            let consultation =
                (requete.method().is_safe() || versions) && !chemin.starts_with("/v1/web/");
            if consultation {
                return suite.run(requete).await;
            }
            refus(
                StatusCode::SERVICE_UNAVAILABLE,
                CODE_LECTURE_SEULE,
                "serveur en lecture seule : anomalie d'intégrité à traiter par l'exploitant",
            )
        },
    ))
}

/// Reçoit le corps en entier, dans une taille et un délai bornés, avant tout traitement.
async fn borner_lecture_du_corps(requete: Request, suite: Next, taille_max: usize) -> Response {
    let (tete, corps) = requete.into_parts();
    match tokio::time::timeout(DELAI_CORPS, to_bytes(corps, taille_max)).await {
        Ok(Ok(octets)) => {
            suite
                .run(Request::from_parts(tete, Body::from(octets)))
                .await
        }
        Ok(Err(_)) => refus(
            StatusCode::PAYLOAD_TOO_LARGE,
            "REQUETE",
            "corps interrompu ou trop volumineux",
        ),
        Err(_) => refus(
            StatusCode::REQUEST_TIMEOUT,
            "REQUETE",
            "corps reçu trop lentement",
        ),
    }
}

/// Poste enrôlé et non bloqué : exigé par toutes les routes d'établissement (MS § 7.2 étape 1).
/// Une chaîne de formation (`F-`) suit le poste réel dont elle dépend. Une source bloquée garde
/// `GET /v1/sources/{source_id}/tete`, nécessaire à son diagnostic.
async fn exiger_poste_actif(
    etat: &EtatServeur,
    identite: Option<&IdentiteClient>,
) -> Result<(), Response> {
    let Some(IdentiteClient(id)) = identite else {
        return Ok(()); // Sans mTLS (développement) : aucune identité à contrôler.
    };
    if !matches!(id.nature(), NatureSource::Poste | NatureSource::Formation) {
        return Err(refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "route réservée aux postes",
        ));
    }
    let poste = match id.as_str().strip_prefix("F-") {
        Some(reste) => SourceId::nouveau(&format!("P-{reste}"))
            .map_err(|e| refus(StatusCode::FORBIDDEN, "IDENTITE", e.to_string()))?,
        None => id.clone(),
    };
    match etat.depot.tete(&poste).await {
        Ok(Some(t)) if t.bloquee => {
            tracing::warn!(source = %poste, "requête d'une source bloquée refusée");
            Err(refus(
                StatusCode::LOCKED,
                "SOURCE_BLOQUEE",
                "source bloquée : intervention humaine requise",
            ))
        }
        Ok(Some(_)) => Ok(()),
        Ok(None) => {
            tracing::warn!(source = %poste, "requête d'une source non enrôlée refusée");
            Err(refus(
                StatusCode::FORBIDDEN,
                "SOURCE_INCONNUE",
                "source non enrôlée",
            ))
        }
        Err(e) => Err(erreur_registre(&e)),
    }
}

fn refus(statut: StatusCode, code: &str, motif: impl Into<String>) -> Response {
    (
        statut,
        Json(RefusDto {
            code: code.to_owned(),
            motif: motif.into(),
            attendu_seq: None,
            seq: None,
            invariant: None,
        }),
    )
        .into_response()
}

fn erreur_interne(e: &dyn core::fmt::Display) -> Response {
    tracing::error!(erreur = %e, "erreur interne");
    refus(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNE",
        "erreur interne du serveur",
    )
}

/// Erreur du registre : 503 à réessayer si une autre écriture tient la chaîne, sinon 500.
fn erreur_registre(e: &ErreurDepot) -> Response {
    if matches!(e, ErreurDepot::VerrouOccupe) {
        tracing::warn!("registre occupé : requête à réessayer");
        return refus(
            StatusCode::SERVICE_UNAVAILABLE,
            CODE_OCCUPE,
            "registre occupé : réessayer dans quelques secondes",
        );
    }
    erreur_interne(e)
}

/// Heure serveur (NTP) : la seule horloge du protocole côté serveur (MS § 7.4).
pub fn maintenant() -> Result<Horodatage, String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis();
    let ms = i64::try_from(ms).map_err(|e| e.to_string())?;
    Horodatage::depuis_ms_unix(ms).map_err(|e| e.to_string())
}

async fn sante(State(etat): State<EtatServeur>) -> Response {
    match etat.depot.verifier_connexion().await {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(e) => erreur_registre(&e),
    }
}

/// Source de l'URL, contrôlée contre l'identité mTLS : un poste ne lit et n'alimente que sa
/// propre chaîne (MS § 7.2 étape 1). Une source `WEB-*` est écrite par le serveur lui-même : elle
/// n'est ni lue ni alimentée ici, même avec son certificat ([`web`]).
fn source_autorisee(
    etat: &EtatServeur,
    texte: &str,
    identite: Option<&IdentiteClient>,
) -> Result<SourceId, Response> {
    let source = SourceId::nouveau(texte)
        .map_err(|e| refus(StatusCode::BAD_REQUEST, "REQUETE", e.to_string()))?;
    if !matches!(source.nature(), NatureSource::Poste) {
        return Err(refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "seules les sources de poste se synchronisent",
        ));
    }
    match identite {
        Some(IdentiteClient(id)) if *id == source => Ok(source),
        Some(IdentiteClient(id)) => {
            tracing::warn!(certificat = %id, url = %source, "identité TLS différente de la source");
            Err(refus(
                StatusCode::FORBIDDEN,
                "IDENTITE",
                "le certificat client ne correspond pas à la source",
            ))
        }
        None if etat.exiger_mtls => Err(refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "certificat client exigé",
        )),
        None => Ok(source),
    }
}

async fn tete(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(source_id): Path<String>,
) -> Response {
    let source = match source_autorisee(&etat, &source_id, identite.as_deref()) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match etat.depot.tete(&source).await {
        Ok(Some(t)) => Json(TeteDto {
            source_id: t.source_id.as_str().to_owned(),
            dernier_seq: t.dernier_seq,
            dernier_hash: t.dernier_hash.en_hex(),
            bloquee: t.bloquee,
        })
        .into_response(),
        Ok(None) => refus(
            StatusCode::NOT_FOUND,
            "SOURCE_INCONNUE",
            "source non enrôlée",
        ),
        Err(e) => erreur_registre(&e),
    }
}

async fn lots(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(source_id): Path<String>,
    corps: Bytes,
) -> Response {
    let source = match source_autorisee(&etat, &source_id, identite.as_deref()) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let lot: LotDto = match serde_json::from_slice(&corps) {
        Ok(l) => l,
        Err(e) => return refus(StatusCode::BAD_REQUEST, "REQUETE", e.to_string()),
    };
    let enregistrements = match lot.decoder(source.as_str()) {
        Ok(e) => e,
        Err(e) => return refus(StatusCode::UNPROCESSABLE_ENTITY, "INVALIDE", e.to_string()),
    };
    let recu_le = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    let issue = etat
        .depot
        .ingerer_lot_contresigne(&source, &enregistrements, &corps, &etat.serveur, recu_le)
        .await;
    match issue {
        Ok(issue) => reponse_lot(&source, issue),
        Err(e) => erreur_registre(&e),
    }
}

fn reponse_lot(source: &SourceId, issue: IssueLot) -> Response {
    match issue.resultat {
        ResultatLot::Accepte {
            de_seq,
            a_seq,
            tete_hash,
            idempotent,
        } => match issue.accuse {
            Some(accuse) => Json(AccuseDto {
                accuse: EnregistrementDto::from(&accuse),
                source_id: source.as_str().to_owned(),
                de_seq,
                a_seq,
                tete_hash: tete_hash.en_hex(),
                idempotent,
            })
            .into_response(),
            None => erreur_interne(&"lot accepté sans accusé"),
        },
        ResultatLot::Trou { attendu } => (
            StatusCode::CONFLICT,
            Json(RefusDto {
                code: "TROU".to_owned(),
                motif: format!("trou de séquence : renvoyer à partir de {attendu}"),
                attendu_seq: Some(attendu),
                seq: None,
                invariant: Some("INV-INALT-02".to_owned()),
            }),
        )
            .into_response(),
        ResultatLot::Fork { seq } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(RefusDto {
                code: "FORK".to_owned(),
                motif: format!(
                    "contenu différent pour le seq {seq} déjà accepté : quarantaine, source bloquée"
                ),
                attendu_seq: None,
                seq: Some(seq),
                invariant: Some("INV-INALT-03".to_owned()),
            }),
        )
            .into_response(),
        ResultatLot::Invalide {
            seq,
            motif,
            invariant,
        } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(RefusDto {
                code: "INVALIDE".to_owned(),
                motif,
                attendu_seq: None,
                seq,
                invariant: Some(invariant.to_owned()),
            }),
        )
            .into_response(),
        ResultatLot::NonPrisEnCharge { seq, motif } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(RefusDto {
                code: "NON_PRIS_EN_CHARGE".to_owned(),
                motif: format!("{motif} : mettre à jour le serveur"),
                attendu_seq: None,
                seq,
                invariant: None,
            }),
        )
            .into_response(),
        ResultatLot::SourceBloquee => refus(
            StatusCode::LOCKED,
            "SOURCE_BLOQUEE",
            "source bloquée : intervention humaine requise",
        ),
        ResultatLot::SourceInconnue => refus(
            StatusCode::NOT_FOUND,
            "SOURCE_INCONNUE",
            "source non enrôlée",
        ),
    }
}
