// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-tpe — terminal de paiement électronique intégré au poste Tilo
//!
//! Implémentation **interne**, sans SDK ni middleware de constructeur ou de prestataire
//! (CLAUDE.md « Indépendance et licences » ; D-INT-01) :
//! - [`terminal`] : abstraction [`terminal::TerminalPaiement`] (envoi du montant, interrogation
//!   d'une transaction, annulation), types d'échange et ticket CB **sans donnée sensible**
//!   (TECH-PAI-01 : jamais de numéro de carte complet) ;
//! - [`pilote`] : dialogue avec reprise après coupure — la **même** `transaction_id` est
//!   interrogée puis rejouée, jamais renouvelée : **aucun double débit** (MS § 6.4) ;
//! - [`simulateur`] : TPE simulé complet (acceptation, refus, annulation par le client,
//!   coupures avant ou après débit, TPE injoignable), idempotent par `transaction_id` ;
//! - [`protocole`] : protocole de démonstration **TILO-TPE-SIM/1** (JSON par ligne sur TCP),
//!   serveur et client, pour brancher le simulateur au poste comme un vrai terminal réseau.
//!
//! Le protocole interprofessionnel français **Caisse-AP** (ex-« Concert ») n'est pas public
//! (spécification vendue par l'Association du Paiement) : son adaptateur se branchera sur la
//! même abstraction après achat de la spécification (étude
//! `docs/etudes/etude-protocoles-tpe.md`, D-INT-01). Aucun montant flottant : centimes `i64`
//! (CLAUDE.md règle 9). La traçabilité fiscale (`PAIEMENT_TENTATIVE`, JET) relève du noyau du
//! poste (`tilo-poste-noyau`).

pub mod pilote;
pub mod protocole;
pub mod simulateur;
pub mod terminal;

pub use pilote::{Issue, ReglagesReprise, payer_avec_reprise, reconcilier};
pub use simulateur::{Scenario, TpeSimule};
pub use terminal::{
    CarteTpe, DemandeTpe, DescriptionTerminal, ErreurTpe, EtatTransaction, ModeLectureTpe,
    ReponseTpe, SensTpe, TerminalPaiement, TicketCb,
};
