// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue maître : articles, séries de prix datées et publication courante, relus et vérifiés
//! par `tilo-store-pg` (empreinte de chaque canon revérifiée). Lecture seule.

use std::collections::{BTreeMap, BTreeSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::modele::{Contenu, Domaine};

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit};
use crate::services::catalogue::periodes_prix;
use crate::services::format;
use crate::services::programmation::en_vigueur;
use crate::services::registre::{Registre, maintenant};
use crate::services::tableau::aujourd_hui;

/// Article (dernière version connue).
#[derive(Clone, Debug, Serialize)]
pub struct VueArticle {
    /// Identifiant.
    pub id: String,
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Version.
    pub version: u32,
    /// Date d'effet.
    pub effet: String,
    /// Actif.
    pub actif: bool,
    /// Prochain changement programmé (`AAAA-MM-JJ`).
    pub change_le: Option<String>,
    /// Prix (séries datées, toutes listes).
    pub prix: Vec<VuePrix>,
}

/// Période d'une série de prix.
#[derive(Clone, Debug, Serialize)]
pub struct VuePrix {
    /// Liste de prix.
    pub liste: String,
    /// Début.
    pub debut: String,
    /// Fin (exclue).
    pub fin: Option<String>,
    /// Palier de quantité.
    pub palier: String,
    /// Prix unitaire formaté.
    pub montant: String,
}

/// Publication courante.
#[derive(Clone, Debug, Serialize)]
pub struct VuePublication {
    /// Racine du jeu (début).
    pub jeu: String,
    /// Position du JET `REFERENTIEL_PUBLIE`.
    pub jet: String,
}

/// Page du catalogue.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::BackofficeAcces)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let articles = articles(&versions, &aujourd_hui(maintenant()?)?.en_texte());
    let publication = match registre.etablissement() {
        Some(etab) => registre
            .depot()
            .publication_courante(&etab, "POSTE")
            .await?
            .map(|(h, enr)| VuePublication {
                jeu: h.en_hex().chars().take(16).collect(),
                jet: format!("{} n° {}", enr.en_tete.source_id, enr.en_tete.seq.get()),
            }),
        None => None,
    };
    // Le bouton ne publie que cet établissement ; les autres se publient par le serveur MCP.
    let etablissement = registre.etablissement();
    let autres_etablissements: Vec<String> = registre
        .etablissements()
        .await?
        .into_iter()
        .filter(|e| Some(e) != etablissement.as_ref())
        .collect();
    let nb_versions = versions.len();
    let ecriture_possible = registre.serveur().is_ok();
    Ok(inertia::render(
        "Catalogue/Index",
        props! {
            articles, publication, nb_versions, ecriture_possible, etablissement,
            autres_etablissements,
        },
    ))
}

/// Articles en vigueur le jour `jour`, avec leurs prix et la date du prochain changement programmé
/// (partagé avec le serveur MCP d'administration).
#[must_use]
pub fn articles(versions: &[VersionScellee], jour: &str) -> Vec<VueArticle> {
    let mut identifiants: BTreeSet<&str> = BTreeSet::new();
    let mut series: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    let mut listes: BTreeMap<&str, &str> = BTreeMap::new();
    for v in versions {
        match &v.version.contenu {
            Contenu::Article(_) => {
                identifiants.insert(&v.version.id);
            }
            Contenu::Prix(p) => {
                series
                    .entry(&p.article)
                    .or_default()
                    .insert(&v.version.id, &p.liste);
            }
            Contenu::ListePrix(l) => {
                listes.insert(&v.version.id, &l.code);
            }
            _ => {}
        }
    }
    identifiants
        .into_iter()
        .filter_map(|id| {
            let (v, futures) = en_vigueur(versions, Domaine::Article, id, jour)?;
            let Contenu::Article(a) = &v.version.contenu else {
                return None;
            };
            let prix = series.get(id).into_iter().flatten();
            Some(VueArticle {
                id: id.to_owned(),
                code: a.code.clone(),
                libelle: a.libelle.clone(),
                version: v.version.version,
                effet: v.version.effet.clone(),
                actif: a.actif,
                change_le: futures.first().map(|f| f.depuis.clone()),
                prix: prix
                    .flat_map(|(serie, liste)| {
                        periodes_prix(versions, serie, jour)
                            .into_iter()
                            .map(|p| VuePrix {
                                liste: listes.get(liste).unwrap_or(liste).to_string(),
                                debut: p.debut,
                                fin: p.fin,
                                palier: format::quantite(p.palier_milli),
                                montant: format::montant(p.montant),
                            })
                    })
                    .collect(),
            })
        })
        .collect()
}
