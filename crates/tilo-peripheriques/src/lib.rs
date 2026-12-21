// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-peripheriques — périphériques du poste de caisse Tilo, implémentés en interne
//!
//! Protocoles documentés seulement, **aucun SDK ni pilote de constructeur** (CLAUDE.md,
//! « Indépendance et licences » ; étude IHM, périphériques) :
//! - [`escpos`] : encodeur ESC/POS (texte, gras, tailles, alignement, coupe, QR code, codes-barres)
//!   et impulsion du tiroir-caisse (`ESC p`) ;
//! - [`codepage`] : pages CP858 (euro) et PC437, translittération des caractères absents ;
//! - [`transport`] : TCP brut (port 9100), périphérique série / USB exposé comme fichier,
//!   transport simulé qui capture les octets ;
//! - [`gabarit`] : gabarits déclaratifs versionnés, identité `{id, version, hash}` scellée dans
//!   `IMPRESSION` (D-MET-14) ;
//! - [`rendu`] : mise en page d'un ticket **depuis son canon scellé**, mentions obligatoires,
//!   « FORMATION - NE PAS ENCAISSER » et « DUPLICATA n° k » ;
//! - [`config`] : configuration des périphériques du poste (simulés par défaut).
//!
//! Aucun montant flottant : centimes `i64` (CLAUDE.md règle 9). La traçabilité fiscale des
//! impressions (enregistrements `IMPRESSION`, JET `DUPLICATA` / `ECHEC_IMPRESSION`) relève de
//! `tilo-poste-noyau`.

pub mod codepage;
pub mod config;
pub mod escpos;
pub mod gabarit;
pub mod rendu;
pub mod transport;

/// Erreurs des périphériques.
#[derive(Debug, thiserror::Error)]
pub enum ErreurPeripherique {
    /// Connexion impossible à une imprimante réseau.
    #[error("connexion à {adresse} impossible : {source}")]
    Connexion {
        /// Adresse.
        adresse: String,
        /// Cause.
        #[source]
        source: std::io::Error,
    },
    /// Adresse non résolue.
    #[error("adresse {0} non résolue")]
    Resolution(String),
    /// Écriture interrompue.
    #[error("écriture vers le périphérique interrompue : {0}")]
    Ecriture(#[source] std::io::Error),
    /// Périphérique fichier indisponible.
    #[error("périphérique {chemin} indisponible : {source}")]
    Fichier {
        /// Chemin.
        chemin: String,
        /// Cause.
        #[source]
        source: std::io::Error,
    },
    /// Panne d'un périphérique simulé.
    #[error("périphérique simulé en panne : {0}")]
    Simulee(String),
    /// Aucun périphérique configuré.
    #[error("aucune imprimante configurée")]
    NonConfigure,
    /// Donnée non imprimable (QR, code-barres).
    #[error("donnée non imprimable : {0}")]
    Donnee(String),
    /// Gabarit invalide (I-REF-17).
    #[error("gabarit invalide : {0}")]
    Gabarit(String),
    /// Verrou interne empoisonné.
    #[error("verrou interne empoisonné")]
    Verrou,
}
