// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Écran de cuisine** (KDS, F-RES-07 ; lot M) servi par le backend de la borne : page web
//! simple (`/cuisine`), sans framework, qui affiche les bons de préparation en cours d'un poste de
//! préparation (cuisine, bar) et permet de les marquer « prêt » puis « servi ».
//!
//! Sources affichées :
//! - les **bons des postes** (envoi différentiel, F-RES-02) transmis par `tilo-sync` ;
//! - les **commandes des bornes de table** (ADR 0005) non encore servies, routées par le plan de
//!   salle (catégorie de l'article dans le référentiel publié) : elles partent en cuisine dès
//!   leur réception, sans ressaisie (le poste qui les reprend ne les renvoie pas).
//!
//! Authentification : jeton d'écran `tilo_kds_…` (outil MCP `ecran_cuisine_enregistrer`, empreinte
//! SHA-512 en base, révocable), remis dans le fragment d'URL (`/cuisine#jeton=…`, jamais envoyé
//! au serveur web) puis en `Authorization: Bearer`. Rien n'est fiscal ici (aucun prix affiché).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::EtatCommandeTable;
use tilo_api_types::restauration::{BonCuisineDto, EtatBon, LigneBon, NatureBon, PlanSalle};
use tilo_store_pg::restauration::EcranCuisine;

use crate::api::{EtatBorne, erreur, indisponible};

/// Page de l'écran de cuisine.
const PAGE: &str = include_str!("cuisine.html");
/// Script de l'écran de cuisine (servi à part : CSP `script-src 'self'`).
const SCRIPT: &str = include_str!("cuisine.js");

/// Écran authentifié par l'en-tête `Authorization: Bearer <jeton>`.
pub(crate) async fn ecran(etat: &EtatBorne, entetes: &HeaderMap) -> Result<EcranCuisine, Response> {
    let jeton = entetes
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let refus = || {
        erreur(
            StatusCode::UNAUTHORIZED,
            "JETON",
            "écran de cuisine non reconnu ou révoqué",
        )
    };
    let Some(jeton) = jeton else {
        return Err(refus());
    };
    match etat.depot.authentifier_ecran_cuisine(jeton).await {
        Ok(Some(e)) => Ok(e),
        Ok(None) => Err(refus()),
        Err(e) => Err(indisponible(&e)),
    }
}

/// Acteur inscrit dans les états : l'écran, jamais une personne.
pub(crate) fn acteur(e: &EcranCuisine) -> String {
    format!("KDS:{}", e.jeton_prefixe)
}

/// Catégories des articles du référentiel publié (routage des commandes des bornes et du site) ;
/// `None` : carte indisponible.
pub(crate) async fn categories(
    etat: &EtatBorne,
    etablissement: &str,
) -> Option<BTreeMap<String, String>> {
    let carte = match etat.catalogues.courant(&etat.depot, etablissement).await {
        Ok(c) => c.carte(etat.instant()).map_err(|x| x.to_string()),
        Err(x) => Err(x.to_string()),
    };
    match carte {
        Ok(carte) => Some(
            carte
                .articles
                .into_iter()
                .map(|a| (a.code, a.categorie))
                .collect(),
        ),
        Err(x) => {
            tracing::error!(etablissement, erreur = %x,
                "écran de cuisine : carte indisponible, commandes non routées");
            None
        }
    }
}

/// Vue de l'écran de cuisine.
#[derive(Debug, Serialize)]
pub struct VueCuisine {
    /// Établissement.
    pub etablissement: String,
    /// Libellé de l'écran.
    pub libelle: String,
    /// Poste de préparation affiché (`None` : tous).
    pub poste_preparation: Option<String>,
    /// Bons en cours, par ancienneté.
    pub bons: Vec<BonCuisineDto>,
    /// Routage des commandes de borne indisponible : elles sont affichées sur tous les écrans.
    pub avertissement: Option<&'static str>,
}

/// Bons issus des commandes de borne non servies, routés par le plan de salle.
pub fn bons_de_borne(
    commandes: &[tilo_api_types::commandes_table::CommandeTableDto],
    plan: Option<&PlanSalle>,
    categories: &BTreeMap<String, String>,
) -> Vec<BonCuisineDto> {
    let mut sortie = Vec::new();
    for c in commandes
        .iter()
        .filter(|c| c.etat < EtatCommandeTable::Servie)
    {
        let mut par_poste: BTreeMap<String, (String, Vec<LigneBon>)> = BTreeMap::new();
        for (i, l) in c.lignes.iter().enumerate() {
            let categorie = categories.get(&l.code_article).map_or("", String::as_str);
            let (code, libelle) = plan
                .and_then(|p| p.poste_pour(categorie, &l.code_article))
                .map_or_else(
                    || {
                        (
                            tilo_api_types::restauration::POSTE_PAR_DEFAUT.to_owned(),
                            "Cuisine".to_owned(),
                        )
                    },
                    |p| (p.code.clone(), p.libelle.clone()),
                );
            par_poste
                .entry(code)
                .or_insert_with(|| (libelle, Vec::new()))
                .1
                .push(LigneBon {
                    num: u32::try_from(i).unwrap_or(u32::MAX).saturating_add(1),
                    code_article: l.code_article.clone(),
                    libelle: l.libelle.clone(),
                    quantite_milli: l.quantite_milli,
                });
        }
        for (poste, (libelle_poste, lignes)) in par_poste {
            sortie.push(BonCuisineDto {
                bon_id: format!("BORNE:{}:{poste}", c.commande_id),
                origine: "BORNE".to_owned(),
                source: format!("borne n° {}", c.numero),
                table: Some(c.table.clone()),
                couverts: None,
                poste_preparation: poste,
                libelle_poste,
                nature: NatureBon::Envoi,
                rang: 1,
                lignes,
                emis_le: c.recue_le.clone(),
                etat: EtatBon::Recu,
            });
        }
    }
    sortie
}

async fn bons(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    let e = match ecran(&etat, &entetes).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let poste = e.poste_preparation.as_deref();
    let mut bons = match etat.depot.bons_cuisine(&e.etablissement, poste).await {
        Ok(b) => b,
        Err(x) => return indisponible(&x),
    };
    let file = match etat.depot.file_commandes_table(&e.etablissement).await {
        Ok(f) => f,
        Err(x) => return indisponible(&x),
    };
    let connues = categories(&etat, &e.etablissement).await;
    let routage = connues.is_some();
    let categories = connues.unwrap_or_default();
    let plan = file.plan_salle.as_ref().map(|p| &p.plan);
    bons.extend(
        bons_de_borne(&file.commandes, plan, &categories)
            .into_iter()
            .filter(|b| !routage || poste.is_none_or(|p| b.poste_preparation == p)),
    );
    bons.sort_by(|a, b| (&a.emis_le, &a.bon_id).cmp(&(&b.emis_le, &b.bon_id)));
    Json(VueCuisine {
        etablissement: e.etablissement,
        libelle: e.libelle,
        poste_preparation: e.poste_preparation,
        bons,
        avertissement: (!routage).then_some(
            "carte indisponible : les commandes des bornes s'affichent sur tous les écrans",
        ),
    })
    .into_response()
}

/// Changement d'état demandé par l'écran.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeEtat {
    /// `PRET` ou `SERVI`.
    pub etat: String,
}

async fn marquer(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Path(bon_id): Path<String>,
    Json(demande): Json<DemandeEtat>,
) -> Response {
    let e = match ecran(&etat, &entetes).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let Some(nouvel) = EtatBon::depuis_code(&demande.etat).filter(|x| *x != EtatBon::Recu) else {
        return erreur(
            StatusCode::UNPROCESSABLE_ENTITY,
            "SAISIE",
            "état PRET ou SERVI attendu",
        );
    };
    if bon_id.starts_with("BORNE:") {
        return erreur(
            StatusCode::UNPROCESSABLE_ENTITY,
            "SAISIE",
            "commande de borne : son état est suivi par la caisse",
        );
    }
    // Un écran limité à un poste de préparation n'agit que sur les bons qu'il affiche.
    if let Some(poste) = e.poste_preparation.as_deref() {
        match etat.depot.bons_cuisine(&e.etablissement, Some(poste)).await {
            Ok(b) if b.iter().any(|x| x.bon_id == bon_id) => {}
            Ok(_) => return erreur(StatusCode::NOT_FOUND, "SAISIE", "bon inconnu de cet écran"),
            Err(x) => return indisponible(&x),
        }
    }
    let instant = match tilo_fiscal::temps::Horodatage::depuis_ms_unix(etat.horloge.ms_unix()) {
        Ok(h) => h,
        Err(x) => return indisponible(&x),
    };
    // Planning (F-RES-07) : les tâches restantes du bon sont terminées d'abord.
    let avant = match crate::planning::terminer_bon(&etat, &e, &bon_id).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    match etat
        .depot
        .marquer_bon(&e.etablissement, &bon_id, nouvel, &acteur(&e), instant)
        .await
    {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => erreur(StatusCode::NOT_FOUND, "SAISIE", "bon inconnu"),
        // Bon reçu il y a un instant : un autre écran vient de le marquer « prêt » (planning).
        Err(tilo_store_pg::ErreurDepot::Restauration(_))
            if nouvel == EtatBon::Pret && avant == Some(EtatBon::Recu) =>
        {
            StatusCode::NO_CONTENT.into_response()
        }
        Err(tilo_store_pg::ErreurDepot::Restauration(m)) => {
            erreur(StatusCode::CONFLICT, "SAISIE", m)
        }
        Err(x) => indisponible(&x),
    }
}

fn texte(contenu: &'static str, mime: &'static str) -> Response {
    let mut r = contenu.into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    r
}

async fn page() -> Response {
    texte(PAGE, "text/html; charset=utf-8")
}

async fn script() -> Response {
    texte(SCRIPT, "text/javascript; charset=utf-8")
}

/// Routes de l'écran de cuisine.
pub fn routes(r: axum::Router<EtatBorne>) -> axum::Router<EtatBorne> {
    use axum::routing::{get, post};
    r.route("/cuisine", get(page))
        .route("/cuisine.js", get(script))
        .route("/api/cuisine/bons", get(bons))
        .route("/api/cuisine/bons/{bon_id}/etat", post(marquer))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use tilo_api_types::commandes_table::{CommandeTableDto, LigneCommandeTableDto};
    use tilo_api_types::restauration::{PostePreparation, SortiePreparation};

    fn ligne(code: &str) -> LigneCommandeTableDto {
        LigneCommandeTableDto {
            code_article: code.into(),
            libelle: code.into(),
            quantite_milli: 1000,
            pu_ttc: 100,
            total_ttc: 100,
            taux_bp: Some(1000),
        }
    }

    #[test]
    fn commande_de_borne_routee_par_le_plan() {
        let plan = PlanSalle {
            postes_preparation: vec![PostePreparation {
                code: "BAR".into(),
                libelle: "Bar".into(),
                categories: vec!["BOISSONS".into()],
                articles: vec![],
                sortie: SortiePreparation::Ecran,
                defaut: false,
            }],
            ..PlanSalle::default()
        };
        let c = CommandeTableDto {
            commande_id: "c1".into(),
            numero: 7,
            etablissement: "E01".into(),
            table: "T4".into(),
            borne_id: "b".into(),
            lignes: vec![ligne("COCA"), ligne("PIZZA")],
            total_ttc: 200,
            jeu_hash: "h".into(),
            recue_le: "2027-01-04T12:00:00.000Z".into(),
            etat: EtatCommandeTable::Recue,
            ticket: None,
            prise_par: None,
        };
        let categories = BTreeMap::from([("COCA".to_owned(), "BOISSONS".to_owned())]);
        let bons = bons_de_borne(std::slice::from_ref(&c), Some(&plan), &categories);
        assert_eq!(bons.len(), 2);
        assert_eq!(bons[0].poste_preparation, "BAR");
        assert_eq!(bons[1].poste_preparation, "CUISINE");
        let mut servie = c;
        servie.etat = EtatCommandeTable::Servie;
        assert!(bons_de_borne(&[servie], Some(&plan), &categories).is_empty());
    }
}
