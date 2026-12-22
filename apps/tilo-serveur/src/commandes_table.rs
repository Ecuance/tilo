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
//!   idempotents. La file servie porte aussi le plan de salle courant (F-RES-01) ;
//! - `GET  /v1/etablissements/{etab}/commandes-retrait` : commandes du site à remettre au comptoir
//!   ([`FileRetraitsDto`], F-WEB-03) ;
//! - `POST /v1/etablissements/{etab}/commandes-retrait/{commande_id}/actions` : réservation,
//!   encaissement, remise ([`ActionRetraitDto`]). Un poste n'encaisse une commande qu'après l'avoir
//!   réservée ici : hors ligne, il ne peut pas en encaisser une seconde fois.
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
use tilo_api_types::web::{ActionRetraitDto, CommandeRetraitDto, FileRetraitsDto};
use tilo_fiscal::numerotation::NatureSource;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::retrait_web::{IssueEncaissement, Retrait};
use tilo_store_pg::vente_en_ligne::CommandeWeb;

use crate::web::{creneau_dto, etat_dto, mode_dto};
use crate::{
    EtatServeur, IdentiteClient, erreur_interne, erreur_registre, exiger_poste_actif, maintenant,
    refus,
};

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
        ErreurDepot::Borne(m) | ErreurDepot::Restauration(m) | ErreurDepot::VenteEnLigne(m) => {
            refus(StatusCode::CONFLICT, "REFUS", m.clone())
        }
        autre => erreur_registre(autre),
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

fn retrait_dto(c: CommandeWeb, reservee_par: Option<String>) -> CommandeRetraitDto {
    CommandeRetraitDto {
        etat: etat_dto(c.etat),
        mode: mode_dto(c.mode),
        creneau: creneau_dto(&c.creneau),
        commande_id: c.commande_id,
        numero: c.numero,
        nom: c.client.map(|k| k.nom),
        lignes: c.lignes,
        total_ttc: c.total_ttc,
        reservee_par,
    }
}

/// `GET /v1/etablissements/{etab}/commandes-retrait`.
pub(crate) async fn file_retraits(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(etab): Path<String>,
) -> Response {
    if let Err(r) = poste_autorise(&etat, &etab, identite.as_deref()).await {
        return r;
    }
    let instant = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    // Le poste n'a qu'une liste : celles du jour, puis les anciennes jamais remises.
    let lire = async || {
        let jour = etat.depot.file_retraits(&etab, instant).await?;
        let anciennes = etat.depot.retraits_anciens(&etab, instant).await?;
        if jour.tronquee || anciennes.tronquee {
            tracing::warn!(etablissement = %etab, "file des retraits tronquée");
        }
        Ok::<_, tilo_store_pg::ErreurDepot>(jour.commandes.into_iter().chain(anciennes.commandes))
    };
    match lire().await {
        Ok(f) => Json(FileRetraitsDto {
            commandes: f.map(|r| retrait_dto(r.commande, r.reservee_par)).collect(),
        })
        .into_response(),
        Err(e) => erreur_depot(&e),
    }
}

/// `POST /v1/etablissements/{etab}/commandes-retrait/{commande_id}/actions`.
pub(crate) async fn agir_sur_retrait(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path((etab, id)): Path<(String, String)>,
    Json(action): Json<ActionRetraitDto>,
) -> Response {
    let poste = match poste_autorise(&etat, &etab, identite.as_deref()).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let instant = match maintenant() {
        Ok(h) => h,
        Err(e) => return erreur_interne(&e),
    };
    let depot = &etat.depot;
    let issue = match action {
        ActionRetraitDto::Reserver => depot
            .reserver_retrait(&etab, &id, &poste, instant)
            .await
            .map(|r| {
                r.map(
                    |Retrait {
                         commande,
                         reservee_par,
                     }| retrait_dto(commande, reservee_par),
                )
            }),
        ActionRetraitDto::Liberer => {
            return match depot
                .liberer_retrait(&etab, &id, &poste, &poste, instant)
                .await
            {
                // Rien à libérer : déjà fait, ou réservée par un autre poste.
                Ok(_) => StatusCode::NO_CONTENT.into_response(),
                Err(e) => erreur_depot(&e),
            };
        }
        ActionRetraitDto::Encaisser { ticket } => {
            if ticket.source_id != poste {
                return refus(
                    StatusCode::FORBIDDEN,
                    "IDENTITE",
                    "le ticket cité n'appartient pas à la chaîne de ce poste",
                );
            }
            match depot.encaisser_retrait(&etab, &id, &ticket, instant).await {
                Ok(Some(IssueEncaissement::DejaEncaissee(t))) => {
                    return refus(
                        StatusCode::CONFLICT,
                        "DOUBLE_ENCAISSEMENT",
                        format!(
                            "commande déjà encaissée par le ticket {} : un des deux est à annuler",
                            t.numero
                        ),
                    );
                }
                Ok(Some(IssueEncaissement::Encaissee(c))) => Ok(Some(retrait_dto(*c, None))),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            }
        }
        ActionRetraitDto::Remettre => depot
            .remettre_retrait(&etab, &id, &poste, instant)
            .await
            .map(|c| c.map(|c| retrait_dto(c, None))),
    };
    match issue {
        Ok(Some(c)) => Json(c).into_response(),
        Ok(None) => refus(
            StatusCode::NOT_FOUND,
            "COMMANDE_INCONNUE",
            "commande inconnue dans cet établissement",
        ),
        Err(e) => erreur_depot(&e),
    }
}
