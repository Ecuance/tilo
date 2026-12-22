// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-facturation — factures sur demande, facture électronique et e-reporting B2C
//!
//! Crate **sans I/O** (aucune base, aucun réseau, aucune horloge : l'instant est passé en
//! paramètre), propriétaire (ADR 0003). Tout le calcul est fait ici, en Rust, à partir des
//! **canons scellés** (`tilo-fiscal`) : React n'affiche que (CLAUDE.md, règle IHM).
//!
//! - [`client`] : client professionnel (SIREN, SIRET, n° de TVA intracommunautaire, adresse),
//!   contrôles de clé (F-CLI-02, LEG-EINV-05) ;
//! - [`facture`] : canon de l'enregistrement fiscal `FACTURE` (`FactureCanonV1`), nature
//!   `FACTURE` ou `AVOIR`, lecture stricte et contrôles (TECH-EINV-02, LEG-EINV-05/06) ;
//! - [`construction`] : facture depuis un ou plusieurs tickets scellés **sans les modifier ni
//!   recalculer** (valeurs recopiées, TECH-CAT-21), avoir total d'une facture (F-DOC-01/02) ;
//! - [`cii`] : XML **CII** EN 16931 (profil Factur-X EN 16931), cadre de facturation BT-23
//!   « TVA déjà collectée » (LEG-EINV-10), contrôles de règles EN 16931 (TECH-EINV-03) ;
//! - [`pdf`] : PDF lisible de la facture, XML CII joint (écart PDF/A-3 : D-FAC-03) ;
//! - [`ereporting`] : préparation des agrégats B2C par jour, catégorie et taux et des données de
//!   paiement des services, depuis les Z journaliers chaînés et les tickets qu'ils couvrent, avec
//!   rapprochement exact (LEG-EINV-07/08, TECH-EINV-04). Aucune connexion à une plateforme agréée.
//!
//! Une facture **n'est pas un second encaissement** : elle référence les tickets par leur
//! empreinte, n'entre dans aucun total de clôture et se corrige uniquement par un avoir
//! (LEG-INALT-01, CLAUDE.md règle 1).
//!
//! Écart assumé (D-FAC-01) : le canon `FACTURE` vit ici et non dans `tilo-fiscal` ; `tilo-verify`
//! contrôle donc le chaînage et les doubles signatures des factures, pas leur contenu.

pub mod cii;
pub mod client;
pub mod construction;
pub mod ereporting;
pub mod facture;
mod lecture;
pub mod montants;
pub mod pdf;

pub use client::{Adresse, ErreurClient, Partie};
pub use facture::{
    CadreFacturation, CategorieOperation, Conditions, ErreurFacture, FactureCanonV1, LigneFacture,
    NatureFacture, RefFactureOrigine, RefTicketFacture, TvaFacture,
};
