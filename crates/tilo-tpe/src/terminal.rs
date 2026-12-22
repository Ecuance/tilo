// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Abstraction du terminal de paiement (F-PAI-04) et types d'échange.
//!
//! Règles :
//! - une transaction est identifiée par la caisse (`transaction_id`, unique, choisie **avant**
//!   l'envoi et scellée dans la tentative `INITIEE`) : c'est la clé d'idempotence du TPE ;
//! - une erreur [`ErreurTpe::Injoignable`] garantit que **rien n'a été présenté** au TPE ; toute
//!   autre erreur après l'envoi laisse l'issue **incertaine** (interrogation obligatoire) ;
//! - les réponses ne contiennent **aucune donnée de carte sensible** (TECH-PAI-01) :
//!   [`ReponseTpe::assainir`] refuse toute réponse contenant un numéro de carte probable.

use serde::{Deserialize, Serialize};
use tilo_fiscal::paiement::{CarteMasquee, ModeLecture, contient_numero_carte};

/// Devise unique admise.
pub const DEVISE: &str = "EUR";

/// Sens de la transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SensTpe {
    /// Débit du client.
    Debit,
    /// Remboursement (crédit du client).
    Remboursement,
}

/// Demande envoyée au TPE.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemandeTpe {
    /// Identifiant de transaction de la caisse (clé d'idempotence).
    pub transaction_id: String,
    /// Sens.
    pub sens: SensTpe,
    /// Montant en centimes, strictement positif.
    pub montant: i64,
    /// Devise (`EUR`).
    pub devise: String,
    /// Numéro de caisse auprès du TPE.
    pub caisse: String,
}

impl DemandeTpe {
    /// Contrôles de forme avant envoi.
    pub fn valider(&self) -> Result<(), ErreurTpe> {
        let id_ok = (1..=64).contains(&self.transaction_id.len())
            && self
                .transaction_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !id_ok {
            return Err(ErreurTpe::Demande(
                "identifiant de transaction invalide".to_owned(),
            ));
        }
        if self.montant <= 0 || self.montant > tilo_fiscal::paiement::MONTANT_MAX_CENTIMES {
            return Err(ErreurTpe::Demande(format!(
                "montant {} centimes hors plage",
                self.montant
            )));
        }
        if self.devise != DEVISE {
            return Err(ErreurTpe::Demande(format!(
                "devise {} non admise",
                self.devise
            )));
        }
        Ok(())
    }
}

/// Mode de lecture de la carte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModeLectureTpe {
    /// Puce avec contact.
    Contact,
    /// Sans contact.
    SansContact,
    /// Piste.
    Piste,
    /// Saisie manuelle.
    Manuel,
}

impl From<ModeLectureTpe> for ModeLecture {
    fn from(m: ModeLectureTpe) -> Self {
        match m {
            ModeLectureTpe::Contact => ModeLecture::Contact,
            ModeLectureTpe::SansContact => ModeLecture::SansContact,
            ModeLectureTpe::Piste => ModeLecture::Piste,
            ModeLectureTpe::Manuel => ModeLecture::Manuel,
        }
    }
}

/// Données **non sensibles** de la carte rapportées par le TPE (TECH-PAI-01).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarteTpe {
    /// Marque ou réseau.
    #[serde(default)]
    pub marque: Option<String>,
    /// Quatre derniers chiffres du PAN.
    #[serde(default)]
    pub quatre_derniers: Option<String>,
    /// AID de l'application carte.
    #[serde(default)]
    pub aid: Option<String>,
    /// Mode de lecture.
    #[serde(default)]
    pub mode_lecture: Option<ModeLectureTpe>,
}

impl CarteTpe {
    /// Forme scellable (canon `PAIEMENT_TENTATIVE`).
    #[must_use]
    pub fn masquee(&self) -> CarteMasquee {
        CarteMasquee {
            marque: self.marque.clone(),
            quatre_derniers: self.quatre_derniers.clone(),
            aid: self.aid.clone(),
            mode_lecture: self.mode_lecture.map(Into::into),
        }
    }
}

/// Ticket CB (justificatif du TPE) : **données non sensibles seulement**.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketCb {
    /// Numéro d'autorisation.
    pub autorisation: String,
    /// Code réponse (`00` : acceptée).
    pub code_reponse: String,
    /// Montant en centimes.
    pub montant: i64,
    /// Carte (masquée).
    pub carte: CarteTpe,
    /// Lignes du ticket à imprimer (PAN masqué, jamais complet).
    pub lignes: Vec<String>,
}

/// Réponse définitive du TPE à une transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "issue", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReponseTpe {
    /// Acceptée.
    Acceptee {
        /// Ticket CB.
        ticket: TicketCb,
    },
    /// Refusée.
    Refusee {
        /// Code réponse (ex. `51` : provision insuffisante).
        code: String,
        /// Libellé affiché.
        libelle: String,
        /// Carte (masquée), si lue.
        #[serde(default)]
        carte: Option<CarteTpe>,
    },
    /// Annulée (client, opérateur, annulation d'une transaction acceptée).
    Annulee {
        /// Motif.
        motif: String,
    },
}

impl ReponseTpe {
    /// Contrôle TECH-PAI-01 : aucune donnée de carte sensible, quatre derniers chiffres
    /// seulement. Une réponse non conforme est **refusée** (jamais tronquée en silence).
    pub fn assainir(self) -> Result<Self, ErreurTpe> {
        let mut textes: Vec<&str> = Vec::new();
        let carte = match &self {
            ReponseTpe::Acceptee { ticket } => {
                textes.push(&ticket.autorisation);
                textes.push(&ticket.code_reponse);
                textes.extend(ticket.lignes.iter().map(String::as_str));
                Some(&ticket.carte)
            }
            ReponseTpe::Refusee {
                code,
                libelle,
                carte,
            } => {
                textes.push(code);
                textes.push(libelle);
                carte.as_ref()
            }
            ReponseTpe::Annulee { motif } => {
                textes.push(motif);
                None
            }
        };
        if textes.iter().any(|t| contient_numero_carte(t)) {
            return Err(ErreurTpe::DonneeSensible);
        }
        if let Some(c) = carte
            && c.masquee().valider().is_err()
        {
            return Err(ErreurTpe::DonneeSensible);
        }
        if let ReponseTpe::Acceptee { ticket } = &self
            && (ticket.autorisation.trim().is_empty() || ticket.autorisation.len() > 32)
        {
            return Err(ErreurTpe::Protocole(
                "numéro d'autorisation absent ou trop long".to_owned(),
            ));
        }
        Ok(self)
    }
}

/// État d'une transaction connu du TPE (interrogation après coupure).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "etat", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatTransaction {
    /// Le TPE ne connaît pas cette transaction : le montant n'a jamais été présenté.
    Inconnue,
    /// Transaction en cours sur le TPE (carte attendue).
    EnCours,
    /// Transaction terminée.
    Terminee {
        /// Réponse définitive.
        reponse: ReponseTpe,
    },
}

/// Description du terminal (citée dans chaque tentative scellée).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescriptionTerminal {
    /// Code du terminal (référentiel).
    pub code: String,
    /// Protocole (`SIMULE`, `TILO_SIM`, `CAISSE_AP`, `NEXO`).
    pub protocole: String,
    /// Terminal de test : aucun débit réel.
    pub mode_test: bool,
}

/// Erreurs de dialogue avec le TPE.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(
    tag = "erreur",
    content = "detail",
    rename_all = "SCREAMING_SNAKE_CASE"
)]
pub enum ErreurTpe {
    /// TPE injoignable **avant** l'envoi : rien n'a été présenté.
    #[error("TPE injoignable : {0}")]
    Injoignable(String),
    /// Coupure **après** l'envoi : issue incertaine, interrogation obligatoire.
    #[error("coupure de la liaison avec le TPE : {0}")]
    Coupure(String),
    /// Délai de réponse dépassé après l'envoi : issue incertaine.
    #[error("délai de réponse du TPE dépassé")]
    DelaiDepasse,
    /// TPE occupé par une autre transaction.
    #[error("TPE occupé")]
    Occupe,
    /// Message non conforme au protocole.
    #[error("réponse du TPE non conforme : {0}")]
    Protocole(String),
    /// Demande invalide (refusée avant envoi).
    #[error("demande invalide : {0}")]
    Demande(String),
    /// Transaction inconnue ou non annulable.
    #[error("transaction {0} inconnue ou non annulable")]
    NonAnnulable(String),
    /// Donnée de carte sensible dans la réponse (TECH-PAI-01).
    #[error("réponse du TPE refusée : donnée de carte sensible (TECH-PAI-01)")]
    DonneeSensible,
}

impl ErreurTpe {
    /// Vrai si l'erreur garantit que le montant n'a pas été présenté au TPE.
    #[must_use]
    pub const fn rien_presente(&self) -> bool {
        matches!(
            self,
            ErreurTpe::Injoignable(_) | ErreurTpe::Demande(_) | ErreurTpe::Occupe
        )
    }
}

/// Terminal de paiement : implémenté par le simulateur, le client TILO-TPE-SIM/1 et, après
/// achat de la spécification, l'adaptateur Caisse-AP (D-INT-01). Appels **bloquants**, bornés
/// par les délais de l'implémentation.
pub trait TerminalPaiement: Send + Sync {
    /// Description citée dans les tentatives.
    fn description(&self) -> DescriptionTerminal;

    /// Présente le montant et attend la réponse définitive.
    fn payer(&self, demande: &DemandeTpe) -> Result<ReponseTpe, ErreurTpe>;

    /// État d'une transaction (après coupure ou au redémarrage).
    fn interroger(&self, transaction_id: &str) -> Result<EtatTransaction, ErreurTpe>;

    /// Annule une transaction acceptée (avant remise en banque).
    fn annuler(&self, transaction_id: &str) -> Result<ReponseTpe, ErreurTpe>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(lignes: Vec<String>) -> ReponseTpe {
        ReponseTpe::Acceptee {
            ticket: TicketCb {
                autorisation: "A1B2C3".to_owned(),
                code_reponse: "00".to_owned(),
                montant: 1234,
                carte: CarteTpe {
                    marque: Some("CB".to_owned()),
                    quatre_derniers: Some("4242".to_owned()),
                    aid: None,
                    mode_lecture: Some(ModeLectureTpe::Contact),
                },
                lignes,
            },
        }
    }

    #[test]
    fn pan_complet_refuse() {
        // TECH-PAI-01 : un TPE qui renverrait le PAN complet est refusé.
        assert!(
            ticket(vec!["**** **** **** 4242".to_owned()])
                .assainir()
                .is_ok()
        );
        assert_eq!(
            ticket(vec!["4970 1012 3456 4242".to_owned()]).assainir(),
            Err(ErreurTpe::DonneeSensible)
        );
    }

    #[test]
    fn demande_controlee() {
        let mut d = DemandeTpe {
            transaction_id: "T-1".to_owned(),
            sens: SensTpe::Debit,
            montant: 100,
            devise: DEVISE.to_owned(),
            caisse: "01".to_owned(),
        };
        assert!(d.valider().is_ok());
        d.montant = 0;
        assert!(d.valider().is_err());
        d.montant = 1;
        d.transaction_id = "a b".to_owned();
        assert!(d.valider().is_err());
    }
}
