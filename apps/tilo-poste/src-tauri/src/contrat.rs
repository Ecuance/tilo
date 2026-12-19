//! Contrat IPC du poste de caisse : modèles d'affichage, demandes, erreurs et commandes Tauri.
//!
//! Règle d'architecture (ADR 0004, décision 1) : **tout calcul fiscal reste en Rust**. Le front
//! React n'envoie que des intentions (ajouter une ligne, encaisser…) et n'affiche que les
//! valeurs renvoyées ici. Les montants circulent en **centimes entiers** (`i64`, bornés à
//! 2^53 − 1 par `tilo-domain`), jamais en nombres flottants ; les quantités en millièmes, les
//! taux de TVA en points de base.
//!
//! Le service qui implémente le contrat est le trait [`ServicePoste`]. L'implémentation actuelle
//! est l'adaptateur **provisoire** en mémoire ([`crate::provisoire`]), à remplacer par la crate
//! `tilo-poste-noyau` (stockage SQLite en ajout seul, chaînage et signatures).
//!
//! Sérialisation : champs en `camelCase` côté JSON ; énumérations en `snake_case` ; arguments
//! des commandes en `camelCase` (convention Tauri). Toute évolution incompatible incrémente
//! [`VERSION_CONTRAT`] et le fichier TypeScript miroir `ui/src/ipc/contrat.ts`.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::State;

/// Version du contrat IPC (miroir : `ui/src/ipc/contrat.ts`).
pub const VERSION_CONTRAT: u16 = 1;

// ---------------------------------------------------------------------------------------------
// Erreurs
// ---------------------------------------------------------------------------------------------

/// Code d'erreur stable, exploité par le front pour choisir le message ou l'écran.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeErreur {
    /// Aucun opérateur connecté.
    NonConnecte,
    /// Code PIN inconnu ou mal formé.
    PinInvalide,
    /// Opération réservée à un autre rôle.
    DroitsInsuffisants,
    /// Aucune session de caisse ouverte.
    SessionAbsente,
    /// Une session est déjà ouverte.
    SessionDejaOuverte,
    /// Le panier est vide.
    PanierVide,
    /// Le panier n'est pas vide (changement de mode, fermeture…).
    PanierNonVide,
    /// Article inconnu du catalogue.
    ArticleInconnu,
    /// Ligne de panier inconnue.
    LigneInconnue,
    /// Ticket inconnu.
    TicketInconnu,
    /// Les règlements ne couvrent pas le total.
    ReglementInsuffisant,
    /// Règlement incohérent (montant nul, rendu impossible…).
    ReglementInvalide,
    /// Remise incohérente (supérieure au montant, taux hors bornes…).
    RemiseInvalide,
    /// Montant ou quantité invalide.
    MontantInvalide,
    /// Opération refusée par une règle métier (ticket déjà annulé, Z avec session ouverte…).
    OperationRefusee,
    /// Erreur interne (verrou empoisonné, dépassement de calcul…).
    Interne,
}

/// Erreur renvoyée au front par toute commande.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{code:?} : {message}")]
pub struct ErreurContrat {
    /// Code stable.
    pub code: CodeErreur,
    /// Message en français, affichable tel quel.
    pub message: String,
}

impl ErreurContrat {
    /// Construit une erreur.
    pub fn nouvelle(code: CodeErreur, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Modèles d'affichage (Rust → front)
// ---------------------------------------------------------------------------------------------

/// Mode de fonctionnement du poste (mode école, CLAUDE.md règle 4).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeVue {
    /// Encaissement réel.
    Reel,
    /// Mode formation : stockage séparé, aucun effet sur les totaux réels.
    Formation,
}

/// Rôle d'un opérateur.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleVue {
    /// Caissier.
    Caissier,
    /// Responsable (clôture Z, mode formation).
    Responsable,
}

/// Opérateur connecté.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperateurVue {
    /// Identifiant.
    pub id: String,
    /// Nom affiché.
    pub nom: String,
    /// Rôle.
    pub role: RoleVue,
}

/// Session de caisse ouverte.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionVue {
    /// Identifiant de session.
    pub id: String,
    /// Horodatage d'ouverture (RFC 3339, UTC).
    pub ouverte_le: String,
    /// Fond de caisse déclaré à l'ouverture.
    pub fond_centimes: i64,
    /// Nombre de tickets émis dans la session.
    pub nb_tickets: u32,
    /// Total TTC encaissé dans la session (ventes moins annulations et retours).
    pub total_ttc_centimes: i64,
}

/// Article de la grille de vente.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleVue {
    /// Identifiant.
    pub id: String,
    /// Libellé.
    pub libelle: String,
    /// Catégorie (onglet de la grille).
    pub categorie: String,
    /// Prix unitaire TTC.
    pub prix_ttc_centimes: i64,
    /// Taux de TVA en points de base (2000 = 20 %).
    pub taux_tva_pb: u16,
}

/// Ligne de panier ou de ticket, montants calculés par Rust.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LigneVue {
    /// Identifiant de ligne (unique dans le panier ou le ticket).
    pub id: u32,
    /// Article vendu.
    pub article_id: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité en millièmes (1000 = une unité ; négative sur un ticket d'annulation).
    pub quantite_milliemes: i64,
    /// Prix unitaire TTC.
    pub prix_unitaire_centimes: i64,
    /// Brut de la ligne (prix × quantité, arrondi unique).
    pub brut_centimes: i64,
    /// Remise de ligne.
    pub remise_centimes: i64,
    /// Montant TTC net de la ligne, part de la remise de ticket déduite.
    pub montant_ttc_centimes: i64,
    /// Taux de TVA en points de base.
    pub taux_tva_pb: u16,
}

/// Ventilation par taux de TVA.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VentilationTvaVue {
    /// Taux en points de base.
    pub taux_tva_pb: u16,
    /// Base hors taxes.
    pub ht_centimes: i64,
    /// TVA.
    pub tva_centimes: i64,
    /// Toutes taxes comprises.
    pub ttc_centimes: i64,
}

/// Panier en cours.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanierVue {
    /// Lignes.
    pub lignes: Vec<LigneVue>,
    /// Remise de ticket.
    pub remise_ticket_centimes: i64,
    /// Total hors taxes.
    pub total_ht_centimes: i64,
    /// Total de TVA.
    pub total_tva_centimes: i64,
    /// Total toutes taxes comprises (à payer).
    pub total_ttc_centimes: i64,
    /// Ventilation par taux.
    pub ventilation_tva: Vec<VentilationTvaVue>,
}

/// État de la synchronisation avec le serveur.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatSynchro {
    /// Connecté, file d'envoi vide.
    EnLigne,
    /// Envoi en cours.
    Synchronisation,
    /// Serveur injoignable : le poste continue hors ligne (TECH-NUM-01).
    HorsLigne,
    /// Erreur de synchronisation (rejet serveur, divergence).
    Erreur,
}

/// Indicateur de synchronisation.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SynchroVue {
    /// État.
    pub etat: EtatSynchro,
    /// Enregistrements réels en attente d'envoi (le mode formation n'est jamais synchronisé).
    pub en_attente: u32,
    /// Dernière synchronisation réussie (RFC 3339), si connue.
    pub derniere_synchro: Option<String>,
    /// Message affichable.
    pub message: String,
}

/// État global du poste.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EtatPosteVue {
    /// Version du contrat IPC.
    pub version_contrat: u16,
    /// Version logicielle (semver + hash de build, TECH-VERS-01).
    pub version_logicielle: String,
    /// Établissement.
    pub etablissement: String,
    /// Identifiant du poste (source de numérotation du mode courant).
    pub poste: String,
    /// Mode courant.
    pub mode: ModeVue,
    /// Opérateur connecté.
    pub operateur: Option<OperateurVue>,
    /// Session ouverte dans le mode courant.
    pub session: Option<SessionVue>,
    /// Panier du mode courant.
    pub panier: PanierVue,
    /// Synchronisation.
    pub synchro: SynchroVue,
    /// Vrai tant que le service est l'adaptateur provisoire (aucune valeur probante).
    pub provisoire: bool,
}

/// Moyen de paiement.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoyenPaiement {
    /// Espèces (seul moyen qui autorise un rendu).
    Especes,
    /// Carte bancaire.
    CarteBancaire,
    /// Chèque.
    Cheque,
    /// Titre-restaurant.
    TitreRestaurant,
}

/// Règlement enregistré sur un ticket.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReglementVue {
    /// Moyen.
    pub moyen: MoyenPaiement,
    /// Montant (négatif pour un remboursement).
    pub montant_centimes: i64,
}

/// Nature d'un ticket.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatureTicket {
    /// Vente.
    Vente,
    /// Annulation totale (contre-passation, LEG-INALT-02).
    Annulation,
    /// Retour (lignes choisies).
    Retour,
}

/// Ticket émis (immuable une fois validé).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketVue {
    /// Numéro `<etablissement>-<poste>-<sequence>` (CLAUDE.md règle 8).
    pub numero: String,
    /// Nature.
    pub nature: NatureTicket,
    /// Horodatage (RFC 3339, UTC).
    pub horodatage: String,
    /// Nom de l'opérateur.
    pub operateur: String,
    /// Lignes (montants négatifs pour une annulation ou un retour).
    pub lignes: Vec<LigneVue>,
    /// Remise de ticket.
    pub remise_ticket_centimes: i64,
    /// Total HT.
    pub total_ht_centimes: i64,
    /// Total TVA.
    pub total_tva_centimes: i64,
    /// Total TTC.
    pub total_ttc_centimes: i64,
    /// Ventilation par taux.
    pub ventilation_tva: Vec<VentilationTvaVue>,
    /// Règlements.
    pub reglements: Vec<ReglementVue>,
    /// Monnaie rendue.
    pub rendu_centimes: i64,
    /// Ticket d'origine (annulation, retour).
    pub reference_origine: Option<String>,
    /// Motif (annulation, retour).
    pub motif: Option<String>,
    /// Mention de réimpression « DUPLICATA n° k » (chaque duplicata est tracé au JET).
    pub mention_duplicata: Option<String>,
    /// Vrai en mode formation : le ticket porte la mention « FORMATION ».
    pub formation: bool,
    /// Empreinte courte de l'enregistrement scellé ; `None` tant que l'adaptateur est provisoire.
    pub empreinte_courte: Option<String>,
}

/// Résumé d'un ticket (liste des derniers tickets).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketResumeVue {
    /// Numéro.
    pub numero: String,
    /// Nature.
    pub nature: NatureTicket,
    /// Horodatage.
    pub horodatage: String,
    /// Total TTC.
    pub total_ttc_centimes: i64,
    /// Vrai si le ticket a fait l'objet d'une annulation ou d'un retour.
    pub corrige: bool,
}

/// Évaluation des règlements saisis, avant validation (calculée par Rust).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluationReglementsVue {
    /// Total dû.
    pub total_du_centimes: i64,
    /// Total des règlements saisis.
    pub total_regle_centimes: i64,
    /// Reste à payer.
    pub reste_du_centimes: i64,
    /// Monnaie à rendre.
    pub rendu_centimes: i64,
    /// Vrai si la vente peut être validée avec ces règlements.
    pub validable: bool,
    /// Explication si non validable.
    pub message: Option<String>,
}

/// Nature d'un mouvement d'espèces hors vente.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatureMouvement {
    /// Apport d'espèces dans le tiroir.
    Apport,
    /// Retrait (prélèvement, dépôt en banque).
    Retrait,
    /// Ouverture du tiroir sans vente (montant nul, tracée au JET).
    OuvertureTiroir,
}

/// Mouvement d'espèces enregistré.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MouvementVue {
    /// Identifiant.
    pub id: String,
    /// Nature.
    pub nature: NatureMouvement,
    /// Montant (positif ou nul).
    pub montant_centimes: i64,
    /// Motif.
    pub motif: String,
    /// Horodatage.
    pub horodatage: String,
}

/// Total par moyen de paiement.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalMoyenVue {
    /// Moyen.
    pub moyen: MoyenPaiement,
    /// Total net (espèces : rendu déduit).
    pub montant_centimes: i64,
}

/// Rapport de fermeture de session (comptage du tiroir).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RapportFermetureVue {
    /// Session fermée.
    pub session_id: String,
    /// Fond de caisse.
    pub fond_centimes: i64,
    /// Espèces nettes des ventes (rendu et remboursements déduits).
    pub especes_ventes_centimes: i64,
    /// Apports.
    pub apports_centimes: i64,
    /// Retraits.
    pub retraits_centimes: i64,
    /// Espèces attendues dans le tiroir.
    pub attendu_centimes: i64,
    /// Espèces comptées.
    pub compte_centimes: i64,
    /// Écart (compté − attendu).
    pub ecart_centimes: i64,
    /// Totaux par moyen.
    pub par_moyen: Vec<TotalMoyenVue>,
}

/// Clôture journalière Z.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClotureZVue {
    /// Numéro de clôture.
    pub numero: String,
    /// Horodatage.
    pub horodatage: String,
    /// Nombre de ventes.
    pub nb_ventes: u32,
    /// Nombre d'annulations et de retours.
    pub nb_corrections: u32,
    /// Total HT de la période.
    pub total_ht_centimes: i64,
    /// Total TVA de la période.
    pub total_tva_centimes: i64,
    /// Total TTC de la période.
    pub total_ttc_centimes: i64,
    /// Ventilation par taux.
    pub ventilation_tva: Vec<VentilationTvaVue>,
    /// Totaux par moyen.
    pub par_moyen: Vec<TotalMoyenVue>,
    /// Grand total perpétuel après cette clôture (jamais remis à zéro, CLAUDE.md règle 5).
    pub grand_total_perpetuel_centimes: i64,
    /// Clôture du mode formation (sans effet sur les totaux réels).
    pub formation: bool,
    /// Empreinte courte de la clôture scellée ; `None` tant que l'adaptateur est provisoire.
    pub empreinte_courte: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Demandes (front → Rust)
// ---------------------------------------------------------------------------------------------

/// Cible d'une remise.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CibleRemise {
    /// Remise sur le ticket entier (répartie au plus fort reste, MET § 4.4).
    Ticket,
    /// Remise sur une ligne.
    Ligne {
        /// Ligne visée.
        ligne_id: u32,
    },
}

/// Nature d'une remise.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum NatureRemise {
    /// Pourcentage en points de base (1000 = 10 %).
    Pourcentage {
        /// Points de base, de 1 à 10 000.
        points_de_base: u16,
    },
    /// Montant fixe.
    Montant {
        /// Centimes, strictement positif.
        centimes: i64,
    },
    /// Supprime la remise existante.
    Aucune,
}

/// Demande de remise.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemandeRemise {
    /// Cible.
    pub cible: CibleRemise,
    /// Nature.
    pub nature: NatureRemise,
}

/// Règlement saisi.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemandeReglement {
    /// Moyen.
    pub moyen: MoyenPaiement,
    /// Montant remis par le client.
    pub montant_centimes: i64,
}

/// Nature d'une correction de ticket.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum NatureCorrection {
    /// Annulation totale.
    Annulation,
    /// Retour des lignes choisies (lignes entières).
    Retour {
        /// Lignes retournées.
        ligne_ids: Vec<u32>,
    },
}

/// Demande d'annulation ou de retour : produit un **nouveau** ticket négatif qui référence
/// l'original, jamais une modification (CLAUDE.md règle 1, LEG-INALT-02).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemandeCorrection {
    /// Ticket d'origine.
    pub numero_ticket: String,
    /// Nature.
    pub nature: NatureCorrection,
    /// Motif obligatoire.
    pub motif: String,
    /// Moyen de remboursement.
    pub moyen_remboursement: MoyenPaiement,
}

/// Demande de mouvement d'espèces.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemandeMouvement {
    /// Nature.
    pub nature: NatureMouvement,
    /// Montant (0 pour une ouverture de tiroir).
    pub montant_centimes: i64,
    /// Motif obligatoire.
    pub motif: String,
}

/// Ligne de comptage du tiroir : une valeur faciale et un nombre de pièces ou de billets.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LigneComptage {
    /// Valeur faciale en centimes.
    pub valeur_centimes: i64,
    /// Nombre.
    pub quantite: u32,
}

// ---------------------------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------------------------

/// Service applicatif du poste, appelé par les commandes Tauri.
///
/// Implémentations : [`crate::provisoire::AdaptateurMemoire`] (PROVISOIRE) ; cible :
/// `tilo-poste-noyau`.
pub trait ServicePoste: Send {
    /// État global du poste.
    fn etat_poste(&self) -> Result<EtatPosteVue, ErreurContrat>;
    /// Articles de la grille de vente.
    fn lister_articles(&self) -> Result<Vec<ArticleVue>, ErreurContrat>;
    /// Connexion par code PIN (JET : connexion).
    fn connexion_pin(&mut self, pin: &str) -> Result<OperateurVue, ErreurContrat>;
    /// Déconnexion (JET).
    fn deconnexion(&mut self) -> Result<(), ErreurContrat>;
    /// Ouverture de session avec fond de caisse (JET).
    fn ouvrir_session(&mut self, fond_centimes: i64) -> Result<SessionVue, ErreurContrat>;
    /// Ajout d'une ligne au panier.
    fn ajouter_ligne(
        &mut self,
        article_id: &str,
        quantite_milliemes: i64,
    ) -> Result<PanierVue, ErreurContrat>;
    /// Retrait d'une ligne du panier (avant validation : rien n'est encore fiscal).
    fn retirer_ligne(&mut self, ligne_id: u32) -> Result<PanierVue, ErreurContrat>;
    /// Remise de ligne ou de ticket.
    fn appliquer_remise(&mut self, demande: &DemandeRemise) -> Result<PanierVue, ErreurContrat>;
    /// Abandon du panier en cours.
    fn vider_panier(&mut self) -> Result<PanierVue, ErreurContrat>;
    /// Évalue des règlements (reste dû, rendu) sans rien enregistrer.
    fn evaluer_reglements(
        &self,
        reglements: &[DemandeReglement],
    ) -> Result<EvaluationReglementsVue, ErreurContrat>;
    /// Valide la vente : émet un ticket numéroté.
    fn valider_vente(
        &mut self,
        reglements: &[DemandeReglement],
    ) -> Result<TicketVue, ErreurContrat>;
    /// Annulation ou retour : nouveau ticket négatif.
    fn corriger_ticket(&mut self, demande: &DemandeCorrection) -> Result<TicketVue, ErreurContrat>;
    /// Derniers tickets du mode courant (du plus récent au plus ancien).
    fn lister_tickets(&self) -> Result<Vec<TicketResumeVue>, ErreurContrat>;
    /// Ticket tel qu'émis (consultation à l'écran, sans réimpression).
    fn consulter_ticket(&self, numero: &str) -> Result<TicketVue, ErreurContrat>;
    /// Duplicata : réimpression numérotée, tracée au JET.
    fn duplicata(&mut self, numero: &str) -> Result<TicketVue, ErreurContrat>;
    /// Mouvement d'espèces hors vente.
    fn mouvement_especes(
        &mut self,
        demande: &DemandeMouvement,
    ) -> Result<MouvementVue, ErreurContrat>;
    /// Total d'un comptage de tiroir.
    fn evaluer_comptage(&self, lignes: &[LigneComptage]) -> Result<i64, ErreurContrat>;
    /// Fermeture de session avec comptage.
    fn fermer_session(
        &mut self,
        comptage: &[LigneComptage],
    ) -> Result<RapportFermetureVue, ErreurContrat>;
    /// Clôture journalière Z.
    fn cloture_z(&mut self) -> Result<ClotureZVue, ErreurContrat>;
    /// Active ou désactive le mode formation.
    fn definir_mode_formation(&mut self, actif: bool) -> Result<EtatPosteVue, ErreurContrat>;
    /// État de la synchronisation.
    fn etat_synchronisation(&self) -> Result<SynchroVue, ErreurContrat>;
}

/// État partagé géré par Tauri : le service derrière un verrou.
pub struct EtatApplication {
    service: Mutex<Box<dyn ServicePoste>>,
}

impl EtatApplication {
    /// Enveloppe un service.
    pub fn nouveau(service: Box<dyn ServicePoste>) -> Self {
        Self {
            service: Mutex::new(service),
        }
    }

    /// Exécute `f` sur le service verrouillé.
    pub fn avec<T>(
        &self,
        f: impl FnOnce(&mut dyn ServicePoste) -> Result<T, ErreurContrat>,
    ) -> Result<T, ErreurContrat> {
        let mut garde = self.service.lock().map_err(|_| {
            ErreurContrat::nouvelle(CodeErreur::Interne, "verrou du service empoisonné")
        })?;
        f(garde.as_mut())
    }
}

// ---------------------------------------------------------------------------------------------
// Commandes Tauri : une par intention. Noms repris dans ui/src/ipc/client.ts et
// capabilities/poste.json ; build.rs les déclare dans le manifeste d'application.
// ---------------------------------------------------------------------------------------------

/// Résultat de toutes les commandes.
pub type Resultat<T> = Result<T, ErreurContrat>;

/// Noms des commandes exposées au front.
pub const COMMANDES: &[&str] = &[
    "etat_poste",
    "lister_articles",
    "connexion_pin",
    "deconnexion",
    "ouvrir_session",
    "ajouter_ligne",
    "retirer_ligne",
    "appliquer_remise",
    "vider_panier",
    "evaluer_reglements",
    "valider_vente",
    "corriger_ticket",
    "lister_tickets",
    "consulter_ticket",
    "duplicata",
    "mouvement_especes",
    "evaluer_comptage",
    "fermer_session",
    "cloture_z",
    "definir_mode_formation",
    "etat_synchronisation",
];

/// État global du poste.
#[tauri::command]
pub fn etat_poste(etat: State<'_, EtatApplication>) -> Resultat<EtatPosteVue> {
    etat.avec(|s| s.etat_poste())
}

/// Articles de la grille.
#[tauri::command]
pub fn lister_articles(etat: State<'_, EtatApplication>) -> Resultat<Vec<ArticleVue>> {
    etat.avec(|s| s.lister_articles())
}

/// Connexion par PIN.
#[tauri::command]
pub fn connexion_pin(etat: State<'_, EtatApplication>, pin: String) -> Resultat<OperateurVue> {
    etat.avec(|s| s.connexion_pin(&pin))
}

/// Déconnexion.
#[tauri::command]
pub fn deconnexion(etat: State<'_, EtatApplication>) -> Resultat<()> {
    etat.avec(|s| s.deconnexion())
}

/// Ouverture de session (argument JS : `fondCentimes`).
#[tauri::command]
pub fn ouvrir_session(
    etat: State<'_, EtatApplication>,
    fond_centimes: i64,
) -> Resultat<SessionVue> {
    etat.avec(|s| s.ouvrir_session(fond_centimes))
}

/// Ajout d'une ligne (arguments JS : `articleId`, `quantiteMilliemes`).
#[tauri::command]
pub fn ajouter_ligne(
    etat: State<'_, EtatApplication>,
    article_id: String,
    quantite_milliemes: i64,
) -> Resultat<PanierVue> {
    etat.avec(|s| s.ajouter_ligne(&article_id, quantite_milliemes))
}

/// Retrait d'une ligne (argument JS : `ligneId`).
#[tauri::command]
pub fn retirer_ligne(etat: State<'_, EtatApplication>, ligne_id: u32) -> Resultat<PanierVue> {
    etat.avec(|s| s.retirer_ligne(ligne_id))
}

/// Remise.
#[tauri::command]
pub fn appliquer_remise(
    etat: State<'_, EtatApplication>,
    demande: DemandeRemise,
) -> Resultat<PanierVue> {
    etat.avec(|s| s.appliquer_remise(&demande))
}

/// Abandon du panier.
#[tauri::command]
pub fn vider_panier(etat: State<'_, EtatApplication>) -> Resultat<PanierVue> {
    etat.avec(|s| s.vider_panier())
}

/// Évaluation des règlements.
#[tauri::command]
pub fn evaluer_reglements(
    etat: State<'_, EtatApplication>,
    reglements: Vec<DemandeReglement>,
) -> Resultat<EvaluationReglementsVue> {
    etat.avec(|s| s.evaluer_reglements(&reglements))
}

/// Validation de la vente.
#[tauri::command]
pub fn valider_vente(
    etat: State<'_, EtatApplication>,
    reglements: Vec<DemandeReglement>,
) -> Resultat<TicketVue> {
    etat.avec(|s| s.valider_vente(&reglements))
}

/// Annulation ou retour.
#[tauri::command]
pub fn corriger_ticket(
    etat: State<'_, EtatApplication>,
    demande: DemandeCorrection,
) -> Resultat<TicketVue> {
    etat.avec(|s| s.corriger_ticket(&demande))
}

/// Derniers tickets.
#[tauri::command]
pub fn lister_tickets(etat: State<'_, EtatApplication>) -> Resultat<Vec<TicketResumeVue>> {
    etat.avec(|s| s.lister_tickets())
}

/// Consultation d'un ticket.
#[tauri::command]
pub fn consulter_ticket(etat: State<'_, EtatApplication>, numero: String) -> Resultat<TicketVue> {
    etat.avec(|s| s.consulter_ticket(&numero))
}

/// Duplicata.
#[tauri::command]
pub fn duplicata(etat: State<'_, EtatApplication>, numero: String) -> Resultat<TicketVue> {
    etat.avec(|s| s.duplicata(&numero))
}

/// Mouvement d'espèces.
#[tauri::command]
pub fn mouvement_especes(
    etat: State<'_, EtatApplication>,
    demande: DemandeMouvement,
) -> Resultat<MouvementVue> {
    etat.avec(|s| s.mouvement_especes(&demande))
}

/// Total d'un comptage.
#[tauri::command]
pub fn evaluer_comptage(
    etat: State<'_, EtatApplication>,
    lignes: Vec<LigneComptage>,
) -> Resultat<i64> {
    etat.avec(|s| s.evaluer_comptage(&lignes))
}

/// Fermeture de session.
#[tauri::command]
pub fn fermer_session(
    etat: State<'_, EtatApplication>,
    comptage: Vec<LigneComptage>,
) -> Resultat<RapportFermetureVue> {
    etat.avec(|s| s.fermer_session(&comptage))
}

/// Clôture Z.
#[tauri::command]
pub fn cloture_z(etat: State<'_, EtatApplication>) -> Resultat<ClotureZVue> {
    etat.avec(|s| s.cloture_z())
}

/// Mode formation.
#[tauri::command]
pub fn definir_mode_formation(
    etat: State<'_, EtatApplication>,
    actif: bool,
) -> Resultat<EtatPosteVue> {
    etat.avec(|s| s.definir_mode_formation(actif))
}

/// État de la synchronisation.
#[tauri::command]
pub fn etat_synchronisation(etat: State<'_, EtatApplication>) -> Resultat<SynchroVue> {
    etat.avec(|s| s.etat_synchronisation())
}
