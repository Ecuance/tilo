// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Diagnostic : contrôle d'intégrité des chaînes par le moteur de `tilo-verify` (chaînage,
//! empreintes, double signature vérifiée par deux implémentations, puis contrôles métier de
//! `tilo_fiscal::controle`), vérification d'une archive, état de la base. Aucune correction
//! automatique (CLAUDE.md règle 1) : une anomalie est signalée, jamais réparée.

use std::path::{Component, Path, PathBuf};

use app::models::Droit;
use serde_json::{Value, json};
use tilo_fiscal::hachage::Empreinte512;
use tilo_store_pg::consultation::Selection;
use tilo_verify::archive::{OptionsArchive, verifier_fichier_archive};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};

use crate::contexte::{Contexte, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::VerificationArchive;

/// Types d'enregistrement comptés par l'état de la base.
const TYPES: [&str; 6] = [
    "TICKET",
    "CLOTURE",
    "JET",
    "ACCUSE_RECEPTION",
    "ARCHIVE",
    "IMPRESSION",
];

/// Répertoire temporaire propre à un contrôle (supprimé ensuite : copie de travail, pas une
/// donnée fiscale).
struct Temporaire(PathBuf);

impl Drop for Temporaire {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn nom_unique() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("tilo-mcp-controle-{}-{ms}", std::process::id())
}

/// Contrôle d'intégrité de tout le registre : export de contrôle dans un répertoire temporaire
/// (instantané `REPEATABLE READ`, lecture seule), puis vérification complète par `tilo-verify`.
pub async fn integrite(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    ctx.exiger(Droit::ExportControle)?;
    let registre = registre().await?;
    let tmp = Temporaire(std::env::temp_dir().join(nom_unique()));
    let resume = registre.depot().exporter_controle(&tmp.0).await?;
    let repertoire = tmp.0.clone();
    let rapport = tokio::task::spawn_blocking(move || {
        let export = Fichiers::depuis_repertoire(&repertoire)?.lire()?;
        // L'export vient d'être produit depuis le registre : ses têtes sont celles du registre.
        let options = Options {
            tetes: export.tetes_declarees(),
            ..Options::default()
        };
        verifier_export(&export, &options)
    })
    .await
    .map_err(|e| ErreurOutil::Technique(e.to_string()))?
    .map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    drop(tmp);
    tracing::info!(
        compte = %ctx.identite.compte.identifiant,
        verdict = ?rapport.verdict,
        anomalies = rapport.nb_anomalies,
        "MCP : contrôle d'intégrité"
    );
    Ok(json!({
        "verdict": rapport.verdict,
        "code_sortie": rapport.code_sortie,
        "nb_anomalies": rapport.nb_anomalies,
        "exporte": {
            "sources": resume.sources,
            "enregistrements": resume.enregistrements,
            "jeux": resume.jeux,
            "cles": resume.cles,
        },
        "rapport": serde_json::to_value(&rapport).map_err(|e| ErreurOutil::Technique(e.to_string()))?,
        "note": "aucune correction automatique ; une anomalie d'intégrité se traite par la procédure d'incident (JET ANOMALIE_INTEGRITE)",
    }))
}

/// Nom de fichier simple (aucun séparateur ni composant relatif).
fn nom_simple(nom: &str) -> bool {
    let p = Path::new(nom);
    !nom.is_empty()
        && p.components().count() == 1
        && matches!(p.components().next(), Some(Component::Normal(_)))
        && Path::new(nom).extension().is_some_and(|e| e == "zip")
}

/// Vérifie une archive `FR-TILO-ARCHIVE/1` du répertoire configuré (sceau, manifeste, jetons
/// RFC 3161, chaînes et contrôles métier), par `tilo-verify`.
pub async fn archive(ctx: Contexte, p: VerificationArchive) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let racine = ctx.config.archives_repertoire.clone().ok_or_else(|| {
        ErreurOutil::Indisponible(
            "répertoire des archives non configuré (TILO_MCP_ARCHIVES_REPERTOIRE)".to_owned(),
        )
    })?;
    if !nom_simple(&p.nom) {
        return Err(ErreurOutil::Saisie(
            "nom de fichier ZIP simple attendu (aucun chemin)".to_owned(),
        ));
    }
    let chemin = racine.join(&p.nom);
    if !chemin.is_file() {
        return Err(ErreurOutil::Introuvable(format!(
            "archive {} absente",
            p.nom
        )));
    }
    let tsa_certificats = p
        .tsa_certificats
        .unwrap_or_default()
        .iter()
        .map(|h| Empreinte512::depuis_hex(h).map_err(|e| ErreurOutil::Saisie(e.to_string())))
        .collect::<Result<_, _>>()?;
    let options = OptionsArchive {
        ancre: None,
        tsa_certificats,
        sans_compagnons: false,
    };
    let rapport = tokio::task::spawn_blocking(move || verifier_fichier_archive(&chemin, &options))
        .await
        .map_err(|e| ErreurOutil::Technique(e.to_string()))?
        .map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    Ok(json!({
        "verdict": rapport.verdict,
        "code_sortie": rapport.code_sortie,
        "nb_anomalies": rapport.nb_anomalies,
        "rapport": serde_json::to_value(&rapport).map_err(|e| ErreurOutil::Technique(e.to_string()))?,
    }))
}

/// État de la base : connexion, volumes par type, sources, chaîne serveur.
pub async fn base(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let depot = registre.depot();
    depot.verifier_connexion().await?;
    let mut volumes = serde_json::Map::new();
    for t in TYPES {
        let n = depot.compter_selection(t, &Selection::default()).await?;
        volumes.insert(t.to_owned(), json!(n));
    }
    let etats = depot.etats_sources().await?;
    let bloquees = etats.iter().filter(|e| e.bloquee).count();
    let quarantaines: u64 = etats.iter().map(|e| e.quarantaines).sum();
    let serveur = match registre.serveur() {
        Ok(s) => {
            let tete = depot.tete(s.source_id()).await?;
            json!({
                "source": s.source_id().as_str(),
                "dernier_seq": tete.map(|t| t.dernier_seq),
            })
        }
        Err(e) => json!({ "indisponible": e.to_string() }),
    };
    Ok(json!({
        "connexion": "OK",
        "volumes": volumes,
        "sources": etats.len(),
        "sources_bloquees": bloquees,
        "lots_en_quarantaine": quarantaines,
        "chaine_serveur": serveur,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_d_archive() {
        assert!(nom_simple("archive-123456789-2027-A-000001.zip"));
        assert!(!nom_simple("../secret.zip"));
        assert!(!nom_simple("a/b.zip"));
        assert!(!nom_simple("archive.txt"));
        assert!(!nom_simple(""));
    }
}
