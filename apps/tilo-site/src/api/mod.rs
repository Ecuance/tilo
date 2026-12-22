// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Accès du site à `tilo-serveur` (`/v1/web/{site}/…`, contrat [`tilo_api_types::web`]).

mod cache;
mod factice;
mod http;

use std::pin::Pin;

use tilo_api_types::web::codes;
use tilo_api_types::web::{
    CarteSiteDto, CommandeCreeeDto, CommandeSuivieDto, CreneauxDto, DemandePanierDto,
    IssueSimuleeDto, NouvelleCommandeDto, PaiementAOuvrirDto, PanierCalculeDto, TicketEnLigneDto,
};

pub use cache::ApiCache;
pub use factice::ApiFactice;
pub use http::ApiHttp;

/// Taille maximale d'une notification relayée (celle que le serveur admet).
pub const TAILLE_MAX_NOTIFICATION: usize = 64 * 1024;

/// Erreur d'un appel au serveur.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErreurApi {
    /// Refus motivé du serveur.
    #[error("{code} : {motif}")]
    Refus {
        /// Code stable ([`tilo_api_types::web::codes`]).
        code: String,
        /// Motif en français.
        motif: String,
    },
    /// Aucune réponse exploitable : la demande a pu être traitée quand même.
    #[error("serveur injoignable : {0}")]
    Injoignable(String),
}

impl ErreurApi {
    /// Code du refus, s'il y en a un.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        match self {
            ErreurApi::Refus { code, .. } => Some(code),
            ErreurApi::Injoignable(_) => None,
        }
    }

    /// Message pour le client du site.
    #[must_use]
    pub fn message(&self) -> String {
        let texte = match self {
            ErreurApi::Injoignable(_) => {
                "Le service ne répond pas pour l'instant. Votre panier est conservé : réessayez \
                 dans quelques minutes."
            }
            ErreurApi::Refus { code, motif } => match code.as_str() {
                codes::SITE_FERME => {
                    "La commande en ligne est fermée pour le moment. Votre panier est conservé."
                }
                codes::CARTE_CHANGEE => {
                    "La carte vient de changer. Vérifiez votre panier et ses nouveaux prix avant \
                     de commander."
                }
                codes::CRENEAU_INDISPONIBLE => {
                    "Ce créneau n'est plus disponible. Choisissez-en un autre : votre panier est \
                     conservé."
                }
                codes::LIMITE => {
                    "Trop de commandes ont été envoyées en peu de temps. Votre panier est \
                     conservé : réessayez dans quelques minutes."
                }
                codes::PAIEMENT_INDISPONIBLE => {
                    "Le paiement en ligne est momentanément indisponible. Réessayez dans quelques \
                     minutes."
                }
                codes::TICKET_ABSENT => {
                    "Aucun ticket n'est disponible en ligne pour cette commande."
                }
                codes::DUPLICATA_RESPONSABLE => {
                    "Ce ticket a déjà été remis, puis dupliqué. Demandez un autre duplicata à \
                     l'établissement."
                }
                codes::COMMANDE_INCONNUE => "Commande introuvable.",
                // Motifs rédigés pour le client.
                codes::SAISIE | codes::PAIEMENT_REFUSE => {
                    return majuscule(motif);
                }
                _ => {
                    "Le service est momentanément indisponible. Votre panier est conservé : \
                     réessayez dans quelques minutes."
                }
            },
        };
        texte.to_owned()
    }
}

/// Phrase à partir d'un motif du serveur.
fn majuscule(motif: &str) -> String {
    let mut c = motif.chars();
    match c.next() {
        Some(p) => format!("{}{}.", p.to_uppercase(), c.as_str().trim_end_matches('.')),
        None => "Demande refusée.".to_owned(),
    }
}

/// Réponse asynchrone d'un appel.
pub type Reponse<'a, T> = Pin<Box<dyn Future<Output = Result<T, ErreurApi>> + Send + 'a>>;

/// Notification du prestataire, à relayer sans la lire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Corps brut.
    pub corps: Vec<u8>,
    /// En-tête `content-type`.
    pub type_contenu: Option<String>,
    /// En-tête [`ENTETE_SIGNATURE`].
    pub signature: Option<String>,
}

/// En-tête de signature des notifications du prestataire.
pub const ENTETE_SIGNATURE: &str = "x-tilo-signature";

/// Vente en ligne vue par le site. Le secret de suivi ne figure dans aucune erreur.
pub trait ApiVente: Send + Sync {
    /// Carte, textes obligatoires et modes de paiement.
    fn carte(&self) -> Reponse<'_, CarteSiteDto>;
    /// Carte relue au serveur, sans cache.
    fn carte_a_jour(&self) -> Reponse<'_, CarteSiteDto> {
        self.carte()
    }
    /// Panier calculé.
    fn panier(&self, demande: DemandePanierDto) -> Reponse<'_, PanierCalculeDto>;
    /// Créneaux d'un jour (`AAAA-MM-JJ`).
    fn creneaux(&self, jour: String) -> Reponse<'_, CreneauxDto>;
    /// Enregistre une commande ; idempotent par clé d'envoi.
    fn commander(&self, commande: NouvelleCommandeDto) -> Reponse<'_, CommandeCreeeDto>;
    /// État d'une commande.
    fn suivre<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, CommandeSuivieDto>;
    /// Ouvre ou reprend le paiement d'une commande.
    fn payer<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, PaiementAOuvrirDto>;
    /// Remise du ticket : inscrite et comptée par le serveur à chaque appel.
    fn ticket<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, TicketEnLigneDto>;
    /// Relaie une notification du prestataire.
    fn notifier(&self, notification: Notification) -> Reponse<'_, ()>;
    /// Décide un paiement simulé.
    fn simuler(&self, transaction_id: String, issue: IssueSimuleeDto) -> Reponse<'_, ()>;
}

/// Vrai pour un identifiant de commande bien formé (UUID) : seul admis dans un chemin d'URL.
#[must_use]
pub fn identifiant_valide(id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok_and(|u| u.hyphenated().to_string() == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn identifiant_seul_admis_dans_un_chemin() {
        assert!(identifiant_valide("00000000-0000-4000-8000-000000000001"));
        for faux in ["", "../carte", "00000000000040008000000000000001", "a/b"] {
            assert!(!identifiant_valide(faux), "{faux}");
        }
    }

    #[test]
    fn un_message_clair_par_refus() {
        let refus = |code: &str| {
            ErreurApi::Refus {
                code: code.to_owned(),
                motif: "téléphone invalide".to_owned(),
            }
            .message()
        };
        let mut vus = std::collections::BTreeSet::new();
        for code in [
            codes::SITE_FERME,
            codes::CARTE_CHANGEE,
            codes::CRENEAU_INDISPONIBLE,
            codes::LIMITE,
        ] {
            let m = refus(code);
            assert!(!m.contains(code), "code technique affiché : {m}");
            assert!(vus.insert(m), "message partagé : {code}");
        }
        assert_eq!(refus(codes::SAISIE), "Téléphone invalide.");
        // Un refus technique (certificat, blocage) ne montre pas son motif.
        assert!(!refus("IDENTITE").contains("téléphone"));
    }
}
