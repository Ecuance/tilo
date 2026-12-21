// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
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
    /// Nature (`CLASSE_FISCALE`, `TAUX_TVA`, `REGLE_TVA`, `FICHIER`).
    pub nature: String,
    /// Lot (opération cohérente, par exemple « TVA restauration ») : une seule décision par
    /// lot (D-MCP-02) ; vide : lot de l'auteur et du jour.
    pub lot: Option<String>,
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
    /// Vrai pour une validation par mandat de l'agent (politique `AGENT_MANDATE`, D-MCP-02).
    pub mandat: Option<bool>,
    /// Chaîne serveur des JET `PARAM_FISCAL_MODIFIE` inscrits à la validation.
    pub jet_source: Option<String>,
    /// Premier JET inscrit (`seq`).
    pub jet_premier: Option<i64>,
    /// Dernier JET inscrit (`seq`).
    pub jet_dernier: Option<i64>,
    /// Création.
    pub created_at: Timestamp,
    /// Modification.
    pub updated_at: Timestamp,
}
