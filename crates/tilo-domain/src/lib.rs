// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Modèle métier Tilo sans I/O : montants, TVA, résolution des prix, panier, règlements.
//!
//! Crate sans I/O : aucune dépendance d'IHM, de réseau, de base de données, de fichier ni
//! d'horloge (le temps est passé en paramètre). Tout le calcul normatif (MET § 4) y vit,
//! partagé par le poste, le serveur (revalidation à l'ingestion) et `tilo-verify`.
//!
//! Modules :
//! - [`fuseau`] : heure locale et règle unique du passage à l'heure d'été ;
//! - [`valeurs`], [`temps`], [`identifiants`] : types de valeur (montants en centimes `i64`) ;
//! - [`calcul`] : arrondi unique, TVA, remises, plus fort reste, ventilation des menus ;
//! - [`catalogue`] : instantané validé du catalogue et résolution du prix et du taux ;
//! - [`vente`] : panier → ticket validé, annulation et retour ;
//! - [`reglement`] : moyens de paiement et rendu de monnaie ;
//! - [`restauration`] : plan de salle, routage en préparation, partage d'addition (F-RES).

pub mod calcul;
pub mod catalogue;
pub mod commandes_table;
pub mod erreurs;
pub mod fuseau;
pub mod identifiants;
pub mod reglement;
pub mod restauration;
pub mod temps;
pub mod valeurs;
pub mod vente;
