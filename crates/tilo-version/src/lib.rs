// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-version — version du noyau fiscal et empreinte du périmètre fiscal
//!
//! Crate propriétaire (ADR 0003). Elle répond à TECH-VERS-01 (LEG-VERS-01 à 03, exigences LNE
//! 20 et 21) :
//!
//! - [`EMPREINTE_PERIMETRE_FISCAL`] : SHA-512 des sources du périmètre fiscal
//!   ([`CRATES_PERIMETRE`], `Cargo.toml` racine, `rust-toolchain.toml`, entrées de `Cargo.lock` des crates du
//!   périmètre et de leurs dépendances), calculé à la compilation par `build.rs`, reproductible
//!   (tri par chemin, fins de ligne normalisées : Windows et Linux donnent la même valeur) ;
//! - [`NOYAU_FISCAL_VERSION`] : version semver du noyau fiscal, lue dans la première entrée de
//!   `CHANGELOG-FISCAL.md`, dont la **majeure est incrémentée à chaque modification du
//!   périmètre** ; l'entrée porte l'empreinte de référence de la version
//!   ([`EMPREINTE_REFERENCE`]). Tant que l'empreinte calculée diffère de la référence, la version
//!   effective est suffixée `+non-publie` ([`version_noyau`]) ;
//! - [`version_binaire`] / [`version_livraison`] : version logicielle inscrite dans chaque
//!   enregistrement (CLAUDE.md règle 10), factorisée pour tous les binaires ;
//! - [`details_version_logiciel`] : détails de l'événement JET `VERSION_LOGICIEL`
//!   (INV-INALT-14), partagés par le poste et le serveur.
//!
//! Liste des fichiers du périmètre : binaire `tilo-perimetre` ([`FICHIERS_PERIMETRE`]) et
//! docs/certification/perimetre-fiscal.md.

use std::collections::BTreeMap;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::VersionLogicielle;

mod perimetre;
pub use perimetre::{CRATES_PERIMETRE, FICHIERS_CRATE, FICHIERS_RACINE, SOUS_REPERTOIRES};

/// SHA-512 (hexadécimal minuscule) du périmètre fiscal, calculé à la compilation.
pub const EMPREINTE_PERIMETRE_FISCAL: &str = env!("TILO_EMPREINTE_PERIMETRE");

/// Version semver du noyau fiscal (première entrée de `CHANGELOG-FISCAL.md`).
pub const NOYAU_FISCAL_VERSION: &str = env!("TILO_NOYAU_VERSION");

/// Empreinte de référence publiée pour [`NOYAU_FISCAL_VERSION`] (vide si non publiée).
pub const EMPREINTE_REFERENCE: &str = env!("TILO_NOYAU_EMPREINTE_REFERENCE");

/// Référence de la justification fiscale (certificat ou attestation) de la version, fixée à la
/// compilation par la variable `TILO_JUSTIFICATION_REF` ; `A_ETABLIR` tant que la version n'est
/// pas justifiée (LEG-JUST, LEG-VERS-02). Le poste peut la surcharger par sa configuration.
pub const JUSTIFICATION_REF: &str = match option_env!("TILO_JUSTIFICATION_REF") {
    Some(v) => v,
    None => "A_ETABLIR",
};

/// Version de livraison (semver du workspace), commune à tous les binaires d'une livraison.
pub const SEMVER_LIVRAISON: &str = env!("CARGO_PKG_VERSION");

/// Liste `<SHA-512>  <chemin>` des fichiers du périmètre, produite à la compilation.
pub const FICHIERS_PERIMETRE: &str = include_str!(concat!(env!("OUT_DIR"), "/perimetre.txt"));

/// Vrai si le périmètre compilé est celui publié pour [`NOYAU_FISCAL_VERSION`].
#[must_use]
pub fn perimetre_conforme() -> bool {
    EMPREINTE_PERIMETRE_FISCAL == EMPREINTE_REFERENCE
}

/// Version effective du noyau fiscal : [`NOYAU_FISCAL_VERSION`], suffixée `+non-publie` si le
/// périmètre compilé diffère de la référence publiée (modification non encore versionnée).
#[must_use]
pub fn version_noyau() -> String {
    if perimetre_conforme() {
        NOYAU_FISCAL_VERSION.to_owned()
    } else {
        format!("{NOYAU_FISCAL_VERSION}+non-publie")
    }
}

/// Erreur de détermination de la version logicielle.
#[derive(Debug, thiserror::Error)]
pub enum ErreurVersion {
    /// Binaire en cours d'exécution illisible.
    #[error("lecture du binaire : {0}")]
    Binaire(#[from] std::io::Error),
    /// Version logicielle invalide.
    #[error("version logicielle : {0}")]
    Version(String),
}

/// SHA-512 du binaire en cours d'exécution (hash de build, CLAUDE.md règle 10).
pub fn sha512_binaire() -> Result<Empreinte512, ErreurVersion> {
    let chemin = std::env::current_exe()?;
    Ok(sha512(&std::fs::read(chemin)?))
}

/// Version logicielle `<semver>+<SHA-512 du binaire>` (TECH-VERS-01) : chaînes à un seul
/// binaire écrivain (poste, poste simulé).
pub fn version_binaire(semver: &str) -> Result<VersionLogicielle, ErreurVersion> {
    let empreinte = sha512_binaire()?;
    VersionLogicielle::nouvelle(&format!("{semver}+{}", empreinte.en_hex()))
        .map_err(|e| ErreurVersion::Version(e.to_string()))
}

/// Version logicielle des chaînes serveur (`SRV-<etab>`, `SRV-A`) : `<semver de livraison>+
/// <empreinte du périmètre fiscal>`, identique pour tous les binaires serveur (serveur, back-office,
/// MCP, `tilo-catalogue`, `tilo-archivage`) construits depuis le même arbre, ce qui supprime
/// l'alternance de `VERSION_LOGICIEL` dans une chaîne écrite par plusieurs binaires (décision
/// D-STO-18). Le SHA-512 propre au binaire reste inscrit dans `build_hash_sha512`.
pub fn version_livraison() -> Result<VersionLogicielle, ErreurVersion> {
    VersionLogicielle::nouvelle(&format!("{SEMVER_LIVRAISON}+{EMPREINTE_PERIMETRE_FISCAL}"))
        .map_err(|e| ErreurVersion::Version(e.to_string()))
}

/// Ce que la dernière `VERSION_LOGICIEL` de la chaîne indique du périmètre.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionPrecedente {
    /// `empreinte_version_majeure` (empreinte du périmètre), si elle y figure.
    pub empreinte: Option<String>,
    /// `version_noyau_fiscal`, si elle y figure.
    pub version_noyau: Option<String>,
}

impl VersionPrecedente {
    /// Lit les détails d'un événement `VERSION_LOGICIEL`.
    #[must_use]
    pub fn depuis_details(details: &BTreeMap<String, ValeurCanonique>) -> Self {
        let texte = |cle: &str| match details.get(cle) {
            Some(ValeurCanonique::Chaine(s)) => Some(s.clone()),
            _ => None,
        };
        VersionPrecedente {
            empreinte: texte("empreinte_version_majeure")
                .filter(|e| e.len() == 128 && e.bytes().all(|b| b.is_ascii_hexdigit())),
            version_noyau: texte("version_noyau_fiscal"),
        }
    }
}

fn majeure(version: &str) -> Option<&str> {
    version.split(['.', '+', '-']).next()
}

/// Détails de `VERSION_LOGICIEL` (INA § 6.4.1, INV-INALT-14) et indicateur de version majeure
/// (gravité ALERTE).
///
/// - `empreinte_version_majeure` : [`EMPREINTE_PERIMETRE_FISCAL`] ;
/// - `perimetre_fiscal_modifie` : l'empreinte diffère de celle de la dernière
///   `VERSION_LOGICIEL` de la chaîne ; `true` si aucune n'est connue (prudence : la justification
///   de la version doit alors être vérifiée) ;
/// - `majeure` : périmètre modifié, ou majeure du noyau fiscal ou de la version logicielle
///   changée (LEG-VERS-01) ;
/// - `justification_ref` : `justification`, sinon [`JUSTIFICATION_REF`].
#[must_use]
pub fn details_version_logiciel(
    ancienne: &VersionLogicielle,
    nouvelle: &VersionLogicielle,
    precedente: Option<&VersionPrecedente>,
    build_hash: &str,
    justification: Option<&str>,
) -> (Vec<(&'static str, ValeurCanonique)>, bool) {
    let perimetre_modifie = precedente
        .and_then(|p| p.empreinte.as_deref())
        .is_none_or(|e| !e.eq_ignore_ascii_case(EMPREINTE_PERIMETRE_FISCAL));
    let noyau = version_noyau();
    let noyau_change = precedente
        .and_then(|p| p.version_noyau.as_deref())
        .is_some_and(|v| majeure(v) != majeure(&noyau));
    let est_majeure = perimetre_modifie
        || noyau_change
        || majeure(ancienne.semver()) != majeure(nouvelle.semver());
    let details = vec![
        ("ancienne", ValeurCanonique::chaine(ancienne.as_str())),
        ("nouvelle", ValeurCanonique::chaine(nouvelle.as_str())),
        ("build_hash_sha512", ValeurCanonique::chaine(build_hash)),
        ("majeure", ValeurCanonique::Booleen(est_majeure)),
        (
            "perimetre_fiscal_modifie",
            ValeurCanonique::Booleen(perimetre_modifie),
        ),
        (
            "empreinte_version_majeure",
            ValeurCanonique::chaine(EMPREINTE_PERIMETRE_FISCAL),
        ),
        ("version_noyau_fiscal", ValeurCanonique::chaine(&noyau)),
        (
            "justification_ref",
            ValeurCanonique::chaine(justification.unwrap_or(JUSTIFICATION_REF)),
        ),
    ];
    (details, est_majeure)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn version(build: char) -> VersionLogicielle {
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", build.to_string().repeat(128))).unwrap()
    }

    #[test]
    fn empreinte_sha512_hexadecimale() {
        // TECH-VERS-01 : SHA-512 (ADR 0001), 128 caractères hexadécimaux minuscules.
        assert_eq!(EMPREINTE_PERIMETRE_FISCAL.len(), 128);
        assert!(
            EMPREINTE_PERIMETRE_FISCAL
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        assert!(FICHIERS_PERIMETRE.contains("crates/tilo-fiscal/src/lib.rs"));
        assert!(FICHIERS_PERIMETRE.contains("crates/tilo-store-pg/migrations/"));
        assert!(FICHIERS_PERIMETRE.contains("rust-toolchain.toml"));
        // Profils, lints et fonctionnalités des dépendances : le `Cargo.toml` de la racine, et pas
        // seulement ceux des crates.
        assert!(
            FICHIERS_PERIMETRE
                .lines()
                .any(|l| l.ends_with("  Cargo.toml"))
        );
        assert!(!FICHIERS_PERIMETRE.contains("/tests/"));
    }

    #[test]
    fn version_livraison_valide() {
        let v = version_livraison().unwrap();
        assert!(v.as_str().ends_with(EMPREINTE_PERIMETRE_FISCAL));
    }

    #[test]
    fn perimetre_modifie_par_comparaison_avec_la_chaine() {
        let (a, b) = (version('a'), version('b'));
        let meme = VersionPrecedente {
            empreinte: Some(EMPREINTE_PERIMETRE_FISCAL.to_owned()),
            version_noyau: Some(version_noyau()),
        };
        let (d, majeure) = details_version_logiciel(&a, &b, Some(&meme), "ab", None);
        let lu: BTreeMap<String, ValeurCanonique> = d
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        assert_eq!(
            lu.get("perimetre_fiscal_modifie"),
            Some(&ValeurCanonique::Booleen(false))
        );
        assert!(!majeure);
        assert_eq!(VersionPrecedente::depuis_details(&lu), meme);

        let autre = VersionPrecedente {
            empreinte: Some("0".repeat(128)),
            version_noyau: None,
        };
        let (d, majeure) = details_version_logiciel(&a, &b, Some(&autre), "ab", Some("CERT-1"));
        assert!(majeure);
        assert!(d.contains(&("perimetre_fiscal_modifie", ValeurCanonique::Booleen(true))));
        assert!(d.contains(&("justification_ref", ValeurCanonique::chaine("CERT-1"))));
        // Aucune VERSION_LOGICIEL connue : prudence.
        let (_, majeure) = details_version_logiciel(&a, &b, None, "ab", None);
        assert!(majeure);
    }

    #[test]
    fn details_conformes_au_catalogue() {
        use tilo_fiscal::jet::CodeJet;
        let champs = CodeJet::VersionLogiciel.champs_details().unwrap();
        let (d, _) = details_version_logiciel(&version('a'), &version('b'), None, "ab", None);
        for (nom, obligatoire) in champs {
            assert!(!obligatoire || d.iter().any(|(k, _)| *k == nom), "{nom}");
        }
        for (k, _) in &d {
            assert!(
                CodeJet::VersionLogiciel
                    .champs_details()
                    .unwrap()
                    .iter()
                    .any(|(n, _)| n == k),
                "{k} absent du catalogue"
            );
        }
    }

    /// À lancer avant toute livraison (`cargo test -p tilo-version -- --ignored`) : le périmètre
    /// compilé doit être celui publié dans CHANGELOG-FISCAL.md (TECH-VERS-01).
    #[test]
    #[ignore = "contrôle de livraison : l'empreinte doit être publiée dans CHANGELOG-FISCAL.md"]
    fn perimetre_publie_dans_le_journal() {
        assert!(
            perimetre_conforme(),
            "périmètre fiscal modifié : ajouter une entrée majeure à CHANGELOG-FISCAL.md avec \
             l'empreinte {EMPREINTE_PERIMETRE_FISCAL}"
        );
    }
}
