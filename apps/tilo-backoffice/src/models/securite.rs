// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Second facteur des comptes back-office (D-REF-06) : clés WebAuthn (ES384 préférée, ES256
//! tolérée) et codes de secours.
//! Tables du schéma `backoffice` (aucune donnée fiscale).

use laravel::model::model;
use laravel::time::Timestamp;

/// Clé WebAuthn enrôlée (ES384 ou ES256, D-REF-06).
#[model(table = "cles_webauthn")]
pub struct CleWebauthn {
    /// Clé.
    pub id: u64,
    /// Compte.
    pub compte_id: u64,
    /// Poignée d'utilisateur WebAuthn du compte (aléatoire, 32 octets).
    #[serde(skip)]
    pub poignee: Vec<u8>,
    /// Identifiant de la clé chez l'authentificateur.
    #[serde(skip)]
    pub identifiant: Vec<u8>,
    /// Point public non compressé (P-384 ou P-256 selon `alg`).
    #[serde(skip)]
    pub cle_publique: Vec<u8>,
    /// Algorithme COSE (`-35` ES384, `-7` ES256).
    pub alg: i32,
    /// AAGUID (informatif, non vérifié).
    #[serde(skip)]
    pub aaguid: Vec<u8>,
    /// Nom donné par l'utilisateur.
    pub nom: String,
    /// Dernier compteur de signatures.
    pub compteur: i64,
    /// Vérification de l'utilisateur à l'enrôlement.
    pub uv: bool,
    /// Retrait (clé perdue ou volée) : elle n'ouvre plus rien, et la ligne reste.
    pub revoquee_le: Option<Timestamp>,
    /// Création.
    pub created_at: Timestamp,
    /// Dernière utilisation.
    pub updated_at: Timestamp,
}

/// Code de secours (usage unique).
#[model(table = "codes_secours")]
pub struct CodeSecours {
    /// Clé.
    pub id: u64,
    /// Compte.
    pub compte_id: u64,
    /// Repère en clair (premier groupe du code), pour ne vérifier qu'une empreinte.
    pub repere: String,
    /// Empreinte Argon2id (PHC) du code entier.
    #[serde(skip)]
    pub empreinte: String,
    /// Déjà utilisé.
    pub utilise: bool,
    /// Création.
    pub created_at: Timestamp,
    /// Utilisation.
    pub updated_at: Timestamp,
}
