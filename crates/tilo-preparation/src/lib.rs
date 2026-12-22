// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Planning de préparation** (F-RES-07, F-WEB-03) : quoi faire, à quel poste et à partir de
//! quand, pour les commandes (caisse, borne, site) et le travail d'avance. Calcul pur : ni I/O, ni
//! horloge (l'instant est un paramètre), entiers seulement.
//!
//! [`travail`] construit les tâches, de la même façon pour l'écran de cuisine et pour les créneaux
//! du site ; [`planifier`] les place ; [`promesses_tenables`] dit quelles heures restent tenables.
//!
//! Rien n'est fiscal : aucun prix, aucun justificatif. Aucune mesure de performance individuelle
//! n'est calculée (données de salariés) : l'affectation d'une tâche ne sert qu'à l'afficher.

mod etat;
mod parametres;
mod planification;
pub mod travail;

pub use etat::EtatTache;
pub use parametres::{
    ARTICLES_MAX, CAPACITE_MAX, CapacitePoste, Capacites, DELAI_SANS_PROMESSE_S, DUREE_MAX_S,
    NOM_PREPARATEUR_MAX, ParametresPreparation, TempsPreparation, nom_preparateur,
};
pub use planification::{
    Planning, RESTE_MINIMAL_S, Tache, TachePlanifiee, planifier, promesses_tenables,
};

/// Erreur du planning de préparation (messages en français).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErreurPreparation {
    /// Capacité hors de 1 à [`CAPACITE_MAX`].
    #[error("poste {poste} : capacité de 1 à {CAPACITE_MAX} tâches de front, reçu {capacite}")]
    Capacite {
        /// Poste de préparation.
        poste: String,
        /// Valeur refusée.
        capacite: u16,
    },
    /// Temps nul ou supérieur à [`DUREE_MAX_S`].
    #[error("{objet} : temps de 1 seconde à 24 heures attendu")]
    Temps {
        /// Poste ou article.
        objet: String,
    },
    /// Code de poste, code article ou nombre d'articles refusé.
    #[error("paramètres de préparation : {0}")]
    Parametres(String),
    /// Prénom ou code de préparateur vide, trop long ou non imprimable.
    #[error("préparateur : prénom ou code de 1 à {NOM_PREPARATEUR_MAX} caractères")]
    Preparateur,
}
