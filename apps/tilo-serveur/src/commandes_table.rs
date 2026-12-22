// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! File des **commandes à table** servie aux postes de l'établissement (F-RES-12, ADR 0005).
//!
//! - `GET  /v1/etablissements/{etab}/commandes-table` : commandes non closes et demandes non
//!   traitées ([`FileCommandesTableDto`]) ;
//! - `POST /v1/etablissements/{etab}/commandes-table/{commande_id}/etats` : nouvel état
//!   ([`ChangementEtatDto`]) ; `ENCAISSEE` cite le ticket scellé du poste (TECH-RES-02) ;
//! - `POST /v1/etablissements/{etab}/demandes-table/{demande_id}/traitee` : demande traitée ;
//! - `POST /v1/etablissements/{etab}/bons-preparation` : bons de préparation émis par le poste
//!   (cuisine, bar ; F-RES-02), affichés par l'écran de cuisine (F-RES-07) ; non fiscaux,
//!   idempotents. La file servie porte aussi le plan de salle courant (F-RES-01).
//!
//! Contrôle d'accès : seul un **poste réel** de l'établissement (`P-<etab>-<poste>`, identité
//! mTLS) consulte et alimente la file ; une chaîne de formation n'y a pas accès (CLAUDE.md
//! règle 4 : aucune commande réelle ne s'encaisse en formation). L'acteur inscrit est la source
//! du poste. Ces données ne sont pas fiscales (TECH-RES-01) : elles sont tenues en ajout seul.

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tilo_api_types::commandes_table::ChangementEtatDto;
use tilo_fiscal::numerotation::NatureSource;
use tilo_store_pg::ErreurDepot;

use crate::{EtatServeur, IdentiteClient, erreur_interne, exiger_poste_actif, maintenant, refus};

/// Établissement de l'URL contrôlé contre l'identité mTLS ; rend l'acteur (source du poste).
async fn poste_autorise(
    etat: &EtatServeur,
    etab: &str,
    identite: Option<&IdentiteClient>,
) -> Result<String, Response> {
    let valide = (1..=16).contains(&etab.len())
        && etab
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !valide {
        return Err(refus(
            StatusCode::BAD_REQUEST,
            "REQUETE",
            "établissement invalide",
        ));
    }
    match identite {
        Some(IdentiteClient(id)) => {
            let du_poste = matches!(id.nature(), NatureSource::Poste)
                && id.as_str().split('-').nth(1) == Some(etab);
            if du_poste {
                exiger_poste_actif(etat, identite).await?;
                Ok(id.as_str().to_owned())
            } else {
                tracing::warn!(certificat = %id, etablissement = etab,
                    "file des commandes à table d'un autre établissement refusée");
                Err(refus(
                    StatusCode::FORBIDDEN,
                    "IDENTITE",
                    "seul un poste réel de cet établissement accède aux commandes à table",
                ))
            }
        }
        None if etat.exiger_mtls => Err(refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "certificat client exigé",
        )),
        None => Ok(format!("P-{etab}-TEST")),
    }
}

fn erreur_depot(e: &ErreurDepot) -> Response {
    match e {
        ErreurDepot::Borne(m) | ErreurDepot::Restauration(m) => {
            refus(StatusCode::CONFLICT, "REFUS", m.clone())
        }
        autre => erreur_interne(autre),
    }
}

/// `GET /v1/etablissements/{etab}/commandes-table`.
pub(crate) async fn file(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(etab): Path<String>,
) -> Response {
    if let Err(r) = poste_autorise(&etat, &etab, identite.as_deref()).await {
        return r;
    }
    match etat.depot.file_commandes_table(&etab).await {
        Ok(f) => Json(f).into_response(),
        Err(e) => erreur_depot(&e),
    }
}

/// `POST /v1/etablissements/{etab}/commandes-table/{commande_id}/etats`.
pub(crate) async fn changer_etat(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path((etab, commande_id)): Path<(String, String)>,
    Json(changement): Json<ChangementEtatDto>,
) -> Response {
    let acteur = match poste_autorise(&etat, &etab, identite.as_deref()).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    // Le ticket cité doit appartenir à la chaîne du poste qui encaisse.
    if let Some(t) = &changement.ticket
        && t.source_id != acteur
    {
        return refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "le ticket cité n'appartient pas à la chaîne de ce poste",
        );
    }
    let instant = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    match etat
        .depot
        .changer_etat_commande_table(&etab, &commande_id, &changement, &acteur, instant)
        .await
    {
        Ok(Some(c)) => Json(c).into_response(),
        Ok(None) => refus(
            StatusCode::NOT_FOUND,
            "COMMANDE_INCONNUE",
            "commande inconnue dans cet établissement",
        ),
        Err(e) => erreur_depot(&e),
    }
}

/// `POST /v1/etablissements/{etab}/demandes-table/{demande_id}/traitee`.
pub(crate) async fn traiter_demande(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path((etab, demande_id)): Path<(String, i64)>,
) -> Response {
    let acteur = match poste_autorise(&etat, &etab, identite.as_deref()).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let instant = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    match etat
        .depot
        .traiter_demande_table(&etab, demande_id, &acteur, instant)
        .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => refus(
            StatusCode::NOT_FOUND,
            "DEMANDE_INCONNUE",
            "demande inconnue dans cet établissement",
        ),
        Err(e) => erreur_depot(&e),
    }
}

/// `POST /v1/etablissements/{etab}/bons-preparation` : bons de préparation du poste (F-RES-02,
/// F-RES-07). Rend le nombre de bons nouveaux (un renvoi est idempotent).
pub(crate) async fn bons_preparation(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(etab): Path<String>,
    Json(bons): Json<Vec<tilo_api_types::restauration::BonPreparationDto>>,
) -> Response {
    let acteur = match poste_autorise(&etat, &etab, identite.as_deref()).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let instant = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    match etat
        .depot
        .enregistrer_bons_preparation(&etab, &acteur, &bons, instant)
        .await
    {
        Ok(n) => Json(serde_json::json!({ "nouveaux": n })).into_response(),
        Err(e) => erreur_depot(&e),
    }
}
