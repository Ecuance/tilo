//! Script de construction : embarque le **code source** de `tilo-verify` et de `tilo-fiscal`
//! (Apache-2.0 OR MIT) dans le binaire de l'archiveur, pour le recopier dans chaque archive
//! d'exercice sous `outils/sources/` (archivage.md § 14.6, LNE exig. 19 : l'outil de vérification
//! doit pouvoir être reconstruit dans dix ans sans l'éditeur).
//!
//! Fichiers retenus : `src/**`, `Cargo.toml` et `README.md` des deux crates, `Cargo.lock`,
//! `rust-toolchain.toml`, licences, et un manifeste de workspace **autonome** dérivé du
//! `Cargo.toml` racine (membres réduits aux deux crates, dépendances de chemin des crates non
//! embarquées retirées). Ordre trié : le contenu de l'archive reste déterministe.

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const CRATES: [&str; 2] = ["crates/tilo-fiscal", "tools/tilo-verify"];
const FICHIERS_RACINE: [&str; 4] = [
    "Cargo.lock",
    "rust-toolchain.toml",
    "LICENSE-APACHE",
    "LICENSE-MIT",
];

fn parcourir(
    racine: &Path,
    relatif: &str,
    sortie: &mut Vec<(String, PathBuf)>,
) -> Result<(), Box<dyn Error>> {
    let dossier = racine.join(relatif);
    for entree in std::fs::read_dir(&dossier)? {
        let entree = entree?;
        let nom = entree.file_name().to_string_lossy().into_owned();
        let chemin = format!("{relatif}/{nom}");
        if entree.file_type()?.is_dir() {
            parcourir(racine, &chemin, sortie)?;
        } else {
            sortie.push((chemin, entree.path()));
        }
    }
    Ok(())
}

/// Manifeste de workspace autonome : seuls les deux crates embarqués en sont membres.
fn manifeste_autonome(racine: &str) -> String {
    let mut sortie = String::from(
        "# Manifeste de workspace autonome dérivé du Cargo.toml du dépôt Tilo (archive d'exercice,\n\
         # archivage.md § 14.6) : seuls tilo-fiscal et tilo-verify (Apache-2.0 OR MIT) sont fournis.\n",
    );
    let mut section = String::new();
    // Tableau multiligne ignoré (`default-members` : membres absents du workspace autonome).
    let mut ignore_tableau = false;
    for ligne in racine.lines() {
        let t = ligne.trim_start();
        if ignore_tableau {
            ignore_tableau = !t.starts_with(']');
            continue;
        }
        if t.starts_with('[') {
            section = t.to_owned();
        }
        if section == "[workspace]" && t.starts_with("default-members") {
            ignore_tableau = !t.trim_end().ends_with(']');
            continue;
        }
        if section == "[workspace]" && t.starts_with("members") {
            sortie.push_str("members = [\"crates/tilo-fiscal\", \"tools/tilo-verify\"]\n");
            continue;
        }
        if section == "[workspace]" && t.starts_with("exclude") {
            continue;
        }
        if section == "[workspace.dependencies]"
            && t.contains("path =")
            && !t.starts_with("tilo-fiscal ")
        {
            continue;
        }
        sortie.push_str(ligne);
        sortie.push('\n');
    }
    sortie
}

fn main() -> Result<(), Box<dyn Error>> {
    let manifeste = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let racine = manifeste
        .parent()
        .and_then(Path::parent)
        .ok_or("racine du dépôt introuvable")?
        .to_path_buf();
    let mut fichiers: Vec<(String, PathBuf)> = Vec::new();
    for f in FICHIERS_RACINE {
        fichiers.push((f.to_owned(), racine.join(f)));
        println!("cargo:rerun-if-changed={}", racine.join(f).display());
    }
    for c in CRATES {
        for f in ["Cargo.toml", "README.md"] {
            fichiers.push((format!("{c}/{f}"), racine.join(c).join(f)));
        }
        parcourir(&racine, &format!("{c}/src"), &mut fichiers)?;
        println!("cargo:rerun-if-changed={}", racine.join(c).display());
    }
    fichiers.sort();
    let mut code = String::from(
        "/// Sources embarquées de `tilo-verify` (chemin relatif, contenu), triées par chemin.\n\
         pub(crate) const FICHIERS_SOURCES: &[(&str, &[u8])] = &[\n",
    );
    for (relatif, absolu) in &fichiers {
        if !relatif.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(format!("chemin non ASCII refusé dans l'archive : {relatif}").into());
        }
        writeln!(
            code,
            "    ({relatif:?}, include_bytes!({:?})),",
            absolu.display().to_string()
        )?;
    }
    code.push_str("];\n");
    let racine_toml = std::fs::read_to_string(racine.join("Cargo.toml"))?;
    println!(
        "cargo:rerun-if-changed={}",
        racine.join("Cargo.toml").display()
    );
    writeln!(
        code,
        "/// Manifeste de workspace autonome des sources embarquées.\n\
         pub(crate) const MANIFESTE_SOURCES: &str = {:?};",
        manifeste_autonome(&racine_toml)
    )?;
    let sortie = PathBuf::from(std::env::var("OUT_DIR")?).join("sources_outil.rs");
    std::fs::write(sortie, code)?;
    println!("cargo:rerun-if-changed=build.rs");
    Ok(())
}
