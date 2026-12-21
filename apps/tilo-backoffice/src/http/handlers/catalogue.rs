// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue maître : articles, séries de prix datées et publication courante, relus et vérifiés
//! par `tilo-store-pg` (empreinte de chaque canon revérifiée). Lecture seule.

use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::modele::Contenu;

use crate::services::format;
use crate::services::registre::Registre;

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
pub async fn index(registre: Inject<Registre>) -> laravel::Result<Page> {
    let versions = registre.depot().versions_catalogue_completes().await?;
    let articles = articles(&versions);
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
    let nb_versions = versions.len();
    let ecriture_possible = registre.serveur().is_ok();
    Ok(inertia::render(
        "Catalogue/Index",
        props! { articles, publication, nb_versions, ecriture_possible },
    ))
}

/// Dernière version de chaque article, avec les périodes de ses séries de prix (partagé avec le
/// serveur MCP d'administration).
#[must_use]
pub fn articles(versions: &[VersionScellee]) -> Vec<VueArticle> {
    let mut derniers: BTreeMap<&str, &VersionScellee> = BTreeMap::new();
    let mut prix: BTreeMap<&str, &VersionScellee> = BTreeMap::new();
    let mut listes: BTreeMap<&str, String> = BTreeMap::new();
    for v in versions {
        let cible = match &v.version.contenu {
            Contenu::Article(_) => &mut derniers,
            Contenu::Prix(_) => &mut prix,
            Contenu::ListePrix(l) => {
                listes.insert(v.version.id.as_str(), l.code.clone());
                continue;
            }
            _ => continue,
        };
        let plus_recente = cible
            .get(v.version.id.as_str())
            .is_none_or(|w| w.version.version < v.version.version);
        if plus_recente {
            cible.insert(v.version.id.as_str(), v);
        }
    }
    derniers
        .values()
        .filter_map(|v| match &v.version.contenu {
            Contenu::Article(a) => Some(VueArticle {
                id: v.version.id.clone(),
                code: a.code.clone(),
                libelle: a.libelle.clone(),
                version: v.version.version,
                effet: v.version.effet.clone(),
                actif: a.actif,
                prix: prix
                    .values()
                    .filter_map(|p| match &p.version.contenu {
                        Contenu::Prix(s) if s.article == v.version.id => Some(s),
                        _ => None,
                    })
                    .flat_map(|s| {
                        let liste = listes
                            .get(s.liste.as_str())
                            .cloned()
                            .unwrap_or_else(|| s.liste.clone());
                        s.periodes.iter().map(move |p| VuePrix {
                            liste: liste.clone(),
                            debut: p.debut.clone(),
                            fin: p.fin.clone(),
                            palier: format::quantite(p.palier_milli),
                            montant: format::montant(p.montant),
                        })
                    })
                    .collect(),
            }),
            _ => None,
        })
        .collect()
}
