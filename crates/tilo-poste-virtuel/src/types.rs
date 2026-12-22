// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clés, réglages, demandes et erreurs du poste virtuel.

use tilo_carte::fuseau::Fuseau;
use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::cloture::Exercice;
use tilo_fiscal::jet::{RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::paiement::{CarteMasquee, PhaseTentative, SensPaiement, TerminalRef};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::RefDocument;
use tilo_store_pg::ErreurDepot;

/// Source `WEB-<site>` et ses deux clés, distinctes de celles du serveur (ADR 0001).
pub struct ClesPosteVirtuel {
    /// Source.
    pub source: SourceId,
    /// Clé ML-DSA-87.
    pub pq: SignataireMlDsa87,
    /// Clé ECDSA P-384.
    pub cl: SignataireEcdsaP384,
}

impl ClesPosteVirtuel {
    pub(crate) fn signataires(&self) -> [&dyn Signataire; 2] {
        [&self.pq, &self.cl]
    }
}

impl core::fmt::Debug for ClesPosteVirtuel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ClesPosteVirtuel")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// Réglages d'exploitation du poste virtuel.
#[derive(Clone, Debug)]
pub struct ReglagesPosteVirtuel {
    /// Libellé recopié sur les tickets.
    pub libelle: String,
    /// Fuseau du site ; la journée commerciale est la date locale (coupure à minuit).
    pub fuseau: Fuseau,
    /// Exercices qui suivent celui des paramètres du moteur, ouverts après la clôture annuelle.
    pub exercices_suivants: Vec<Exercice>,
    /// Prestataire de paiement, recopié dans chaque tentative.
    pub prestataire: TerminalRef,
    /// Version logicielle (CLAUDE.md règle 10).
    pub version: VersionLogicielle,
    /// Référence de la justification de cette version, si elle est connue.
    pub justification_version: Option<String>,
}

/// Tentative de paiement ouverte auprès du prestataire et déjà scellée (`INITIEE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaiementInitie {
    /// Identifiant de transaction : clé d'idempotence auprès du prestataire.
    pub transaction_id: String,
    /// Commande.
    pub commande_id: String,
    /// Débit ou remboursement.
    pub sens: SensPaiement,
    /// Montant (centimes).
    pub montant: i64,
    /// Référence scellée de la tentative.
    pub tentative: RefDocument,
    /// Dernière phase scellée.
    pub phase: PhaseTentative,
    /// Journée commerciale de la tentative, dont elle retient la clôture.
    pub journee: DateMetier,
}

impl PaiementInitie {
    /// Référence à porter par le règlement du ticket : même forme que les postes de caisse.
    #[must_use]
    pub fn reference_reglement(&self, autorisation: &str) -> String {
        format!("AUT:{autorisation} TENT:{}", self.tentative.numero)
    }
}

/// Issue d'un paiement rapportée par le prestataire. Jamais de numéro de carte (TECH-PAI-01).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuePaiement {
    /// Transaction concernée.
    pub transaction_id: String,
    /// Phase (toute phase sauf `INITIEE`).
    pub phase: PhaseTentative,
    /// Montant rapporté par le prestataire (centimes).
    pub montant: i64,
    /// Numéro d'autorisation, obligatoire pour `ACCEPTEE`.
    pub autorisation: Option<String>,
    /// Code réponse.
    pub code_reponse: Option<String>,
    /// Motif, obligatoire pour `ABANDONNEE` et `INCONNUE`.
    pub motif: Option<String>,
    /// Données non sensibles de la carte.
    pub carte: Option<CarteMasquee>,
}

/// Ticket remis en ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketRemis {
    /// Numéro.
    pub numero: String,
    /// Texte à chasse fixe, rendu depuis le canon scellé.
    pub texte: String,
    /// Rang du duplicata ; `None` : original.
    pub duplicata: Option<u32>,
}

/// Annulation demandée par un responsable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeAnnulation {
    /// Code du motif.
    pub motif_code: String,
    /// Texte du motif.
    pub motif: String,
    /// Auteur (pseudonyme et nom affiché).
    pub auteur: RefOperateur,
}

/// Erreurs du poste virtuel.
#[derive(Debug, thiserror::Error)]
pub enum ErreurPosteVirtuel {
    /// Registre.
    #[error(transparent)]
    Depot(#[from] ErreurDepot),
    /// Refus fiscal (période close, cumul des corrections, clôture…).
    #[error("refus fiscal : {0}")]
    Fiscal(#[from] tilo_scellement::Erreur),
    /// Événement du JET invalide.
    #[error("JET : {0}")]
    Jet(#[from] tilo_fiscal::jet::ErreurJet),
    /// Publication du catalogue refusée.
    #[error("catalogue : {0}")]
    Referentiel(#[from] tilo_fiscal::referentiel::ErreurReferentiel),
    /// Demande incohérente avec la commande, ou réglage invalide.
    #[error("{0}")]
    Metier(String),
    /// Donnée relue illisible.
    #[error("donnée incohérente : {0}")]
    Donnee(String),
    /// Commande inconnue sur ce site.
    #[error("commande {0} inconnue")]
    CommandeInconnue(String),
    /// Transaction inconnue pour cette commande.
    #[error("transaction {0} inconnue")]
    PaiementInconnu(String),
    /// Montant rapporté différent du montant demandé : rien n'est scellé, alerter.
    #[error("montant payé {recu} différent du montant attendu {attendu} (centimes)")]
    MontantDifferent {
        /// Montant de la commande.
        attendu: i64,
        /// Montant rapporté.
        recu: i64,
    },
    /// Second paiement accepté d'une commande déjà vendue : son acceptation est scellée, aucun
    /// second ticket n'est émis, il est à rembourser.
    #[error("commande déjà vendue (ticket {}) : transaction {transaction_id} à rembourser", ticket.numero)]
    PaiementEnDouble {
        /// Ticket de la vente.
        ticket: Box<RefTicketDto>,
        /// Transaction en trop.
        transaction_id: String,
    },
    /// Commande sans ticket en ligne à remettre.
    #[error("commande sans ticket en ligne")]
    TicketAbsent,
    /// Original et duplicata déjà remis : un autre duplicata exige un responsable (D-INA-06).
    #[error("ticket {0} déjà dupliqué : nouveau duplicata par un responsable seulement")]
    DuplicataResponsable(String),
    /// Mise en page du ticket.
    #[error("mise en page : {0}")]
    Rendu(#[from] tilo_peripheriques::ErreurPeripherique),
    /// Journée hors des exercices réglés : aucun paiement n'est ouvert et aucune vente n'est
    /// scellée tant que l'exercice qui la contient manque aux réglages (D-CLO-08).
    #[error("exercice à régler : {0}")]
    ExerciceNonRegle(String),
    /// Clôture d'une journée passée différée : ces paiements n'ont pas encore d'issue. Demander
    /// leur état au prestataire, sceller leur issue, puis recommencer.
    #[error("clôture du {journee} différée : paiements sans issue ({})", transactions.join(", "))]
    ClotureDifferee {
        /// Journée à clore.
        journee: String,
        /// Transactions sans issue.
        transactions: Vec<String>,
    },
}
