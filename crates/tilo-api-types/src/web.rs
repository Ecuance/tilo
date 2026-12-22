// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! API du site de vente en ligne, `/v1/web/{site}/…` (F-WEB-01 à F-WEB-04) : contrat entre
//! l'application du site et le serveur.
//!
//! | Route | Corps | Réponse |
//! |---|---|---|
//! | `GET carte` | | [`CarteSiteDto`] |
//! | `POST panier` | [`DemandePanierDto`] | [`PanierCalculeDto`] |
//! | `GET creneaux?jour=AAAA-MM-JJ` | | [`CreneauxDto`] |
//! | `POST commandes` | [`NouvelleCommandeDto`] | 201 (ou 200 : renvoi) [`CommandeCreeeDto`] |
//! | `GET commandes/{id}` | secret | [`CommandeSuivieDto`] |
//! | `POST commandes/{id}/paiement` | secret | [`PaiementAOuvrirDto`] |
//! | `POST commandes/{id}/ticket` | secret | [`TicketEnLigneDto`] |
//! | `POST paiements/notification` | requête du prestataire, telle quelle | 204 |
//! | `POST paiements/simulation` | [`SimulationPaiementDto`] | 204 ; prestataire simulé seulement |
//!
//! - **Identité** : certificat client `WEB-<site>`, qui n'ouvre que les routes de ce site.
//! - **Secret de suivi** : en-tête [`ENTETE_SUIVI`], jamais dans une URL adressée au serveur. Un
//!   secret faux et une commande inconnue rendent la même réponse 404.
//! - **Montants** : centimes ; quantités : millièmes ; instants : RFC 3339 UTC. Le serveur calcule
//!   tout ; le seul montant lu, [`NouvelleCommandeDto::total_affiche`], est comparé, jamais facturé.
//! - **Refus** : [`crate::RefusDto`], dont `code` vaut l'une des constantes de [`codes`].
//! - **Preuve** : le retour du navigateur après paiement ne prouve rien. Le site relit la commande ;
//!   seul l'état `PAYEE` et les suivants annoncent une vente payée en ligne.

use serde::{Deserialize, Serialize};

use crate::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto, RefTicketDto};

/// En-tête HTTP qui porte le secret de suivi d'une commande.
pub const ENTETE_SUIVI: &str = "x-tilo-suivi";

/// Codes de refus propres au site.
pub mod codes {
    /// 503 : site inactif, ou mentions légales, conditions de vente ou allergènes manquants.
    pub const SITE_FERME: &str = "SITE_FERME";
    /// 422 : article inconnu, quantité invalide, coordonnées refusées…
    pub const SAISIE: &str = "SAISIE";
    /// 409 : créneau complet, fermé ou trop proche ; en proposer un autre.
    pub const CRENEAU_INDISPONIBLE: &str = "CRENEAU_INDISPONIBLE";
    /// 409 : la carte ou un prix a changé depuis l'affichage ; recalculer et montrer le nouveau panier.
    pub const CARTE_CHANGEE: &str = "CARTE_CHANGEE";
    /// 409 : clé d'envoi déjà employée pour un autre contenu.
    pub const CLE_REUTILISEE: &str = "CLE_REUTILISEE";
    /// 429 : trop de commandes ; réessayer plus tard.
    pub const LIMITE: &str = "LIMITE";
    /// 404 : commande inconnue ou secret faux.
    pub const COMMANDE_INCONNUE: &str = "COMMANDE_INCONNUE";
    /// 503 : prestataire injoignable ou clôture en attente ; réessayer dans quelques minutes.
    pub const PAIEMENT_INDISPONIBLE: &str = "PAIEMENT_INDISPONIBLE";
    /// 409 : aucun paiement à ouvrir pour cette commande.
    pub const PAIEMENT_REFUSE: &str = "PAIEMENT_REFUSE";
    /// 401 : notification de paiement non authentifiée.
    pub const NOTIFICATION: &str = "NOTIFICATION";
    /// 409 : pas de ticket en ligne (commande non payée, ou ticket remis par la caisse).
    pub const TICKET_ABSENT: &str = "TICKET_ABSENT";
    /// 409 : ticket déjà remis et dupliqué ; un autre duplicata se demande à l'établissement.
    pub const DUPLICATA_RESPONSABLE: &str = "DUPLICATA_RESPONSABLE";
}

/// Catégorie de la carte.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategorieCarteDto {
    /// Code figé.
    pub code: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Ordre d'affichage.
    pub ordre: u16,
}

/// Prix d'un article à partir d'une quantité.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrixQuantiteDto {
    /// Quantité à partir de laquelle ce prix s'applique, en millièmes.
    pub quantite_min_milli: i64,
    /// Total TTC facturé pour exactement cette quantité, en centimes.
    pub total_ttc: i64,
}

/// Article de la carte (prix TTC du régime et du canal de vente, résolu par `tilo-domain`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleCarteDto {
    /// Code article.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Code de la catégorie.
    pub categorie: String,
    /// Prix TTC réellement facturé pour une unité, en centimes, promotions comprises.
    pub pu_ttc: i64,
    /// Prix plus avantageux à partir d'une quantité (promotion ou palier), dans l'ordre des
    /// quantités ; absent s'il n'y en a pas. `pu_ttc` ne les comprend pas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prix_par_quantite: Vec<PrixQuantiteDto>,
    /// Prix de référence barré (promotion annoncée), en centimes.
    pub prix_barre: Option<i64>,
    /// Taux de TVA en points de base.
    pub taux_bp: Option<u16>,
}

/// Carte servie à la borne ou au site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarteDto {
    /// Racine du jeu publié (hex).
    pub jeu_hash: String,
    /// Catégories (ordre, puis libellé).
    pub categories: Vec<CategorieCarteDto>,
    /// Articles vendables à l'instant (catégorie, puis libellé).
    pub articles: Vec<ArticleCarteDto>,
    /// Mention des allergènes (LEG-CAT-17).
    pub mention_allergenes: String,
}

/// Panier calculé (affichage ; la commande envoyée est recalculée par le serveur).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanierCalculeDto {
    /// Lignes calculées.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total HT en centimes.
    pub total_ht: i64,
    /// TVA en centimes.
    pub total_tva: i64,
    /// Total TTC en centimes.
    pub total_ttc: i64,
    /// Racine du jeu publié (hex).
    pub jeu_hash: String,
    /// Mention « NOTE NON VALANT TICKET » (TECH-RES-01).
    pub mention: String,
}

/// Mention du panier d'un site qui vend en ligne : le mode de paiement n'est pas encore choisi.
pub const MENTION_PANIER: &str = "Récapitulatif de commande : NOTE NON VALANT TICKET (commande \
    payée en ligne : ticket disponible en ligne après le paiement ; payée au retrait : ticket \
    remis par la caisse)";
/// Mention d'une commande payée en ligne.
pub const MENTION_EN_LIGNE: &str = "Récapitulatif de commande : NOTE NON VALANT TICKET (le \
    ticket est disponible en ligne après le paiement)";
/// Mention d'une commande payée au retrait.
pub const MENTION_AU_RETRAIT: &str = "Récapitulatif de commande : NOTE NON VALANT TICKET (le \
    ticket est remis par la caisse au retrait)";

/// Mode de paiement choisi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModePaiementDto {
    /// En ligne, chez le prestataire.
    EnLigne,
    /// Au retrait, à la caisse.
    AuRetrait,
}

/// Textes à afficher avant l'achat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextesSiteDto {
    /// Mentions légales.
    pub mentions_legales: String,
    /// Conditions générales de vente.
    pub conditions_vente: String,
    /// Information sur les allergènes : due avant la conclusion de l'achat (LEG-CAT-17).
    pub information_allergenes: String,
}

/// Carte et présentation du site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarteSiteDto {
    /// Libellé du site.
    pub libelle: String,
    /// Carte : prix à emporter du canal en ligne, sans article alcoolisé.
    pub carte: CarteDto,
    /// Textes obligatoires.
    pub textes: TextesSiteDto,
    /// Modes de paiement proposés. `EN_LIGNE` manque sans prestataire.
    pub modes_paiement: Vec<ModePaiementDto>,
}

/// Panier à calculer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemandePanierDto {
    /// Articles et quantités.
    pub lignes: Vec<LigneDemandeeDto>,
}

/// Créneau de retrait.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreneauDto {
    /// Début.
    pub debut: String,
    /// Fin (exclue).
    pub fin: String,
}

/// Créneaux proposés un jour donné : ouverts, avec une place, et tenables en cuisine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreneauxDto {
    /// Jour local (`AAAA-MM-JJ`).
    pub jour: String,
    /// Créneaux, par heure.
    pub creneaux: Vec<CreneauDto>,
}

/// Commande envoyée par le site. Un champ inconnu est ignoré.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NouvelleCommandeDto {
    /// Clé d'envoi : UUID aléatoire tiré une fois par commande et gardé pour les renvois.
    pub cle: String,
    /// Articles et quantités.
    pub lignes: Vec<LigneDemandeeDto>,
    /// Racine de la carte montrée au client ([`PanierCalculeDto::jeu_hash`]) : si la carte a changé
    /// depuis, la commande est refusée au lieu d'être facturée à un autre prix.
    pub jeu_hash: String,
    /// Début du créneau choisi.
    pub creneau_debut: String,
    /// Mode de paiement.
    pub mode: ModePaiementDto,
    /// Nom donné pour le retrait.
    pub nom: String,
    /// Téléphone.
    pub telephone: String,
    /// Étiquette opaque et stable du visiteur (par exemple l'empreinte à clé de son adresse ; en
    /// IPv6, de son préfixe /56 : `tilo_tls::connexions::origine`), pour limiter les envois d'une
    /// même origine. Gardée quelques minutes en mémoire, jamais stockée.
    #[serde(default)]
    pub origine: Option<String>,
    /// Total montré au client (centimes TTC). Comparé au total recalculé par le serveur, qui refuse
    /// la commande s'il diffère ([`codes::CARTE_CHANGEE`]) : un prix peut changer à une heure donnée
    /// sans que la carte change. Ne sert jamais à facturer (TECH-RES-03).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_affiche: Option<i64>,
}

/// État d'une commande.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatCommandeDto {
    /// Paiement en ligne attendu.
    EnPaiement,
    /// Payée en ligne.
    Payee,
    /// Confirmée, à payer au retrait.
    PayeeARetirer,
    /// En préparation.
    EnPreparation,
    /// Prête.
    Prete,
    /// Remise au client.
    Retiree,
    /// Paiement non reçu à temps.
    Expiree,
    /// Annulée.
    Annulee,
}

/// Commande vue par son client. Ce n'est pas un justificatif de paiement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandeSuivieDto {
    /// Identifiant.
    pub commande_id: String,
    /// Numéro à annoncer au comptoir (non fiscal, devinable : il n'ouvre rien).
    pub numero: i64,
    /// État.
    pub etat: EtatCommandeDto,
    /// Mode de paiement.
    pub mode: ModePaiementDto,
    /// Lignes figées à la commande.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total TTC.
    pub total_ttc: i64,
    /// Réception.
    pub recue_le: String,
    /// Créneau de retrait.
    pub creneau: CreneauDto,
    /// Un ticket peut être demandé par `POST commandes/{id}/ticket` : faux avant le paiement, et
    /// de nouveau après la remise de l'original et de son duplicata.
    pub ticket_disponible: bool,
    /// Mention à afficher avec le récapitulatif (TECH-RES-01).
    pub mention: String,
}

/// Paiement à ouvrir : rediriger le client vers `url`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaiementAOuvrirDto {
    /// Transaction.
    pub transaction_id: String,
    /// Page de paiement du prestataire. Prestataire simulé : `simule:<transaction_id>`.
    pub url: String,
}

/// Commande enregistrée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandeCreeeDto {
    /// Commande.
    pub commande: CommandeSuivieDto,
    /// Secret de suivi, rendu cette seule fois. Un renvoi de la même clé en délivre un autre, qui
    /// s'ajoute. `null` : trop de renvois.
    pub secret: Option<String>,
    /// Paiement à ouvrir. `null` au retrait, ou si le paiement est momentanément indisponible :
    /// réessayer par `POST commandes/{id}/paiement`.
    pub paiement: Option<PaiementAOuvrirDto>,
}

/// Ticket remis en ligne, rendu depuis l'enregistrement scellé. Chaque remise est inscrite dans la
/// chaîne fiscale (INA § 8) : ne la demander que sur action du client, jamais au chargement d'une
/// page. La première est l'original, la deuxième un duplicata, les suivantes sont refusées.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketEnLigneDto {
    /// Numéro du ticket.
    pub numero: String,
    /// Texte à chasse fixe, à afficher tel quel.
    pub texte: String,
    /// Rang du duplicata ; `null` pour l'original.
    pub duplicata: Option<u32>,
}

/// Issue choisie sur la page de paiement simulée.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IssueSimuleeDto {
    /// Paiement accepté.
    Accepter,
    /// Carte refusée.
    Refuser,
    /// Abandon du client.
    Abandonner,
}

/// Décision prise sur la page de paiement simulée (développement et démonstration).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimulationPaiementDto {
    /// Transaction.
    pub transaction_id: String,
    /// Issue.
    pub issue: IssueSimuleeDto,
}

/// Commande du site à remettre au comptoir, servie aux **postes** de l'établissement
/// (`GET /v1/etablissements/{etab}/commandes-retrait`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandeRetraitDto {
    /// Identifiant.
    pub commande_id: String,
    /// Numéro annoncé par le client.
    pub numero: i64,
    /// État.
    pub etat: EtatCommandeDto,
    /// `AU_RETRAIT` : à encaisser ; `EN_LIGNE` : déjà payée, à remettre.
    pub mode: ModePaiementDto,
    /// Nom donné pour le retrait, tant qu'il n'est pas effacé.
    pub nom: Option<String>,
    /// Créneau.
    pub creneau: CreneauDto,
    /// Lignes.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total TTC annoncé au client.
    pub total_ttc: i64,
    /// Poste qui a réservé l'encaissement.
    pub reservee_par: Option<String>,
}

/// File des commandes du site d'un établissement.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRetraitsDto {
    /// Commandes, par créneau.
    pub commandes: Vec<CommandeRetraitDto>,
}

/// Action d'un poste sur une commande du site
/// (`POST /v1/etablissements/{etab}/commandes-retrait/{id}/actions`), idempotente.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "SCREAMING_SNAKE_CASE",
    deny_unknown_fields
)]
pub enum ActionRetraitDto {
    /// Réserve l'encaissement à ce poste : obligatoire avant d'encaisser.
    Reserver,
    /// Rend la réservation.
    Liberer,
    /// Encaissée : cite le ticket scellé dans la chaîne de ce poste.
    Encaisser {
        /// Ticket.
        ticket: RefTicketDto,
    },
    /// Remise d'une commande déjà payée en ligne.
    Remettre,
}
