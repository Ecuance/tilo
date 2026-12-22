// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Dossier de justification fiscale (F-FIS-20, LEG-JUST, LEG-VERS-02) : rassemble, pour la
//! version en service, ce que demande l'évaluation par l'organisme certificateur ou
//! l'attestation de l'éditeur : version et empreinte du périmètre fiscal (règle 10), liste
//! scellée des fichiers du périmètre, journal des évolutions fiscales, matrice de traçabilité
//! exigences → code → tests, et résultat d'un contrôle d'intégrité complet par `tilo-verify`.
//! Le tout est écrit dans un répertoire neuf, avec un manifeste SHA-512 (ADR 0001).

use std::path::Path;

use app::models::Droit;
use serde_json::{Value, json};
use tilo_fiscal::hachage::sha512;

use crate::contexte::Contexte;
use crate::diagnostic;
use crate::erreurs::ErreurOutil;

/// Journal des évolutions du noyau fiscal (racine du dépôt), figé à la compilation.
const CHANGELOG_FISCAL: &str = include_str!("../../../CHANGELOG-FISCAL.md");
/// Matrice de traçabilité générée par `scripts/tracabilite.mjs`.
const TRACABILITE: &str = include_str!("../../../docs/certification/tracabilite.md");
/// Description du périmètre fiscal.
const PERIMETRE_FISCAL: &str = include_str!("../../../docs/certification/perimetre-fiscal.md");

/// Nom du manifeste.
pub const MANIFESTE: &str = "MANIFESTE.sha512";

fn technique(e: impl ToString) -> ErreurOutil {
    ErreurOutil::Technique(e.to_string())
}

/// Écrit les pièces dans `dossier` (créé, jamais réutilisé) et rend le manifeste
/// `<sha512>  <nom>` trié par nom.
pub fn ecrire_pieces(dossier: &Path, pieces: &[(&str, Vec<u8>)]) -> Result<String, ErreurOutil> {
    std::fs::create_dir_all(dossier.parent().unwrap_or(dossier)).map_err(technique)?;
    std::fs::create_dir(dossier).map_err(technique)?;
    let mut lignes: Vec<String> = Vec::new();
    for (nom, contenu) in pieces {
        std::fs::write(dossier.join(nom), contenu).map_err(technique)?;
        lignes.push(format!("{}  {nom}", sha512(contenu).en_hex()));
    }
    lignes.sort_by(|a, b| a.get(130..).cmp(&b.get(130..)));
    let manifeste = lignes.join("\n") + "\n";
    std::fs::write(dossier.join(MANIFESTE), &manifeste).map_err(technique)?;
    Ok(manifeste)
}

/// Pièces de version (sans accès à la base).
#[must_use]
pub fn version() -> Value {
    json!({
        "semver_livraison": tilo_version::SEMVER_LIVRAISON,
        "noyau_version": tilo_version::version_noyau(),
        "empreinte_perimetre_sha512": tilo_version::EMPREINTE_PERIMETRE_FISCAL,
        "empreinte_reference_sha512": tilo_version::EMPREINTE_REFERENCE,
        "perimetre_conforme": tilo_version::perimetre_conforme(),
        "justification_ref": tilo_version::JUSTIFICATION_REF,
        "crates_perimetre": tilo_version::CRATES_PERIMETRE,
    })
}

/// Outil `dossier_justification`.
pub async fn dossier(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::ExportControle)?;
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let racine = ctx
        .config
        .archives_repertoire
        .clone()
        .unwrap_or_else(std::env::temp_dir);
    let dossier = racine.join(format!(
        "justification-{}-{ms}",
        tilo_version::version_noyau()
    ));
    let version = version();
    // Le contrôle d'intégrité n'empêche pas le dossier : son échec y est consigné tel quel.
    let integrite = match diagnostic::integrite(ctx.clone()).await {
        Ok(v) => v,
        Err(e) => json!({ "erreur": e.to_string() }),
    };
    let pieces: Vec<(&str, Vec<u8>)> = vec![
        (
            "version.json",
            serde_json::to_vec_pretty(&version).map_err(technique)?,
        ),
        (
            "perimetre.txt",
            tilo_version::FICHIERS_PERIMETRE.as_bytes().to_vec(),
        ),
        ("CHANGELOG-FISCAL.md", CHANGELOG_FISCAL.as_bytes().to_vec()),
        ("tracabilite.md", TRACABILITE.as_bytes().to_vec()),
        ("perimetre-fiscal.md", PERIMETRE_FISCAL.as_bytes().to_vec()),
        (
            "integrite.json",
            serde_json::to_vec_pretty(&integrite).map_err(technique)?,
        ),
    ];
    let manifeste = ecrire_pieces(&dossier, &pieces)?;
    tracing::info!(auteur = %ctx.auteur(), dossier = %dossier.display(), "MCP : dossier de justification");
    Ok(json!({
        "dossier": dossier,
        "manifeste_sha512": sha512(manifeste.as_bytes()).en_hex(),
        "pieces": pieces.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        "version": version,
        "integrite_verdict": integrite.get("verdict").cloned().unwrap_or(Value::Null),
        "note": "pièces à remettre avec le certificat ou l'attestation ; une modification du périmètre (empreinte différente de la référence) exige d'évaluer une nouvelle justification (règle 10)",
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn pieces_et_manifeste() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("j");
        let m = ecrire_pieces(&d, &[("b.txt", b"b".to_vec()), ("a.txt", b"a".to_vec())]).unwrap();
        let lignes: Vec<&str> = m.lines().collect();
        assert_eq!(lignes.len(), 2);
        assert!(lignes[0].ends_with("  a.txt"));
        assert!(lignes[0].starts_with(&sha512(b"a").en_hex()));
        assert!(d.join(MANIFESTE).exists());
        // Jamais de réutilisation d'un dossier existant.
        assert!(ecrire_pieces(&d, &[]).is_err());
        assert!(CHANGELOG_FISCAL.contains('#'));
        assert_eq!(
            version()["semver_livraison"],
            tilo_version::SEMVER_LIVRAISON
        );
    }
}
