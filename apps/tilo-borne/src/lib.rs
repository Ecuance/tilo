// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-borne — borne de commande à table (F-RES-12, ADR 0005)
//!
//! Backend Rust (axum) de la PWA posée sur la table (tablette) ou ouverte par le client depuis
//! le QR code de sa table (téléphone). Il sert :
//! - la **carte** de l'établissement, issue du **jeu de référentiel publié** (`REFERENTIEL_PUBLIE`,
//!   racine et SHA-512 de chaque version revérifiés par `tilo_referentiel::JeuCatalogue::recu`) ;
//! - le **calcul du panier** par `tilo-domain` (prix, promotions, TVA du régime sur place,
//!   totaux), par le **même chemin** que le poste de caisse ([`calcul`]) : React n'affiche que ;
//! - l'**envoi de la commande** (conservée en ajout seul côté serveur, transmise aux postes par
//!   `tilo-serveur` / `tilo-sync`), le **suivi** de son état, l'**appel du serveur** et la
//!   **demande d'addition**.
//!
//! Fiscal (TECH-RES-01) : une commande à table n'est **pas** une vente encaissée ; la borne
//! n'émet aucun justificatif (son récapitulatif porte la mention « NOTE NON VALANT TICKET »).
//! Le poste qui encaisse produit le ticket chaîné et doublement signé et le cite dans la
//! commande (TECH-RES-02). Le paiement à table (borne = poste virtuel signé) est en V2.
//!
//! Authentification : jeton de borne opaque (`tilo_borne_…`, empreinte SHA-512 en base,
//! révocable), transmis par le QR code dans le **fragment** d'URL (jamais envoyé au serveur
//! web ni journalisé), puis en en-tête `Authorization: Bearer`. Une borne sert **une** table.

pub mod api;
pub mod calcul;
pub mod catalogue;
pub mod cuisine;
pub mod planning;
pub mod statique;
pub mod tls;

pub use api::{
    ConfigBorne, EtatBorne, Horloge, HorlogeFixe, HorlogeSysteme, routeur, routeur_avec_planning,
};
pub use calcul::{CatalogueBorne, ErreurCalcul, InstantBorne, PanierCalculeDto};
pub use tilo_carte::fuseau::{self, Fuseau};
