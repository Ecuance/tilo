//! # tilo-serveur — API de synchronisation (MS § 7.2)
//!
//! - `GET  /sante` : vivacité et accès à la base ;
//! - `GET  /v1/sources/{source_id}/tete` : tête connue du serveur ;
//! - `POST /v1/sources/{source_id}/lots` : ingestion d'un lot (200 accusé, 409 trou, 422 invalide
//!   ou fork en quarantaine, 423 source bloquée, 404 source inconnue).
//!
//! PROVISOIRE (jalon serveur 1) : pas encore de mTLS (MS § 7.1), d'accusé `LOT_INGESTION`
//! contre-signé, ni de JET serveur (`FORK_DETECTE`, blocage de source). Le serveur écoute par
//! défaut sur la boucle locale uniquement.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tilo_api_types::{AccuseDto, LotDto, RefusDto, TeteDto};
use tilo_fiscal::numerotation::SourceId;
use tilo_store_pg::{DepotPg, ResultatLot};

/// Taille maximale d'un lot (MS § 7.2 : 8 Mo, plus la marge du base64 et du JSON).
pub const TAILLE_MAX_CORPS: usize = 12 * 1024 * 1024;

/// Construit le routeur de l'API.
pub fn routeur(depot: Arc<DepotPg>) -> Router {
    Router::new()
        .route("/sante", get(sante))
        .route("/v1/sources/{source_id}/tete", get(tete))
        .route("/v1/sources/{source_id}/lots", post(lots))
        .layer(DefaultBodyLimit::max(TAILLE_MAX_CORPS))
        .with_state(depot)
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

fn erreur_interne(e: &tilo_store_pg::ErreurDepot) -> Response {
    tracing::error!(erreur = %e, "erreur interne");
    refus(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNE",
        "erreur interne du serveur",
    )
}

async fn sante(State(depot): State<Arc<DepotPg>>) -> Response {
    match sqlx_ping(&depot).await {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(e) => erreur_interne(&e),
    }
}

async fn sqlx_ping(depot: &DepotPg) -> Result<(), tilo_store_pg::ErreurDepot> {
    depot.verifier_connexion().await
}

fn source(texte: &str) -> Result<SourceId, Response> {
    SourceId::nouveau(texte).map_err(|e| refus(StatusCode::BAD_REQUEST, "REQUETE", e.to_string()))
}

async fn tete(State(depot): State<Arc<DepotPg>>, Path(source_id): Path<String>) -> Response {
    let source = match source(&source_id) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match depot.tete(&source).await {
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
        Err(e) => erreur_interne(&e),
    }
}

async fn lots(
    State(depot): State<Arc<DepotPg>>,
    Path(source_id): Path<String>,
    corps: Bytes,
) -> Response {
    let source = match source(&source_id) {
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
    match depot.ingerer_lot(&source, &enregistrements, &corps).await {
        Ok(ResultatLot::Accepte {
            de_seq,
            a_seq,
            tete_hash,
            idempotent,
        }) => Json(AccuseDto {
            source_id: source.as_str().to_owned(),
            de_seq,
            a_seq,
            tete_hash: tete_hash.en_hex(),
            idempotent,
        })
        .into_response(),
        Ok(ResultatLot::Trou { attendu }) => (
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
        Ok(ResultatLot::Fork { seq }) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(RefusDto {
                code: "FORK".to_owned(),
                motif: format!("contenu différent pour le seq {seq} déjà accepté : quarantaine"),
                attendu_seq: None,
                seq: Some(seq),
                invariant: Some("INV-INALT-03".to_owned()),
            }),
        )
            .into_response(),
        Ok(ResultatLot::Invalide {
            seq,
            motif,
            invariant,
        }) => (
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
        Ok(ResultatLot::SourceBloquee) => refus(
            StatusCode::LOCKED,
            "SOURCE_BLOQUEE",
            "source bloquée : intervention humaine requise",
        ),
        Ok(ResultatLot::SourceInconnue) => refus(
            StatusCode::NOT_FOUND,
            "SOURCE_INCONNUE",
            "source non enrôlée",
        ),
        Err(e) => erreur_interne(&e),
    }
}
