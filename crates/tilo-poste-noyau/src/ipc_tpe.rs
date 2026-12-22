// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Types IPC du paiement par carte au TPE intégré (F-PAI-04, D-INT-01) : intentions transmises
//! par l'IHM et vues calculées par Rust. Montants en centimes entiers ; aucune donnée de carte
//! sensible (TECH-PAI-01 : quatre derniers chiffres au plus, dans les lignes du ticket CB).

use serde::{Deserialize, Serialize};

/// Action demandée au TPE intégré (requête `TPE` du noyau).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "action", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActionTpe {
    /// État du terminal et tentatives à traiter (en suspens, acceptées non utilisées).
    Etat,
    /// Présente un montant au TPE et attend le résultat (tentative `INITIEE` scellée avant).
    Payer {
        /// Montant en centimes (> 0).
        montant: i64,
        /// Moyen électronique (`CB` par défaut).
        #[serde(default)]
        moyen: Option<String>,
        /// Toujours refusé s'il est vrai : un crédit n'est émis que par l'annulation ou le
        /// retour d'un ticket (INA § 4.3 règle 11).
        #[serde(default)]
        remboursement: bool,
    },
    /// Interroge le TPE pour chaque tentative restée sans issue (réconciliation, MS § 6.4).
    Reconcilier,
    /// Clôt une tentative sans issue comme `INCONNUE` (TPE définitivement muet), avec motif.
    ForcerInconnue {
        /// Transaction.
        transaction_id: String,
        /// Motif (obligatoire).
        motif: String,
        /// Accord d'un responsable, exigé pour un caissier : le client a peut-être été débité
        /// et le panier redevient encaissable par un autre moyen (F-SEC-04).
        #[serde(default)]
        responsable: Option<crate::ipc::AutorisationDto>,
    },
    /// Annule au TPE une transaction acceptée et non utilisée dans un ticket.
    Annuler {
        /// Transaction.
        transaction_id: String,
    },
}

/// Terminal configuré.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTerminal {
    /// TPE intégré branché (sinon : TPE autonome, D-TPE-01, règlement CB saisi).
    pub integre: bool,
    /// Code du terminal utilisé dans le mode courant.
    #[serde(default)]
    pub code: Option<String>,
    /// Protocole (`SIMULE`, `TILO_SIM`, `CAISSE_AP`…).
    #[serde(default)]
    pub protocole: Option<String>,
    /// Terminal de test (formation, démonstration) : aucun débit réel.
    pub mode_test: bool,
}

/// Issue d'un paiement par carte vue par l'IHM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatutPaiementCarte {
    /// Accepté : ajouter le règlement avec `reference_reglement`.
    Accepte,
    /// Refusé par le TPE ou l'émetteur.
    Refuse,
    /// Annulé (client, opérateur).
    Annule,
    /// Abandonné : montant jamais présenté, aucun débit.
    Abandonne,
    /// Issue incertaine : reprise (réconciliation) obligatoire avant tout nouvel essai.
    Incertain,
}

/// Résultat d'un paiement, d'une réconciliation ou d'une annulation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VuePaiementCarte {
    /// Issue.
    pub statut: StatutPaiementCarte,
    /// Transaction (clé d'idempotence auprès du TPE).
    pub transaction_id: String,
    /// Numéro de la tentative initiale scellée (`<source>-T<n>`).
    pub tentative: String,
    /// Montant en centimes.
    pub montant: i64,
    /// Moyen.
    pub moyen: String,
    /// Numéro d'autorisation (accepté).
    #[serde(default)]
    pub autorisation: Option<String>,
    /// Référence à reporter dans le règlement (`ref_externe`) : `AUT:<autorisation>
    /// TENT:<tentative>`.
    #[serde(default)]
    pub reference_reglement: Option<String>,
    /// Message affiché (refus, motif, conduite à tenir).
    pub message: String,
    /// Lignes du ticket CB (PAN masqué, quatre derniers chiffres au plus).
    #[serde(default)]
    pub ticket_cb: Vec<String>,
}

/// Tentative à traiter (en suspens ou acceptée non utilisée).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTentativeCarte {
    /// Transaction.
    pub transaction_id: String,
    /// Numéro de la tentative initiale.
    pub tentative: String,
    /// Dernière phase scellée (`INITIEE` : en suspens, réconciliation obligatoire).
    pub phase: String,
    /// Montant en centimes.
    pub montant: i64,
    /// Moyen.
    pub moyen: String,
    /// `DEBIT` ou `REMBOURSEMENT`.
    pub sens: String,
    /// Panier concerné.
    #[serde(default)]
    pub commande: Option<String>,
    /// Numéro d'autorisation (acceptée).
    #[serde(default)]
    pub autorisation: Option<String>,
    /// Référence de règlement (acceptée).
    #[serde(default)]
    pub reference_reglement: Option<String>,
}

/// Réponse de la requête `TPE`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTpe {
    /// Terminal.
    pub terminal: VueTerminal,
    /// Résultat de l'action (paiement, annulation), le cas échéant.
    #[serde(default)]
    pub paiement: Option<VuePaiementCarte>,
    /// Résultats d'une réconciliation.
    #[serde(default)]
    pub reconciliations: Vec<VuePaiementCarte>,
    /// Tentatives à traiter dans le mode courant.
    pub tentatives: Vec<VueTentativeCarte>,
}
