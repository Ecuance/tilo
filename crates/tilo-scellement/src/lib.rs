// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-scellement — pont entre le métier (`tilo-domain`) et le noyau fiscal (`tilo-fiscal`)
//!
//! Crate **sans I/O**, **propriétaire** (ADR 0003) : elle dépend de `tilo-domain`, ce que
//! `tilo-fiscal` (Apache-2.0 OR MIT, requis par `tilo-verify`) ne doit jamais faire.
//!
//! - [`conversion`] : `TicketValide` (immuable, invariants I-VEN vérifiés) → canon `TICKET`
//!   en types simples (valeurs recopiées, catalogue § 7.7, D-CAT-22 en hypothèse) ;
//! - [`moteur`] : moteur de clôture d'une source — agrégation par le moteur unique de
//!   `tilo-fiscal`, génération des clôtures J / M / exercice, grand total perpétuel jamais remis à
//!   zéro, refus d'une vente datée d'une période close (LEG-CLOT-05, INV-CLO-12), mode formation
//!   séparé **par le type** (`MoteurCloture<Reel>` ≠ `MoteurCloture<Formation>`, CLAUDE.md règle 4).
//! - [`reconstruction`] : ticket métier recalculé depuis son canon scellé, identité vérifiée, pour
//!   l'annuler ou en rendre une partie (INV-INALT-05).
//!
//! Le scellement reste **pur** : les fonctions rendent un `EnregistrementScelle` ; l'appelant
//! (stockage) le valide durablement, puis appelle `EtatChaine::avancer` et
//! [`moteur::MoteurCloture::observer`] (ADR 0002).

pub mod conversion;
mod erreurs;
pub mod moteur;
pub mod reconstruction;

pub use erreurs::Erreur;
