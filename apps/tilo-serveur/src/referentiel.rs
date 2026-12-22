// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Synchronisation descendante du référentiel (schema-catalogue-prix § 6.4) : le serveur sert le
//! jeu publié d'un établissement (JET `REFERENTIEL_PUBLIE` scellé, manifeste, canons des
//! versions). Le transport n'a aucune valeur probante : le poste revérifie tout (signatures,
//! racine du jeu, SHA-512 de chaque version) avant usage (LEG-SECU-01, TECH-STO-03).
//!
//! Contrôle d'accès : un poste (`P-<etab>-<poste>` ou sa chaîne formation `F-<etab>-<poste>`,
//! identité mTLS) ne lit que les jeux de son établissement ; les versions demandées doivent être
//! membres du manifeste du jeu.

use std::collections::BTreeSet;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tilo_api_types::EnregistrementDto;
use tilo_api_types::referentiel::{
    CLES_MAX_PAR_DEMANDE, DemandeVersionsDto, ManifesteDto, PublicationDto, VersionDto, VersionsDto,
};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::NatureSource;
use tilo_fiscal::referentiel::decoder_manifeste;

use crate::{
    EtatServeur, IdentiteClient, erreur_interne, erreur_registre, exiger_poste_actif, refus,
};

/// Périmètre servi aux postes (seul périmètre publié au MVP).
const PERIMETRE_DEFAUT: &str = "POSTE";

/// Établissement de l'URL, contrôlé contre l'identité mTLS du poste.
async fn etablissement_autorise(
    etat: &EtatServeur,
    etab: &str,
    identite: Option<&IdentiteClient>,
) -> Result<(), Response> {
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
            let du_poste = matches!(id.nature(), NatureSource::Poste | NatureSource::Formation)
                && id.as_str().split('-').nth(1) == Some(etab);
            if du_poste {
                exiger_poste_actif(etat, identite).await
            } else {
                tracing::warn!(certificat = %id, etablissement = etab,
                    "lecture du référentiel d'un autre établissement refusée");
                Err(refus(
                    StatusCode::FORBIDDEN,
                    "IDENTITE",
                    "le certificat client n'appartient pas à cet établissement",
                ))
            }
        }
        None if etat.exiger_mtls => Err(refus(
            StatusCode::FORBIDDEN,
            "IDENTITE",
            "certificat client exigé",
        )),
        None => Ok(()),
    }
}

fn empreinte(texte: &str) -> Result<Empreinte512, Response> {
    Empreinte512::depuis_hex(texte)
        .map_err(|e| refus(StatusCode::BAD_REQUEST, "REQUETE", e.to_string()))
}

/// `GET /v1/etablissements/{etab}/referentiel/tete?perimetre=POSTE[&connu=<jeu_hash>]`.
pub(crate) async fn tete(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path(etab): Path<String>,
    RawQuery(requete): RawQuery,
) -> Response {
    if let Err(r) = etablissement_autorise(&etat, &etab, identite.as_deref()).await {
        return r;
    }
    let mut perimetre = PERIMETRE_DEFAUT.to_owned();
    let mut connu = None;
    for paire in requete
        .as_deref()
        .unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty())
    {
        match paire.split_once('=') {
            Some(("perimetre", v)) => v.clone_into(&mut perimetre),
            Some(("connu", v)) => match empreinte(v) {
                Ok(h) => connu = Some(h),
                Err(r) => return r,
            },
            _ => {
                return refus(
                    StatusCode::BAD_REQUEST,
                    "REQUETE",
                    format!("paramètre inconnu : {paire}"),
                );
            }
        }
    }
    match etat.depot.publication_courante(&etab, &perimetre).await {
        Ok(Some((hash, _))) if connu.as_ref() == Some(&hash) => {
            StatusCode::NOT_MODIFIED.into_response()
        }
        Ok(Some((hash, publication))) => Json(PublicationDto {
            jeu_hash: hash.en_hex(),
            publication: EnregistrementDto::from(&publication),
        })
        .into_response(),
        Ok(None) => refus(
            StatusCode::NOT_FOUND,
            "REFERENTIEL_ABSENT",
            "aucun jeu publié pour cet établissement",
        ),
        Err(e) => erreur_registre(&e),
    }
}

/// `GET /v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/manifeste`.
pub(crate) async fn manifeste(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path((etab, jeu_hash)): Path<(String, String)>,
) -> Response {
    if let Err(r) = etablissement_autorise(&etat, &etab, identite.as_deref()).await {
        return r;
    }
    let hash = match empreinte(&jeu_hash) {
        Ok(h) => h,
        Err(r) => return r,
    };
    match etat.depot.manifeste_jeu(&etab, &hash).await {
        Ok(Some(octets)) => Json(ManifesteDto::nouveau(hash.en_hex(), &octets)).into_response(),
        Ok(None) => refus(StatusCode::NOT_FOUND, "JEU_INCONNU", "jeu non publié"),
        Err(e) => erreur_registre(&e),
    }
}

/// `POST /v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/versions`.
pub(crate) async fn versions(
    State(etat): State<EtatServeur>,
    identite: Option<Extension<IdentiteClient>>,
    Path((etab, jeu_hash)): Path<(String, String)>,
    Json(demande): Json<DemandeVersionsDto>,
) -> Response {
    if let Err(r) = etablissement_autorise(&etat, &etab, identite.as_deref()).await {
        return r;
    }
    if demande.cles.len() > CLES_MAX_PAR_DEMANDE {
        return refus(
            StatusCode::BAD_REQUEST,
            "REQUETE",
            format!("au plus {CLES_MAX_PAR_DEMANDE} clés par demande"),
        );
    }
    let hash = match empreinte(&jeu_hash) {
        Ok(h) => h,
        Err(r) => return r,
    };
    let manifeste = match etat.depot.manifeste_jeu(&etab, &hash).await {
        Ok(Some(m)) => m,
        Ok(None) => return refus(StatusCode::NOT_FOUND, "JEU_INCONNU", "jeu non publié"),
        Err(e) => return erreur_registre(&e),
    };
    let membres: BTreeSet<(String, String, u32)> = match decoder_manifeste(&manifeste) {
        Ok(m) => m
            .into_iter()
            .map(|m| (m.domaine, m.objet_id, m.version))
            .collect(),
        Err(e) => return erreur_interne(&e),
    };
    let cles: Vec<(String, String, u32)> = demande
        .cles
        .into_iter()
        .map(|c| (c.domaine, c.objet_id, c.version))
        .collect();
    if let Some(c) = cles.iter().find(|c| !membres.contains(*c)) {
        return refus(
            StatusCode::FORBIDDEN,
            "HORS_JEU",
            format!("{} {} v{} n'appartient pas au jeu", c.0, c.1, c.2),
        );
    }
    match etat.depot.versions_catalogue(&cles).await {
        Ok(v) => Json(VersionsDto {
            versions: v
                .iter()
                .map(|(d, i, n, c)| VersionDto::nouveau(d, i, *n, c))
                .collect(),
        })
        .into_response(),
        Err(e) => erreur_registre(&e),
    }
}
