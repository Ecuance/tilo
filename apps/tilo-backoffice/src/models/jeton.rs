// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Jeton de service d'un compte back-office (serveur MCP d'administration, D-MCP-01). Table du
//! schéma `backoffice` : aucune donnée fiscale, aucun secret en clair (empreinte Argon2id).

use laravel::model::model;
use laravel::time::Timestamp;

/// Jeton de service : authentifie un agent non interactif sous l'identité d'un compte, avec un
/// rôle plafond (les droits effectifs sont l'intersection des droits du compte et du rôle).
#[model(table = "jetons_service")]
pub struct JetonService {
    /// Clé.
    pub id: u64,
    /// Compte dont le jeton porte l'identité.
    pub compte_id: u64,
    /// Préfixe public (`tilo_mcp_<prefixe>_<secret>`), unique.
    pub prefixe: String,
    /// Libellé (usage du jeton).
    pub libelle: String,
    /// Rôle plafond (`ADMIN`, `GESTIONNAIRE`, `COMPTABLE`, `CONTROLEUR`, `LECTEUR`).
    pub role: String,
    /// Empreinte Argon2id (PHC) du secret.
    #[serde(skip)]
    pub empreinte: String,
    /// Auteur de la création (identifiant ou `console`).
    pub cree_par: String,
    /// Expiration (aucune : jeton sans échéance).
    pub expire_le: Option<Timestamp>,
    /// Révocation (définitive).
    pub revoque_le: Option<Timestamp>,
    /// Création.
    pub created_at: Timestamp,
    /// Dernière modification.
    pub updated_at: Timestamp,
}
