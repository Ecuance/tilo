//! Propositions de paramètres fiscaux en attente de validation par un second compte (double
//! validation, REF § 1.5 ; D-REF-16) et décisions associées, en ajout seul.

use laravel::model::model;
use laravel::time::Timestamp;

/// Proposition (versions de catalogue fiscales sérialisées, empreinte SHA-512 de leurs canons).
#[model]
pub struct Proposition {
    /// Clé.
    pub id: u64,
    /// Compte auteur.
    pub compte_id: u64,
    /// Identifiant de l'auteur (inscrit au JET).
    pub auteur: String,
    /// Nature (`CLASSE_FISCALE`, `TAUX_TVA`, `FICHIER`).
    pub nature: String,
    /// Résumé lisible.
    pub resume: String,
    /// Versions proposées (JSON `FichierCatalogue`).
    #[serde(skip)]
    pub versions: String,
    /// SHA-512 (hexadécimal) de la concaténation des empreintes des canons proposés.
    pub empreinte: String,
    /// Création.
    pub created_at: Timestamp,
    /// Modification (jamais : la proposition est figée).
    pub updated_at: Timestamp,
}

/// Décision sur une proposition (une seule par proposition).
#[model(table = "decisions_propositions")]
pub struct DecisionProposition {
    /// Clé.
    pub id: u64,
    /// Proposition.
    pub proposition_id: u64,
    /// Compte validateur.
    pub compte_id: u64,
    /// Identifiant du validateur.
    pub validateur: String,
    /// `VALIDEE` ou `REFUSEE`.
    pub decision: String,
    /// Motif (refus) ou bilan (validation).
    pub motif: Option<String>,
    /// Création.
    pub created_at: Timestamp,
    /// Modification.
    pub updated_at: Timestamp,
}
