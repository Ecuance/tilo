// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs typées du noyau du poste (`thiserror`) et leur forme sérialisable pour l'IPC.

use serde::{Deserialize, Serialize};
use tilo_store_local::ErreurStoreLocal;

/// Erreur du service applicatif du poste.
#[derive(Debug, thiserror::Error)]
pub enum ErreurNoyau {
    /// Base fiscale altérée : **refus de démarrer** (INA § 3.13, LEG-INALT-01).
    #[error("base fiscale altérée, démarrage refusé : {0}")]
    BaseAlteree(#[source] ErreurStoreLocal),
    /// Erreur du stockage local.
    #[error("stockage local : {0}")]
    Stockage(#[source] ErreurStoreLocal),
    /// Refus fiscal (période close, cumul des corrections, session, invariant…).
    #[error("refus fiscal : {0}")]
    Fiscal(#[source] tilo_scellement::Erreur),
    /// Événement du JET invalide (INV-INALT-08).
    #[error("JET : {0}")]
    Jet(#[from] tilo_fiscal::jet::ErreurJet),
    /// Refus du modèle métier (panier, remise, règlement, retour…).
    #[error("refus métier : {0}")]
    Metier(String),
    /// Données lues incohérentes (canon illisible, référence invalide).
    #[error("donnée incohérente : {0}")]
    Donnee(String),
    /// Aucun opérateur connecté.
    #[error("aucun opérateur connecté")]
    NonConnecte,
    /// Authentification refusée (le PIN n'est jamais journalisé).
    #[error("authentification refusée")]
    AuthentificationRefusee,
    /// Compte verrouillé après des échecs répétés (F-SEC-02, D-INA-06).
    #[error("compte verrouillé après plusieurs échecs : réessayer dans {reste_s} s")]
    CompteVerrouille {
        /// Secondes restantes.
        reste_s: u64,
    },
    /// Restauration dont rien ne permet d'exclure un recul de la numérotation (TECH-NUM-01).
    #[error(
        "aucun état antérieur connu (ni base lisible, ni accusé du serveur) : des tickets déjà \
         émis peuvent manquer à la sauvegarde ; l'accord explicite d'un responsable est exigé"
    )]
    PlancherInconnu,
    /// Source figée après une restauration ou la perte de sa base : consultable, jamais remise en
    /// service, pour ne réutiliser aucun numéro (ADR 0002, D-INA-10).
    #[error(
        "source {source_id} figée : {detail}. Ses tickets restent consultables ; la vente ne reprend \
         que sur une source successeur"
    )]
    SourceFigee {
        /// Source figée.
        source_id: String,
        /// Raison, ou source qui la remplace.
        detail: String,
    },
    /// Habilitation insuffisante.
    #[error("habilitation insuffisante : {0}")]
    Habilitation(String),
    /// Opération qui exige une session de caisse ouverte.
    #[error("aucune session de caisse ouverte")]
    SessionRequise,
    /// Panier vide ou absent.
    #[error("panier vide")]
    PanierVide,
    /// Opération interdite dans l'état courant.
    #[error("opération interdite : {0}")]
    Interdit(String),
    /// Document introuvable dans la chaîne du mode courant.
    #[error("document inconnu : {0}")]
    DocumentInconnu(String),
    /// Ticket d'origine impossible à reconstruire à l'identique depuis son canon.
    #[error("reconstruction du ticket d'origine impossible : {0}")]
    ReconstructionImpossible(String),
    /// Article inconnu ou non vendable.
    #[error("catalogue : {0}")]
    Catalogue(String),
    /// Horloge indisponible.
    #[error("horloge : {0}")]
    Horloge(String),
    /// Horloge du poste antérieure au dernier enregistrement de la chaîne (au-delà de la
    /// tolérance de la politique) : écriture refusée, caisse bloquée jusqu'à la remise à l'heure
    /// (INV-INALT-09, TECH-HORO-01). Jamais de correction automatique des dates.
    #[error(
        "horloge du poste reculée de {s} s par rapport au dernier enregistrement fiscal : caisse \
         bloquée jusqu'à la remise à l'heure ({r})",
        s = .0.recul_ms / 1000,
        r = .0
    )]
    HorlogeReculee(tilo_fiscal::chaine::chronologie::ReculHorloge),
    /// Configuration invalide.
    #[error("configuration : {0}")]
    Configuration(String),
    /// Le noyau a constaté une désynchronisation entre la base et l'état en mémoire après une
    /// écriture durable : il refuse toute nouvelle écriture jusqu'au redémarrage (qui revérifie).
    #[error("noyau bloqué, redémarrage requis : {0}")]
    Bloque(String),
    /// Verrou interne empoisonné.
    #[error("verrou interne empoisonné")]
    Verrou,
    /// Périphérique (imprimante, tiroir) en échec ; l'échec est tracé dans la chaîne quand il
    /// concerne une remise (INA § 8.3).
    #[error("périphérique : {0}")]
    Peripherique(String),
    /// Envoi au serveur d'une source figée en échec ; rien n'est perdu, il peut être relancé.
    #[error("envoi au serveur : {0}")]
    Synchronisation(String),
}

impl From<tilo_scellement::Erreur> for ErreurNoyau {
    fn from(e: tilo_scellement::Erreur) -> Self {
        match e {
            tilo_scellement::Erreur::Reconstruction(d) => ErreurNoyau::ReconstructionImpossible(d),
            e => ErreurNoyau::Fiscal(e),
        }
    }
}

impl ErreurNoyau {
    /// Traduit une erreur du stockage : altération → [`ErreurNoyau::BaseAlteree`] ; erreur de
    /// scellement levée par le noyau lui-même → erreur d'origine.
    pub(crate) fn depuis_store(e: ErreurStoreLocal) -> Self {
        match e {
            ErreurStoreLocal::BaseAlteree(_) => ErreurNoyau::BaseAlteree(e),
            ErreurStoreLocal::Scellement(b) => match b.downcast::<ErreurNoyau>() {
                Ok(interne) => *interne,
                Err(autre) => ErreurNoyau::Stockage(ErreurStoreLocal::Scellement(autre)),
            },
            autre => ErreurNoyau::Stockage(autre),
        }
    }

    /// Code stable pour l'IHM.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            ErreurNoyau::BaseAlteree(_) => "BASE_ALTEREE",
            ErreurNoyau::Stockage(_) => "STOCKAGE",
            ErreurNoyau::Fiscal(_) => "REFUS_FISCAL",
            ErreurNoyau::Jet(_) => "JET",
            ErreurNoyau::Metier(_) => "REFUS_METIER",
            ErreurNoyau::Donnee(_) => "DONNEE",
            ErreurNoyau::NonConnecte => "NON_CONNECTE",
            ErreurNoyau::AuthentificationRefusee => "AUTHENTIFICATION_REFUSEE",
            ErreurNoyau::CompteVerrouille { .. } => "COMPTE_VERROUILLE",
            ErreurNoyau::PlancherInconnu => "PLANCHER_INCONNU",
            ErreurNoyau::SourceFigee { .. } => "SOURCE_FIGEE",
            ErreurNoyau::Habilitation(_) => "HABILITATION",
            ErreurNoyau::SessionRequise => "SESSION_REQUISE",
            ErreurNoyau::PanierVide => "PANIER_VIDE",
            ErreurNoyau::Interdit(_) => "INTERDIT",
            ErreurNoyau::DocumentInconnu(_) => "DOCUMENT_INCONNU",
            ErreurNoyau::ReconstructionImpossible(_) => "RECONSTRUCTION_IMPOSSIBLE",
            ErreurNoyau::Catalogue(_) => "CATALOGUE",
            ErreurNoyau::Horloge(_) => "HORLOGE",
            ErreurNoyau::HorlogeReculee(_) => "HORLOGE_RECULEE",
            ErreurNoyau::Configuration(_) => "CONFIGURATION",
            ErreurNoyau::Bloque(_) => "BLOQUE",
            ErreurNoyau::Verrou => "VERROU",
            ErreurNoyau::Peripherique(_) => "PERIPHERIQUE",
            ErreurNoyau::Synchronisation(_) => "SYNCHRONISATION",
        }
    }
}

/// Raccourci : erreur métier depuis une erreur de `tilo-domain`.
pub(crate) fn metier(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Metier(e.to_string())
}

/// Raccourci : donnée incohérente.
pub(crate) fn donnee(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Donnee(e.to_string())
}

/// Erreur transmise à l'IHM : code stable + message français.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ErreurIpc {
    /// Code stable (`BASE_ALTEREE`, `REFUS_FISCAL`, `SESSION_REQUISE`…).
    pub code: String,
    /// Message lisible (français).
    pub message: String,
}

impl From<ErreurNoyau> for ErreurIpc {
    fn from(e: ErreurNoyau) -> Self {
        ErreurIpc {
            code: e.code().to_owned(),
            message: e.to_string(),
        }
    }
}
