// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Index des exports de contrôle déclenchés depuis le back-office ou le serveur MCP (schéma
//! `backoffice`, aucune donnée fiscale) : demandeur, répertoire, volumes et référence de
//! l'enregistrement fiscal `EXPORT` qui atteste l'export (F-FIS-13, INA § 6.4.11). Cette table
//! **ne fait pas preuve** : la preuve est l'enregistrement `EXPORT` chaîné et doublement signé de
//! la chaîne serveur et son miroir JET.

use laravel::model::model;
use laravel::time::Timestamp;

/// Export de contrôle écrit sur le serveur.
#[model(table = "exports_controle")]
pub struct ExportControle {
    /// Clé.
    pub id: u64,
    /// Compte demandeur.
    pub compte_id: u64,
    /// Identifiant du demandeur au moment de l'export.
    pub demandeur: String,
    /// Nom du répertoire d'export (sous `TILO_EXPORTS_REPERTOIRE`).
    pub nom: String,
    /// Finalité (`CONTROLE`).
    pub finalite: String,
    /// Sources exportées.
    pub sources: i64,
    /// Enregistrements exportés (JET compris).
    pub enregistrements: i64,
    /// Jeux de référentiel exportés.
    pub jeux: i64,
    /// Clés publiques du trousseau.
    pub cles: i64,
    /// Source de l'enregistrement `EXPORT` (vide pour un export antérieur à l'attestation).
    pub export_source: Option<String>,
    /// Position de l'enregistrement `EXPORT` dans cette source.
    pub export_seq: Option<i64>,
    /// Création.
    pub created_at: Timestamp,
    /// Dernière modification.
    pub updated_at: Timestamp,
}
