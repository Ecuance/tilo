// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commandes passées par le client sur une **borne de commande à table** (F-RES-12, ADR 0005) :
//! types échangés entre la borne (`tilo-borne`), le serveur (`tilo-serveur`) et les postes de
//! l'établissement (`tilo-sync`, `tilo-poste-noyau`).
//!
//! Une commande à table **n'est pas** un enregistrement fiscal (INA § 4.1, TECH-RES-01) : aucun
//! justificatif n'est émis par la borne. Elle est conservée en ajout seul côté serveur et
//! **rattachée** au ticket scellé du poste qui l'encaisse (référence `{source_id, seq, numero,
//! hash}`, TECH-RES-02). Montants en centimes, quantités en millièmes : aucun flottant
//! (CLAUDE.md règle 9).

use serde::{Deserialize, Serialize};

/// Nombre maximal de lignes d'une commande à table (garde-fou d'exploitation).
pub const LIGNES_MAX_COMMANDE: usize = 60;

/// Mention affichée par la borne sur tout récapitulatif de commande (TECH-RES-01).
pub const MENTION_NON_JUSTIFICATIF: &str =
    "Récapitulatif de commande : NOTE NON VALANT TICKET (le justificatif est remis par la caisse)";

/// État d'une commande à table (suite d'événements en ajout seul ; l'état courant est le dernier).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatCommandeTable {
    /// Reçue par le serveur, pas encore prise en charge.
    Recue,
    /// Reprise dans le panier d'un poste.
    PriseEnCharge,
    /// En préparation (cuisine, bar).
    EnPreparation,
    /// Servie à table.
    Servie,
    /// Encaissée : le ticket fiscal du poste est cité (TECH-RES-02).
    Encaissee,
    /// Annulée par le personnel avant encaissement (aucun effet fiscal).
    Annulee,
}

impl EtatCommandeTable {
    /// Code stable (`RECUE`, `PRISE_EN_CHARGE`, …).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            EtatCommandeTable::Recue => "RECUE",
            EtatCommandeTable::PriseEnCharge => "PRISE_EN_CHARGE",
            EtatCommandeTable::EnPreparation => "EN_PREPARATION",
            EtatCommandeTable::Servie => "SERVIE",
            EtatCommandeTable::Encaissee => "ENCAISSEE",
            EtatCommandeTable::Annulee => "ANNULEE",
        }
    }

    /// État lu depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        [
            EtatCommandeTable::Recue,
            EtatCommandeTable::PriseEnCharge,
            EtatCommandeTable::EnPreparation,
            EtatCommandeTable::Servie,
            EtatCommandeTable::Encaissee,
            EtatCommandeTable::Annulee,
        ]
        .into_iter()
        .find(|e| e.code() == code)
    }

    /// État final : plus aucun événement n'est accepté.
    #[must_use]
    pub const fn est_final(self) -> bool {
        matches!(
            self,
            EtatCommandeTable::Encaissee | EtatCommandeTable::Annulee
        )
    }

    /// Transition permise (les états intermédiaires peuvent être sautés, jamais remontés ;
    /// rien après un état final).
    #[must_use]
    pub fn transition_permise(self, suivant: Self) -> bool {
        !self.est_final() && suivant > self
    }
}

/// Ligne demandée par la borne : article et quantité ; prix et taux sont **toujours** résolus
/// par le serveur (`tilo-domain`), jamais repris du navigateur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LigneDemandeeDto {
    /// Code article du référentiel publié.
    pub code_article: String,
    /// Quantité en millièmes (1 000 = une pièce).
    pub quantite_milli: i64,
}

/// Ligne d'une commande à table, calculée par `tilo-domain` sur le référentiel publié.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LigneCommandeTableDto {
    /// Code article.
    pub code_article: String,
    /// Libellé du référentiel.
    pub libelle: String,
    /// Quantité en millièmes.
    pub quantite_milli: i64,
    /// Prix unitaire TTC de la liste, en centimes, avant promotion : seul `total_ttc` est facturé.
    pub pu_ttc: i64,
    /// Total TTC de la ligne en centimes.
    pub total_ttc: i64,
    /// Taux de TVA en points de base (régime sur place).
    pub taux_bp: Option<u16>,
}

/// Référence au ticket fiscal qui a encaissé la commande (TECH-RES-02).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefTicketDto {
    /// Source émettrice (`P-<etab>-<poste>`).
    pub source_id: String,
    /// Position dans la chaîne.
    pub seq: u64,
    /// Numéro de document.
    pub numero: String,
    /// Empreinte SHA-512 (hex) de l'enregistrement scellé.
    pub hash: String,
}

/// Commande à table telle que conservée par le serveur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandeTableDto {
    /// Identifiant (UUID).
    pub commande_id: String,
    /// Numéro d'affichage, non fiscal (trous admis, modele-donnees-metier § 2.0).
    pub numero: i64,
    /// Établissement.
    pub etablissement: String,
    /// Table.
    pub table: String,
    /// Borne d'origine (UUID).
    pub borne_id: String,
    /// Lignes calculées.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total TTC indicatif en centimes (le ticket du poste fait foi).
    pub total_ttc: i64,
    /// Racine du jeu de référentiel utilisé pour le calcul (hex).
    pub jeu_hash: String,
    /// Réception (RFC 3339).
    pub recue_le: String,
    /// État courant.
    pub etat: EtatCommandeTable,
    /// Ticket d'encaissement, une fois encaissée.
    #[serde(default)]
    pub ticket: Option<RefTicketDto>,
    /// Poste (`P-<etab>-<poste>`) qui a pris la commande en charge et ne l'a pas rendue : lui seul
    /// l'encaisse (F-RES-12). Absent si elle est libre, ou d'un serveur antérieur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prise_par: Option<String>,
}

/// Nature d'une demande faite depuis la table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureDemandeTable {
    /// Appel du serveur.
    AppelServeur,
    /// Demande de l'addition (le justificatif provisoire est émis par le poste, LEG-DATA-03).
    Addition,
}

impl NatureDemandeTable {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            NatureDemandeTable::AppelServeur => "APPEL_SERVEUR",
            NatureDemandeTable::Addition => "ADDITION",
        }
    }

    /// Nature lue depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code {
            "APPEL_SERVEUR" => Some(NatureDemandeTable::AppelServeur),
            "ADDITION" => Some(NatureDemandeTable::Addition),
            _ => None,
        }
    }
}

/// Demande en attente de traitement par le personnel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeTableDto {
    /// Identifiant technique.
    pub demande_id: i64,
    /// Établissement.
    pub etablissement: String,
    /// Table.
    pub table: String,
    /// Nature.
    pub nature: NatureDemandeTable,
    /// Émission (RFC 3339).
    pub emise_le: String,
}

/// File servie aux postes de l'établissement : commandes non finales et demandes non traitées.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileCommandesTableDto {
    /// Commandes non encaissées ni annulées, par numéro croissant.
    pub commandes: Vec<CommandeTableDto>,
    /// Demandes non traitées, par ancienneté.
    pub demandes: Vec<DemandeTableDto>,
    /// Plan de salle courant de l'établissement (F-RES-01), transmis aux postes au même cycle ;
    /// absent si aucun plan n'a été défini.
    #[serde(default)]
    pub plan_salle: Option<crate::restauration::PlanSalleVersionDto>,
}

/// Changement d'état demandé par un poste.
///
/// Deux demandes portent sur la **prise** de la commande par le poste, sans jamais faire reculer
/// l'état de préparation : `PRISE_EN_CHARGE` la prend (refusée si un autre poste la tient) ;
/// `RECUE` la rend (admise du seul poste qui la tient).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangementEtatDto {
    /// Nouvel état.
    pub etat: EtatCommandeTable,
    /// Ticket d'encaissement (obligatoire pour `ENCAISSEE`, interdit sinon).
    #[serde(default)]
    pub ticket: Option<RefTicketDto>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn transitions_en_avant_seulement() {
        use EtatCommandeTable::*;
        assert!(Recue.transition_permise(PriseEnCharge));
        assert!(Recue.transition_permise(Encaissee));
        assert!(PriseEnCharge.transition_permise(Servie));
        assert!(!Servie.transition_permise(PriseEnCharge));
        assert!(!Encaissee.transition_permise(Annulee));
        assert!(!Annulee.transition_permise(Encaissee));
        assert!(!Recue.transition_permise(Recue));
        for e in [
            Recue,
            PriseEnCharge,
            EnPreparation,
            Servie,
            Encaissee,
            Annulee,
        ] {
            assert_eq!(EtatCommandeTable::depuis_code(e.code()), Some(e));
        }
    }

    #[test]
    fn json_stable() {
        let c = ChangementEtatDto {
            etat: EtatCommandeTable::PriseEnCharge,
            ticket: None,
        };
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"{"etat":"PRISE_EN_CHARGE","ticket":null}"#
        );
        assert_eq!(
            NatureDemandeTable::depuis_code("ADDITION"),
            Some(NatureDemandeTable::Addition)
        );
    }
}
