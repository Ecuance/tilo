//! # tilo-fiscal — noyau de sécurisation fiscale de Tilo (jalon J1)
//!
//! Crate **sans I/O** : aucune dépendance d'IHM, de réseau, de base de données, de fichiers ni
//! d'horloge système. Le temps est toujours passé en paramètre (`temps::Horodatage`). Tout le code
//! fiscal partagé par le poste et le serveur vit ici (CLAUDE.md, « Architecture cible »).
//!
//! Contenu :
//! - [`canon`] : sérialisation canonique `canon_v = 1` (**PROVISOIRE**, non figée), JSON canonique
//!   RFC 8785 restreint (MS § 4.1) ;
//! - [`domaine`] : étiquettes de séparation de domaine et encodage TLV du cadre (MS § 4.2) ;
//! - [`hachage`] : empreintes SHA-512 avec `hash_alg` explicite (ADR 0001) ;
//! - [`numerotation`] : `Seq`, `NumDoc`, identifiants de source, types d'enregistrement ;
//! - [`signature`] : double signature ML-DSA-87 + ECDSA P-384 crypto-agile (production :
//!   `aws-lc-rs` ; contre-vérification : RustCrypto) ;
//! - [`politique`] et [`trousseau`] : politiques de vérification versionnées, clés publiques ;
//! - [`chaine`] : genèse, chaînage par source, scellement et vérification d'une chaîne
//!   (rapport d'anomalies typé, base du futur `tilo-verify`) ;
//! - [`jet`] : journal des événements techniques (catalogue normatif `code_v = 1`).
//!
//! Exigences : LEG-INALT-*, LEG-SECU-*, TECH-JET-*, CLAUDE.md règles 1, 2, 3, 8, 10.

pub mod canon;
pub mod chaine;
pub mod domaine;
pub mod hachage;
mod hex;
pub mod jet;
pub mod numerotation;
pub mod politique;
pub mod signature;
pub mod temps;
pub mod trousseau;
