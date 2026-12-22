// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-store-local — stockage fiscal du poste de caisse (SQLite)
//!
//! Registre local **en ajout seul** du poste Tilo (MS § 3.7, § 6.2 ; ADR 0002 ; INA § 3.10–3.13) :
//! - fichier SQLite (`rusqlite`, SQLite embarqué), mode WAL, `synchronous = FULL`, verrou
//!   exclusif par défaut (D-INA-03), tables `STRICT`, `application_id` propre au mode ;
//! - migrations versionnées ([`schema`]) ; chaque table fiscale porte une paire de triggers qui
//!   refusent `UPDATE` et `DELETE` (LEG-INALT-01), même en SQL direct ; un trigger revérifie la
//!   contiguïté de la chaîne (INV-01, INV-02) ; signatures dans une table séparée ;
//! - allocation **sans trou** : la tête est relue dans une transaction `BEGIN IMMEDIATE`, le
//!   scellement (`tilo-fiscal`, signataires passés en paramètre) se fait sous ce verrou, puis
//!   l'insertion et la validation ; un échec annule tout et ne consomme aucun numéro (ADR 0002) ;
//! - lots atomiques ([`LotEcriture`]) : plusieurs enregistrements (opération et miroir JET,
//!   cascade de clôtures, enrôlement et premier enregistrement) dans une seule transaction,
//!   tout ou rien (CL § 6.3, INA § 6.3 règle 1) ;
//! - vérification d'intégrité au démarrage (`quick_check`, clés étrangères, empreinte du schéma,
//!   genèses, chaînes complètes avec double signature vérifiée par deux implémentations,
//!   cohérence des accusés) : une base altérée est **refusée** ([`ErreurStoreLocal::BaseAlteree`]) ;
//! - file d'envoi (outbox, [`FileEnvoi`]) : enregistrements non acquittés par ordre de `seq`, en
//!   lots bornés ; accusés du serveur en **ajout seul**, l'état « acquitté » se déduit par jointure ;
//! - mode formation : fichier distinct, `application_id` et mode inscrits dans la base, sources
//!   `F-*` seulement (INV-10, CLAUDE.md règle 4).
//!
//! - sauvegarde en ligne vérifiée et restauration sans recul ([`StoreLocal::sauvegarder`],
//!   [`restaurer`], F-ADM-04) ;
//! - export de contrôle ([`StoreLocal::exporter_controle`]) au format d'entrée de `tilo-verify`.
//!
//! - liens d'encaissement ([`StoreLocal::encaissement`], F-ENC-16) : référence d'exploitation →
//!   ticket, non fiscaux, écrits dans la transaction du ticket ;
//! - vérification d'intégrité par tranches ([`StoreLocal::preparer_verification`]) : le calcul
//!   se fait sans retenir la base.
//!
//! Aucune fonction de modification ni de suppression n'existe, par construction.

mod consultation;
mod depot;
mod encaissements;
mod erreurs;
mod export;
mod fichiers;
mod lot;
mod outbox;
mod referentiel;
mod sauvegarde;
pub mod schema;
mod verification;

pub use consultation::{FiltreConsultation, LIMITE_MAX_CONSULTATION};
pub use depot::{
    Enrolement, Metadonnees, OptionsOuverture, SourcePrecedente, StoreLocal, nom_fichier,
};
pub use erreurs::{Alteration, ErreurStoreLocal};
pub use export::{ComplementsExport, ResumeExport};
pub use fichiers::{ecrire_durable, renommer_durable, synchroniser_repertoire};
pub use lot::LotEcriture;
pub use outbox::{AccuseReception, BornesLot, FileEnvoi, LotSortant, ResultatAccuse};
pub use referentiel::{
    ApplicationCache, CacheReferentiel, CleVersionCache, ErreurCacheReferentiel, JeuCache,
};
pub use sauvegarde::{
    RapportRestauration, RapportSauvegarde, SauvegardeAVerifier, TeteSource, restaurer,
    restaurer_avec, verifier_fichier,
};
pub use verification::{Tranche, VerificationEnCours};
