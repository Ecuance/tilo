// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs typées du stockage local.

use tilo_fiscal::chaine::{ErreurScellement, RapportVerification};

/// Nature d'une altération détectée dans la base (INA § 3.13) : la caisse passe à l'état
/// `BLOQUE` et l'anomalie est inscrite au JET `ANOMALIE_INTEGRITE` par l'appelant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alteration {
    /// Schéma (tables, triggers, index, vues) différent de celui attendu (trigger supprimé…).
    Schema(String),
    /// `quick_check` ou `foreign_key_check` en échec.
    ControleSqlite(String),
    /// Genèse stockée différente de la genèse recalculée.
    Genese {
        /// Source concernée.
        source_id: String,
    },
    /// Clé publique dont l'identifiant ne correspond pas à son SPKI.
    Cle(String),
    /// Chaîne d'une source invalide (rapport de `tilo_fiscal::chaine::verifier_chaine`).
    Chaine {
        /// Source concernée.
        source_id: String,
        /// Rapport complet (anomalies typées et invariants violés).
        rapport: Box<RapportVerification>,
    },
    /// Accusé de réception incohérent avec la chaîne locale (recul, divergence).
    Accuse(String),
}

impl core::fmt::Display for Alteration {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Alteration::Schema(d) => write!(f, "schéma altéré : {d}"),
            Alteration::ControleSqlite(d) => write!(f, "contrôle SQLite en échec : {d}"),
            Alteration::Genese { source_id } => write!(f, "genèse altérée (source {source_id})"),
            Alteration::Cle(d) => write!(f, "clé publique altérée : {d}"),
            Alteration::Chaine { source_id, rapport } => write!(
                f,
                "chaîne altérée (source {source_id}) : {} anomalie(s)",
                rapport.anomalies.len()
            ),
            Alteration::Accuse(d) => write!(f, "accusé incohérent : {d}"),
        }
    }
}

/// Erreurs du stockage local.
#[derive(Debug, thiserror::Error)]
pub enum ErreurStoreLocal {
    /// Erreur SQLite (dont un refus de trigger : ajout seul, contiguïté, mode).
    #[error("SQLite : {0}")]
    Sql(#[from] rusqlite::Error),
    /// Le fichier n'est pas une base Tilo (`application_id` inconnu).
    #[error("fichier non reconnu (application_id {trouve:#x}, attendu {attendu:#x})")]
    FichierEtranger {
        /// Valeur lue.
        trouve: i32,
        /// Valeur attendue.
        attendu: i32,
    },
    /// Base réelle ouverte en formation, ou l'inverse (INV-10).
    #[error("base en mode {base}, ouverture demandée en mode {demande}")]
    ModeIncompatible {
        /// Mode de la base.
        base: &'static str,
        /// Mode demandé.
        demande: &'static str,
    },
    /// Schéma plus récent que le logiciel (retour arrière de version interdit).
    #[error("version de schéma {trouvee} postérieure à celle du logiciel ({prise_en_charge})")]
    SchemaFutur {
        /// Version lue.
        trouvee: i64,
        /// Dernière version connue.
        prise_en_charge: i64,
    },
    /// Base altérée : démarrage refusé (INA § 3.13, LEG-INALT-01).
    #[error("base altérée, démarrage refusé : {0}")]
    BaseAlteree(Alteration),
    /// Source absente de la base.
    #[error("source inconnue : {0}")]
    SourceInconnue(String),
    /// Source incompatible avec le mode de la base (INV-10).
    #[error("source {source_id} incompatible avec une base en mode {mode}")]
    SourceHorsMode {
        /// Source.
        source_id: String,
        /// Mode de la base.
        mode: &'static str,
    },
    /// Demande d'enrôlement invalide.
    #[error("enrôlement refusé : {0}")]
    Enrolement(String),
    /// Politique absente du registre.
    #[error("politique inconnue : {0}")]
    PolitiqueInconnue(String),
    /// Échec du scellement demandé par l'appelant (rien n'a été écrit).
    #[error("scellement : {0}")]
    Scellement(Box<dyn std::error::Error + Send + Sync>),
    /// L'enregistrement scellé ne prolonge pas la tête (rien n'a été écrit).
    #[error(transparent)]
    Chaine(#[from] ErreurScellement),
    /// Accusé de réception refusé (divergence, au-delà de la tête, conflit).
    #[error("accusé refusé : {0}")]
    AccuseRefuse(String),
    /// Lot d'écriture empoisonné par une erreur antérieure : il ne peut plus qu'être abandonné.
    #[error("lot d'écriture abandonné après une erreur : aucune écriture ne sera validée")]
    LotAbandonne,
    /// Donnée stockée illisible.
    #[error("donnée stockée illisible : {0}")]
    Donnee(String),
    /// Écriture de l'export de contrôle impossible (fichier existant, disque…).
    #[error("export de contrôle : {0}")]
    Export(String),
    /// Sauvegarde ou restauration refusée (copie non vérifiée, recul, divergence, F-ADM-04).
    #[error("sauvegarde : {0}")]
    Sauvegarde(String),
}

pub(crate) fn donnee(detail: impl ToString) -> ErreurStoreLocal {
    ErreurStoreLocal::Donnee(detail.to_string())
}
