//! Journal des exports de contrôle déclenchés depuis le back-office (schéma `backoffice`, aucune
//! donnée fiscale) : demandeur, répertoire et volumes. PROVISOIRE : l'enregistrement fiscal
//! `EXPORT` et son miroir JET (INA § 11.3, F-FIS-13) ne sont pas encore produits, faute de canon
//! `EXPORT` dans `tilo-fiscal` ; ce journal technique en tient lieu pour l'affichage.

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
    /// Création.
    pub created_at: Timestamp,
    /// Dernière modification.
    pub updated_at: Timestamp,
}
