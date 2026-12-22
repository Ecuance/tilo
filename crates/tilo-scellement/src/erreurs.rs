// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs typées du pont métier → fiscal.

use tilo_fiscal::chaine::ErreurScellement;
use tilo_fiscal::cloture::{ErreurCloture, ErreurTotaux, IncoherenceCloture};
use tilo_fiscal::cumul::ErreurCumul;
use tilo_fiscal::paiement::ErreurPaiement;
use tilo_fiscal::schema::ErreurSchema;
use tilo_fiscal::session::ErreurSession;
use tilo_fiscal::temps::{DateMetier, ErreurTemps};
use tilo_fiscal::ticket::ErreurTicket;

/// Erreurs de conversion, de scellement et de clôture.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Erreur {
    /// Le ticket métier ne peut pas être converti (contexte incohérent).
    #[error("conversion impossible ({invariant}) : {detail}")]
    Conversion {
        /// Exigence concernée.
        invariant: &'static str,
        /// Détail.
        detail: String,
    },
    /// Canon `TICKET` refusé.
    #[error(transparent)]
    Ticket(#[from] ErreurTicket),
    /// Canon `CLOTURE` refusé.
    #[error(transparent)]
    Cloture(#[from] ErreurCloture),
    /// Moteur de totaux.
    #[error(transparent)]
    Totaux(#[from] ErreurTotaux),
    /// Canon de session refusé ou suivi des espèces incohérent (INV-CLO-14).
    #[error(transparent)]
    Session(#[from] ErreurSession),
    /// Canon de tentative de paiement refusé.
    #[error(transparent)]
    Paiement(#[from] ErreurPaiement),
    /// Correction refusée par le cumul sur l'original (INV-INALT-06).
    #[error(transparent)]
    Cumul(#[from] ErreurCumul),
    /// Z demandé alors qu'une session est ouverte : sceller d'abord sa fermeture (motif `Z`).
    #[error("session de caisse ouverte : la fermer (fermeture forcée, motif Z) avant le Z")]
    SessionOuverte,
    /// Fermeture demandée sans session ouverte.
    #[error("aucune session de caisse ouverte")]
    AucuneSessionOuverte,
    /// Schéma ou dépassement.
    #[error(transparent)]
    Schema(#[from] ErreurSchema),
    /// Date invalide.
    #[error(transparent)]
    Temps(#[from] ErreurTemps),
    /// Chaînage.
    #[error(transparent)]
    Scellement(#[from] ErreurScellement),
    /// Écriture datée d'une période close (LEG-CLOT-05, INV-CLO-12).
    #[error("journée {date} dans une période close (clôturée jusqu'au {close})")]
    PeriodeClose {
        /// Date demandée.
        date: String,
        /// Dernier jour clos.
        close: String,
    },
    /// Une clôture inférieure manque (LEG-CLOT-01).
    #[error("clôture inférieure manquante : {0}")]
    InferieureManquante(String),
    /// Aucun enregistrement à couvrir.
    #[error("aucune activité depuis la dernière clôture")]
    AucuneActivite,
    /// Un ticket de l'intervalle n'appartient pas à la journée clôturée.
    #[error("ticket du {ticket} dans le Z du {z} : clôturer d'abord la journée en retard")]
    JourneeEnRetard {
        /// Date du ticket.
        ticket: String,
        /// Date du Z demandé.
        z: String,
    },
    /// M ou A demandée alors que des opérations (tickets, sessions, mouvements…) postérieures au
    /// dernier Z ne sont couvertes par aucun Z : le Z de leur journée doit être émis d'abord
    /// (LEG-CLOT-01). Les événements JET, impressions et clôtures intercalés sont admis.
    #[error(
        "des opérations postérieures au dernier Z ne sont pas encore clôturées : Z requis avant la clôture M / A"
    )]
    CascadeNonImmediate,
    /// Mode de la source incompatible avec le moteur (CLAUDE.md règle 4).
    #[error("mode incompatible : source {0}")]
    ModeIncompatible(String),
    /// Enregistrement d'une autre source ou hors séquence.
    #[error("enregistrement hors séquence ou d'une autre source : {0}")]
    HorsSequence(String),
    /// L'état de chaîne ne correspond pas aux enregistrements observés.
    #[error("état de chaîne désynchronisé du moteur de clôture")]
    ChaineDesynchronisee,
    /// Auto-vérification de la clôture produite en échec (aucune clôture n'est rendue).
    #[error("auto-vérification de la clôture en échec : {0:?}")]
    Invariant(Vec<IncoherenceCloture>),
    /// Ticket d'origine non reconstructible à l'identique : aucune correction n'est déduite.
    #[error("reconstruction du ticket d'origine impossible : {0}")]
    Reconstruction(String),
}

pub(crate) fn periode_close(date: DateMetier, close: DateMetier) -> Erreur {
    Erreur::PeriodeClose {
        date: date.en_texte(),
        close: close.en_texte(),
    }
}
