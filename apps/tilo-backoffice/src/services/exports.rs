// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Exports de contrôle déclenchés depuis le back-office et le serveur MCP (F-FIS-13, F-SEC-05,
//! TECH-ACCES-01) : écriture, depuis un instantané du registre, du format d'entrée de
//! `tilo-verify` (toutes les chaînes, **JET compris**, sources, trousseau, jeux de référentiel,
//! manifeste SHA-512) dans un répertoire neuf sous `TILO_EXPORTS_REPERTOIRE` (jamais écrasé),
//! puis **attestation** par `DepotPg::exporter_et_attester` : enregistrement fiscal `EXPORT`
//! chaîné et doublement signé dans la chaîne serveur, avec son miroir JET `EXPORT`, dans la même
//! transaction (INA § 6.4.11, ADR 0002) ; il porte le périmètre, le format, le SHA-512 du
//! manifeste, l'auteur (compte, rôle, origine `BACKOFFICE` ou `MCP:<compte>`, second facteur) et
//! la version logicielle. Sans attestation, l'export est supprimé (TECH-JET-02).
//!
//! L'enregistrement `EXPORT` est inscrit après l'instantané : il figure dans les exports suivants
//! et dans l'archive, pas dans l'export qu'il atteste. La table `backoffice.exports_controle` n'est
//! qu'un index d'affichage (référence de l'enregistrement `EXPORT`) : elle ne fait pas preuve.

use std::path::{Path, PathBuf};

use laravel::model::create;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::export::chemins;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::export::{DemandeExport, ExportAtteste};

use crate::config::tilo::TiloConfig;
use crate::models::{Compte, ExportControle};
use crate::services::registre::{Registre, maintenant};

/// Finalité inscrite pour un export de contrôle.
pub const FINALITE_CONTROLE: &str = "CONTROLE";

/// Fichiers téléchargeables d'un export : (clé d'URL, chemin relatif, nom proposé).
pub const FICHIERS: [(&str, &str, &str); 6] = [
    (
        "enregistrements",
        chemins::ENREGISTREMENTS,
        "enregistrements.jsonl",
    ),
    ("signatures", chemins::SIGNATURES, "signatures.jsonl"),
    ("jeux", chemins::JEUX, "jeux.jsonl"),
    ("sources", chemins::SOURCES, "sources.json"),
    ("trousseau", chemins::TROUSSEAU, "trousseau.json"),
    ("manifeste", chemins::MANIFESTE, "manifeste.json"),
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
    /// Refus ou erreur du dépôt (fichier existant, disque, chaîne purgée, attestation…).
    #[error(transparent)]
    Depot(#[from] ErreurDepot),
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

/// Écrit et atteste un export de contrôle demandé au back-office par `compte` ;
/// `second_facteur` : vérifié dans la session.
pub async fn exporter(
    service: &Exports,
    registre: &Registre,
    compte: &Compte,
    second_facteur: bool,
) -> laravel::Result<Result<ExportControle, String>> {
    let auteur = crate::services::auteur::auteur(compte, second_facteur)?;
    exporter_pour(service, registre, compte, &auteur).await
}

/// Comme [`exporter`], pour un auteur donné (origine `MCP:<compte>` pour le serveur MCP
/// d'administration) : export écrit, enregistrement `EXPORT` et miroir JET inscrits, puis index
/// `backoffice.exports_controle`.
pub async fn exporter_pour(
    service: &Exports,
    registre: &Registre,
    compte: &Compte,
    auteur: &AuteurAction,
) -> laravel::Result<Result<ExportControle, String>> {
    let mut nom = nom_export(compte).map_err(|e| laravel::Error::new(500, e))?;
    if matches!(auteur.origine, OrigineAction::Mcp(_)) {
        nom.push_str("-mcp");
    }
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    let cible: PathBuf = service.repertoire.join(&nom);
    let demande = DemandeExport {
        nom: nom.clone(),
        finalite: FINALITE_CONTROLE.to_owned(),
        auteur: auteur.clone(),
    };
    let horloge = || maintenant().map_err(|e| e.to_string());
    let atteste: ExportAtteste = match registre
        .depot()
        .exporter_et_attester(serveur, Path::new(&cible), &demande, horloge)
        .await
    {
        Ok(a) => a,
        Err(e @ ErreurDepot::Export(_)) => return Ok(Err(e.to_string())),
        Err(e) => return Err(laravel::Error::new(500, ErreurExportBo::from(e))),
    };
    let resume = &atteste.resume;
    let vers_i64 = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let seq = i64::try_from(atteste.enregistrement.en_tete.seq.get()).unwrap_or(i64::MAX);
    let export = create!(ExportControle {
        compte_id: compte.id,
        demandeur: &auteur.libelle(),
        nom: &nom,
        finalite: FINALITE_CONTROLE,
        sources: vers_i64(resume.sources),
        enregistrements: vers_i64(resume.enregistrements),
        jeux: vers_i64(resume.jeux),
        cles: vers_i64(resume.cles),
        export_source: Some(atteste.enregistrement.en_tete.source_id.as_str().to_owned()),
        export_seq: Some(seq),
    })
    .await?;
    tracing::info!(
        demandeur = %auteur.libelle(),
        nom = %nom,
        enregistrements = resume.enregistrements,
        export_seq = seq,
        "export de contrôle écrit et attesté (F-FIS-13)"
    );
    Ok(Ok(export))
}
