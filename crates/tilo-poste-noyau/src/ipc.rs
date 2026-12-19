//! Types de requêtes et de réponses sérialisables (serde) pour l'IPC avec l'IHM, **sans
//! dépendance à Tauri**. Les montants circulent en **centimes entiers** (`i64`), les quantités en
//! **millièmes** ; aucun nombre flottant (CLAUDE.md règle 9, ADR 0004). L'IHM n'effectue aucun
//! calcul : elle affiche les vues calculées et signées par Rust et transmet des intentions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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
    /// Duplicata d'un ticket (JET `DUPLICATA`).
    Duplicata {
        /// Numéro du ticket.
        numero: String,
        /// Motif.
        motif: String,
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
}
