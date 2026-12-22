// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-poste-noyau — service applicatif du poste de caisse Tilo (sans IHM)
//!
//! Orchestration de `tilo-domain` (panier, ticket validé, corrections), `tilo-scellement`
//! (canon `TICKET`, moteur de clôture), `tilo-fiscal` (JET, sessions, signatures),
//! `tilo-store-local` (SQLite en ajout seul, outbox) et `tilo-sync` (synchronisation mTLS).
//! C'est l'API appelée par l'application du poste (commandes Tauri) : voir [`PosteNoyau`] et,
//! pour l'IPC, [`ipc::Requete`] / [`ipc::Reponse`] (serde, sans dépendance à Tauri).
//!
//! Garanties :
//! - démarrage refusé sur une base altérée (LEG-INALT-01, INA § 3.13) ; état (têtes, session
//!   ouverte, moteur de clôture) **reconstruit** à partir des enregistrements stockés ;
//! - chaque écriture est scellée (SHA-512, ML-DSA-87 + ECDSA P-384, ADR 0001) et stockée
//!   atomiquement (ADR 0002) ; aucune modification ni suppression (CLAUDE.md règle 1) ;
//! - JET : enrôlement, démarrage, changement de version, connexions, lignes supprimées, abandon,
//!   duplicata, formation, clôtures, réseau (TECH-JET-01, CLAUDE.md règle 3) ; miroirs
//!   obligatoires écrits dans la transaction de l'opération (D-INA-02) ;
//! - clôtures M / A différées : émises à la première action de la période suivante ou au
//!   redémarrage (CL § 4.4, § 6.3) ;
//! - mode formation dans une base séparée, marqué « FORMATION », sans effet sur les totaux
//!   réels (CLAUDE.md règle 4) ;
//! - aucun flottant : centimes `i64`, millièmes (CLAUDE.md règle 9).

mod acces;
mod attente;
mod chaine;
pub mod erreurs;
pub mod ipc;
pub mod ipc_tpe;
mod noyau;
mod operations;
mod peripheriques;
pub mod referentiel;
mod salle;
pub mod services;
mod sync;
mod vues;

pub use acces::SEUIL_ECHECS_PIN;
pub use erreurs::{ErreurIpc, ErreurNoyau};
pub use noyau::PosteNoyau;
pub use noyau::{
    CommandeTiroir, MOYEN_CB, OrigineClotureAuto, PermisTiroir, SEUIL_TIROIR_SESSION,
    TacheClotureAuto, reference_reglement,
};
pub use noyau::{
    DemandeRestauration, REPERTOIRE_SAUVEGARDES, SAUVEGARDES_CONSERVEES, TacheVerification,
    base_intacte, derniere_sauvegarde, restaurer_poste,
};
pub use noyau::{
    DemandeSuccesseur, DernierZ, PredecesseurEnrole, SourceFigee, SuccesseurEnrole,
    adopter_successeur, designer_successeur, lire_ticket_fige, source_figee, source_remplacee,
    tickets_figes,
};
pub use peripheriques::Peripheriques;
pub use referentiel::CatalogueReferentiel;
pub use services::{
    Authentificateur, AuthentificateurMemoire, Catalogue, CatalogueFixe, ConfigPoste, Horloge,
    HorlogeFuseau, HorlogeManuelle, HorlogeSysteme, InstantPoste, JeuSignataires, Operateur,
    RegleHeureEte, RoleOperateur, Services, SignatairesLogiciels,
};
pub use sync::{FileOutbox, TacheSync, transmettre_source_figee};
/// Pilotes des périphériques (configuration, transports, rendu ESC/POS).
pub use tilo_peripheriques as pilotes;
/// Écriture durable d'un fichier (temporaire, synchronisation, renommage).
pub use tilo_store_local::ecrire_durable;
/// Terminal de paiement intégré (abstraction, simulateur, protocole de démonstration).
pub use tilo_tpe as tpe;
