// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-mcp — serveur MCP d'administration de Tilo
//!
//! Expose à un agent IA les fonctions d'administration du back-office (consultation du registre
//! fiscal, du JET, de la synchronisation, des archives, du référentiel et du catalogue ; gestion
//! du catalogue, des comptes, des exports de contrôle et des archives ; diagnostic d'intégrité),
//! par le SDK MCP officiel `rmcp` (transport stdio, HTTP « streamable » en option).
//!
//! Garde-fous (CLAUDE.md, D-MCP-01) :
//! - l'agent agit sous l'identité d'un **compte back-office** authentifié par un **jeton de
//!   service** (empreinte Argon2id), dans la limite d'un rôle plafond ; chaque outil vérifie les
//!   mêmes droits que le back-office (REF § 9.1), l'identité étant relue à chaque appel ;
//! - aucune logique métier n'est dupliquée : outils = couche services du back-office (`app`),
//!   `tilo-store-pg` et `tilo-verify` ; toute écriture fiscale est en ajout seul, avec le JET,
//!   l'auteur ou l'opérateur valant `MCP:<identifiant>` (LEG-INALT-01, TECH-JET-01) ;
//! - aucun outil de suppression, de modification d'une vente validée, de contournement du
//!   chaînage ni de SQL libre ; paramètres fiscaux : proposition seulement (validation humaine,
//!   REF § 1.5) ; publication et archivage : `confirmer = true` ;
//! - journalisation technique (`tracing`, sortie d'erreur) distincte du JET.

pub mod archivage;
pub mod borne;
pub mod config;
pub mod consultation;
pub mod contexte;
pub mod cuisine;
pub mod diagnostic;
pub mod erreurs;
pub mod facturation;
pub mod gestion;
#[cfg(feature = "http")]
pub mod http;
pub mod justification;
pub mod organisation;
pub mod parametres;
pub mod qr;
pub mod restauration;
pub mod serveur;
pub mod site_web;

pub use serveur::ServeurMcp;
