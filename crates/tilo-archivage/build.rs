// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Script de construction : embarque le **code source** de `tilo-verify` et de `tilo-fiscal`
//! (Apache-2.0 OR MIT) dans le binaire de l'archiveur, pour le recopier dans chaque archive
//! d'exercice sous `outils/sources/` (archivage.md § 14.6, LNE exig. 19 : l'outil de vérification
//! doit pouvoir être reconstruit dans dix ans sans l'éditeur).
//!
//! Fichiers retenus : `src/**`, `Cargo.toml`, `README.md`, `LICENSE-APACHE` et `LICENSE-MIT` des
//! deux crates (les licences vivent dans chaque crate ouverte, la racine du dépôt étant
//! propriétaire), `rust-toolchain.toml`, un manifeste de workspace **autonome** dérivé du `Cargo.toml`
//! racine (membres réduits aux deux crates, dépendances de chemin des crates non embarquées
//! retirées) et un `Cargo.lock` **propre à ce sous-workspace** (D-A09) : généré ici par
//! `cargo metadata --offline` à partir du lock global (mêmes versions, entrées inutiles
//! retirées), jamais le lock global lui-même. Ordre trié : le contenu de l'archive reste
//! déterministe.
//!
//!
//! Sources des dépendances **non vendorisées** (D-A09) : `cargo vendor` du sous-workspace pèse
//! 161 Mo (mesure du 2026-12-21 : aws-lc-sys 70 Mo, dépendance optionnelle de tilo-fiscal que le
//! lock garde ; windows-sys 18 Mo ; linux-raw-sys 17 Mo ; libc 5 Mo…), soit plus que l'archive
//! d'un exercice : déraisonnable dans chaque archive et dans le binaire de l'archiveur. La
//! reconstruction repose sur `cargo build --locked` (versions et sommes de contrôle SHA-256 de
//! crates.io figées par le lock) ; test : `sources_outil_reconstruit_tilo_verify`.

use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const CRATES: [&str; 2] = ["crates/tilo-fiscal", "tools/tilo-verify"];
const FICHIERS_RACINE: [&str; 1] = ["rust-toolchain.toml"];
/// Fichiers recopiés de chaque crate embarquée, en plus de `src/**`.
const FICHIERS_CRATE: [&str; 4] = ["Cargo.toml", "README.md", "LICENSE-APACHE", "LICENSE-MIT"];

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

/// `Cargo.lock` du sous-workspace autonome : copie des manifestes et des sources dans
/// `OUT_DIR/sous-workspace`, lock global en point de départ, puis `cargo metadata --offline`
/// qui ne garde que les entrées nécessaires aux deux crates (aucune version ne change).
fn lock_autonome(
    racine: &Path,
    sortie: &Path,
    fichiers: &[(String, PathBuf)],
    manifeste: &str,
) -> Result<PathBuf, Box<dyn Error>> {
    let dossier = sortie.join("sous-workspace");
    if dossier.exists() {
        std::fs::remove_dir_all(&dossier)?;
    }
    for (relatif, absolu) in fichiers {
        let cible = dossier.join(relatif);
        if let Some(parent) = cible.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(absolu, &cible)?;
    }
    std::fs::write(dossier.join("Cargo.toml"), manifeste)?;
    std::fs::copy(racine.join("Cargo.lock"), dossier.join("Cargo.lock"))?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let metadata = |hors_ligne: bool| {
        let mut commande = std::process::Command::new(&cargo);
        commande.args(["metadata", "--format-version", "1"]);
        if hors_ligne {
            commande.arg("--offline");
        }
        commande
            .arg("--manifest-path")
            .arg(dossier.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", dossier.join("target"))
            .stdout(std::process::Stdio::null())
            .output()
    };
    // Hors ligne d'abord ; si le cache local ne contient pas les manifestes de dépendances propres à
    // d'autres plateformes (image Docker préparée par cargo-chef pour Linux seulement), lecture en
    // ligne : les versions et sommes de contrôle restent celles du lock global, rien ne change.
    let mut resultat = metadata(true)?;
    if !resultat.status.success() {
        resultat = metadata(false)?;
    }
    if !resultat.status.success() {
        return Err(format!(
            "Cargo.lock du sous-workspace tilo-fiscal + tilo-verify impossible à générer : {}",
            String::from_utf8_lossy(&resultat.stderr)
        )
        .into());
    }
    let lock = sortie.join("Cargo.lock");
    std::fs::copy(dossier.join("Cargo.lock"), &lock)?;
    Ok(lock)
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
        for f in FICHIERS_CRATE {
            fichiers.push((format!("{c}/{f}"), racine.join(c).join(f)));
        }
        parcourir(&racine, &format!("{c}/src"), &mut fichiers)?;
        println!("cargo:rerun-if-changed={}", racine.join(c).display());
    }
    let racine_toml = std::fs::read_to_string(racine.join("Cargo.toml"))?;
    println!(
        "cargo:rerun-if-changed={}",
        racine.join("Cargo.toml").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        racine.join("Cargo.lock").display()
    );
    let manifeste_autonome = manifeste_autonome(&racine_toml);
    let sortie = PathBuf::from(std::env::var("OUT_DIR")?);
    let lock = lock_autonome(&racine, &sortie, &fichiers, &manifeste_autonome)?;
    fichiers.push(("Cargo.lock".to_owned(), lock));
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
    writeln!(
        code,
        "/// Manifeste de workspace autonome des sources embarquées.\n\
         pub(crate) const MANIFESTE_SOURCES: &str = {manifeste_autonome:?};"
    )?;
    std::fs::write(sortie.join("sources_outil.rs"), code)?;
    println!("cargo:rerun-if-changed=build.rs");
    Ok(())
}
