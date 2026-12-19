//! Écriture et vues du catalogue partagées par le back-office web et le serveur MCP
//! d'administration (`tilo-mcp`) : une seule implémentation de l'écriture par le service commun
//! `DepotPg::importer_catalogue` (ajout seul, JET `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE`,
//! LEG-INALT-01, TECH-JET-01), des propositions de paramètres fiscaux (double validation,
//! REF § 1.5) et de la publication (`REFERENTIEL_PUBLIE` doublement signé). Les montants sont
//! formatés en Rust.

use laravel::model::create;
use serde::Serialize;
use tilo_fiscal::auteur::AuteurAction;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::edition::derniere_version;
use tilo_referentiel::modele::{Contenu, Domaine, ValeurPromotion};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::catalogue::{ApercuCatalogue, BilanImport, PublicationCatalogue};

use crate::models::{DecisionProposition, Proposition};
use crate::services::edition::{self, References};
use crate::services::format;
use crate::services::registre::{Registre, maintenant};

/// Écrit des versions par le service commun ; `Err(motif)` pour un refus du référentiel.
/// `auteur` (compte, rôle, origine `BACKOFFICE` ou `MCP:<compte>`, second facteur) est inscrit
/// au JET (LEG-INALT-02).
pub async fn ecrire(
    registre: &Registre,
    versions: &[VersionScellee],
    auteur: &AuteurAction,
    validateurs: &[String],
) -> laravel::Result<Result<BilanImport, String>> {
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    match registre
        .depot()
        .importer_catalogue(serveur, versions, auteur, validateurs, maintenant()?)
        .await
    {
        Ok(b) => Ok(Ok(b)),
        Err(ErreurDepot::Referentiel(motif)) => Ok(Err(motif)),
        Err(e) => Err(e.into()),
    }
}

/// Publie le jeu courant (périmètre `POSTE`) ; `Err(motif)` pour un refus (jeu incohérent).
/// `auteur` est inscrit dans le JET `REFERENTIEL_PUBLIE` (LEG-INALT-02).
pub async fn publier(
    registre: &Registre,
    auteur: &AuteurAction,
) -> laravel::Result<Result<PublicationCatalogue, String>> {
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    match registre
        .depot()
        .publier_catalogue(serveur, "POSTE", maintenant()?, None, auteur)
        .await
    {
        Ok(p) => Ok(Ok(p)),
        Err(ErreurDepot::Referentiel(motif)) => Ok(Err(motif)),
        Err(e) => Err(e.into()),
    }
}

/// Enregistre une proposition de paramètre fiscal (versions figées, empreinte SHA-512) ; rien
/// n'est écrit au registre fiscal avant la validation par un autre compte (REF § 1.5).
pub async fn proposer(
    compte_id: u64,
    auteur: &str,
    nature: &str,
    versions: &[VersionScellee],
    tout: &[VersionScellee],
) -> laravel::Result<Result<u64, String>> {
    let (json, empreinte) = match edition::figer(versions) {
        Ok(f) => f,
        Err(e) => return Ok(Err(e.0)),
    };
    let resume = versions
        .iter()
        .map(|v| {
            format!(
                "{} (v{}, effet {})",
                edition::libelle(tout, &v.version),
                v.version.version,
                v.version.effet
            )
        })
        .collect::<Vec<_>>()
        .join(" ; ");
    let p = create!(Proposition {
        compte_id,
        auteur,
        nature,
        resume: &resume,
        versions: &json,
        empreinte: &empreinte,
    })
    .await?;
    Ok(Ok(p.id))
}

/// Période de prix affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VuePeriode {
    /// Liste.
    pub liste: String,
    /// Palier.
    pub palier: String,
    /// Début.
    pub debut: String,
    /// Fin exclue.
    pub fin: Option<String>,
    /// Montant formaté.
    pub montant: String,
}

/// Version historique.
#[derive(Clone, Debug, Serialize)]
pub struct VueVersion {
    /// Numéro.
    pub version: u32,
    /// Valide depuis.
    pub valide_depuis: String,
    /// Effet.
    pub effet: String,
    /// Empreinte (début).
    pub empreinte: String,
}

/// Fiche d'un article : dernière version, périodes de prix, historique des versions.
#[derive(Clone, Debug, Serialize)]
pub struct FicheArticle {
    /// Contenu de la dernière version (avec `id`, `version`, `effet`).
    pub article: serde_json::Value,
    /// Périodes de prix de chaque série (dernière version de la série).
    pub prix: Vec<VuePeriode>,
    /// Versions, de la plus récente à la plus ancienne.
    pub historique: Vec<VueVersion>,
}

/// Construit la fiche d'un article (`None` : article inconnu).
#[must_use]
pub fn fiche_article(
    versions: &[VersionScellee],
    references: &References,
    id: &str,
) -> Option<FicheArticle> {
    let derniere = derniere_version(versions, Domaine::Article, id)?;
    let mut article = serde_json::to_value(&derniere.version.contenu)
        .ok()?
        .get("article")
        .cloned()
        .unwrap_or_default();
    if let Some(objet) = article.as_object_mut() {
        objet.insert("id".to_owned(), serde_json::json!(id));
        objet.insert(
            "version".to_owned(),
            serde_json::json!(derniere.version.version),
        );
        objet.insert(
            "effet".to_owned(),
            serde_json::json!(derniere.version.effet),
        );
    }
    let nom_liste = |l: &str| {
        references
            .listes
            .iter()
            .find(|c| c.valeur == l)
            .map_or_else(|| l.to_owned(), |c| c.libelle.clone())
    };
    let mut prix = Vec::new();
    let mut series: Vec<&VersionScellee> = versions
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == id))
        .collect();
    series.sort_by_key(|v| (v.version.id.clone(), core::cmp::Reverse(v.version.version)));
    series.dedup_by(|a, b| a.version.id == b.version.id);
    for s in series {
        if let Contenu::Prix(p) = &s.version.contenu {
            for periode in &p.periodes {
                prix.push(VuePeriode {
                    liste: nom_liste(&p.liste),
                    palier: format::quantite(periode.palier_milli),
                    debut: periode.debut.clone(),
                    fin: periode.fin.clone(),
                    montant: format::montant(periode.montant),
                });
            }
        }
    }
    let mut historique: Vec<VueVersion> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::Article && v.version.id == id)
        .map(|v| VueVersion {
            version: v.version.version,
            valide_depuis: v.version.valide_depuis.clone(),
            effet: v.version.effet.clone(),
            empreinte: v.hash.en_hex().chars().take(16).collect(),
        })
        .collect();
    historique.sort_by_key(|v| core::cmp::Reverse(v.version));
    Some(FicheArticle {
        article,
        prix,
        historique,
    })
}

/// Promotion affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VuePromotion {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Valeur lisible.
    pub valeur: String,
    /// Début.
    pub debut: String,
    /// Fin.
    pub fin: Option<String>,
    /// Établissements.
    pub etablissements: Vec<String>,
    /// Annonce de réduction.
    pub annonce_reduction: bool,
    /// Prix de référence (article, montant formaté).
    pub prix_reference: Vec<(String, String)>,
}

/// Promotions du catalogue.
#[must_use]
pub fn promotions(versions: &[VersionScellee], references: &References) -> Vec<VuePromotion> {
    let nom_article = |a: &str| {
        references
            .articles
            .iter()
            .find(|c| c.valeur == a)
            .map_or_else(|| a.to_owned(), |c| c.libelle.clone())
    };
    versions
        .iter()
        .filter_map(|v| match &v.version.contenu {
            Contenu::ReglePrix(r) => Some(VuePromotion {
                code: r.code.clone(),
                libelle: r.libelle.clone(),
                valeur: match &r.valeur {
                    ValeurPromotion::PrixFixe(m) => format!("prix fixe {}", format::montant(*m)),
                    ValeurPromotion::RemisePourcent(bp) => {
                        format!("remise {} %", format::taux(u32::from(*bp)))
                    }
                    ValeurPromotion::RemiseMontant(m) => {
                        format!("remise {}", format::montant(*m))
                    }
                },
                debut: r.debut.clone(),
                fin: r.fin.clone(),
                etablissements: r.etablissements.clone(),
                annonce_reduction: r.annonce_reduction,
                prix_reference: r
                    .prix_reference
                    .iter()
                    .map(|p| (nom_article(&p.article), format::montant(p.montant)))
                    .collect(),
            }),
            _ => None,
        })
        .collect()
}

/// Bascule affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueBascule {
    /// Objet.
    pub objet: String,
    /// Version.
    pub version: u32,
    /// Effet.
    pub effet: String,
}

/// Vue de l'aperçu du jeu que publierait la publication (lecture seule).
#[must_use]
pub fn apercu(versions: &[VersionScellee], a: &ApercuCatalogue, etab: &str) -> serde_json::Value {
    let nommer = |domaine: &str, id: &str, numero: u32| {
        versions
            .iter()
            .find(|v| {
                v.version.domaine().code() == domaine
                    && v.version.id == id
                    && v.version.version == numero
            })
            .map_or_else(
                || format!("{domaine} {id}"),
                |v| edition::libelle(versions, &v.version),
            )
    };
    let nouvelles: Vec<VueBascule> = a
        .nouvelles
        .iter()
        .map(|(d, id, n)| {
            let effet = versions
                .iter()
                .find(|v| v.version.id == *id && v.version.version == *n)
                .map(|v| v.version.effet.clone())
                .unwrap_or_default();
            VueBascule {
                objet: nommer(d, id, *n),
                version: *n,
                effet,
            }
        })
        .collect();
    let bascules: Vec<VueBascule> = a
        .bascules
        .iter()
        .map(|b| VueBascule {
            objet: nommer(&b.domaine, &b.objet_id, b.version),
            version: b.version,
            effet: b.effet.clone(),
        })
        .collect();
    serde_json::json!({
        "jeu": a.jeu_hash.en_hex().chars().take(16).collect::<String>(),
        "identique": a.identique,
        "nb_versions": a.nb_versions,
        "nouvelles": nouvelles,
        "bascules": bascules,
        "nb_bascules": a.nb_bascules,
        "erreur": a.coherence.clone().err(),
        "etablissement": etab,
    })
}

/// Proposition affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueProposition {
    /// Clé.
    pub id: u64,
    /// Auteur.
    pub auteur: String,
    /// Nature.
    pub nature: String,
    /// Résumé.
    pub resume: String,
    /// Empreinte (début).
    pub empreinte: String,
    /// Date.
    pub creee: String,
    /// Décision (`VALIDEE`, `REFUSEE`) ou `None` (en attente).
    pub decision: Option<String>,
    /// Validateur.
    pub validateur: Option<String>,
    /// Motif ou bilan.
    pub motif: Option<String>,
    /// Le compte `compte_id` peut décider (autre compte, proposition en attente).
    pub peut_decider: bool,
}

/// Cent dernières propositions, vues par le compte `compte_id`.
pub async fn propositions(compte_id: u64) -> laravel::Result<Vec<VueProposition>> {
    let liste = Proposition::query()
        .order_by(Proposition::id.desc())
        .limit(100)
        .get()
        .await?;
    let decisions = DecisionProposition::query().get().await?;
    Ok(liste
        .into_iter()
        .map(|p| {
            let d = decisions.iter().find(|d| d.proposition_id == p.id);
            VueProposition {
                id: p.id,
                peut_decider: d.is_none() && p.compte_id != compte_id,
                auteur: p.auteur,
                nature: p.nature,
                resume: p.resume,
                empreinte: p.empreinte.chars().take(16).collect(),
                creee: p.created_at.to_string(),
                decision: d.map(|d| d.decision.clone()),
                validateur: d.map(|d| d.validateur.clone()),
                motif: d.and_then(|d| d.motif.clone()),
            }
        })
        .collect())
}
