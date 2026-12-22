// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Écran de cuisine** (KDS, F-RES-07 ; lot M) servi par le backend de la borne : page web
//! simple (`/cuisine`), sans framework, qui affiche les bons de préparation en cours d'un poste de
//! préparation (cuisine, bar) et permet de les marquer « prêt » puis « servi ».
//!
//! Sources affichées :
//! - les **bons des postes** (envoi différentiel, F-RES-02) transmis par `tilo-sync` ;
//! - les **commandes des bornes de table** (ADR 0005) non encore servies, routées par le plan de
//!   salle (catégorie de l'article dans le référentiel publié) : elles partent en cuisine dès
//!   leur réception, sans ressaisie (le poste qui les reprend ne les renvoie pas) ;
//! - les **commandes du site** payées ou à payer au retrait (F-WEB-03), avec leur heure promise,
//!   jusqu'à ce qu'elles soient prêtes.
//!
//! Seuls les bons des postes se marquent ici ; les commandes des bornes se suivent en caisse,
//! celles du site au planning (`/cuisine/planning`).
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
use tilo_fiscal::temps::Horodatage;
use tilo_preparation::travail::Routage;
use tilo_store_pg::planning::CommandeSitePlanning;
use tilo_store_pg::restauration::EcranCuisine;
use tilo_store_pg::vente_en_ligne::EtatCommandeWeb;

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

/// Bon affiché.
#[derive(Debug, Serialize)]
pub struct BonAffiche {
    /// Bon.
    #[serde(flatten)]
    pub bon: BonCuisineDto,
    /// Heure promise au client du site (« 12:15 »).
    pub pour: Option<String>,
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
    /// Bons en cours, par ancienneté ; une commande du site prend rang à son heure promise.
    pub bons: Vec<BonAffiche>,
    /// Routage des commandes des bornes et du site indisponible : elles sont affichées sur tous les écrans.
    pub avertissement: Option<&'static str>,
}

/// Lignes réparties par poste de préparation : (code, libellé, lignes).
fn par_poste<'a>(
    lignes: impl Iterator<Item = &'a LigneBon>,
    plan: Option<&PlanSalle>,
    categories: &BTreeMap<String, String>,
) -> Vec<(String, String, Vec<LigneBon>)> {
    let routage = Routage {
        plan,
        categories: Some(categories),
    };
    let mut postes: BTreeMap<String, Vec<LigneBon>> = BTreeMap::new();
    for l in lignes {
        postes
            .entry(routage.poste(&l.code_article))
            .or_default()
            .push(l.clone());
    }
    postes
        .into_iter()
        .map(|(code, lignes)| {
            let libelle = plan
                .and_then(|p| p.postes_preparation.iter().find(|x| x.code == code))
                .map_or_else(|| "Cuisine".to_owned(), |p| p.libelle.clone());
            (code, libelle, lignes)
        })
        .collect()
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
        let lignes: Vec<LigneBon> = (1..)
            .zip(&c.lignes)
            .map(|(num, l)| LigneBon {
                num,
                code_article: l.code_article.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: l.quantite_milli,
            })
            .collect();
        for (poste, libelle_poste, lignes) in par_poste(lignes.iter(), plan, categories) {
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

/// Bons issus des commandes du site à préparer, avec leur heure promise (ms Unix). `emis_le` est
/// cette heure : c'est elle qui donne le rang à l'écran.
fn bons_du_site(
    commandes: &[CommandeSitePlanning],
    plan: Option<&PlanSalle>,
    categories: &BTreeMap<String, String>,
) -> Result<Vec<(BonCuisineDto, i64)>, tilo_fiscal::temps::ErreurTemps> {
    let mut sortie = Vec::new();
    for c in commandes.iter().filter(|c| {
        matches!(
            c.etat,
            EtatCommandeWeb::Payee
                | EtatCommandeWeb::PayeeARetirer
                | EtatCommandeWeb::EnPreparation
        )
    }) {
        let promise = Horodatage::depuis_ms_unix(c.promise_ms)?.en_rfc3339();
        for (poste, libelle_poste, lignes) in par_poste(c.lignes.iter(), plan, categories) {
            let bon = BonCuisineDto {
                bon_id: format!("WEB:{}:{poste}", c.commande_id),
                origine: "SITE".to_owned(),
                source: crate::planning::origine_site(c.numero),
                table: None,
                couverts: None,
                poste_preparation: poste,
                libelle_poste,
                nature: NatureBon::Envoi,
                rang: 1,
                lignes,
                emis_le: promise.clone(),
                etat: EtatBon::Recu,
            };
            sortie.push((bon, c.promise_ms));
        }
    }
    Ok(sortie)
}

async fn bons(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    let e = match ecran(&etat, &entetes).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let poste = e.poste_preparation.as_deref();
    let maintenant = etat.horloge.ms_unix();
    let instant = match Horodatage::depuis_ms_unix(maintenant) {
        Ok(h) => h,
        Err(x) => return indisponible(&x),
    };
    let bons = match etat.depot.bons_cuisine(&e.etablissement, poste).await {
        Ok(b) => b,
        Err(x) => return indisponible(&x),
    };
    let file = match etat.depot.file_commandes_table(&e.etablissement).await {
        Ok(f) => f,
        Err(x) => return indisponible(&x),
    };
    let sources = match etat.depot.sources_planning(&e.etablissement, instant).await {
        Ok(s) => s,
        Err(x) => return indisponible(&x),
    };
    let connues = categories(&etat, &e.etablissement).await;
    let routage = connues.is_some();
    let categories = connues.unwrap_or_default();
    let plan = file.plan_salle.as_ref().map(|p| &p.plan);
    let site = match bons_du_site(&sources.site, plan, &categories) {
        Ok(b) => b,
        Err(x) => return indisponible(&x),
    };
    let fuseau = etat.config.fuseau;
    let mut bons: Vec<BonAffiche> = bons
        .into_iter()
        .map(|bon| BonAffiche { bon, pour: None })
        .collect();
    bons.extend(
        bons_de_borne(&file.commandes, plan, &categories)
            .into_iter()
            .map(|bon| BonAffiche { bon, pour: None })
            .chain(site.into_iter().map(|(bon, promise)| BonAffiche {
                bon,
                pour: Some(crate::planning::heure(promise, maintenant, fuseau)),
            }))
            .filter(|b| !routage || poste.is_none_or(|p| b.bon.poste_preparation == p)),
    );
    bons.sort_by(|a, b| (&a.bon.emis_le, &a.bon.bon_id).cmp(&(&b.bon.emis_le, &b.bon.bon_id)));
    Json(VueCuisine {
        etablissement: e.etablissement,
        libelle: e.libelle,
        poste_preparation: e.poste_preparation,
        bons,
        avertissement: (!routage).then_some(
            "carte indisponible : les commandes des bornes et du site s'affichent sur tous les écrans",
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
    if bon_id.starts_with("WEB:") {
        return erreur(
            StatusCode::UNPROCESSABLE_ENTITY,
            "SAISIE",
            "commande du site : son état se suit au planning de préparation",
        );
    }
    // Un écran limité à un poste de préparation n'agit que sur les bons qu'il affiche.
    let affiches = match etat
        .depot
        .bons_cuisine(&e.etablissement, e.poste_preparation.as_deref())
        .await
    {
        Ok(b) => b,
        Err(x) => return indisponible(&x),
    };
    let avant = affiches.iter().find(|b| b.bon_id == bon_id).map(|b| b.etat);
    if e.poste_preparation.is_some() && avant.is_none() {
        return erreur(StatusCode::NOT_FOUND, "SAISIE", "bon inconnu de cet écran");
    }
    let instant = match Horodatage::depuis_ms_unix(etat.horloge.ms_unix()) {
        Ok(h) => h,
        Err(x) => return indisponible(&x),
    };
    match etat
        .depot
        .marquer_bon(&e.etablissement, &bon_id, nouvel, &acteur(&e), instant)
        .await
    {
        Ok(true) => {}
        Ok(false) => return erreur(StatusCode::NOT_FOUND, "SAISIE", "bon inconnu"),
        // Bon reçu il y a un instant : un autre écran vient de le marquer « prêt » (planning).
        Err(tilo_store_pg::ErreurDepot::Restauration(_))
            if nouvel == EtatBon::Pret && avant == Some(EtatBon::Recu) =>
        {
            return StatusCode::NO_CONTENT.into_response();
        }
        Err(tilo_store_pg::ErreurDepot::Restauration(m)) => {
            return erreur(StatusCode::CONFLICT, "SAISIE", m);
        }
        Err(x) => return indisponible(&x),
    }
    // Le bon d'abord, ses tâches ensuite (F-RES-07) : un bon refusé laisse ses tâches à faire, et
    // un bon clos retire les siennes de l'écran même si elles n'ont pas pu être terminées.
    if let Err(x) = crate::planning::terminer_bon(&etat, &e, &bon_id).await {
        tracing::warn!(etablissement = %e.etablissement, bon = %bon_id, erreur = %x,
            "bon marqué, tâches non terminées");
    }
    StatusCode::NO_CONTENT.into_response()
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
