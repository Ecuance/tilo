//! Exports de contrôle déclenchés depuis le back-office (F-FIS-13, F-SEC-05, TECH-ACCES-01) :
//! écriture, **en lecture seule du registre**, du format d'entrée de `tilo-verify` par
//! `DepotPg::exporter_controle` (toutes les chaînes, **JET compris**, sources, trousseau, jeux de
//! référentiel), dans un répertoire neuf sous `TILO_EXPORTS_REPERTOIRE` (jamais écrasé).
//!
//! Écart provisoire (à arbitrer) : l'enregistrement fiscal `EXPORT` et son miroir JET (INA
//! § 11.3) ne sont pas produits, faute de canon `EXPORT` et d'API d'écriture dans
//! `tilo-fiscal` / `tilo-store-pg` ; l'export est tracé au journal technique (`tracing`) et dans
//! la table `backoffice.exports_controle`, qui ne font pas preuve.

use std::path::{Path, PathBuf};

use laravel::model::create;
use tilo_fiscal::export::chemins;
use tilo_store_pg::DepotPg;
use tilo_store_pg::export::ResumeExportPg;

use crate::config::tilo::TiloConfig;
use crate::models::{Compte, ExportControle};
use crate::services::registre::maintenant;

/// Finalité inscrite pour un export de contrôle.
pub const FINALITE_CONTROLE: &str = "CONTROLE";

/// Fichiers téléchargeables d'un export : (clé d'URL, chemin relatif, nom proposé).
pub const FICHIERS: [(&str, &str, &str); 5] = [
    (
        "enregistrements",
        chemins::ENREGISTREMENTS,
        "enregistrements.jsonl",
    ),
    ("signatures", chemins::SIGNATURES, "signatures.jsonl"),
    ("jeux", chemins::JEUX, "jeux.jsonl"),
    ("sources", chemins::SOURCES, "sources.json"),
    ("trousseau", chemins::TROUSSEAU, "trousseau.json"),
];

/// Service des exports (répertoire racine).
#[derive(Clone, Debug)]
pub struct Exports {
    /// Répertoire racine des exports.
    pub repertoire: PathBuf,
}

impl Exports {
    /// Lit la configuration (`TILO_EXPORTS_REPERTOIRE`).
    #[must_use]
    pub fn depuis_config(config: &TiloConfig) -> Self {
        Exports {
            repertoire: PathBuf::from(&config.exports_repertoire),
        }
    }

    /// Chemin d'un fichier d'un export connu, s'il existe (clé d'URL de [`FICHIERS`]).
    #[must_use]
    pub fn fichier(&self, export: &ExportControle, cle: &str) -> Option<(PathBuf, &'static str)> {
        let (_, relatif, nom) = FICHIERS.iter().find(|(c, _, _)| *c == cle)?;
        // Le nom vient de la table (construit par ce service) : jamais d'entrée de l'URL.
        let chemin = self.repertoire.join(&export.nom).join(relatif);
        chemin.is_file().then_some((chemin, *nom))
    }

    /// Fichiers présents d'un export.
    #[must_use]
    pub fn presents(&self, export: &ExportControle) -> Vec<&'static str> {
        FICHIERS
            .iter()
            .filter(|(_, relatif, _)| self.repertoire.join(&export.nom).join(relatif).is_file())
            .map(|(cle, _, _)| *cle)
            .collect()
    }
}

/// Erreur d'export.
#[derive(Debug, thiserror::Error)]
pub enum ErreurExportBo {
    /// Horloge illisible.
    #[error("horloge : {0}")]
    Horloge(String),
    /// Refus ou erreur du dépôt (fichier existant, disque, chaîne purgée…).
    #[error(transparent)]
    Depot(#[from] tilo_store_pg::ErreurDepot),
}

/// Nom de répertoire d'un export : `export-controle-<AAAAMMJJTHHMMSSmmmZ>-c<compte>` (suffixe
/// `-mcp` quand l'export est demandé par le serveur MCP d'administration).
fn nom_export(compte: &Compte) -> Result<String, ErreurExportBo> {
    let instant = maintenant()
        .map_err(|e| ErreurExportBo::Horloge(e.to_string()))?
        .en_rfc3339();
    let compact: String = instant
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == 'T' || *c == 'Z')
        .collect();
    Ok(format!("export-controle-{compact}-c{}", compte.id))
}

/// Écrit un export de contrôle complet et l'inscrit au journal technique des exports.
pub async fn exporter(
    service: &Exports,
    depot: &DepotPg,
    compte: &Compte,
) -> laravel::Result<Result<ExportControle, String>> {
    exporter_pour(service, depot, compte, &compte.identifiant).await
}

/// Comme [`exporter`], avec le demandeur inscrit au journal des exports (`MCP:<identifiant>`
/// pour le serveur MCP d'administration).
pub async fn exporter_pour(
    service: &Exports,
    depot: &DepotPg,
    compte: &Compte,
    demandeur: &str,
) -> laravel::Result<Result<ExportControle, String>> {
    let mut nom = nom_export(compte).map_err(|e| laravel::Error::new(500, e))?;
    if demandeur != compte.identifiant {
        nom.push_str("-mcp");
    }
    let cible: PathBuf = service.repertoire.join(&nom);
    let resume: ResumeExportPg = match depot.exporter_controle(Path::new(&cible)).await {
        Ok(r) => r,
        Err(e @ tilo_store_pg::ErreurDepot::Export(_)) => return Ok(Err(e.to_string())),
        Err(e) => return Err(laravel::Error::new(500, ErreurExportBo::from(e))),
    };
    let vers_i64 = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let export = create!(ExportControle {
        compte_id: compte.id,
        demandeur,
        nom: &nom,
        finalite: FINALITE_CONTROLE,
        sources: vers_i64(resume.sources),
        enregistrements: vers_i64(resume.enregistrements),
        jeux: vers_i64(resume.jeux),
        cles: vers_i64(resume.cles),
    })
    .await?;
    tracing::info!(
        demandeur = %demandeur,
        nom = %nom,
        enregistrements = resume.enregistrements,
        "export de contrôle écrit (F-FIS-13)"
    );
    Ok(Ok(export))
}
