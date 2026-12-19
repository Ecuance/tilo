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
    /// Journée commerciale réelle antérieure à aujourd'hui dont le Z n'est pas fait (Z de
    /// secours à produire, CL § 5.2) : à afficher « Journée du … non clôturée ».
    #[serde(default)]
    pub journee_non_cloturee: Option<String>,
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
    /// Page de tickets scellés.
    Tickets(PageTickets),
    /// Ouverture du tiroir sans vente journalisée.
    Tiroir(VueTiroir),
    /// Évaluation d'un retour.
    EvaluationRetour(VueEvaluationRetour),
    /// Remise d'un justificatif (impression de l'original).
    Impression(VueImpression),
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
