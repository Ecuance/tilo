// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sources de `tilo-verify` embarquées dans chaque archive d'exercice (archivage.md § 14.6, LNE
//! exig. 19, D-A09) : l'outil doit se reconstruire depuis ces seules sources, avec le
//! `Cargo.lock` propre au sous-workspace (`cargo build --locked`), sans aws-lc-rs (implémentation
//! indépendante, RustCrypto seul).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::Path;
use std::process::Command;

use tilo_archivage::contenu::sources_outil;

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

#[test]
fn sources_outil_lock_propre_au_sous_workspace() {
    let sources = sources_outil();
    let lock = sources
        .iter()
        .find(|(c, _)| c == "Cargo.lock")
        .map(|(_, o)| String::from_utf8(o.clone()).unwrap())
        .expect("Cargo.lock embarqué");
    let global =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))
            .unwrap();
    assert_ne!(lock, global, "jamais le lock global");
    for present in [
        "name = \"tilo-fiscal\"",
        "name = \"tilo-verify\"",
        "name = \"ml-dsa\"",
    ] {
        assert!(lock.contains(present), "{present} absent du lock embarqué");
    }
    for absent in [
        "name = \"tilo-store-pg\"",
        "name = \"sqlx\"",
        "name = \"tauri\"",
        "name = \"rustls\"",
    ] {
        assert!(
            !lock.contains(absent),
            "{absent} présent dans le lock embarqué"
        );
    }
    let manifeste = sources.iter().find(|(c, _)| c == "Cargo.toml").unwrap();
    let manifeste = String::from_utf8(manifeste.1.clone()).unwrap();
    assert!(!manifeste.contains("default-members"));
}

// LEG-ARCH-04, TECH-CONS-02 : le vérificateur se reconstruit depuis les seules sources de
// l'archive.
/// Reconstruction hors ligne (`--offline` : dépendances déjà dans le cache local de cargo) depuis
/// les sources embarquées ; l'outil reconstruit ne dépend pas d'aws-lc-rs.
#[test]
fn sources_outil_reconstruit_tilo_verify() {
    let dir = tempfile::tempdir().unwrap();
    for (relatif, octets) in sources_outil() {
        let cible = dir.path().join(&relatif);
        std::fs::create_dir_all(cible.parent().unwrap()).unwrap();
        std::fs::write(cible, octets).unwrap();
    }
    let construction = Command::new(cargo())
        .args(["build", "--locked", "--offline", "-p", "tilo-verify"])
        .current_dir(dir.path())
        .env("CARGO_TARGET_DIR", dir.path().join("target"))
        .output()
        .unwrap();
    assert!(
        construction.status.success(),
        "reconstruction de tilo-verify : {}",
        String::from_utf8_lossy(&construction.stderr)
    );
    let arbre = Command::new(cargo())
        .args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "tilo-verify",
            "-e",
            "normal",
            "--target",
            "all",
        ])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(arbre.status.success());
    let arbre = String::from_utf8_lossy(&arbre.stdout);
    assert!(arbre.contains("tilo-fiscal"), "{arbre}");
    assert!(
        !arbre.contains("aws-lc"),
        "aws-lc-rs dans l'outil : {arbre}"
    );
    let binaire = dir
        .path()
        .join("target")
        .join("debug")
        .join(format!("tilo-verify{}", std::env::consts::EXE_SUFFIX));
    let aide = Command::new(binaire).arg("--help").output().unwrap();
    assert!(aide.status.success());
    assert!(String::from_utf8_lossy(&aide.stdout).contains("tilo-verify"));
}
