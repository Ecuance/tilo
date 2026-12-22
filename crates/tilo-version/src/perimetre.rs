// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
// Liste du périmètre fiscal (TECH-VERS-01, exigence LNE 20), partagée par `build.rs`
// (`include!`) et par la bibliothèque. Toute modification de cette liste est elle-même une
// modification du périmètre : voir docs/certification/perimetre-fiscal.md.

/// Répertoires (relatifs à la racine du dépôt) des crates du périmètre fiscal. Pour chacun, sont
/// hachés `Cargo.toml`, `build.rs` s'il existe et les répertoires `src/`, `migrations/` et
/// `sql/` ; les tests, exemples et documents n'en font pas partie.
pub const CRATES_PERIMETRE: &[&str] = &[
    "crates/tilo-api-types",
    "crates/tilo-archivage",
    "crates/tilo-carte",
    "crates/tilo-domain",
    "crates/tilo-enrolement",
    "crates/tilo-facturation",
    "crates/tilo-fiscal",
    "crates/tilo-peripheriques",
    "crates/tilo-poste-noyau",
    "crates/tilo-preparation",
    "crates/tilo-poste-virtuel",
    "crates/tilo-referentiel",
    "crates/tilo-scellement",
    "crates/tilo-store-local",
    "crates/tilo-store-pg",
    "crates/tilo-sync",
    "crates/tilo-tls",
    "crates/tilo-tpe",
    "crates/tilo-version",
    "tools/tilo-verify",
];

/// Sous-répertoires hachés de chaque crate du périmètre.
pub const SOUS_REPERTOIRES: &[&str] = &["src", "migrations", "sql"];

/// Fichiers hachés à la racine de chaque crate du périmètre (s'ils existent).
pub const FICHIERS_CRATE: &[&str] = &["Cargo.toml", "build.rs"];

/// Fichiers de la racine du dépôt inclus dans le périmètre (chaîne de compilation figée).
pub const FICHIERS_RACINE: &[&str] = &["rust-toolchain.toml"];
