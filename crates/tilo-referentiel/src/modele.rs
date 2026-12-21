// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Modèle des versions du catalogue (sous-ensemble MVP de schema-catalogue-prix § 4 et § 5) et
//! leur **forme canonique** : chaque version est un objet JSON fermé (`deny_unknown_fields`),
//! encodé par le canonicaliseur de `tilo-fiscal` (RFC 8785 restreint : entiers, NFC, sans
//! flottant ni `null`). `hash_contenu = SHA-512(canon)` (CAT § 6.3).
//!
//! Domaines du MVP : catégories, classes fiscales, articles (diffusion à tous, codes-barres
//! GS1), séries datées de taux, matrice classe × régime × territoire, listes de prix `BASE` et
//! d'établissement, séries datées de prix (paliers), promotions simples (prix fixe, pourcentage,
//! montant) avec annonce de réduction et prix de référence 30 jours figé (LEG-CAT-11,
//! I-CAT-23).
//! Portée d'établissements des articles (D-CAT-31) : un article peut être réservé à certains
//! établissements ([`ContenuArticle::etablissements`], vide = tous) ; la règle normative unique
//! est [`portee_vise`].
//! Reste à faire : compositions, options, créneaux, chaînes de réductions successives,
//! diffusion par canal, contributions et consignes.
//!
//! Champs ajoutés sans changer le canon des versions existantes : `codes_barres`,
//! `etablissements` de l'article (D-CAT-31),
//! `annonce_reduction` et `prix_reference` sont omis du canon quand ils sont vides ou faux ;
//! `libelle` et `ordre` de la catégorie, `libelle` de la liste de prix (CAT § 5) sont omis
//! quand ils sont absents.

use serde::{Deserialize, Serialize};
use tilo_domain::catalogue as dom;
use tilo_domain::valeurs::BasePrix;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::erreurs::{ErreurCatalogue, format};

/// Type et version du canon d'une version de catalogue.
pub const TYPE_VERSION: &str = "REF_VERSION";
/// Version du canon d'une version de catalogue.
pub const VERSION_CANON: i64 = 1;

macro_rules! miroir {
    ($(#[$doc:meta])* $nom:ident => $cible:path { $($(#[$vdoc:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
        pub enum $nom {
            $( $(#[$vdoc])* #[serde(rename = $s)] $v ),+
        }

        impl From<$nom> for $cible {
            fn from(x: $nom) -> Self {
                match x { $( $nom::$v => <$cible>::$v ),+ }
            }
        }
    };
}

miroir!(
    /// Nature d'article (CAT § 4.2).
    NatureArticle => dom::NatureArticle {
        /// Article ordinaire.
        Standard = "STANDARD",
        /// Menu.
        Composition = "COMPOSITION",
        /// Option payante.
        Option = "OPTION",
        /// Bon à usage unique.
        BonUnique = "BON_UNIQUE",
        /// Bon polyvalent (hors CA).
        BonPolyvalent = "BON_POLYVALENT",
        /// Recharge (hors CA).
        Recharge = "RECHARGE",
        /// Consigne (hors CA).
        Consigne = "CONSIGNE",
        /// Débours (hors CA).
        Debours = "DEBOURS",
    }
);
miroir!(
    /// Nature d'opération (D-CAT-01).
    NatureOperation => dom::NatureOperation {
        /// Bien.
        Bien = "BIEN",
        /// Service.
        Service = "SERVICE",
    }
);
miroir!(
    /// Unité de vente.
    Unite => dom::Unite {
        /// Pièce.
        Piece = "PIECE",
        /// Kilogramme.
        Kg = "KG",
        /// Litre.
        Litre = "LITRE",
        /// Mètre.
        Metre = "METRE",
        /// Mètre carré.
        MetreCarre = "METRE_CARRE",
        /// Heure.
        Heure = "HEURE",
    }
);
miroir!(
    /// Mode de quantité.
    ModeQuantite => dom::ModeQuantite {
        /// Entière.
        Entiere = "ENTIERE",
        /// Décimale.
        Decimale = "DECIMALE",
        /// Pesée.
        Pesee = "PESEE",
        /// Durée.
        Duree = "DUREE",
    }
);
miroir!(
    /// Régime de consommation.
    Regime => dom::RegimeConsommation {
        /// Sur place.
        SurPlace = "SUR_PLACE",
        /// À emporter.
        AEmporter = "A_EMPORTER",
        /// Livraison.
        Livraison = "LIVRAISON",
        /// Sans objet.
        SansObjet = "SANS_OBJET",
    }
);
miroir!(
    /// Territoire de TVA (D-CAT-04 b).
    Territoire => dom::TerritoireTva {
        /// Métropole hors Corse.
        Metropole = "METROPOLE",
        /// Corse.
        Corse = "CORSE",
        /// Guadeloupe, Martinique, La Réunion.
        DomGmr = "DOM_GMR",
        /// Guyane, Mayotte.
        DomGm = "DOM_GM",
    }
);
miroir!(
    /// Code de taux.
    CodeTaux => dom::CodeTaux {
        /// Normal.
        Normal = "NORMAL",
        /// Intermédiaire.
        Intermediaire = "INTERMEDIAIRE",
        /// Réduit.
        Reduit = "REDUIT",
        /// Particulier.
        Particulier = "PARTICULIER",
        /// Spécifique.
        Specifique = "SPECIFIQUE",
        /// Zéro.
        Zero = "ZERO",
        /// Exonéré.
        Exonere = "EXONERE",
        /// Hors champ.
        HorsChamp = "HORS_CHAMP",
        /// Franchise.
        Franchise = "FRANCHISE",
        /// Autoliquidation.
        Autoliquidation = "AUTOLIQUIDATION",
    }
);
miroir!(
    /// Catégorie UNTDID 5305.
    CategorieUntdid => dom::CategorieTvaUntdid {
        /// Standard.
        S = "S",
        /// Zéro.
        Z = "Z",
        /// Exonéré.
        E = "E",
        /// Autoliquidation.
        AE = "AE",
        /// Livraison intracommunautaire.
        K = "K",
        /// Export.
        G = "G",
        /// Hors champ.
        O = "O",
    }
);
miroir!(
    /// Type de liste de prix (MVP : `BASE` et `ETABLISSEMENT` sont seuls publiés).
    TypeListe => dom::TypeListe {
        /// Base.
        Base = "BASE",
        /// Établissement.
        Etablissement = "ETABLISSEMENT",
        /// Canal.
        Canal = "CANAL",
        /// Zone.
        Zone = "ZONE",
        /// Préréglage.
        Preset = "PRESET",
        /// Groupe de clients.
        GroupeClient = "GROUPE_CLIENT",
        /// Nominative.
        Nominative = "NOMINATIVE",
    }
);
miroir!(
    /// Base des prix d'une liste.
    Base => BasePrix {
        /// TTC.
        Ttc = "TTC",
        /// HT.
        Ht = "HT",
    }
);

/// Catégorie d'articles.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuCategorie {
    /// Code figé.
    pub code: String,
    /// Catégorie parente (UUID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Libellé affiché (CAT § 5, `categorie_version.libelle`, 80 caractères au plus).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libelle: Option<String>,
    /// Ordre d'affichage (CAT § 5, `categorie_version.ordre`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordre: Option<u16>,
}

/// Classe fiscale.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuClasse {
    /// Code figé.
    pub code: String,
    /// Active.
    pub actif: bool,
}

/// Article (diffusion à tous les établissements et canaux dans le MVP).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuArticle {
    /// Code figé.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Libellé court du ticket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libelle_ticket: Option<String>,
    /// Catégorie (UUID).
    pub categorie: String,
    /// Classe fiscale (UUID).
    pub classe_fiscale: String,
    /// Nature.
    pub nature: NatureArticle,
    /// Nature d'opération.
    pub nature_operation: NatureOperation,
    /// Unité.
    pub unite: Unite,
    /// Mode de quantité.
    pub mode_quantite: ModeQuantite,
    /// Prix libre.
    pub prix_libre: bool,
    /// Actif (un article retiré reste publié : pierre tombale, CAT § 6.3).
    pub actif: bool,
    /// Codes-barres GS1 (EAN-8, UPC-A, EAN-13, GTIN-14, clé de contrôle vérifiée). Écart
    /// provisoire à D-CAT-27 (objet code-barres distinct) : portés par la version d'article.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub codes_barres: Vec<String>,
    /// Portée d'établissements (codes `[A-Z0-9]{1,16}`, triés, sans doublon ; D-CAT-31) : vide =
    /// tous les établissements. Datée et versionnée comme le reste de l'article (ajout seul : une
    /// réservation est une nouvelle version) ; omise du canon quand elle est vide.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub etablissements: Vec<String>,
}

impl ContenuArticle {
    /// Vrai si la portée de l'article vise `etablissement` (règle [`portee_vise`], D-CAT-31).
    #[must_use]
    pub fn dans_portee(&self, etablissement: &str) -> bool {
        portee_vise(&self.etablissements, etablissement)
    }
}

/// **Règle normative unique** de portée d'établissements d'un article (D-CAT-31) : une portée
/// vide vise tous les établissements ; sinon, seulement ceux qu'elle liste. Utilisée par la
/// publication du serveur (jeu de l'établissement), le poste (grille et saisie) et la borne
/// (carte et panier), et traduite à l'identique en `tilo_domain::catalogue::Diffusion`.
#[must_use]
pub fn portee_vise(etablissements: &[String], etablissement: &str) -> bool {
    etablissements.is_empty() || etablissements.iter().any(|e| e == etablissement)
}

/// Code d'établissement valide (`[A-Z0-9]{1,16}`, segment `<etab>` des sources).
#[must_use]
pub fn code_etablissement_valide(code: &str) -> bool {
    (1..=16).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Portée normalisée (D-CAT-31) : codes rognés, triés, sans doublon ni vide ; refus d'un code
/// invalide.
pub fn normaliser_portee(codes: &[String]) -> Result<Vec<String>, ErreurCatalogue> {
    let mut portee: Vec<String> = codes
        .iter()
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .collect();
    if let Some(c) = portee.iter().find(|c| !code_etablissement_valide(c)) {
        return Err(format(format!(
            "établissement « {c} » invalide ([A-Z0-9]{{1,16}})"
        )));
    }
    portee.sort();
    portee.dedup();
    Ok(portee)
}

/// Période d'un taux (dates civiles, fin exclue).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodeTaux {
    /// Début inclus (`AAAA-MM-JJ`).
    pub debut: String,
    /// Fin exclue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<String>,
    /// Taux en points de base.
    pub taux_bp: u16,
    /// Catégorie UNTDID.
    pub categorie: CategorieUntdid,
    /// Code VATEX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vatex: Option<String>,
    /// Mention légale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention: Option<String>,
}

/// Série datée d'un code de taux dans un territoire.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuTaux {
    /// Code de taux.
    pub code_taux: CodeTaux,
    /// Territoire.
    pub territoire: Territoire,
    /// Chronologie.
    pub periodes: Vec<PeriodeTaux>,
}

/// Entrée de la matrice classe × régime.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntreeTva {
    /// Classe fiscale (UUID).
    pub classe: String,
    /// Régime.
    pub regime: Regime,
    /// Début inclus (date civile).
    pub debut: String,
    /// Fin exclue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<String>,
    /// Code de taux.
    pub code_taux: CodeTaux,
    /// Surcharge VATEX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vatex: Option<String>,
    /// Surcharge de mention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention: Option<String>,
}

/// Règle de TVA (matrice), par portée et territoire.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuRegleTva {
    /// `TERRITOIRE` ou code de règle spéciale.
    pub portee: String,
    /// Territoire.
    pub territoire: Territoire,
    /// Active.
    pub actif: bool,
    /// Entrées.
    pub entrees: Vec<EntreeTva>,
}

/// En-tête de liste de prix.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuListe {
    /// Code figé.
    pub code: String,
    /// Libellé (CAT § 5, `liste_prix_version.libelle` ; jamais le nom d'une personne,
    /// TECH-CAT-22).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libelle: Option<String>,
    /// Type.
    pub type_liste: TypeListe,
    /// Base.
    pub base_prix: Base,
    /// Priorité.
    pub priorite: i32,
    /// Active.
    pub actif: bool,
    /// Établissements visés (codes) ; vide : sans portée d'établissement.
    #[serde(default)]
    pub etablissements: Vec<String>,
}

/// Période d'un prix (palier × instants, fin exclue).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodePrix {
    /// Quantité minimale (millièmes).
    pub palier_milli: i64,
    /// Début inclus (RFC 3339).
    pub debut: String,
    /// Fin exclue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<String>,
    /// Prix unitaire en centimes, dans la base de la liste.
    pub montant: i64,
}

/// Série de prix d'un article dans une liste.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuPrix {
    /// Liste (UUID).
    pub liste: String,
    /// Article (UUID).
    pub article: String,
    /// Active.
    pub actif: bool,
    /// Chronologie.
    pub periodes: Vec<PeriodePrix>,
}

/// Valeur d'une promotion.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum ValeurPromotion {
    /// Prix unitaire fixe (centimes).
    PrixFixe(i64),
    /// Remise en points de base.
    RemisePourcent(u16),
    /// Remise unitaire (centimes).
    RemiseMontant(i64),
}

/// Cible d'une promotion.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum CiblePromotion {
    /// Article (UUID).
    Article(String),
    /// Catégorie et descendantes (UUID).
    Categorie(String),
}

/// Promotion simple (règle de prix sans créneau ni annonce de réduction dans le MVP).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenuPromotion {
    /// Code figé.
    pub code: String,
    /// Libellé imprimé.
    pub libelle: String,
    /// Valeur.
    pub valeur: ValeurPromotion,
    /// Début inclus (RFC 3339).
    pub debut: String,
    /// Fin exclue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<String>,
    /// Établissements visés (codes) ; vide : partout.
    #[serde(default)]
    pub etablissements: Vec<String>,
    /// Cibles.
    pub cibles: Vec<CiblePromotion>,
    /// Exclusions.
    #[serde(default)]
    pub exclusions: Vec<CiblePromotion>,
    /// Quantité minimale de la ligne (millièmes).
    pub quantite_min_milli: i64,
    /// Cumulable.
    pub cumulable: bool,
    /// Priorité.
    pub priorite: i32,
    /// Active.
    pub actif: bool,
    /// Annonce de réduction (prix barré) : exige un prix de référence par article ciblé actif
    /// (I-CAT-23, LEG-CAT-11).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub annonce_reduction: bool,
    /// Prix de référence figés à la création de la version (TECH-CAT-11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prix_reference: Vec<PrixReferencePromotion>,
}

/// Méthode de détermination d'un prix de référence (CAT `regle_prix_reference.methode`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MethodeReference {
    /// Plus bas prix pratiqué des 30 jours précédant la réduction (C. conso. L. 112-1-1).
    #[serde(rename = "PLUS_BAS_30J")]
    PlusBas30j,
}

/// Prix de référence figé d'un article ciblé par une promotion annoncée (I-CAT-23).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrixReferencePromotion {
    /// Article (UUID).
    pub article: String,
    /// Prix de référence TTC en centimes.
    pub montant: i64,
    /// Méthode.
    pub methode: MethodeReference,
    /// Début de la fenêtre d'observation (RFC 3339, inclus).
    pub fenetre_debut: String,
    /// Fin de la fenêtre (RFC 3339, exclue) : début de la réduction.
    pub fenetre_fin: String,
}

/// Contenu d'une version, par domaine (CAT § 8.2) ; clé en `snake_case` (règle des clés du
/// canon, MS § 4.1).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contenu {
    /// Catégorie.
    Categorie(ContenuCategorie),
    /// Classe fiscale.
    ClasseFiscale(ContenuClasse),
    /// Article.
    Article(ContenuArticle),
    /// Série de taux.
    TauxTva(ContenuTaux),
    /// Règle de TVA.
    RegleTva(ContenuRegleTva),
    /// Liste de prix.
    ListePrix(ContenuListe),
    /// Série de prix.
    Prix(ContenuPrix),
    /// Promotion.
    ReglePrix(ContenuPromotion),
}

/// Domaine d'une version (clé du manifeste).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Domaine {
    /// `CATEGORIE`.
    Categorie,
    /// `CLASSE_FISCALE`.
    ClasseFiscale,
    /// `ARTICLE`.
    Article,
    /// `TAUX_TVA`.
    TauxTva,
    /// `REGLE_TVA`.
    RegleTva,
    /// `LISTE_PRIX`.
    ListePrix,
    /// `PRIX`.
    Prix,
    /// `REGLE_PRIX`.
    ReglePrix,
}

impl Domaine {
    /// Tous les domaines.
    pub const TOUS: [Domaine; 8] = [
        Domaine::Categorie,
        Domaine::ClasseFiscale,
        Domaine::Article,
        Domaine::TauxTva,
        Domaine::RegleTva,
        Domaine::ListePrix,
        Domaine::Prix,
        Domaine::ReglePrix,
    ];

    /// Code du domaine.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Domaine::Categorie => "CATEGORIE",
            Domaine::ClasseFiscale => "CLASSE_FISCALE",
            Domaine::Article => "ARTICLE",
            Domaine::TauxTva => "TAUX_TVA",
            Domaine::RegleTva => "REGLE_TVA",
            Domaine::ListePrix => "LISTE_PRIX",
            Domaine::Prix => "PRIX",
            Domaine::ReglePrix => "REGLE_PRIX",
        }
    }

    /// Lit un code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        Domaine::TOUS.into_iter().find(|d| d.code() == code)
    }

    /// Domaine fiscal (JET `PARAM_FISCAL_MODIFIE`, double validation : CAT § 8.2).
    #[must_use]
    pub const fn est_fiscal(self) -> bool {
        matches!(
            self,
            Domaine::ClasseFiscale | Domaine::TauxTva | Domaine::RegleTva
        )
    }

    /// Domaine du JET (`details.domaine`, CAT § 8.2).
    #[must_use]
    pub const fn domaine_jet(self) -> &'static str {
        match self {
            Domaine::Categorie | Domaine::Article => "CATALOGUE",
            Domaine::ListePrix | Domaine::Prix | Domaine::ReglePrix => "PRIX",
            Domaine::ClasseFiscale | Domaine::TauxTva | Domaine::RegleTva => "TVA",
        }
    }

    /// Table de versions du serveur (`referentiel.<table>`).
    #[must_use]
    pub const fn table(self) -> &'static str {
        match self {
            Domaine::Categorie => "categorie_version",
            Domaine::ClasseFiscale => "classe_fiscale_version",
            Domaine::Article => "article_version",
            Domaine::TauxTva => "taux_tva_version",
            Domaine::RegleTva => "regle_tva_version",
            Domaine::ListePrix => "liste_prix_version",
            Domaine::Prix => "prix_version",
            Domaine::ReglePrix => "regle_prix_version",
        }
    }
}

impl Contenu {
    /// Domaine du contenu.
    #[must_use]
    pub const fn domaine(&self) -> Domaine {
        match self {
            Contenu::Categorie(_) => Domaine::Categorie,
            Contenu::ClasseFiscale(_) => Domaine::ClasseFiscale,
            Contenu::Article(_) => Domaine::Article,
            Contenu::TauxTva(_) => Domaine::TauxTva,
            Contenu::RegleTva(_) => Domaine::RegleTva,
            Contenu::ListePrix(_) => Domaine::ListePrix,
            Contenu::Prix(_) => Domaine::Prix,
            Contenu::ReglePrix(_) => Domaine::ReglePrix,
        }
    }
}

/// Version d'un objet du catalogue (gabarit des versions, CAT § 2.2) : insertion seule, jamais
/// modifiée ; une correction est une nouvelle version.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionCatalogue {
    /// Identifiant de l'objet (UUID `8-4-4-4-12` en minuscules) ; pour une série, identifiant
    /// de la série.
    pub id: String,
    /// Numéro de version (≥ 1, strictement croissant dans l'objet).
    pub version: u32,
    /// Instant de publication (RFC 3339, UTC, millisecondes).
    pub valide_depuis: String,
    /// Date métier d'effet (`AAAA-MM-JJ`, ≥ date de `valide_depuis` : CAT § 2.3).
    pub effet: String,
    /// Contenu.
    pub contenu: Contenu,
}

/// Valeur JSON → valeur canonique (entiers seulement, jamais de flottant ni de `null`).
pub(crate) fn vers_canonique(v: &serde_json::Value) -> Result<ValeurCanonique, ErreurCatalogue> {
    Ok(match v {
        serde_json::Value::Bool(b) => ValeurCanonique::Booleen(*b),
        serde_json::Value::Number(n) => ValeurCanonique::Entier(
            n.as_i64()
                .ok_or_else(|| format("nombre non entier ou hors plage (CLAUDE.md règle 9)"))?,
        ),
        serde_json::Value::String(s) => ValeurCanonique::chaine(s),
        serde_json::Value::Array(a) => {
            ValeurCanonique::Tableau(a.iter().map(vers_canonique).collect::<Result<_, _>>()?)
        }
        serde_json::Value::Object(o) => ValeurCanonique::Objet(
            o.iter()
                .map(|(k, v)| Ok((k.clone(), vers_canonique(v)?)))
                .collect::<Result<_, ErreurCatalogue>>()?,
        ),
        serde_json::Value::Null => return Err(format("null interdit dans le canon")),
    })
}

pub(crate) fn depuis_canonique(v: &ValeurCanonique) -> serde_json::Value {
    match v {
        ValeurCanonique::Booleen(b) => serde_json::Value::Bool(*b),
        ValeurCanonique::Entier(n) => serde_json::Value::from(*n),
        ValeurCanonique::Chaine(s) => serde_json::Value::String(s.clone()),
        ValeurCanonique::Tableau(a) => {
            serde_json::Value::Array(a.iter().map(depuis_canonique).collect())
        }
        ValeurCanonique::Objet(o) => serde_json::Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), depuis_canonique(v)))
                .collect(),
        ),
    }
}

/// Code-barres GS1 valide : 8, 12, 13 ou 14 chiffres dont le dernier est la clé de contrôle
/// (pondération 3-1 depuis la droite, modulo 10).
#[must_use]
pub fn code_barres_valide(code: &str) -> bool {
    let chiffres: Option<Vec<u32>> = code.chars().map(|c| c.to_digit(10)).collect();
    let Some(chiffres) = chiffres else {
        return false;
    };
    let Some((cle, corps)) = chiffres.split_last() else {
        return false;
    };
    if ![8usize, 12, 13, 14].contains(&chiffres.len()) {
        return false;
    }
    let somme: u32 = corps
        .iter()
        .rev()
        .enumerate()
        .map(|(i, c)| if i % 2 == 0 { c * 3 } else { *c })
        .sum();
    (10 - somme % 10) % 10 == *cle
}

/// Identifiant UUID `8-4-4-4-12` hexadécimal minuscule → 128 bits.
pub fn uuid(texte: &str) -> Result<u128, ErreurCatalogue> {
    let groupes: Vec<&str> = texte.split('-').collect();
    let longueurs_ok = groupes.iter().map(|g| g.len()).eq([8usize, 4, 4, 4, 12]);
    let chiffres_ok = texte
        .bytes()
        .all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !longueurs_ok || !chiffres_ok {
        return Err(format(format!(
            "identifiant {texte} : UUID minuscule attendu"
        )));
    }
    u128::from_str_radix(&groupes.concat(), 16)
        .map_err(|_| format(format!("identifiant {texte} illisible")))
}

/// Instant RFC 3339 (UTC, millisecondes) → millisecondes Unix.
pub fn instant_ms(texte: &str) -> Result<i64, ErreurCatalogue> {
    Horodatage::depuis_rfc3339(texte)
        .map(Horodatage::ms_unix)
        .map_err(|e| format(format!("instant {texte} : {e}")))
}

/// Date `AAAA-MM-JJ` → date de `tilo-fiscal`.
pub fn date(texte: &str) -> Result<DateMetier, ErreurCatalogue> {
    DateMetier::depuis_texte(texte).map_err(|e| format(format!("date {texte} : {e}")))
}

impl VersionCatalogue {
    /// Domaine.
    #[must_use]
    pub const fn domaine(&self) -> Domaine {
        self.contenu.domaine()
    }

    /// Contrôles de forme indépendants du reste du jeu (identifiants, dates, entiers).
    pub fn controler(&self) -> Result<(), ErreurCatalogue> {
        uuid(&self.id)?;
        if self.version == 0 {
            return Err(format("version 0 interdite"));
        }
        let publication = instant_ms(&self.valide_depuis)?;
        let effet = date(&self.effet)?;
        let jour_publication = Horodatage::depuis_ms_unix(publication)
            .map_err(|e| format(e.to_string()))?
            .en_rfc3339();
        if effet.en_texte().as_str() < jour_publication.get(..10).unwrap_or_default() {
            return Err(format(format!(
                "{} v{} : effet {} antérieur à la publication (I-CAT-06)",
                self.id, self.version, self.effet
            )));
        }
        match &self.contenu {
            Contenu::Article(a) => {
                for (i, c) in a.codes_barres.iter().enumerate() {
                    if !code_barres_valide(c) {
                        return Err(format(format!(
                            "{} : code-barres {c} invalide (GS1 à 8, 12, 13 ou 14 chiffres, clé \
                             de contrôle)",
                            a.code
                        )));
                    }
                    if a.codes_barres.iter().take(i).any(|d| d == c) {
                        return Err(format(format!("{} : code-barres {c} en double", a.code)));
                    }
                }
                // D-CAT-31 : portée canonique (codes valides, triés, sans doublon).
                if normaliser_portee(&a.etablissements)? != a.etablissements {
                    return Err(format(format!(
                        "{} : portée d'établissements non canonique (codes triés, sans doublon)",
                        a.code
                    )));
                }
            }
            Contenu::ReglePrix(r) => {
                for p in &r.prix_reference {
                    uuid(&p.article)?;
                    instant_ms(&p.fenetre_debut)?;
                    instant_ms(&p.fenetre_fin)?;
                    if p.montant < 0 {
                        return Err(format(format!("{} : prix de référence négatif", r.code)));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Canon de la version (`{"t": "REF_VERSION", "v": 1, ...}`).
    pub fn canon(&self) -> Result<Vec<u8>, ErreurCatalogue> {
        self.controler()?;
        let mut valeur = serde_json::to_value(self).map_err(|e| format(e.to_string()))?;
        let objet = valeur
            .as_object_mut()
            .ok_or_else(|| format("objet attendu"))?;
        objet.insert("t".to_owned(), serde_json::Value::from(TYPE_VERSION));
        objet.insert("v".to_owned(), serde_json::Value::from(VERSION_CANON));
        canon::encoder(&vers_canonique(&valeur)?).map_err(|e| format(e.to_string()))
    }

    /// Relit une version depuis son canon (strict : canon exact, schéma fermé).
    pub fn depuis_canon(octets: &[u8]) -> Result<Self, ErreurCatalogue> {
        let valeur = canon::decoder(octets).map_err(|e| format(e.to_string()))?;
        let mut json = depuis_canonique(&valeur);
        let objet = json
            .as_object_mut()
            .ok_or_else(|| format("objet attendu"))?;
        let t = objet.remove("t");
        let v = objet.remove("v");
        if t.as_ref().and_then(serde_json::Value::as_str) != Some(TYPE_VERSION)
            || v.as_ref().and_then(serde_json::Value::as_i64) != Some(VERSION_CANON)
        {
            return Err(format("type ou version de canon inattendu"));
        }
        let version: VersionCatalogue =
            serde_json::from_value(json).map_err(|e| format(e.to_string()))?;
        if version.canon()? != octets {
            return Err(format("canon non canonique"));
        }
        Ok(version)
    }

    /// Empreinte du contenu (`hash_contenu`).
    pub fn hash_contenu(&self) -> Result<Empreinte512, ErreurCatalogue> {
        Ok(sha512(&self.canon()?))
    }
}
