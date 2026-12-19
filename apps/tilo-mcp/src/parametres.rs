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
    /// Nouveau contenu complet de l'article.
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
