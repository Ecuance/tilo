// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Types de requêtes et de réponses sérialisables (serde) pour l'IPC avec l'IHM, **sans
//! dépendance à Tauri**. Les montants circulent en **centimes entiers** (`i64`), les quantités en
//! **millièmes** ; aucun nombre flottant (CLAUDE.md règle 9, ADR 0004). L'IHM n'effectue aucun
//! calcul : elle affiche les vues calculées et signées par Rust et transmet des intentions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

mod exploitation;
pub use exploitation::{
    MotifVerrouillageDto, VueFichierSauvegarde, VueHeureCorrigee, VueSauvegarde,
    VueVerificationIntegrite,
};

/// Mode d'exploitation affiché.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModePoste {
    /// Exploitation réelle.
    Reel,
    /// Mode formation (base séparée, marquage « FORMATION », aucun effet sur les totaux réels).
    Formation,
}

/// Marquage obligatoire à l'écran et sur les justificatifs en mode formation (CLAUDE.md règle 4).
pub const MARQUAGE_FORMATION: &str = "FORMATION";

/// Montants HT / TVA / TTC en centimes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MontantsDto {
    /// Hors taxes.
    pub ht: i64,
    /// TVA.
    pub tva: i64,
    /// Toutes taxes comprises.
    pub ttc: i64,
}

/// Nombre de pièces ou billets d'une coupure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CoupureDto {
    /// Valeur faciale en centimes (2000 = billet de 20 €).
    pub valeur: u32,
    /// Nombre compté.
    pub nombre: u32,
}

/// Comptage d'un fond ou d'une caisse : coupures et autres moyens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComptageDto {
    /// Espèces par coupure (chaque valeur au plus une fois).
    pub coupures: Vec<CoupureDto>,
    /// Autres moyens comptés (code du moyen → centimes).
    #[serde(default)]
    pub autres: BTreeMap<String, i64>,
}

/// Règlement saisi.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReglementDto {
    /// Code du moyen (`ESPECES`, `CB`…).
    pub moyen: String,
    /// Montant apporté en centimes (négatif : remboursement).
    pub montant: i64,
    /// Référence externe (autorisation, n° de chèque).
    #[serde(default)]
    pub ref_externe: Option<String>,
}

/// Type de remise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeRemiseDto {
    /// Pourcentage en points de base (1 000 = 10 %).
    Pourcent {
        /// Points de base.
        points_de_base: u16,
    },
    /// Montant en centimes.
    Montant {
        /// Centimes.
        centimes: i64,
    },
    /// Offert (ligne seulement).
    Offert,
}

/// Remise manuelle (ligne ou ticket).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RemiseDto {
    /// Type.
    pub type_remise: TypeRemiseDto,
    /// Libellé imprimé.
    pub libelle: String,
    /// Code motif.
    #[serde(default)]
    pub motif: Option<String>,
}

/// Ligne retournée d'un ticket d'origine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LigneRetourDto {
    /// Numéro de la ligne dans le ticket d'origine.
    pub num: u32,
    /// Quantité retournée, en millièmes (positive).
    pub quantite_milli: i64,
}

/// Nature d'un mouvement d'espèces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureMouvementDto {
    /// Apport au tiroir.
    Apport,
    /// Prélèvement (vers le coffre).
    Prelevement,
    /// Dépense payée en espèces.
    Depense,
}

/// Requête de l'IHM (intention). Sérialisée `{"type": "...", ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Requete {
    /// État du poste.
    Etat,
    /// Connexion d'un opérateur (JET `CONNEXION` / `ECHEC_CONNEXION`).
    Connexion {
        /// Identifiant.
        operateur_id: String,
        /// PIN (jamais journalisé).
        pin: String,
    },
    /// Déconnexion (JET `DECONNEXION`).
    Deconnexion,
    /// Verrouillage de la caisse sans perte du panier (F-SEC-03, JET `DECONNEXION`).
    Verrouiller {
        /// Motif (demande de l'opérateur ou inactivité).
        motif: MotifVerrouillageDto,
    },
    /// Changement rapide d'opérateur (F-SEC-03, `DECONNEXION` puis `CONNEXION`), panier
    /// conservé.
    ChangerOperateur {
        /// Identifiant du nouvel opérateur.
        operateur_id: String,
        /// PIN (jamais journalisé).
        pin: String,
    },
    /// Correction de l'heure confirmée par un responsable (TECH-HORO-01, `HEURE_CORRIGEE`).
    CorrigerHeure {
        /// Responsable.
        responsable_id: String,
        /// PIN du responsable.
        pin: String,
    },
    /// Sauvegarde vérifiée des bases du poste (F-ADM-04).
    Sauvegarder,
    /// Vérification d'intégrité complète des bases du poste (F-FIS-06).
    VerifierIntegrite,
    /// Ouverture d'une session de caisse avec fond compté.
    OuvrirSession {
        /// Fond de caisse.
        fond: ComptageDto,
    },
    /// Panier en cours.
    Panier,
    /// Ajout d'une ligne.
    AjouterLigne {
        /// Code article.
        code_article: String,
        /// Quantité en millièmes (1 000 = une pièce).
        quantite_milli: i64,
    },
    /// Retrait d'une ligne (JET `LIGNE_SUPPRIMEE`).
    RetirerLigne {
        /// Numéro de ligne.
        num: u32,
        /// Code motif.
        #[serde(default)]
        motif: Option<String>,
    },
    /// Remise manuelle de ligne.
    RemiseLigne {
        /// Numéro de ligne.
        num: u32,
        /// Remise.
        remise: RemiseDto,
    },
    /// Remise de ticket.
    RemiseTicket {
        /// Remise.
        remise: RemiseDto,
    },
    /// Abandon du panier (JET `VENTE_ABANDONNEE`).
    AbandonnerPanier {
        /// Motif.
        motif: String,
    },
    /// Validation du panier avec ses règlements : ticket scellé, stocké, mis en file d'envoi.
    Valider {
        /// Règlements.
        reglements: Vec<ReglementDto>,
        /// Identifiant du panier validé (`VuePanier.commande`) : un double appui ou une relance
        /// avec le même identifiant rend le ticket déjà scellé, sans en créer un second
        /// (F-ENC-16, LEG-INALT-03).
        #[serde(default)]
        commande: Option<String>,
    },
    /// File des commandes à table reçues des bornes (F-RES-12, non fiscales).
    CommandesTable,
    /// Reprise d'une commande à table dans le panier (lignes rejouées par le catalogue du poste).
    ReprendreCommandeTable {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Changement d'état d'une commande à table (`EN_PREPARATION`, `SERVIE`, `ANNULEE`).
    MarquerCommandeTable {
        /// Identifiant de la commande.
        commande_id: String,
        /// Nouvel état.
        etat: String,
    },
    /// Refus du serveur sur les commandes à table, lus par l'opérateur : ne plus les afficher.
    MasquerAvisTables,
    /// Appel du serveur ou demande d'addition traité.
    TraiterDemandeTable {
        /// Identifiant de la demande.
        demande_id: i64,
    },
    /// File des commandes du site à remettre au comptoir (F-WEB-03, non fiscales).
    CommandesRetrait,
    /// Demande au serveur de réserver à ce poste une commande à payer au retrait.
    ReserverRetrait {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Rend la réservation d'une commande.
    LibererRetrait {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Reprise d'une commande réservée dans le panier (lignes rejouées par le catalogue du poste).
    EncaisserRetrait {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Remise d'une commande déjà payée en ligne.
    RemettreRetrait {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Annulation totale d'un ticket (contre-passation, jamais de suppression).
    Annuler {
        /// Numéro du ticket d'origine.
        numero: String,
        /// Code motif.
        motif_code: String,
        /// Motif libre.
        #[serde(default)]
        motif: Option<String>,
    },
    /// Retour partiel (cumul contrôlé, INV-INALT-06).
    Retourner {
        /// Numéro du ticket d'origine.
        numero: String,
        /// Lignes retournées.
        lignes: Vec<LigneRetourDto>,
        /// Remboursements (montants négatifs, exacts).
        remboursements: Vec<ReglementDto>,
        /// Code motif.
        motif_code: String,
        /// Motif libre.
        #[serde(default)]
        motif: Option<String>,
    },
    /// Mouvement d'espèces de la session ouverte.
    MouvementEspeces {
        /// Nature.
        nature: NatureMouvementDto,
        /// Montant en centimes (positif).
        montant: i64,
        /// Code motif.
        motif_code: String,
        /// Motif libre.
        #[serde(default)]
        motif: Option<String>,
        /// Référence du justificatif.
        #[serde(default)]
        justificatif: Option<String>,
    },
    /// Fermeture de la session avec comptage.
    FermerSession {
        /// Comptage.
        comptage: ComptageDto,
        /// Motif d'un écart au-delà du seuil.
        #[serde(default)]
        motif_ecart: Option<String>,
    },
    /// Clôture Z de la journée, avec cascade M / A.
    ClotureZ {
        /// Forcer (`true`) ou interdire (`false`) la clôture mensuelle ; par défaut, cascade
        /// le dernier jour du mois.
        #[serde(default)]
        cascade_mensuelle: Option<bool>,
    },
    /// Duplicata d'un ticket (JET `DUPLICATA`) ; accord d'un responsable exigé dès le 2ᵉ
    /// duplicata d'un même ticket (D-INA-06).
    Duplicata {
        /// Numéro du ticket.
        numero: String,
        /// Motif.
        motif: String,
        /// Accord d'un responsable (identifiant et PIN, jamais journalisé), dès le 2ᵉ duplicata.
        #[serde(default)]
        responsable: Option<AutorisationDto>,
    },
    /// Entrée en mode formation, autorisée par un responsable (JET `ENTREE_ECOLE`).
    EntrerFormation {
        /// Identifiant du responsable.
        responsable_id: String,
        /// PIN du responsable.
        pin: String,
    },
    /// Sortie du mode formation (JET `SORTIE_ECOLE`).
    SortirFormation,
    /// Arrêt propre (JET `ARRET`).
    Arret,
    /// Consultation des tickets scellés du mode courant, relus depuis la base locale (lecture
    /// seule, persistants après redémarrage), du plus récent au plus ancien, par page.
    Tickets {
        /// Filtre et pagination.
        #[serde(default)]
        filtre: FiltreTicketsDto,
    },
    /// Lecture d'un ticket scellé du mode courant (lecture seule : ni JET ni réimpression).
    LireTicket {
        /// Numéro de document (`<etab>-<poste>-<séquence>`).
        numero: String,
    },
    /// Ouverture du tiroir sans vente, motivée (JET `TIROIR_SANS_VENTE`, F-SES-03).
    OuvrirTiroir {
        /// Motif (liste fermée).
        motif: MotifTiroirDto,
        /// Commentaire libre.
        #[serde(default)]
        commentaire: Option<String>,
        /// Autorisation d'un responsable, exigée au-delà du seuil d'ouvertures par session.
        #[serde(default)]
        responsable: Option<AutorisationDto>,
    },
    /// Retrait de la remise manuelle d'une ligne du panier (avant validation, sans effet fiscal).
    RetirerRemiseLigne {
        /// Numéro de ligne.
        num: u32,
    },
    /// Retrait d'une remise de ticket du panier (avant validation, sans effet fiscal).
    RetirerRemiseTicket {
        /// Indice de la remise dans `VuePanier.remises_ticket` (à partir de 0).
        indice: u32,
    },
    /// Évaluation d'un retour (quantités restantes retournables, remboursement exact calculé au
    /// prorata par `tilo-domain`, cumul des retours antérieurs vérifié), sans écriture.
    EvaluerRetour {
        /// Ticket d'origine.
        numero: String,
        /// Lignes et quantités envisagées (vide : seulement les quantités retournables).
        #[serde(default)]
        lignes: Vec<LigneRetourDto>,
    },
    /// Impression de l'**original** d'un ticket du mode courant (enregistrement `IMPRESSION`,
    /// MS § 3.4.5) ; refusée si le ticket a déjà été remis (demander un duplicata).
    Imprimer {
        /// Numéro du ticket.
        numero: String,
    },
    /// Grille d'articles du jeu de catalogue appliqué : prix et taux résolus par `tilo-domain`
    /// à l'instant, dans le régime du ticket en cours ; filtre de catégorie et recherche faits
    /// en Rust (ADR 0004 point 1).
    Articles {
        /// Catégorie (code) ; toutes si absente.
        #[serde(default)]
        categorie: Option<String>,
        /// Texte recherché dans le code ou le libellé (casse et accents ignorés).
        #[serde(default)]
        recherche: Option<String>,
    },
    /// Choix du régime de consommation du ticket en cours (`SUR_PLACE`, `A_EMPORTER`,
    /// `LIVRAISON`…), avant sa première ligne (F-TAR-01, CAT § 7.1 `regime_panier`).
    ChoisirRegime {
        /// Code du régime.
        regime: String,
    },
    /// Rapport X (non fiscal, sans remise à zéro) : calcul sur l'intervalle ouvert depuis le
    /// dernier Z par le moteur des clôtures, JET `RAPPORT_X` à chaque affichage ou impression
    /// (CL § 10.3, INV-CLO-16).
    RapportX {
        /// Imprimer le rapport (sinon affichage seul).
        #[serde(default)]
        imprimer: bool,
    },
    /// Clôtures scellées (Z, M, A) du mode courant, de la plus récente à la plus ancienne.
    ListeClotures {
        /// Nombre maximal (20 par défaut, 200 au plus).
        #[serde(default)]
        limite: Option<u32>,
    },
    /// Impression d'une clôture scellée, rendue depuis son canon (CL § 10.1) : original à la
    /// première remise, ensuite duplicata (motif obligatoire, responsable dès le 2ᵉ, D-INA-06).
    ImprimerCloture {
        /// Position de l'enregistrement `CLOTURE` dans la chaîne du mode courant.
        seq: u64,
        /// Motif d'un duplicata (liste fermée ou texte libre).
        #[serde(default)]
        motif: Option<String>,
        /// Accord d'un responsable, dès le 2ᵉ duplicata.
        #[serde(default)]
        responsable: Option<AutorisationDto>,
    },
    /// Prix modifié à la volée sur une ligne du panier (F-ENC-07) : le prix du référentiel est
    /// conservé (`prix_reference` du canon) et un JET `PRIX_MODIFIE` est scellé dans la
    /// transaction du ticket. Un caissier doit obtenir l'accord d'un responsable (F-SEC-04).
    ModifierPrix {
        /// Numéro de ligne.
        num: u32,
        /// Nouveau prix unitaire, centimes (base du panier, positif ou nul).
        pu: i64,
        /// Code motif (obligatoire).
        motif: String,
        /// Accord d'un responsable (exigé pour un caissier).
        #[serde(default)]
        responsable: Option<AutorisationDto>,
    },
    /// Mise en attente du panier en cours (F-ENC-09) : non fiscal, retrouvé après redémarrage.
    MettreEnAttente {
        /// Nom donné au panier (« Table 4 »…).
        #[serde(default)]
        nom: Option<String>,
    },
    /// Paniers en attente du mode courant.
    PaniersAttente,
    /// Reprise d'un panier en attente (rejoué à l'identique par `tilo-domain`).
    ReprendrePanier {
        /// Identifiant du panier (`VuePanierAttente.id`).
        id: String,
    },
    /// Abandon d'un panier en attente (JET `VENTE_ABANDONNEE`).
    AbandonnerAttente {
        /// Identifiant du panier.
        id: String,
        /// Motif.
        motif: String,
    },
    /// Solde d'un bon d'avoir (F-PAI-08) : montant émis par le retour `numero` moins les
    /// utilisations, déduit des enregistrements scellés de la chaîne (aucun solde mutable).
    SoldeAvoir {
        /// Numéro du ticket de retour qui a émis le bon.
        numero: String,
    },
    /// Paiement par carte au TPE intégré : paiement, réconciliation, annulation, état
    /// (F-PAI-04, MS § 6.4).
    Tpe {
        /// Action.
        action: crate::ipc_tpe::ActionTpe,
    },
    /// Plan de salle et occupation des tables (F-RES-01).
    PlanSalle,
    /// Ouvre une table dans le panier (nouvelle commande ou reprise de la commande ouverte).
    OuvrirTable {
        /// Code de la table.
        table: String,
        /// Couverts (à l'ouverture ou pour corriger).
        #[serde(default)]
        couverts: Option<u16>,
    },
    /// Pose la table (le panier retourne sur la table) ; pendant un partage, l'annule.
    PoserTable,
    /// Envoie en préparation les lignes nouvelles ou modifiées de la table (F-RES-02).
    EnvoyerPreparation,
    /// Transfère une commande vers une table libre (F-RES-05).
    TransfererTable {
        /// Table d'origine.
        de: String,
        /// Table de destination (libre).
        vers: String,
    },
    /// Fusionne la commande d'une table dans celle d'une autre (F-RES-05).
    FusionnerTables {
        /// Table fusionnée (libérée).
        source: String,
        /// Table qui reçoit les lignes.
        cible: String,
    },
    /// Affecte une ligne à un couvert (partage par couvert) ; `None` : ligne commune.
    AffecterCouvert {
        /// Numéro de ligne.
        num: u32,
        /// Couvert.
        #[serde(default)]
        couvert: Option<u16>,
    },
    /// Partage par article : les lignes choisies forment une part encaissée seule (un ticket).
    ScinderTable {
        /// Lignes et quantités prises.
        lignes: Vec<PartScissionDto>,
    },
    /// Calcule les parts d'une addition (un ticket, N règlements).
    CalculerPartage {
        /// Mode de partage.
        partage: ModePartageDto,
    },
}

/// Opérateur connecté.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueOperateur {
    /// Identifiant.
    pub id: String,
    /// Nom affiché.
    pub nom_affiche: String,
    /// Rôle (`CAISSIER`, `RESPONSABLE`).
    pub role: String,
}

/// Ligne du panier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueLignePanier {
    /// Numéro (stable dans le panier).
    pub num: u32,
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité en millièmes.
    pub quantite_milli: i64,
    /// Prix unitaire (base du panier), centimes.
    pub pu: i64,
    /// Brut `arrondir(pu × q)`, centimes.
    pub brut: i64,
    /// Taux de TVA en points de base.
    pub taux_bp: Option<u16>,
    /// Libellés des remises de la ligne.
    pub remises: Vec<String>,
    /// Libellé de la remise manuelle de la ligne (retirable par `RETIRER_REMISE_LIGNE`).
    #[serde(default)]
    pub remise_manuelle: Option<String>,
    /// Prix du référentiel quand le prix a été modifié (affiché barré), centimes.
    #[serde(default)]
    pub prix_reference: Option<i64>,
}

/// Panier en cours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VuePanier {
    /// Mode.
    pub mode: ModePoste,
    /// Marquages à afficher (`FORMATION`).
    pub marquages: Vec<String>,
    /// Lignes.
    pub lignes: Vec<VueLignePanier>,
    /// Libellés des remises de ticket.
    pub remises_ticket: Vec<String>,
    /// Totaux provisoires calculés par Rust.
    pub totaux: MontantsDto,
    /// Régime de consommation du ticket (choisi, sinon régime par défaut du poste) ; absent si
    /// le catalogue ne connaît pas les régimes.
    #[serde(default)]
    pub regime: Option<String>,
    /// Régimes proposés au choix (vide : pas de choix par ticket).
    #[serde(default)]
    pub regimes: Vec<String>,
    /// Identifiant du panier, à renvoyer avec `VALIDER` (idempotence, F-ENC-16) ; absent
    /// sans panier.
    #[serde(default)]
    pub commande: Option<String>,
    /// Nombre de paniers en attente dans le mode courant (F-ENC-09).
    #[serde(default)]
    pub nb_en_attente: u32,
}

/// Ligne d'un ticket scellé.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueLigneTicket {
    /// Numéro.
    pub num: u32,
    /// Ligne de l'original (corrections).
    pub ref_num: Option<u32>,
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité en millièmes (négative sur une correction).
    pub quantite_milli: i64,
    /// Prix unitaire, centimes.
    pub pu: i64,
    /// Taux de TVA en points de base.
    pub taux_bp: Option<u32>,
    /// Montants nets de la ligne.
    pub net: MontantsDto,
}

/// Ventilation par taux.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTva {
    /// Taux en points de base.
    pub taux_bp: u32,
    /// Montants.
    pub montants: MontantsDto,
}

/// Règlement figé.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueReglement {
    /// Moyen.
    pub moyen: String,
    /// Montant apporté.
    pub montant: i64,
    /// Monnaie rendue.
    pub rendu: i64,
}

/// Ticket scellé (relu depuis son canon signé).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTicket {
    /// Numéro de document (`<etab>-<poste>-<séquence>`).
    pub numero: String,
    /// Source.
    pub source_id: String,
    /// Position dans la chaîne.
    pub seq: u64,
    /// Empreinte SHA-512 (hex).
    pub hash: String,
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`).
    pub nature: String,
    /// Mode.
    pub mode: ModePoste,
    /// Marquages (`FORMATION`, `DUPLICATA`).
    pub marquages: Vec<String>,
    /// Journée commerciale.
    pub date_metier: String,
    /// Instant (RFC 3339).
    pub horodatage: String,
    /// Opérateur.
    pub operateur: Option<String>,
    /// Ticket d'origine (correction).
    pub origine: Option<String>,
    /// Lignes.
    pub lignes: Vec<VueLigneTicket>,
    /// TVA par taux.
    pub tva: Vec<VueTva>,
    /// Totaux.
    pub totaux: MontantsDto,
    /// Règlements.
    pub reglements: Vec<VueReglement>,
    /// Émis hors ligne.
    pub hors_ligne: bool,
}

/// Session de caisse ouverte.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueSession {
    /// Source.
    pub source_id: String,
    /// `seq` de l'ouverture.
    pub seq: u64,
    /// Opérateur d'ouverture.
    pub operateur_id: String,
    /// Fond d'ouverture (espèces).
    pub fond: i64,
    /// Espèces attendues dans le tiroir.
    pub attendu_especes: i64,
    /// Tickets rattachés.
    pub nb_tickets: i64,
    /// Encaissements nets par autre moyen.
    pub nets: BTreeMap<String, i64>,
}

/// Résultat d'une fermeture de session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueFermeture {
    /// Espèces attendues.
    pub attendu: i64,
    /// Espèces comptées.
    pub compte: Option<i64>,
    /// Écart (compté − attendu).
    pub ecart: Option<i64>,
    /// Tickets de la session.
    pub nb_tickets: i64,
    /// `seq` de la fermeture.
    pub seq: u64,
}

/// Clôture scellée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCloture {
    /// Niveau (`J`, `M`, `A`).
    pub niveau: String,
    /// Numéro dans le niveau.
    pub numero_niveau: u64,
    /// Début de période.
    pub date_debut: String,
    /// Fin de période.
    pub date_fin: String,
    /// Chiffre d'affaires de la période.
    pub ca: MontantsDto,
    /// Grand total perpétuel TTC (jamais remis à zéro).
    pub perpetuel_ttc: i64,
    /// Grand total perpétuel en valeur absolue cumulée.
    pub perpetuel_abs_ttc: i64,
    /// Espèces attendues (si des sessions ont eu lieu).
    pub especes_attendu: Option<i64>,
    /// Position dans la chaîne.
    pub seq: u64,
    /// Empreinte (hex).
    pub hash: String,
    /// Déjà remise (imprimée) : une nouvelle impression est un duplicata.
    #[serde(default)]
    pub remise: bool,
}

/// Tête d'une chaîne.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTete {
    /// Source.
    pub source_id: String,
    /// Dernier `seq` (0 : genèse seule).
    pub seq: u64,
    /// Dernier hash (hex), ou genèse.
    pub hash: String,
}

/// État fiscal d'une chaîne reconstruit à partir des enregistrements (identique après
/// redémarrage).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EtatChaineDto {
    /// Tête.
    pub tete: VueTete,
    /// Session ouverte.
    pub session: Option<VueSession>,
    /// Dernier jour clos.
    pub date_close: Option<String>,
    /// Dernières clôtures J, M, A.
    pub dernieres_clotures: Vec<VueCloture>,
    /// Exercice en cours.
    pub exercice: String,
    /// Tickets dans la chaîne.
    pub nb_tickets: u64,
}

/// État du poste.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EtatPoste {
    /// Mode courant.
    pub mode: ModePoste,
    /// Marquages à afficher en permanence (`FORMATION`).
    pub marquages: Vec<String>,
    /// Version logicielle.
    pub version: String,
    /// Opérateur connecté.
    pub operateur: Option<VueOperateur>,
    /// Lignes du panier en cours.
    pub lignes_panier: usize,
    /// Chaîne réelle.
    pub reel: EtatChaineDto,
    /// Chaîne de formation.
    pub formation: EtatChaineDto,
    /// Dernière synchronisation réussie (le serveur a répondu).
    pub en_ligne: bool,
    /// Enregistrements réels non acquittés par le serveur.
    pub en_attente_sync: u64,
    /// Dernière erreur de synchronisation.
    pub derniere_erreur_sync: Option<String>,
    /// Blocage (redémarrage requis).
    pub bloque: Option<String>,
    /// Journée commerciale réelle antérieure à aujourd'hui dont le Z n'est pas fait (Z de
    /// secours à produire, CL § 5.2) : à afficher « Journée du … non clôturée ».
    #[serde(default)]
    pub journee_non_cloturee: Option<String>,
    /// Caisse verrouillée (F-SEC-03) : panier conservé, déverrouillage par `CONNEXION`.
    #[serde(default)]
    pub verrouille: bool,
    /// Envoi au serveur suspendu après un refus définitif (motif) : la vente continue hors
    /// ligne ; l'envoi reprend sur demande de l'opérateur ou au redémarrage.
    #[serde(default)]
    pub sync_suspendue: Option<String>,
    /// Mise à jour du catalogue refusée (poste bloqué, non enrôlé, publication refusée) : le
    /// poste vend avec le dernier catalogue appliqué.
    #[serde(default)]
    pub erreur_referentiel: Option<String>,
    /// Paiements par carte acceptés du mode courant que ne cite aucun ticket (panier abandonné,
    /// règlement retiré, coupure) : le client est débité sans vente. Avertissement permanent,
    /// non bloquant : utiliser le paiement ou l'annuler au TPE (F-PAI-04).
    #[serde(default)]
    pub paiements_sans_ticket: Vec<crate::ipc_tpe::VueTentativeCarte>,
}

/// Réponse du noyau. Sérialisée `{"type": "...", "donnees": ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", content = "donnees", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Reponse {
    /// Opération effectuée, sans donnée.
    Ok,
    /// État du poste.
    Etat(Box<EtatPoste>),
    /// Opérateur connecté.
    Operateur(VueOperateur),
    /// Sauvegarde vérifiée (F-ADM-04).
    Sauvegarde(VueSauvegarde),
    /// Heure corrigée (TECH-HORO-01).
    HeureCorrigee(VueHeureCorrigee),
    /// Vérification d'intégrité (F-FIS-06).
    VerificationIntegrite(VueVerificationIntegrite),
    /// Session ouverte (après ouverture ou mouvement).
    Session(VueSession),
    /// Panier.
    Panier(VuePanier),
    /// Ticket scellé.
    Ticket(Box<VueTicket>),
    /// Fermeture de session.
    Fermeture(VueFermeture),
    /// Clôtures scellées (Z, puis M et A en cascade).
    Clotures(Vec<VueCloture>),
    /// Page de tickets scellés.
    Tickets(PageTickets),
    /// Ouverture du tiroir sans vente journalisée.
    Tiroir(VueTiroir),
    /// Évaluation d'un retour.
    EvaluationRetour(VueEvaluationRetour),
    /// Remise d'un justificatif (impression de l'original).
    Impression(VueImpression),
    /// Grille d'articles.
    Articles(VueGrille),
    /// Rapport X (non fiscal).
    RapportX(Box<VueRapportX>),
    /// Paniers en attente du mode courant, du plus ancien au plus récent.
    PaniersAttente(Vec<VuePanierAttente>),
    /// Solde d'un bon d'avoir.
    SoldeAvoir(VueSoldeAvoir),
    /// Plan de salle (F-RES-01).
    PlanSalle(VuePlanSalle),
    /// Table ouverte dans le panier.
    Table(Box<VueTable>),
    /// Bons de préparation émis (F-RES-02).
    Envoi(VueEnvoi),
    /// Parts d'une addition partagée (F-RES-04).
    Partage(VuePartage),
    /// File des commandes à table (F-RES-12).
    CommandesTable(VueCommandesTable),
    /// File des commandes du site (F-WEB-03).
    CommandesRetrait(VueCommandesRetrait),
    /// TPE intégré : terminal, résultat du paiement, tentatives à traiter (F-PAI-04).
    Tpe(Box<crate::ipc_tpe::VueTpe>),
}

/// Ligne d'une commande à table (valeurs indicatives de la borne ; le poste rejoue la ligne).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueLigneCommandeTable {
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité en millièmes.
    pub quantite_milli: i64,
    /// Total TTC indicatif, centimes.
    pub total_ttc: i64,
}

/// Commande passée sur une borne de table (non fiscale, TECH-RES-01).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCommandeTable {
    /// Identifiant (repris par `REPRENDRE_COMMANDE_TABLE`).
    pub commande_id: String,
    /// Numéro d'affichage (non fiscal).
    pub numero: i64,
    /// Table.
    pub table: String,
    /// État (`RECUE`, `PRISE_EN_CHARGE`, `EN_PREPARATION`, `SERVIE`).
    pub etat: String,
    /// Réception (RFC 3339).
    pub recue_le: String,
    /// Total TTC indicatif calculé par la borne, centimes (le ticket du poste fait foi).
    pub total_ttc: i64,
    /// Poste qui tient la commande, seul à pouvoir l'encaisser ; absent si elle est libre.
    pub prise_par: Option<String>,
    /// Lignes.
    pub lignes: Vec<VueLigneCommandeTable>,
}

/// Appel du serveur ou demande d'addition en attente.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueDemandeTable {
    /// Identifiant.
    pub demande_id: i64,
    /// Table.
    pub table: String,
    /// `APPEL_SERVEUR` ou `ADDITION`.
    pub nature: String,
    /// Émission (RFC 3339).
    pub emise_le: String,
}

/// File des commandes à table connue du poste.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCommandesTable {
    /// Commandes ouvertes, par numéro.
    pub commandes: Vec<VueCommandeTable>,
    /// Demandes non traitées.
    pub demandes: Vec<VueDemandeTable>,
    /// Changements en attente d'envoi au serveur.
    pub en_attente_envoi: u32,
    /// Dernière lecture réussie de la file (RFC 3339).
    pub lue_le: Option<String>,
    /// Dernière erreur de synchronisation.
    pub erreur: Option<String>,
    /// Commande reprise dans le panier en cours.
    pub reprise: Option<String>,
    /// Le serveur n'a pas (encore) confirmé que ce poste tient la commande reprise : un autre poste
    /// peut l'encaisser aussi. Avertissement, non bloquant (vente hors ligne).
    pub reprise_non_confirmee: bool,
    /// Refus du serveur à lire, du plus ancien au plus récent (`MASQUER_AVIS_TABLES`).
    pub avis: Vec<String>,
}

/// Commande du site à remettre au comptoir (F-WEB-03).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCommandeRetrait {
    /// Identifiant.
    pub commande_id: String,
    /// Numéro annoncé par le client.
    pub numero: i64,
    /// État (`PAYEE`, `PAYEE_A_RETIRER`, `EN_PREPARATION`, `PRETE`).
    pub etat: String,
    /// `AU_RETRAIT` : à encaisser ; `EN_LIGNE` : déjà payée.
    pub mode: String,
    /// Nom donné pour le retrait.
    pub nom: Option<String>,
    /// Début du créneau (RFC 3339).
    pub creneau_debut: String,
    /// Fin du créneau (RFC 3339).
    pub creneau_fin: String,
    /// Total annoncé au client, centimes (le ticket du poste fait foi).
    pub total_ttc: i64,
    /// Lignes.
    pub lignes: Vec<VueLigneCommandeTable>,
    /// Poste qui a réservé l'encaissement.
    pub reservee_par: Option<String>,
    /// Réservée par ce poste : encaissable, même hors ligne.
    pub reservee_ici: bool,
    /// Réservation demandée, réponse du serveur attendue.
    pub reservation_demandee: bool,
}

/// File des commandes du site connue du poste.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCommandesRetrait {
    /// Commandes, par créneau.
    pub commandes: Vec<VueCommandeRetrait>,
    /// Actions en attente d'envoi au serveur.
    pub en_attente_envoi: u32,
    /// Dernière lecture réussie de la file (RFC 3339).
    pub lue_le: Option<String>,
    /// Dernière erreur de synchronisation.
    pub erreur: Option<String>,
    /// Dernière action refusée par le serveur.
    pub avis: Option<String>,
    /// Commande reprise dans le panier en cours.
    pub reprise: Option<String>,
    /// Total du panier moins total annoncé au client, centimes, pour la commande reprise.
    pub ecart: Option<i64>,
}

/// Panier en attente (non fiscal, F-ENC-09).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VuePanierAttente {
    /// Identifiant (repris par `REPRENDRE_PANIER`).
    pub id: String,
    /// Nom donné par l'opérateur.
    pub nom: Option<String>,
    /// Instant de la mise en attente (RFC 3339).
    pub mis_en_attente: String,
    /// Opérateur.
    pub operateur: String,
    /// Nombre de lignes.
    pub nb_lignes: u32,
    /// Total TTC à la mise en attente, centimes.
    pub ttc: i64,
    /// Régime de consommation du ticket.
    pub regime: Option<String>,
}

/// Solde d'un bon d'avoir, déduit des enregistrements scellés (F-PAI-08, F-COR-03).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueSoldeAvoir {
    /// Numéro du ticket de retour qui a émis le bon (identifiant du bon).
    pub numero: String,
    /// Montant émis, centimes (positif).
    pub emis: i64,
    /// Montant déjà utilisé (net des annulations), centimes.
    pub utilise: i64,
    /// Solde restant utilisable, centimes.
    pub solde: i64,
}

/// Filtre de consultation des tickets (tous les champs sont facultatifs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FiltreTicketsDto {
    /// Journée commerciale minimale (`AAAA-MM-JJ`, incluse).
    #[serde(default)]
    pub date_du: Option<String>,
    /// Journée commerciale maximale (`AAAA-MM-JJ`, incluse).
    #[serde(default)]
    pub date_au: Option<String>,
    /// Session de caisse (`seq` de son ouverture).
    #[serde(default)]
    pub session_seq: Option<u64>,
    /// Curseur : tickets de `seq` strictement inférieur (valeur `suivant` de la page précédente).
    #[serde(default)]
    pub avant_seq: Option<u64>,
    /// Taille de page (50 par défaut, 200 au plus).
    #[serde(default)]
    pub limite: Option<u32>,
}

/// Résumé d'un ticket scellé (liste de consultation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueResumeTicket {
    /// Numéro de document.
    pub numero: String,
    /// Position dans la chaîne.
    pub seq: u64,
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`).
    pub nature: String,
    /// Journée commerciale.
    pub date_metier: String,
    /// Instant (RFC 3339).
    pub horodatage: String,
    /// Total TTC, centimes.
    pub ttc: i64,
    /// Opérateur.
    pub operateur: Option<String>,
    /// Session de caisse (`seq` de son ouverture).
    pub session_seq: Option<u64>,
    /// Ticket d'origine (correction).
    pub origine: Option<String>,
    /// Au moins une correction (annulation, retour) de la chaîne référence ce ticket.
    pub corrige: bool,
    /// Émis hors ligne.
    pub hors_ligne: bool,
}

/// Page de consultation des tickets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PageTickets {
    /// Mode de la chaîne consultée.
    pub mode: ModePoste,
    /// Marquages (`FORMATION`).
    pub marquages: Vec<String>,
    /// Tickets, du plus récent au plus ancien.
    pub tickets: Vec<VueResumeTicket>,
    /// Curseur de la page suivante (`avant_seq`), absent en fin de liste.
    pub suivant: Option<u64>,
}

/// Motif d'une ouverture du tiroir sans vente (INA § 6.4.3, liste fermée).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MotifTiroirDto {
    /// Faire de la monnaie.
    Monnaie,
    /// Contrôle du contenu.
    Controle,
    /// Fond de caisse.
    Fond,
    /// Autre motif (commentaire recommandé).
    Autre,
}

/// Autorisation ponctuelle d'un responsable (identifiant et PIN, jamais journalisé).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AutorisationDto {
    /// Identifiant du responsable.
    pub responsable_id: String,
    /// PIN du responsable.
    pub pin: String,
}

/// Résultat d'une ouverture du tiroir sans vente.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTiroir {
    /// `seq` du JET `TIROIR_SANS_VENTE` qui justifie l'ouverture.
    pub seq: u64,
    /// Empreinte du JET (hex).
    pub hash: String,
    /// Rang de cette ouverture sans vente dans la session.
    pub rang_session: u32,
    /// Seuil d'ouvertures par session au-delà duquel un responsable est exigé (D-INA-06).
    pub seuil_session: u32,
    /// Gravité ALERTE (au-delà du seuil).
    pub alerte: bool,
    /// Commande physique : `COMMANDEE`, `AUCUN_PILOTE` (pilote non branché) ou `ECHEC`.
    pub commande: String,
    /// Erreur du pilote, en français.
    pub erreur_commande: Option<String>,
}

/// Ligne d'un ticket de vente et sa quantité encore retournable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueLigneRetournable {
    /// Numéro de la ligne dans le ticket d'origine.
    pub num: u32,
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité vendue, millièmes.
    pub quantite_vendue: i64,
    /// Quantité déjà retournée (retours antérieurs de la chaîne), millièmes.
    pub deja_retournee: i64,
    /// Quantité encore retournable, millièmes.
    pub retournable: i64,
}

/// Évaluation d'un retour, calculée par Rust (le front ne calcule rien).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueEvaluationRetour {
    /// Ticket d'origine.
    pub numero: String,
    /// Lignes retournables (lignes de premier niveau).
    pub lignes: Vec<VueLigneRetournable>,
    /// Montants (négatifs) du retour demandé ; zéro sans ligne demandée.
    pub montants: MontantsDto,
    /// Remboursement exact à saisir (négatif), centimes.
    pub remboursement: i64,
}

/// Remise d'un justificatif imprimé (enregistrement `IMPRESSION` scellé, MS § 3.4.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueImpression {
    /// Identifiant de l'enregistrement `IMPRESSION` (`<source>-I<num_doc>`, INA § 8.2).
    pub identifiant: String,
    /// Numéro du document remis.
    pub document: String,
    /// Nature (`ORIGINAL`, `DUPLICATA`, `ECHEC_IMPRESSION`).
    pub nature: String,
    /// Rang du duplicata.
    pub rang: Option<u32>,
    /// Envoi réussi au périphérique.
    pub imprime: bool,
    /// Erreur du périphérique, en français (échec tracé dans la chaîne).
    pub erreur: Option<String>,
    /// Aperçu texte du justificatif rendu depuis le canon scellé.
    pub apercu: Vec<String>,
}

/// Article de la grille de vente (prix et taux résolus par `tilo-domain`, jamais par l'IHM).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueArticleGrille {
    /// Code article transmis à `AJOUTER_LIGNE`.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Catégorie (code, onglet de la grille).
    pub categorie: String,
    /// Prix unitaire résolu pour une unité, centimes (base du ticket).
    pub pu: i64,
    /// Taux de TVA résolu, en points de base.
    pub taux_bp: Option<u16>,
    /// Promotion automatique en vigueur (remise appliquée à l'ajout).
    pub promotion: bool,
}

/// Grille d'articles filtrée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueGrille {
    /// Catégories de tous les articles vendables, triées.
    pub categories: Vec<String>,
    /// Articles retenus par le filtre, par catégorie puis libellé.
    pub articles: Vec<VueArticleGrille>,
    /// Régime dans lequel les prix et taux ont été résolus.
    pub regime: Option<String>,
    /// Nombre d'articles vendables avant filtre.
    pub total: u32,
}

/// Totaux d'une nature de ticket (rapport X).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueNatureX {
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`).
    pub nature: String,
    /// Nombre de tickets.
    pub nb: i64,
    /// TTC signé, centimes.
    pub ttc: i64,
}

/// Totaux d'un moyen de paiement (rapport X).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueMoyenX {
    /// Code du moyen.
    pub moyen: String,
    /// Nombre de règlements.
    pub nb: i64,
    /// Encaissé.
    pub encaisse: i64,
    /// Rendu.
    pub rendu: i64,
    /// Net (encaissé − rendu).
    pub net: i64,
}

/// Espèces de la session ouverte (rapport X).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueEspecesX {
    /// Fond d'ouverture.
    pub fond: i64,
    /// Encaissé net en espèces.
    pub encaisse_net: i64,
    /// Apports.
    pub apports: i64,
    /// Prélèvements.
    pub prelevements: i64,
    /// Dépenses.
    pub depenses: i64,
    /// Attendu dans le tiroir.
    pub attendu: i64,
}

/// Rapport X : situation **non fiscale** de l'intervalle ouvert depuis le dernier Z, sans remise
/// à zéro ni enregistrement fiscal ; sa consultation est tracée (JET `RAPPORT_X`, CL § 10.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueRapportX {
    /// Mode.
    pub mode: ModePoste,
    /// Marquages (`FORMATION`).
    pub marquages: Vec<String>,
    /// Heure du calcul (RFC 3339).
    pub horodatage: String,
    /// Journée commerciale.
    pub date_metier: String,
    /// Première position couverte (absente : aucune activité depuis le dernier Z).
    pub seq_debut: Option<u64>,
    /// Tête de chaîne couverte.
    pub seq_fin_couvert: u64,
    /// Enregistrements couverts.
    pub nb_enregistrements: u64,
    /// Chiffre d'affaires.
    pub ca: MontantsDto,
    /// Ventilation par taux.
    pub tva: Vec<VueTva>,
    /// Totaux par nature.
    pub natures: Vec<VueNatureX>,
    /// Totaux par moyen de paiement.
    pub moyens: Vec<VueMoyenX>,
    /// Remises de ligne (déjà incluses dans le CA).
    pub remises_lignes: i64,
    /// Remises de ticket TTC (déjà incluses dans le CA).
    pub remises_ticket: i64,
    /// Tickets émis hors ligne.
    pub tickets_hors_ligne: i64,
    /// Espèces de la session ouverte.
    pub especes: Option<VueEspecesX>,
    /// SHA-512 (hex) du contenu rendu, recopié dans le JET `RAPPORT_X`.
    pub sha512_contenu: String,
    /// `seq` du JET `RAPPORT_X`.
    pub jet_seq: u64,
    /// Envoyé à l'imprimante avec succès.
    pub imprime: bool,
    /// Erreur de l'imprimante (JET `PERIPHERIQUE_ERREUR`), en français.
    pub erreur_impression: Option<String>,
    /// Aperçu texte du rapport.
    pub apercu: Vec<String>,
}

/// Table du plan de salle et son occupation (F-RES-01).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTableSalle {
    /// Code de la table.
    pub code: String,
    /// Zone (vide : table hors plan).
    pub zone: String,
    /// Couverts habituels.
    pub couverts_max: u16,
    /// Position (grille 0 à 1000).
    pub x: u16,
    /// Position (grille 0 à 1000).
    pub y: u16,
    /// Forme (`CARREE`, `RONDE`, `RECTANGULAIRE`).
    pub forme: String,
    /// Commande ouverte sur la table.
    pub ouverte: Option<VueTableOuverte>,
}

/// Commande ouverte sur une table (non fiscale).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTableOuverte {
    /// Identifiant de la commande (identifiant du panier).
    pub commande: String,
    /// Couverts.
    pub couverts: u16,
    /// Ouverture (RFC 3339).
    pub ouverte_le: String,
    /// Serveur (identifiant de l'opérateur).
    pub serveur: String,
    /// Nombre de lignes.
    pub nb_lignes: u32,
    /// Total TTC indicatif (calculé par `tilo-domain`), centimes.
    pub ttc: i64,
    /// Lignes nouvelles ou modifiées non encore envoyées en préparation.
    pub a_envoyer: bool,
    /// Table chargée dans le panier en cours.
    pub active: bool,
}

/// Zone du plan de salle et ses tables.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueZone {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Tables.
    pub tables: Vec<VueTableSalle>,
}

/// Entrée du journal de service (non fiscal, D-RES-03).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueEvenementService {
    /// Instant (RFC 3339).
    pub le: String,
    /// Opérateur.
    pub operateur: String,
    /// Nature.
    pub nature: String,
    /// Détail.
    pub detail: String,
}

/// Plan de salle et occupation des tables (F-RES-01).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VuePlanSalle {
    /// Version du plan reçu du serveur (absent : aucun plan, codes de table libres).
    pub version: Option<u32>,
    /// Zones et tables du plan.
    pub zones: Vec<VueZone>,
    /// Tables ouvertes absentes du plan.
    pub hors_plan: Vec<VueTableSalle>,
    /// Table chargée dans le panier en cours.
    pub active: Option<String>,
    /// Bons de préparation en attente d'envoi à l'écran de cuisine.
    pub bons_en_attente: u32,
    /// Dernières entrées du journal de service, de la plus récente à la plus ancienne.
    pub journal: Vec<VueEvenementService>,
}

/// Affectation d'une ligne à un couvert.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueCouvertLigne {
    /// Numéro de ligne.
    pub num: u32,
    /// Couvert (1 à n).
    pub couvert: u16,
}

/// Table ouverte dans le panier en cours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueTable {
    /// Table.
    pub table: String,
    /// Identifiant de la commande de la table.
    pub commande: String,
    /// Couverts.
    pub couverts: u16,
    /// Ouverture (RFC 3339).
    pub ouverte_le: String,
    /// Serveur.
    pub serveur: String,
    /// Panier en cours (la table, ou la part en cours de partage).
    pub panier: VuePanier,
    /// Affectation des lignes aux couverts.
    pub couverts_lignes: Vec<VueCouvertLigne>,
    /// Lignes nouvelles ou modifiées non encore envoyées en préparation.
    pub non_envoyees: Vec<u32>,
    /// Bons déjà émis pour la commande.
    pub rang_bons: u32,
    /// Partage par article en cours : le panier est une part, le reste demeure sur la table.
    pub partage_en_cours: bool,
}

/// Ligne d'un bon de préparation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueLigneBon {
    /// Numéro de ligne.
    pub num: u32,
    /// Libellé.
    pub libelle: String,
    /// Quantité (millièmes, positive ; le sens est la nature du bon).
    pub quantite_milli: i64,
}

/// Bon de préparation émis (non fiscal, sans prix).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueBon {
    /// Identifiant stable.
    pub bon_id: String,
    /// Poste de préparation (code).
    pub poste: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// `ENVOI` ou `ANNULATION`.
    pub nature: String,
    /// Rang dans la commande.
    pub rang: u32,
    /// Sortie (`ECRAN`, `IMPRIMANTE_POSTE`, `IMPRIMANTE_RESEAU`).
    pub sortie: String,
    /// Imprimé avec succès.
    pub imprime: bool,
    /// Erreur d'impression, en français.
    pub erreur_impression: Option<String>,
    /// Lignes.
    pub lignes: Vec<VueLigneBon>,
}

/// Résultat d'un envoi en préparation (F-RES-02).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VueEnvoi {
    /// Table.
    pub table: String,
    /// Bons émis.
    pub bons: Vec<VueBon>,
    /// Bons en attente d'envoi à l'écran de cuisine.
    pub bons_en_attente: u32,
}

/// Mode de partage de l'addition en montants (F-RES-04, un ticket et N règlements).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModePartageDto {
    /// Parts égales.
    PartsEgales {
        /// Nombre de parts.
        parts: u16,
    },
    /// Montants annoncés par les convives ; le reste forme une dernière part.
    Montants {
        /// Montants, centimes.
        montants: Vec<i64>,
    },
    /// Par couvert, d'après l'affectation des lignes.
    ParCouvert,
}

/// Ligne prise dans une part (partage par article, N tickets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PartScissionDto {
    /// Numéro de ligne.
    pub num: u32,
    /// Quantité prise, millièmes.
    pub quantite_milli: i64,
}

/// Parts calculées par `tilo-domain` (somme exacte du total, D-RES-02) : montants des règlements
/// à saisir pour le ticket unique.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VuePartage {
    /// Mode (`PARTS_EGALES`, `MONTANTS`, `PAR_COUVERT`).
    pub mode: String,
    /// Total à partager, centimes.
    pub total: i64,
    /// Parts, centimes (`Σ parts == total`).
    pub parts: Vec<i64>,
}
