// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Énumérations fermées (catalogue § 4.2) et données du catalogue (articles, fiscalité,
//! tarification) telles que chargées depuis le jeu de référentiel appliqué.

use serde::Serialize;

use super::serie::{Intervalle, Version};
use crate::identifiants::{
    ArticleId, CategorieId, ClasseFiscaleId, EtablissementId, GroupeClientId, ListePrixId,
    PresetId, ReglePrixId, SalleId,
};
use crate::temps::{DateCivile, HeureLocale, Horodatage, JourSemaine};
use crate::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};

/// Nature d'un article (seules les quatre premières sont vendables tant que D-CLO-04 n'est pas tranchée).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureArticle {
    /// Article ordinaire.
    Standard,
    /// Menu ou formule (ligne parent à montants nuls).
    Composition,
    /// Option payante (ligne enfant).
    Option,
    /// Bon à usage unique.
    BonUnique,
    /// Bon polyvalent (hors CA, non vendable : D-CLO-04).
    BonPolyvalent,
    /// Recharge (hors CA, non vendable : D-CLO-04).
    Recharge,
    /// Consigne (hors CA, non vendable : D-CLO-04).
    Consigne,
    /// Débours (hors CA, non vendable : D-CLO-04).
    Debours,
}

/// Nature de l'opération pour l'e-reporting (D-CAT-01).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureOperation {
    /// Livraison de bien.
    Bien,
    /// Prestation de service.
    Service,
}

/// Unité de vente (liste fermée, D-CAT-14).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Unite {
    /// Pièce (C62).
    Piece,
    /// Kilogramme (KGM).
    Kg,
    /// Litre (LTR).
    Litre,
    /// Mètre (MTR).
    Metre,
    /// Mètre carré (MTK).
    MetreCarre,
    /// Heure (HUR).
    Heure,
}

/// Mode de saisie de la quantité.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModeQuantite {
    /// Entière (⇒ pièce).
    Entiere,
    /// Décimale.
    Decimale,
    /// Pesée (⇒ kg).
    Pesee,
    /// Durée (⇒ heure).
    Duree,
}

/// Régime de consommation (MET § 2.4.3).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RegimeConsommation {
    /// Consommation sur place.
    SurPlace,
    /// Vente à emporter.
    AEmporter,
    /// Livraison.
    Livraison,
    /// Sans objet (commerce non alimentaire).
    SansObjet,
}

impl RegimeConsommation {
    /// Toutes les valeurs, dans l'ordre (contrôle de totalité de la matrice, I-CAT-17).
    pub const TOUS: [RegimeConsommation; 4] = [
        RegimeConsommation::SurPlace,
        RegimeConsommation::AEmporter,
        RegimeConsommation::Livraison,
        RegimeConsommation::SansObjet,
    ];
}

/// Territoire de TVA (D-CAT-04 b : 4 valeurs).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TerritoireTva {
    /// France métropolitaine hors Corse.
    Metropole,
    /// Corse.
    Corse,
    /// Guadeloupe, Martinique, La Réunion.
    DomGmr,
    /// Guyane, Mayotte.
    DomGm,
}

/// Code de taux (rang), dont la valeur dépend du territoire et de la date.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CodeTaux {
    /// Taux normal.
    Normal,
    /// Taux intermédiaire.
    Intermediaire,
    /// Taux réduit.
    Reduit,
    /// Taux particulier.
    Particulier,
    /// Taux spécifique.
    Specifique,
    /// Taux zéro.
    Zero,
    /// Exonération.
    Exonere,
    /// Hors champ.
    HorsChamp,
    /// Franchise en base.
    Franchise,
    /// Autoliquidation.
    Autoliquidation,
}

impl CodeTaux {
    /// Vrai pour les codes qui imposent un taux nul (I-CAT-19).
    pub const fn impose_taux_nul(self) -> bool {
        matches!(
            self,
            CodeTaux::Zero
                | CodeTaux::Exonere
                | CodeTaux::HorsChamp
                | CodeTaux::Franchise
                | CodeTaux::Autoliquidation
        )
    }
}

/// Catégorie de TVA UNTDID 5305.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
pub enum CategorieTvaUntdid {
    /// Taux standard (S).
    S,
    /// Taux zéro (Z).
    Z,
    /// Exonéré (E).
    E,
    /// Autoliquidation (AE).
    AE,
    /// Livraison intracommunautaire (K).
    K,
    /// Export (G).
    G,
    /// Hors champ (O).
    O,
}

/// Canal de vente.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Canal {
    /// Poste de caisse.
    Caisse,
    /// Borne libre-service.
    Borne,
    /// Terminal mobile de prise de commande.
    PriseCommande,
    /// Site web (poste virtuel).
    Web,
    /// Place de marché ou plateforme tierce.
    Plateforme,
}

/// Type de liste de prix, dans l'ordre croissant de spécificité (catalogue § 7.3).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeListe {
    /// Liste de base (unique, TTC, niveau 1).
    Base,
    /// Liste d'établissement (niveau 2).
    Etablissement,
    /// Liste de canal (niveau 3).
    Canal,
    /// Zone tarifaire / salle (niveau 4).
    Zone,
    /// Préréglage de vente (niveau 5).
    Preset,
    /// Groupe de clients (niveau 6).
    GroupeClient,
    /// Liste nominative (niveau 7).
    Nominative,
}

impl TypeListe {
    /// Niveau de spécificité (7 = le plus spécifique).
    pub const fn niveau(self) -> u8 {
        match self {
            TypeListe::Base => 1,
            TypeListe::Etablissement => 2,
            TypeListe::Canal => 3,
            TypeListe::Zone => 4,
            TypeListe::Preset => 5,
            TypeListe::GroupeClient => 6,
            TypeListe::Nominative => 7,
        }
    }
}

/// Méthode de ventilation du prix d'un menu (D-MET-06 c, défaut a).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MethodeVentilation {
    /// Prorata des prix à la carte résolus dans le même contexte (D-CAT-25 a). Défaut.
    #[default]
    ProrataPrixCarte,
    /// Poids fixés par la composition.
    PoidsFixes,
}

/// Rôle d'une ligne (D-MET-03 a).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoleLigne {
    /// Vente simple.
    Article,
    /// En-tête de menu, montants nuls, hors ventilation de TVA.
    Composition,
    /// Composant de menu (part ventilée du prix du menu).
    Composant,
    /// Supplément payant, enfant d'un article, d'un composant ou d'une option.
    Option,
}

/// Régime de la ligne au regard du chiffre d'affaires (hypothèse D-CLO-04 a : seule `CA`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize)]
pub enum RegimeLigne {
    /// Chiffre d'affaires.
    #[default]
    #[serde(rename = "CA")]
    Ca,
}

/// Diffusion d'un article.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub enum Diffusion {
    /// Tous établissements, tous canaux.
    Tous,
    /// Seulement les cibles listées.
    Restreinte(Vec<CibleDiffusion>),
}

/// Cible de diffusion (`None` : tous).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CibleDiffusion {
    /// Établissement ciblé.
    pub etablissement: Option<EtablissementId>,
    /// Canal ciblé.
    pub canal: Option<Canal>,
}

/// Version applicable d'un article (unité vendable).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Article {
    /// Identifiant.
    pub id: ArticleId,
    /// Version (citée sur le ticket pour la traçabilité).
    pub version: u32,
    /// Code figé.
    pub code: Code,
    /// Libellé français.
    pub libelle: Libelle,
    /// Libellé court pour le ticket, s'il existe.
    pub libelle_ticket: Option<Libelle>,
    /// Catégorie.
    pub categorie: CategorieId,
    /// Classe fiscale (le taux en découle par la matrice).
    pub classe_fiscale: ClasseFiscaleId,
    /// Nature.
    pub nature: NatureArticle,
    /// Nature d'opération (D-CAT-01).
    pub nature_operation: NatureOperation,
    /// Unité de vente.
    pub unite: Unite,
    /// Mode de quantité.
    pub mode_quantite: ModeQuantite,
    /// Prix libre saisi en caisse.
    pub prix_libre: bool,
    /// Actif (un article n'est jamais supprimé, seulement retiré : I-CAT-01).
    pub actif: bool,
    /// Diffusion.
    pub diffusion: Diffusion,
}

/// Catégorie d'articles (arbre de profondeur ≤ 4, I-CAT-10).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Categorie {
    /// Identifiant.
    pub id: CategorieId,
    /// Code figé (recopié sur la ligne).
    pub code: Code,
    /// Parent.
    pub parent: Option<CategorieId>,
}

/// Classe fiscale : catégorie de traitement TVA indépendante du taux.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ClasseFiscale {
    /// Identifiant.
    pub id: ClasseFiscaleId,
    /// Code figé (recopié, D-CAT-22).
    pub code: Code,
    /// Active.
    pub actif: bool,
}

/// Portée d'une liste de prix ou d'une promotion (`None` : indifférent).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
pub struct Portee {
    /// Établissement.
    pub etablissement: Option<EtablissementId>,
    /// Canal.
    pub canal: Option<Canal>,
    /// Salle (zone tarifaire).
    pub salle: Option<SalleId>,
    /// Préréglage.
    pub preset: Option<PresetId>,
    /// Groupe de clients.
    pub groupe_client: Option<GroupeClientId>,
}

/// En-tête de liste de prix.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ListePrix {
    /// Identifiant.
    pub id: ListePrixId,
    /// Code figé (recopié, D-CAT-22).
    pub code: Code,
    /// Type (niveau de spécificité).
    pub type_liste: TypeListe,
    /// Base des prix de la liste.
    pub base_prix: BasePrix,
    /// Priorité (départage à niveau égal, décroissante).
    pub priorite: i32,
    /// Active.
    pub actif: bool,
    /// Portées.
    pub portees: Vec<Portee>,
}

/// Période d'un prix : palier de quantité × intervalle d'instants.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PeriodePrix {
    /// Quantité minimale de la ligne pour ce palier (D-CAT-30 a).
    pub palier: Quantite,
    /// Intervalle de validité.
    pub intervalle: Intervalle<Horodatage>,
    /// Prix unitaire dans la base de la liste.
    pub montant: Montant,
}

/// Contenu d'une version de prix.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct VersionPrix {
    /// Active (inactive : la liste suivante est consultée).
    pub actif: bool,
    /// Chronologie des paliers et périodes.
    pub periodes: Vec<PeriodePrix>,
}

/// Série de prix d'un article dans une liste (clé figée : liste × article).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SeriePrix {
    /// Liste.
    pub liste: ListePrixId,
    /// Article.
    pub article: ArticleId,
    /// Versions.
    pub versions: Vec<Version<VersionPrix>>,
}

/// Période d'un taux de TVA (date civile).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PeriodeTaux {
    /// Intervalle de dates civiles.
    pub intervalle: Intervalle<DateCivile>,
    /// Valeur du taux.
    pub taux: TauxTva,
    /// Catégorie UNTDID.
    pub categorie: CategorieTvaUntdid,
    /// Code d'exonération VATEX.
    pub vatex: Option<Code>,
    /// Mention légale.
    pub mention: Option<Libelle>,
}

/// Série datée d'un code de taux dans un territoire.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SerieTaux {
    /// Code de taux.
    pub code: CodeTaux,
    /// Territoire.
    pub territoire: TerritoireTva,
    /// Versions (chronologie de périodes).
    pub versions: Vec<Version<Vec<PeriodeTaux>>>,
}

/// Portée d'une règle de TVA.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
pub enum PorteeRegleTva {
    /// Règle du territoire (matrice totale, I-CAT-17).
    Territoire,
    /// Règle spéciale (franchise, export, autoliquidation…), par code.
    Speciale(Code),
}

/// Entrée de la matrice classe × régime → code de taux.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct EntreeRegleTva {
    /// Classe fiscale.
    pub classe: ClasseFiscaleId,
    /// Régime de consommation.
    pub regime: RegimeConsommation,
    /// Intervalle de dates civiles.
    pub intervalle: Intervalle<DateCivile>,
    /// Code de taux applicable.
    pub code_taux: CodeTaux,
    /// Surcharge VATEX.
    pub vatex: Option<Code>,
    /// Surcharge de mention.
    pub mention: Option<Libelle>,
}

/// Contenu d'une version de règle de TVA.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct VersionRegleTva {
    /// Active.
    pub actif: bool,
    /// Entrées de la matrice.
    pub entrees: Vec<EntreeRegleTva>,
}

/// Règle de TVA (matrice classe × régime × période), par portée et territoire.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RegleTva {
    /// Portée.
    pub portee: PorteeRegleTva,
    /// Territoire.
    pub territoire: TerritoireTva,
    /// Versions.
    pub versions: Vec<Version<VersionRegleTva>>,
}

/// Valeur d'une règle de prix. Seuls les types évalués par le moteur existent : tout autre type
/// est refusé à la construction (étude A, P14). `N_ACHETES_M_OFFERTS`, `LOT_PRIX`,
/// `PALIER_QUANTITE` restent à faire.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ValeurRegle {
    /// Prix unitaire fixe (dans la base de la liste).
    PrixFixe(Montant),
    /// Remise en points de base.
    RemisePourcent(u16),
    /// Remise unitaire en montant.
    RemiseMontant(Montant),
}

/// Cible ou exclusion d'une règle de prix.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub enum CibleRegle {
    /// Un article.
    Article(ArticleId),
    /// Une catégorie et ses descendantes.
    Categorie(CategorieId),
}

/// Créneau horaire local `[debut, fin)` sur certains jours (happy hour).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Creneau {
    /// Jours concernés.
    pub jours: Vec<JourSemaine>,
    /// Début inclus.
    pub debut: HeureLocale,
    /// Fin exclue.
    pub fin: HeureLocale,
}

/// Prix de référence figé d'un article pour une promotion annoncée (I-CAT-23, LEG-CAT-11).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PrixReference {
    /// Article.
    pub article: ArticleId,
    /// Prix de référence TTC (plus bas prix des 30 jours précédents).
    pub montant: Montant,
}

/// Règle de prix (promotion automatique, happy hour).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ReglePrix {
    /// Identifiant.
    pub id: ReglePrixId,
    /// Version.
    pub version: u32,
    /// Code figé (recopié dans la remise).
    pub code: Code,
    /// Libellé imprimé.
    pub libelle: Libelle,
    /// Valeur.
    pub valeur: ValeurRegle,
    /// Période de validité.
    pub intervalle: Intervalle<Horodatage>,
    /// Créneaux (vide : toute la journée).
    pub creneaux: Vec<Creneau>,
    /// Portées (vide : partout).
    pub portees: Vec<Portee>,
    /// Cibles.
    pub cibles: Vec<CibleRegle>,
    /// Exclusions.
    pub exclusions: Vec<CibleRegle>,
    /// Quantité minimale de la ligne.
    pub quantite_min: Quantite,
    /// Cumulable avec d'autres règles.
    pub cumulable: bool,
    /// Priorité (décroissante).
    pub priorite: i32,
    /// Annonce de réduction (prix barré) : exige un prix de référence par article ciblé.
    pub annonce_reduction: bool,
    /// Prix de référence figés.
    pub prix_reference: Vec<PrixReference>,
    /// Active.
    pub actif: bool,
}

/// Choix possible dans un groupe de composition.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ChoixComposition {
    /// Article composant.
    pub article: ArticleId,
    /// Poids fixe (méthode `POIDS_FIXES`).
    pub poids: Option<i64>,
    /// Supplément unitaire ajouté au composant.
    pub supplement: Montant,
}

/// Groupe de choix d'une composition (entrée, plat, boisson…).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct GroupeComposition {
    /// Code du groupe.
    pub code: Code,
    /// Libellé.
    pub libelle: Libelle,
    /// Nombre minimal de choix.
    pub min: u8,
    /// Nombre maximal de choix.
    pub max: u8,
    /// Choix possibles.
    pub choix: Vec<ChoixComposition>,
}

/// Composition (menu ou formule) attachée à un article de nature `COMPOSITION`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Composition {
    /// Article menu.
    pub article: ArticleId,
    /// Version.
    pub version: u32,
    /// Méthode de ventilation.
    pub methode: MethodeVentilation,
    /// Groupes.
    pub groupes: Vec<GroupeComposition>,
}

/// Données brutes d'un jeu de catalogue, avant validation par [`super::InstantaneCatalogue::construire`].
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
pub struct DonneesCatalogue {
    /// Articles (version applicable).
    pub articles: Vec<Article>,
    /// Catégories.
    pub categories: Vec<Categorie>,
    /// Classes fiscales.
    pub classes: Vec<ClasseFiscale>,
    /// Listes de prix.
    pub listes: Vec<ListePrix>,
    /// Séries de prix.
    pub prix: Vec<SeriePrix>,
    /// Séries de taux.
    pub taux: Vec<SerieTaux>,
    /// Règles de TVA.
    pub regles_tva: Vec<RegleTva>,
    /// Règles de prix (promotions).
    pub regles_prix: Vec<ReglePrix>,
    /// Compositions.
    pub compositions: Vec<Composition>,
}
