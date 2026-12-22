// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Archivage fiscal annuel de Tilo (CLAUDE.md règle 7 ; docs/conception/archivage.md, « AR »).
//!
//! Production de l'archive d'un exercice depuis le registre PostgreSQL (`tilo-store-pg`) :
//!
//! 1. plan de couverture et événement JET `ARCHIVE_DEMANDEE` dans la chaîne `SRV-A` ;
//! 2. lecture des enregistrements **canoniques** (jamais des projections), des signatures, du
//!    trousseau et des jeux de référentiel, dans un instantané en lecture seule ;
//! 3. contenu de l'archive ([`contenu`]) : JSONL, preuves, PKI, index CSV, notice en français ;
//! 4. manifeste `FR-TILO-ARCHIVE/1` signé ML-DSA-87 + ECDSA P-384 (ADR 0001), horodaté
//!    RFC 3161 en SHA-512 ([`tsa`]) ;
//! 5. conteneur ZIP déterministe `FR-TILO-ZIP/1` ([`zipw`]), sceau externe (`.sha512`, `.sig`,
//!    `.tsr`) ;
//! 6. vérification par `tilo-verify` **avant** toute inscription, puis enregistrement `ARCHIVE`
//!    et son miroir JET dans `SRV-A` ;
//! 7. dépôt WORM S3 Object Lock en mode `COMPLIANCE` ([`s3`]) avec la rétention de
//!    [`retention`], relecture et événements `ARCHIVE_DEPOSEE` / `ARCHIVE_VERIFIEE`.
//!
//! Aucune fonction de suppression, de purge ou de réécriture (CLAUDE.md règles 1 et 6) : une archive
//! existante n'est jamais écrasée, ni sur disque ni dans le seau. Preuves de conservation
//! RFC 4998 encodées en DER ([`ers`] : preuve initiale `.zip.ers.1`, renouvellement groupé par
//! arbre de hachage) et ré-horodatage périodique ([`rehorodatage`], JET `REHORODATAGE`).

pub mod ancrage;
pub mod contenu;
pub mod ers;
pub mod production;
pub mod rehorodatage;
pub mod retention;
pub mod s3;
pub mod tsa;
pub mod zipw;

/// Erreur de l'archivage.
#[derive(Debug, thiserror::Error)]
pub enum ErreurArchivage {
    /// Conteneur ZIP impossible à produire.
    #[error("conteneur : {0}")]
    Conteneur(String),
    /// Contenu ou manifeste incohérent.
    #[error("contenu de l'archive : {0}")]
    Contenu(String),
    /// Horodatage RFC 3161 refusé ou invalide.
    #[error("horodatage : {0}")]
    Horodatage(String),
    /// Dépôt WORM refusé ou non conforme.
    #[error("dépôt WORM : {0}")]
    Depot(String),
    /// Erreur du registre PostgreSQL.
    #[error("registre : {0}")]
    Registre(#[from] tilo_store_pg::ErreurDepot),
    /// L'archive produite ne passe pas la vérification : rien n'est inscrit.
    #[error("vérification de l'archive : {0}")]
    Verification(String),
    /// Paramètre ou configuration invalide.
    #[error("configuration : {0}")]
    Configuration(String),
    /// Entrée-sortie.
    #[error("E/S sur {chemin} : {erreur}")]
    Io {
        /// Chemin concerné.
        chemin: String,
        /// Erreur système.
        erreur: std::io::Error,
    },
}

pub(crate) fn io(chemin: &std::path::Path, erreur: std::io::Error) -> ErreurArchivage {
    ErreurArchivage::Io {
        chemin: chemin.to_string_lossy().into_owned(),
        erreur,
    }
}
