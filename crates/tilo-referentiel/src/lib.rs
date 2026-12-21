// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-referentiel — jeu de catalogue Tilo (sans I/O)
//!
//! Sous-ensemble MVP du catalogue synchronisé du serveur vers le poste
//! (`docs/conception/schema-catalogue-prix.md` § 4 à § 7, D-CAT-20) :
//! - [`modele`] : versions du catalogue (catégories, classes fiscales, articles, séries de taux,
//!   matrice classe × régime × territoire, listes de prix `BASE` et d'établissement, séries de
//!   prix, promotions simples), forme canonique et `hash_contenu` (SHA-512) ;
//! - [`jeu`] : jeu identifié par la racine de Merkle de son manifeste (`tilo_fiscal::referentiel`),
//!   filtre d'un établissement (versions en vigueur et futures), reconstruction **vérifiée** d'un
//!   jeu reçu (I-CAT-25), bascules futures ;
//! - [`instantane`] : sélection dans le temps (bascules appliquées hors ligne), conversion en
//!   `tilo_domain::catalogue::InstantaneCatalogue` validé, résolution d'une ligne ;
//! - [`import`] : fichier JSON de catalogue (outil d'import du back-office minimal) ;
//! - [`edition`] : nouvelles versions saisies au back-office (chronologie des prix, prix de
//!   référence 30 jours des promotions annoncées, unicité des codes-barres).
//!
//! Crate propriétaire, sans I/O, partagée par le serveur (publication) et le poste
//! (vérification, application). Montants en centimes, quantités en millièmes, taux en points de
//! base : aucun flottant (CLAUDE.md règle 9).

pub mod edition;
pub mod erreurs;
pub mod exemple;
pub mod import;
pub mod instantane;
pub mod jeu;
pub mod modele;

pub use erreurs::ErreurCatalogue;
pub use instantane::{InstantaneCalcule, ParametresVente, Selection, etablissement_id};
pub use jeu::{CleVersion, JeuCatalogue, VersionScellee};
pub use modele::{Contenu, Domaine, VersionCatalogue};
