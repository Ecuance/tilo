// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-simulateur — service de restaurant simulé de bout en bout
//!
//! Simule une ou plusieurs journées d'un établissement (par défaut la pizzeria de démonstration)
//! sur ses **postes réellement enrôlés** : chaque poste est un vrai `tilo-poste-noyau` (base
//! SQLite locale chaînée et doublement signée ML-DSA-87 + ECDSA P-384, ADR 0001) ouvert sur son
//! dossier de démonstration (`tilo-poste.json`, clés, certificat mTLS) ; il télécharge le
//! référentiel publié pour son établissement (`tilo-sync`, D-CAT-20) et synchronise sa chaîne
//! avec le **vrai serveur** `tilo-serveur` (TLS 1.3 + mTLS, ML-KEM-1024), démarré par le
//! simulateur sur PostgreSQL.
//!
//! Contenu d'une journée : ouverture des sessions, services du midi et du soir, tickets sur place
//! et à emporter (régimes de TVA, CAT § 7.1), paiements CB, espèces (avec rendu) et mixtes,
//! annulations (contre-passation, LEG-INALT-02), un retour avec avoir remboursé, une **coupure
//! réseau** sur un poste puis la reprise (TECH-NUM-01 : la vente n'est jamais bloquée), rapport X,
//! fermeture de session comptée, Z (CLAUDE.md règle 5). En fin de simulation, chaque poste est
//! exporté (export de contrôle) puis vérifié par `tilo-verify` (code 0 exigé, règle 7).
//!
//! Le temps simulé vient d'une horloge manuelle par poste ; les journées reprennent après la
//! dernière activité de chaque poste (jamais de recul d'horloge, INV-INALT-14). Les montants sont
//! des entiers en centimes (règle 9) et l'aléa est à graine (rejouable).

pub mod alea;
pub mod borne;
pub mod controle;
pub mod poste;
pub mod rapport;
pub mod relais;
pub mod salle;
pub mod scenario;
pub mod serveur;
pub mod servir;
pub mod site;

use std::path::PathBuf;

use tilo_fiscal::temps::DateMetier;

pub use borne::{ParametresBorne, simuler_borne};
pub use rapport::Rapport;
pub use salle::{ParametresSalle, simuler_salle};
pub use scenario::simuler;
pub use serveur::ServeurSimule;
pub use servir::{Accueil, PosteConnu, servir};
pub use site::SiteSimule;

/// Erreur du simulateur (messages en français).
#[derive(Debug, thiserror::Error)]
pub enum ErreurSimulation {
    /// Paramètre ou dossier de poste invalide.
    #[error("configuration : {0}")]
    Configuration(String),
    /// Opération refusée par un poste.
    #[error("poste {source_id} : {detail}")]
    Poste {
        /// Source du poste.
        source_id: String,
        /// Détail.
        detail: String,
    },
    /// Serveur (démarrage, TLS).
    #[error("serveur : {0}")]
    Serveur(String),
    /// Registre PostgreSQL.
    #[error("registre : {0}")]
    Depot(#[from] tilo_store_pg::ErreurDepot),
    /// Synchronisation inachevée ou divergente.
    #[error("synchronisation : {0}")]
    Synchronisation(String),
    /// Export ou vérification d'intégrité.
    #[error("contrôle : {0}")]
    Controle(String),
}

/// Paramètres d'une simulation.
#[derive(Clone, Debug)]
pub struct Parametres {
    /// Racine des dossiers de poste (`<racine>/<source>/`, autorité dans `<racine>/autorite/`).
    pub racine_postes: PathBuf,
    /// Code de l'établissement simulé (`PIZZ`).
    pub etablissement: String,
    /// Nombre de journées.
    pub jours: u32,
    /// Couverts servis par journée (tous postes).
    pub couverts: u32,
    /// Graine de l'aléa.
    pub graine: u64,
    /// Préfixe des catégories vendues (`PZ_`) ; vide : toutes les catégories vendables.
    pub prefixe_categories: String,
    /// Première journée souhaitée (au plus tôt : aujourd'hui, la mise en service et le lendemain
    /// de la dernière activité de chaque poste).
    pub date_debut: Option<DateMetier>,
    /// Coupure réseau d'un poste pendant le service du soir de la première journée.
    pub coupure: bool,
    /// Répertoire des exports de contrôle.
    pub exports: PathBuf,
    /// Journée raccourcie (un seul service, peu de tickets) : tests d'intégration.
    pub courte: bool,
}
