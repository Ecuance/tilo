// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paramètres d'entrée des outils (schémas JSON générés par `schemars` ; la documentation des
//! champs devient la description du schéma).

use rmcp::schemars;
use serde::Deserialize;

/// Filtres d'une liste du registre.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FiltresListe {
    /// Source (`P-E01-P01`, `SRV-E01`…) ; vide : toutes.
    pub source: Option<String>,
    /// Première journée commerciale (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernière journée commerciale (`AAAA-MM-JJ`).
    pub au: Option<String>,
    /// Page (à partir de 1, 50 lignes par page).
    pub page: Option<u32>,
}

/// Filtres des clôtures.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FiltresClotures {
    /// Source ; vide : toutes.
    pub source: Option<String>,
    /// Première journée commerciale (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernière journée commerciale (`AAAA-MM-JJ`).
    pub au: Option<String>,
    /// Niveau : `J` (Z journalier), `M` (mensuel) ou `A` (exercice).
    pub niveau: Option<String>,
    /// Page (à partir de 1).
    pub page: Option<u32>,
}

/// Filtres du JET.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FiltresJet {
    /// Source ; vide : toutes.
    pub source: Option<String>,
    /// Première journée commerciale (`AAAA-MM-JJ`).
    pub du: Option<String>,
    /// Dernière journée commerciale (`AAAA-MM-JJ`).
    pub au: Option<String>,
    /// Code du catalogue JET (`PARAM_MODIFIE`, `TROU_DETECTE`…).
    pub code: Option<String>,
    /// Gravité : `INFO`, `ALERTE` ou `CRITIQUE`.
    pub gravite: Option<String>,
    /// Page (à partir de 1).
    pub page: Option<u32>,
}

/// Désignation d'un enregistrement fiscal.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Enregistrement {
    /// Source.
    pub source: String,
    /// Position dans la chaîne (`seq`).
    pub seq: u64,
}

/// Source facultative.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct SourceFacultative {
    /// Source ; vide : toutes.
    pub source: Option<String>,
}

/// Seuil de retard de synchronisation.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Seuil {
    /// Heures sans réception au-delà desquelles un poste est « en retard » (défaut 24).
    pub seuil_heures: Option<u32>,
}

/// Période.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Periode {
    /// Premier jour (`AAAA-MM-JJ`, défaut : il y a 30 jours).
    pub du: Option<String>,
    /// Dernier jour (`AAAA-MM-JJ`, défaut : aujourd'hui).
    pub au: Option<String>,
}

/// Identifiant d'objet du catalogue.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct IdArticle {
    /// Identifiant (UUID) de l'article.
    pub id: String,
}

/// Article (création ou nouvelle version).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Article {
    /// Code (figé après création).
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Libellé court imprimé sur le ticket (40 caractères au plus).
    pub libelle_ticket: Option<String>,
    /// Catégorie (UUID, voir catalogue_references).
    pub categorie: String,
    /// Classe fiscale (UUID, voir catalogue_references).
    pub classe_fiscale: String,
    /// Nature : `STANDARD`…
    pub nature: String,
    /// Nature d'opération : `BIEN` ou `SERVICE`.
    pub nature_operation: String,
    /// Unité : `PIECE`, `KG`, `LITRE`, `METRE`, `METRE_CARRE` ou `HEURE`.
    pub unite: String,
    /// Mode de quantité : `ENTIERE`, `DECIMALE`, `PESEE` ou `DUREE`.
    pub mode_quantite: String,
    /// Prix libre (saisi en caisse).
    pub prix_libre: Option<bool>,
    /// Actif (défaut vrai).
    pub actif: Option<bool>,
    /// Codes-barres GS1.
    pub codes_barres: Option<Vec<String>>,
    /// Établissements où l'article est vendable (codes `[A-Z0-9]{1,16}`, ex. `["EPIC"]` ;
    /// D-CAT-31). `[]` : tous les établissements. Absent : portée de la version précédente
    /// (tous pour une création).
    pub etablissements: Option<Vec<String>>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
}

/// Réservation en lot des articles d'une ou plusieurs catégories à des établissements.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReservationCategorie {
    /// Catégorie : code exact (`EP_PATES`), UUID, ou préfixe de code terminé par `*`
    /// (`EP_*` : toutes les catégories dont le code commence par `EP_`) ; sous-catégories
    /// comprises.
    pub categorie: String,
    /// Établissements où ces articles sont vendables (codes, ex. `["EPIC"]`) ; `[]` lève la
    /// réservation (vendables partout).
    pub etablissements: Vec<String>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
}

/// Création d'article, avec prix initial facultatif.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationArticle {
    /// Article.
    #[serde(flatten)]
    pub article: Article,
    /// Liste du prix initial (UUID).
    pub liste: Option<String>,
    /// Prix initial en euros (`1,80`).
    pub prix: Option<String>,
}

/// Nouvelle version d'un article.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ModificationArticle {
    /// Identifiant (UUID) de l'article.
    pub id: String,
    /// Version lue par article_consulter (champ `version`) : seuls les champs qui en diffèrent
    /// sont modifiés. Absente : le contenu donné est l'état voulu à la date d'effet. Dans les
    /// deux cas, les changements programmés ensuite sont conservés.
    pub version: Option<u32>,
    /// Contenu complet de l'article.
    #[serde(flatten)]
    pub article: Article,
}

/// Changement de prix (nouvelle version de la série, non rétroactive).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangementPrix {
    /// Article (UUID).
    pub article: String,
    /// Liste de prix (UUID).
    pub liste: String,
    /// Prix en euros (`1,80`).
    pub montant: String,
    /// Palier de quantité (`1,5`), défaut 0.
    pub palier: Option<String>,
    /// Début (RFC 3339 ; défaut : maintenant, jamais passé).
    pub debut: Option<String>,
    /// Fin exclue (RFC 3339).
    pub fin: Option<String>,
}

/// Promotion.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Promotion {
    /// Code (unique).
    pub code: String,
    /// Libellé imprimé.
    pub libelle: String,
    /// `PRIX_FIXE`, `REMISE_POURCENT` ou `REMISE_MONTANT`.
    pub type_valeur: String,
    /// Valeur (euros ou pourcentage, `12,5`).
    pub valeur: String,
    /// Début (RFC 3339 ; défaut : maintenant, jamais passé).
    pub debut: Option<String>,
    /// Fin exclue (RFC 3339).
    pub fin: Option<String>,
    /// Établissements (vide : partout).
    pub etablissements: Option<Vec<String>>,
    /// Articles ciblés (UUID).
    pub articles: Vec<String>,
    /// Quantité minimale (`2`).
    pub quantite_min: Option<String>,
    /// Cumulable.
    pub cumulable: Option<bool>,
    /// Priorité.
    pub priorite: Option<i32>,
    /// Annonce de réduction (prix barré) : prix de référence 30 jours calculé et figé.
    pub annonce_reduction: Option<bool>,
}

/// Arrêt d'une promotion.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ArretPromotion {
    /// Identifiant (UUID) de la promotion (voir promotions_lister).
    pub id: String,
}

/// Correction d'une promotion : les champs absents ne changent pas. Une fois la promotion
/// commencée, seuls le libellé et la fin se corrigent.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CorrectionPromotion {
    /// Identifiant (UUID) de la promotion (voir promotions_lister).
    pub id: String,
    /// Libellé imprimé.
    pub libelle: Option<String>,
    /// `PRIX_FIXE`, `REMISE_POURCENT` ou `REMISE_MONTANT` ; à donner avec `valeur`.
    pub type_valeur: Option<String>,
    /// Valeur (euros ou pourcentage, `12,5`) ; à donner avec `type_valeur`.
    pub valeur: Option<String>,
    /// Début (RFC 3339, jamais passé).
    pub debut: Option<String>,
    /// Fin exclue (RFC 3339) ; chaîne vide : sans fin.
    pub fin: Option<String>,
    /// Établissements ; `[]` : partout.
    pub etablissements: Option<Vec<String>>,
    /// Articles ciblés (UUID).
    pub articles: Option<Vec<String>>,
    /// Quantité minimale (`2`).
    pub quantite_min: Option<String>,
    /// Cumulable.
    pub cumulable: Option<bool>,
    /// Priorité.
    pub priorite: Option<i32>,
    /// Annonce de réduction (prix barré).
    pub annonce_reduction: Option<bool>,
}

/// Création d'une catégorie d'articles.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationCategorie {
    /// Code figé (`[A-Z0-9_-]`, 40 caractères au plus), recopié sur les lignes de ticket.
    pub code: String,
    /// Libellé affiché (80 caractères au plus).
    pub libelle: String,
    /// Catégorie parente (UUID, voir catalogue_references) ; vide : catégorie racine.
    pub parent: Option<String>,
    /// Ordre d'affichage (entier positif).
    pub ordre: Option<u16>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
}

/// Nouvelle version d'une catégorie (le code reste figé).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ModificationCategorie {
    /// Identifiant (UUID) de la catégorie.
    pub id: String,
    /// Nouveau libellé.
    pub libelle: String,
    /// Catégorie parente (UUID) ; vide : catégorie racine.
    pub parent: Option<String>,
    /// Ordre d'affichage.
    pub ordre: Option<u16>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
}

/// Création d'une liste de prix.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationListe {
    /// Code figé (`[A-Z0-9_-]`, 40 caractères au plus), par exemple `BASE` ou `ETAB-E01`.
    pub code: String,
    /// Libellé (jamais le nom d'une personne).
    pub libelle: String,
    /// `BASE` (une seule, TTC, priorité 0), `ETABLISSEMENT`, ou `CANAL` pour la vente en ligne :
    /// code `WEB` (tous les sites) ou `WEB-<site>` (établissement du site obligatoire), en TTC.
    /// Défaut : `BASE` sans établissement, `ETABLISSEMENT` sinon.
    pub type_liste: Option<String>,
    /// Base des prix : `TTC` (défaut) ou `HT`.
    pub base: Option<String>,
    /// Établissements visés (codes, voir catalogue_references) ; obligatoires hors `BASE`
    /// et `WEB`.
    pub etablissements: Option<Vec<String>>,
    /// Priorité (0 à 999) ; défaut : 0 pour `BASE`, 10 sinon.
    pub priorite: Option<i32>,
    /// Devise : `EUR` seule (défaut).
    pub devise: Option<String>,
}

/// Proposition de classe fiscale.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PropositionClasse {
    /// Classe existante (UUID) pour une nouvelle version ; vide : création.
    pub id: Option<String>,
    /// Code.
    pub code: String,
    /// Active (défaut vrai).
    pub actif: Option<bool>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée).
    pub effet: Option<String>,
    /// Lot (opération cohérente, par exemple « TVA restauration ») : les propositions d'un même
    /// lot sont décidées ensemble, en une fois.
    pub lot: Option<String>,
}

/// Proposition de taux de TVA.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PropositionTaux {
    /// Code de taux : `NORMAL`, `INTERMEDIAIRE`, `REDUIT`, `PARTICULIER`…
    pub code_taux: String,
    /// Territoire : `METROPOLE`…
    pub territoire: String,
    /// Début (`AAAA-MM-JJ`, jamais passé).
    pub debut: String,
    /// Fin exclue (`AAAA-MM-JJ`).
    pub fin: Option<String>,
    /// Taux en pourcentage (`5,5`).
    pub taux: String,
    /// Catégorie UNTDID 5305 (`S`, `Z`, `E`…).
    pub categorie: String,
    /// Motif d'exonération VATEX.
    pub vatex: Option<String>,
    /// Mention légale.
    pub mention: Option<String>,
    /// Lot (opération cohérente, par exemple « TVA restauration ») : les propositions d'un même
    /// lot sont décidées ensemble, en une fois.
    pub lot: Option<String>,
}

/// Entrée de la matrice de TVA.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EntreeMatrice {
    /// Classe fiscale (UUID, déjà validée).
    pub classe: String,
    /// Régime : `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON` ou `SANS_OBJET`.
    pub regime: String,
    /// Code de taux (`NORMAL`, `INTERMEDIAIRE`, `REDUIT`…), série déjà validée.
    pub code_taux: String,
    /// Surcharge VATEX.
    pub vatex: Option<String>,
    /// Surcharge de mention.
    pub mention: Option<String>,
}

/// Proposition de matrice de TVA (classe × régime → code de taux) d'un territoire.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PropositionRegleTva {
    /// Territoire : `METROPOLE` (défaut), `CORSE`, `DOM_GMR`, `DOM_GM`.
    pub territoire: Option<String>,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
    /// Entrées (re)définies à partir de l'effet ; les autres entrées sont reprises. La matrice
    /// obtenue doit couvrir chaque classe active × les quatre régimes.
    pub entrees: Vec<EntreeMatrice>,
    /// Lot (opération cohérente, par exemple « TVA restauration ») : les propositions d'un même
    /// lot sont décidées ensemble, en une fois.
    pub lot: Option<String>,
}

/// Sélection de propositions de l'agent en attente (au moins un critère).
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct SelectionPropositions {
    /// Propositions (identifiants, voir propositions_lister).
    pub ids: Option<Vec<u64>>,
    /// Lot entier (libellé donné à la proposition, voir propositions_lister).
    pub lot: Option<String>,
    /// Toutes les propositions de l'agent en attente.
    pub toutes: Option<bool>,
}

/// Validation de propositions par mandat (politique `AGENT_MANDATE`).
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ValidationPropositions {
    /// Propositions visées.
    #[serde(flatten)]
    pub selection: SelectionPropositions,
    /// Doit valoir `true` : versions fiscales inscrites en ajout seul, irréversible.
    pub confirmer: Option<bool>,
}

/// Refus (retrait) de propositions de l'agent.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct RefusPropositions {
    /// Propositions visées.
    #[serde(flatten)]
    pub selection: SelectionPropositions,
    /// Motif (inscrit dans la décision).
    pub motif: String,
}

/// Confirmation d'une action irréversible.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Confirmation {
    /// Doit valoir `true` : l'action est inscrite en ajout seul et ne peut pas être annulée.
    pub confirmer: Option<bool>,
}

/// Création de compte.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationCompte {
    /// Identifiant de connexion (pseudonyme inscrit au JET).
    pub identifiant: String,
    /// Nom affiché.
    pub nom: String,
    /// Rôle : `GESTIONNAIRE`, `COMPTABLE`, `CONTROLEUR` ou `LECTEUR` (jamais `ADMIN`).
    pub role: String,
}

/// Changement de rôle.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChangementRole {
    /// Identifiant du compte.
    pub identifiant: String,
    /// Nouveau rôle (jamais `ADMIN`).
    pub role: String,
}

/// Désactivation ou réactivation d'un compte.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EtatCompte {
    /// Identifiant du compte.
    pub identifiant: String,
    /// Motif (inscrit au JET).
    pub motif: String,
}

/// Production d'archive d'exercice.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProductionArchive {
    /// Premier jour de l'exercice (`AAAA-MM-JJ`).
    pub debut: String,
    /// Dernier jour de l'exercice (`AAAA-MM-JJ`, exercice terminé).
    pub fin: String,
    /// Raison sociale de l'assujetti.
    pub raison_sociale: String,
    /// Doit valoir `true` (archive inscrite en ajout seul dans `SRV-A`).
    pub confirmer: Option<bool>,
}

/// Vérification d'une archive.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct VerificationArchive {
    /// Nom du fichier ZIP dans le répertoire des archives (`TILO_MCP_ARCHIVES_REPERTOIRE`).
    pub nom: String,
    /// SHA-512 (hexadécimal) des certificats de TSA reconnus.
    pub tsa_certificats: Option<Vec<String>>,
}

/// Création d'un établissement.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationEtablissement {
    /// Code figé (`[A-Z0-9]`, 16 caractères au plus), segment des sources `P-<code>-<poste>`
    /// (exemple `PIZZ`) ; jamais réattribué.
    pub code: String,
    /// Enseigne imprimée sur les tickets.
    pub enseigne: String,
    /// Adresse postale sur une ligne.
    pub adresse: String,
    /// SIRET (14 chiffres, clé de Luhn), facultatif.
    pub siret: Option<String>,
    /// Territoire de TVA : `METROPOLE` (défaut), `CORSE`, `DOM_GMR`, `DOM_GM`.
    pub territoire: Option<String>,
    /// Régime de consommation par défaut : `SUR_PLACE` (défaut), `A_EMPORTER`, `LIVRAISON`,
    /// `SANS_OBJET` (commerce de détail).
    pub regime_defaut: Option<String>,
    /// Fuseau IANA (défaut `Europe/Paris`).
    pub fuseau: Option<String>,
}

/// Établissement visé (facultatif).
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct EtablissementFacultatif {
    /// Code de l'établissement ; vide : tous.
    pub etablissement: Option<String>,
}

/// Enrôlement d'un poste.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EnrolementPoste {
    /// Code du poste dans l'établissement : `P` suivi de 2 ou 3 chiffres (`P01`).
    pub code: String,
    /// Code de l'établissement (créé par etablissement_creer).
    pub etablissement: String,
    /// Libellé du poste (« Caisse salle »).
    pub libelle: String,
    /// Rôle : `SALLE` (sur place), `COMPTOIR` (comptoir et vente à emporter) ou `BAR`.
    pub role: String,
}

/// Perte d'enregistrements constatée par un responsable.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PerteDeclaree {
    /// Dernier numéro d'enregistrement émis par la caisse, s'il est connu.
    pub jusqu_a_seq: Option<u64>,
    /// Estimations du responsable (Z imprimés, relevés du TPE), jamais rédigées par l'agent.
    pub estimations: String,
}

/// Remplacement d'une caisse dont la source est figée ou perdue.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RemplacementPoste {
    /// Doit valoir `true` : l'action est inscrite en ajout seul et ne peut pas être annulée.
    pub confirmer: Option<bool>,
    /// Source à remplacer (`P-E01-P01`).
    pub source: String,
    /// Libellé de la nouvelle source ; absent : celui de l'ancienne.
    pub libelle: Option<String>,
    /// Motif (sauvegarde ancienne restaurée, base perdue, vol…).
    pub motif: String,
    /// Nom du responsable qui déclare le remplacement et, le cas échéant, la perte.
    pub responsable: String,
    /// Dernier numéro d'enregistrement affiché par la caisse figée ; absent seulement si elle est
    /// perdue ou ne peut plus rien transmettre.
    pub dernier_seq_poste: Option<u64>,
    /// `true` : le responsable déclare qu'aucun enregistrement ne manque (sinon : `perte`).
    pub aucune_perte: Option<bool>,
    /// Perte constatée (JET PERTE_DONNEES) ; exclusif de `aucune_perte`.
    pub perte: Option<PerteDeclaree>,
}

/// Publication du catalogue.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct Publication {
    /// Doit valoir `true` : l'action est inscrite en ajout seul et ne peut pas être annulée.
    pub confirmer: Option<bool>,
    /// Établissements visés (codes) ; vide : l'établissement de la chaîne serveur et tous les
    /// établissements créés (un jeu filtré par établissement).
    pub etablissements: Option<Vec<String>>,
}
