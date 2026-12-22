// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Restauration** (F-RES-01, F-RES-02, F-RES-04, F-RES-05, F-RES-07) : plan de salle, routage
//! des lignes vers les postes de préparation, bons de préparation différentiels et partage
//! d'addition. Calcul pur, sans I/O (CLAUDE.md, « crates communes sans I/O »).
//!
//! Rien ici n'est fiscal (MET § 2.12) : le plan de salle est un référentiel **non fiscal**
//! versionné en ajout seul côté serveur, la commande ouverte d'une table est un état de travail
//! (catégorie C) et un bon de préparation n'est **pas** un justificatif. Le partage d'addition
//! calcule seulement des montants (en centimes, jamais de flottant, CLAUDE.md règle 9) ; la
//! preuve reste le ticket scellé par le poste :
//! - **par article** (ou par couvert, lignes affectées) : N tickets, un par part, obtenus en
//!   scindant la commande ([`verifier_scission`]) ;
//! - **à parts égales**, **par montant**, **par couvert en montants** : **un** ticket et N
//!   règlements ([`parts_egales`], [`parts_par_montants`], [`parts_par_couvert`]) — D-MET-17 a,
//!   D-RES-01.
//!
//! Règle d'arrondi des parts (D-RES-02) : répartition au **plus fort reste**
//! ([`crate::calcul::plus_fort_reste`], MET § 4.4) ; à poids égaux, les centimes restants vont
//! aux **premières** parts (100,00 € en 3 : 33,34 + 33,33 + 33,33). La somme des parts est
//! toujours exactement le total (I-RES-01).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::calcul::plus_fort_reste;
use crate::erreurs::ErreurCalcul;
use crate::valeurs::Montant;

/// Nombre maximal de zones d'un plan de salle.
pub const ZONES_MAX: usize = 30;
/// Nombre maximal de tables d'un plan de salle.
pub const TABLES_MAX: usize = 300;
/// Nombre maximal de postes de préparation.
pub const POSTES_PREPARATION_MAX: usize = 12;
/// Nombre maximal de couverts d'une table ou d'une commande.
pub const COUVERTS_MAX: u16 = 99;
/// Nombre maximal de parts d'un partage d'addition.
pub const PARTS_MAX: u16 = 50;
/// Poste de préparation retenu quand aucun plan ni aucun poste ne correspond.
pub const POSTE_PAR_DEFAUT: &str = "CUISINE";
/// Mention portée par tout bon de préparation (MET § 2.12.3) : ce n'est pas un justificatif.
pub const MENTION_BON_PREPARATION: &str = "BON DE PRÉPARATION - NE VAUT PAS JUSTIFICATIF";

/// Erreur du module restauration (messages en français).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErreurRestauration {
    /// Plan de salle incohérent.
    #[error("plan de salle : {0}")]
    Plan(String),
    /// Partage d'addition impossible.
    #[error("partage d'addition : {0}")]
    Partage(String),
    /// Scission de commande impossible.
    #[error("scission : {0}")]
    Scission(String),
    /// Erreur de calcul.
    #[error(transparent)]
    Calcul(#[from] ErreurCalcul),
}

fn plan(detail: impl Into<String>) -> ErreurRestauration {
    ErreurRestauration::Plan(detail.into())
}

/// Code de zone, de table ou de poste de préparation : 1 à 16 caractères `[A-Z0-9_-]` (même
/// alphabet que les tables des bornes, ADR 0005).
#[must_use]
pub fn code_valide(texte: &str) -> bool {
    (1..=16).contains(&texte.len())
        && texte
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn libelle_valide(texte: &str) -> bool {
    let n = texte.trim().chars().count();
    (1..=80).contains(&n)
}

/// Zone de la salle (salle, terrasse, bar…).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    /// Code (`SALLE`, `TERRASSE`).
    pub code: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Ordre d'affichage.
    #[serde(default)]
    pub ordre: u16,
}

/// Forme d'une table sur le plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormeTable {
    /// Carrée.
    #[default]
    Carree,
    /// Ronde.
    Ronde,
    /// Rectangulaire.
    Rectangulaire,
}

impl FormeTable {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            FormeTable::Carree => "CARREE",
            FormeTable::Ronde => "RONDE",
            FormeTable::Rectangulaire => "RECTANGULAIRE",
        }
    }
}

/// Table du plan de salle (MET § 2.12.1, `table_version`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableSalle {
    /// Code de la table (`T1`, `TERRASSE-4`), unique dans l'établissement ; c'est aussi le code
    /// de la borne de la table (ADR 0005).
    pub code: String,
    /// Zone.
    pub zone: String,
    /// Couverts (places) habituels.
    pub couverts: u16,
    /// Position sur le plan (grille de 0 à 1000).
    #[serde(default)]
    pub x: u16,
    /// Position sur le plan (grille de 0 à 1000).
    #[serde(default)]
    pub y: u16,
    /// Forme.
    #[serde(default)]
    pub forme: FormeTable,
}

/// Sortie d'un poste de préparation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum SortiePreparation {
    /// Écran de cuisine seulement (KDS, F-RES-07).
    #[default]
    Ecran,
    /// Imprimante du poste de caisse (petite salle) et écran de cuisine.
    ImprimantePoste,
    /// Imprimante ESC/POS réseau (`hôte:port`) et écran de cuisine.
    ImprimanteReseau {
        /// Adresse `hôte:port` (port 9100 en général).
        adresse: String,
    },
}

/// Poste de préparation (cuisine chaude, bar…) et son routage (MET § 2.12.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostePreparation {
    /// Code (`CUISINE`, `BAR`).
    pub code: String,
    /// Libellé (« Cuisine chaude »).
    pub libelle: String,
    /// Catégories d'articles routées vers ce poste (codes de catégorie du catalogue).
    #[serde(default)]
    pub categories: Vec<String>,
    /// Articles routés vers ce poste (prioritaires sur les catégories).
    #[serde(default)]
    pub articles: Vec<String>,
    /// Sortie (écran, imprimante du poste, imprimante réseau).
    #[serde(default)]
    pub sortie: SortiePreparation,
    /// Poste qui reçoit les lignes non routées (un seul au plus).
    #[serde(default)]
    pub defaut: bool,
}

/// Plan de salle d'un établissement : zones, tables et postes de préparation (référentiel non
/// fiscal, versionné en ajout seul côté serveur, F-RES-01).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSalle {
    /// Zones.
    #[serde(default)]
    pub zones: Vec<Zone>,
    /// Tables.
    #[serde(default)]
    pub tables: Vec<TableSalle>,
    /// Postes de préparation et routage.
    #[serde(default)]
    pub postes_preparation: Vec<PostePreparation>,
}

impl PlanSalle {
    /// Contrôle la cohérence du plan : codes, unicité, rattachements, bornes, routage sans
    /// ambiguïté (une catégorie ou un article vers un seul poste, un seul poste par défaut).
    pub fn valider(&self) -> Result<(), ErreurRestauration> {
        if self.zones.len() > ZONES_MAX {
            return Err(plan(format!("{ZONES_MAX} zones au plus")));
        }
        if self.tables.len() > TABLES_MAX {
            return Err(plan(format!("{TABLES_MAX} tables au plus")));
        }
        if self.postes_preparation.len() > POSTES_PREPARATION_MAX {
            return Err(plan(format!(
                "{POSTES_PREPARATION_MAX} postes de préparation au plus"
            )));
        }
        let mut zones = BTreeSet::new();
        for z in &self.zones {
            if !code_valide(&z.code) {
                return Err(plan(format!("zone {} : code [A-Z0-9_-] de 1 à 16", z.code)));
            }
            if !libelle_valide(&z.libelle) {
                return Err(plan(format!(
                    "zone {} : libellé de 1 à 80 caractères",
                    z.code
                )));
            }
            if !zones.insert(z.code.as_str()) {
                return Err(plan(format!("zone {} en double", z.code)));
            }
        }
        let mut tables = BTreeSet::new();
        for t in &self.tables {
            if !code_valide(&t.code) {
                return Err(plan(format!(
                    "table {} : code [A-Z0-9_-] de 1 à 16",
                    t.code
                )));
            }
            if !tables.insert(t.code.as_str()) {
                return Err(plan(format!("table {} en double", t.code)));
            }
            if !zones.contains(t.zone.as_str()) {
                return Err(plan(format!("table {} : zone {} inconnue", t.code, t.zone)));
            }
            if !(1..=COUVERTS_MAX).contains(&t.couverts) {
                return Err(plan(format!(
                    "table {} : de 1 à {COUVERTS_MAX} couverts",
                    t.code
                )));
            }
            if t.x > 1000 || t.y > 1000 {
                return Err(plan(format!(
                    "table {} : position hors grille (0 à 1000)",
                    t.code
                )));
            }
        }
        let mut postes = BTreeSet::new();
        let mut categories = BTreeMap::new();
        let mut articles = BTreeMap::new();
        let mut defauts = 0_usize;
        for p in &self.postes_preparation {
            if !code_valide(&p.code) {
                return Err(plan(format!(
                    "poste de préparation {} : code [A-Z0-9_-] de 1 à 16",
                    p.code
                )));
            }
            if !libelle_valide(&p.libelle) {
                return Err(plan(format!(
                    "poste de préparation {} : libellé de 1 à 80 caractères",
                    p.code
                )));
            }
            if !postes.insert(p.code.as_str()) {
                return Err(plan(format!("poste de préparation {} en double", p.code)));
            }
            if let SortiePreparation::ImprimanteReseau { adresse } = &p.sortie {
                let ok = adresse
                    .rsplit_once(':')
                    .is_some_and(|(h, port)| !h.is_empty() && port.parse::<u16>().is_ok());
                if !ok {
                    return Err(plan(format!(
                        "poste de préparation {} : adresse hôte:port attendue",
                        p.code
                    )));
                }
            }
            if p.defaut {
                defauts = defauts.saturating_add(1);
            }
            for c in &p.categories {
                if let Some(autre) = categories.insert(c.as_str(), p.code.as_str()) {
                    return Err(plan(format!(
                        "catégorie {c} routée vers {autre} et {}",
                        p.code
                    )));
                }
            }
            for a in &p.articles {
                if let Some(autre) = articles.insert(a.as_str(), p.code.as_str()) {
                    return Err(plan(format!(
                        "article {a} routé vers {autre} et {}",
                        p.code
                    )));
                }
            }
        }
        if defauts > 1 {
            return Err(plan("un seul poste de préparation par défaut"));
        }
        Ok(())
    }

    /// Table du plan.
    #[must_use]
    pub fn table(&self, code: &str) -> Option<&TableSalle> {
        self.tables.iter().find(|t| t.code == code)
    }

    /// Poste de préparation d'une ligne : article routé, sinon catégorie routée, sinon poste par
    /// défaut, sinon aucun.
    #[must_use]
    pub fn poste_pour(&self, categorie: &str, code_article: &str) -> Option<&PostePreparation> {
        let p = &self.postes_preparation;
        p.iter()
            .find(|x| x.articles.iter().any(|a| a == code_article))
            .or_else(|| {
                p.iter()
                    .find(|x| x.categories.iter().any(|c| c == categorie))
            })
            .or_else(|| p.iter().find(|x| x.defaut))
    }
}

/// Ligne d'une commande, telle qu'envoyée (ou à envoyer) en préparation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LigneAEnvoyer {
    /// Numéro de la ligne dans la commande.
    pub num: u32,
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Code de catégorie (routage).
    pub categorie: String,
    /// Quantité en millièmes.
    pub quantite_milli: i64,
    /// Poste qui a reçu la ligne, retenu par [`etat_envoye`] ; `None` : ligne pas encore envoyée,
    /// ou envoyée avant que ce champ n'existe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poste: Option<PosteEnvoi>,
}

/// Poste de préparation tel qu'il était à l'envoi d'une ligne.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PosteEnvoi {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Sortie.
    #[serde(default)]
    pub sortie: SortiePreparation,
}

/// Nature d'un bon de préparation (MET § 2.12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureBon {
    /// Lignes nouvelles ou quantités augmentées.
    Envoi,
    /// Lignes supprimées ou quantités diminuées après envoi.
    Annulation,
}

impl NatureBon {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            NatureBon::Envoi => "ENVOI",
            NatureBon::Annulation => "ANNULATION",
        }
    }

    /// Nature lue depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code {
            "ENVOI" => Some(NatureBon::Envoi),
            "ANNULATION" => Some(NatureBon::Annulation),
            _ => None,
        }
    }
}

/// Ligne d'un bon de préparation (quantité toujours positive ; le sens est la nature du bon).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LigneBon {
    /// Numéro de la ligne dans la commande.
    pub num: u32,
    /// Code article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité (millièmes, `> 0`).
    pub quantite_milli: i64,
}

/// Bon de préparation calculé pour un poste de préparation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BonCalcule {
    /// Poste de préparation (code).
    pub poste: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Sortie du poste.
    pub sortie: SortiePreparation,
    /// Nature.
    pub nature: NatureBon,
    /// Lignes, dans l'ordre de la commande.
    pub lignes: Vec<LigneBon>,
}

impl From<&PostePreparation> for PosteEnvoi {
    fn from(p: &PostePreparation) -> Self {
        PosteEnvoi {
            code: p.code.clone(),
            libelle: p.libelle.clone(),
            sortie: p.sortie.clone(),
        }
    }
}

/// Poste d'une ligne : celui qui l'a déjà reçue s'il figure encore au plan (dans sa définition
/// courante), sinon celui du routage. Un poste retiré du plan ne garde que ses annulations et ses
/// lignes inchangées (`ajout` faux).
fn poste_d_envoi(
    l: &LigneAEnvoyer,
    envoyee: Option<&LigneAEnvoyer>,
    ajout: bool,
    plan_salle: Option<&PlanSalle>,
) -> PosteEnvoi {
    if let Some(p) = envoyee.and_then(|e| e.poste.as_ref()) {
        let au_plan = plan_salle
            .and_then(|plan| plan.postes_preparation.iter().find(|x| x.code == p.code))
            .map(PosteEnvoi::from);
        if let Some(retenu) = au_plan.or_else(|| (!ajout).then(|| p.clone())) {
            return retenu;
        }
    }
    plan_salle
        .and_then(|p| p.poste_pour(&l.categorie, &l.code_article))
        .map_or_else(
            || PosteEnvoi {
                code: POSTE_PAR_DEFAUT.to_owned(),
                libelle: "Cuisine".to_owned(),
                sortie: SortiePreparation::Ecran,
            },
            PosteEnvoi::from,
        )
}

/// État à retenir après l'émission des bons de [`bons_differentiels`] (mêmes arguments) : les
/// lignes courantes, chacune avec le poste qui la prépare.
#[must_use]
pub fn etat_envoye(
    lignes: &[LigneAEnvoyer],
    deja_envoye: &BTreeMap<u32, LigneAEnvoyer>,
    plan_salle: Option<&PlanSalle>,
) -> BTreeMap<u32, LigneAEnvoyer> {
    lignes
        .iter()
        .map(|l| {
            let avant = deja_envoye.get(&l.num);
            let ajout = l.quantite_milli > avant.map_or(0, |e| e.quantite_milli);
            let poste = Some(poste_d_envoi(l, avant, ajout, plan_salle));
            (l.num, LigneAEnvoyer { poste, ..l.clone() })
        })
        .collect()
}

/// **Envoi différentiel** (F-RES-02, MET § 2.12.3) : compare l'état courant de la commande au
/// dernier état envoyé et rend les bons à émettre, par poste de préparation et par nature
/// (seules les lignes nouvelles ou modifiées partent). Une ligne déjà envoyée garde son poste
/// quand le plan de salle change : son annulation arrive là où elle est préparée. Ordre
/// déterministe : poste, nature, ligne. L'appelant retient ensuite [`etat_envoye`] comme nouvel
/// état envoyé.
#[must_use]
pub fn bons_differentiels(
    lignes: &[LigneAEnvoyer],
    deja_envoye: &BTreeMap<u32, LigneAEnvoyer>,
    plan_salle: Option<&PlanSalle>,
) -> Vec<BonCalcule> {
    let mut bons: BTreeMap<(String, NatureBon), BonCalcule> = BTreeMap::new();
    let mut pousser = |l: &LigneAEnvoyer, delta: i64| {
        if delta == 0 {
            return;
        }
        let p = poste_d_envoi(l, deja_envoye.get(&l.num), delta > 0, plan_salle);
        let nature = if delta > 0 {
            NatureBon::Envoi
        } else {
            NatureBon::Annulation
        };
        bons.entry((p.code.clone(), nature))
            .or_insert_with(|| BonCalcule {
                poste: p.code,
                libelle_poste: p.libelle,
                sortie: p.sortie,
                nature,
                lignes: Vec::new(),
            })
            .lignes
            .push(LigneBon {
                num: l.num,
                code_article: l.code_article.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: delta.saturating_abs(),
            });
    };
    let courantes: BTreeSet<u32> = lignes.iter().map(|l| l.num).collect();
    for l in lignes {
        let avant = deja_envoye.get(&l.num).map_or(0, |e| e.quantite_milli);
        pousser(l, l.quantite_milli.saturating_sub(avant));
    }
    for (num, e) in deja_envoye {
        if !courantes.contains(num) {
            pousser(e, e.quantite_milli.saturating_neg());
        }
    }
    let mut sortie: Vec<BonCalcule> = bons.into_values().collect();
    for b in &mut sortie {
        b.lignes.sort_by_key(|l| l.num);
    }
    sortie
}

fn partage(detail: impl Into<String>) -> ErreurRestauration {
    ErreurRestauration::Partage(detail.into())
}

fn montants(centimes: Vec<i64>) -> Result<Vec<Montant>, ErreurRestauration> {
    centimes
        .into_iter()
        .map(|c| Montant::depuis_centimes(c).map_err(|_| ErreurCalcul::Depassement.into()))
        .collect()
}

/// **Parts égales** (F-RES-04, D-RES-02) : `n` parts dont la somme est exactement `total` ; les
/// centimes restants vont aux premières parts (plus fort reste à poids égaux).
pub fn parts_egales(total: Montant, n: u16) -> Result<Vec<Montant>, ErreurRestauration> {
    if !(1..=PARTS_MAX).contains(&n) {
        return Err(partage(format!("de 1 à {PARTS_MAX} parts")));
    }
    if total.est_negatif() {
        return Err(partage("total négatif"));
    }
    let poids = vec![1_i64; usize::from(n)];
    montants(plus_fort_reste(total.centimes(), &poids)?)
}

/// **Par montant** (F-RES-04) : chaque convive annonce son montant ; le reste éventuel forme une
/// dernière part. Refusé si un montant est nul ou négatif, ou si la somme dépasse le total.
pub fn parts_par_montants(
    total: Montant,
    annonces: &[Montant],
) -> Result<Vec<Montant>, ErreurRestauration> {
    if annonces.is_empty() || annonces.len() >= usize::from(PARTS_MAX) {
        return Err(partage(format!("de 1 à {} montants", PARTS_MAX - 1)));
    }
    if annonces.iter().any(|m| !m.est_positif()) {
        return Err(partage("chaque montant doit être positif"));
    }
    let somme = Montant::somme(annonces.iter().copied())?;
    let reste = total.checked_sub(somme)?;
    if reste.est_negatif() {
        return Err(partage(format!(
            "les montants annoncés ({} c) dépassent l'addition ({} c)",
            somme.centimes(),
            total.centimes()
        )));
    }
    let mut parts = annonces.to_vec();
    if reste.est_positif() {
        parts.push(reste);
    }
    Ok(parts)
}

/// Ligne d'addition pour un partage par couvert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LigneCouvert {
    /// Numéro de ligne.
    pub num: u32,
    /// Couvert (1 à `couverts`) ; `None` : ligne commune, répartie entre tous.
    pub couvert: Option<u16>,
    /// Montant TTC de la ligne (après remises de ligne).
    pub ttc: Montant,
}

/// **Par couvert, en montants** (F-RES-04) : chaque couvert paie ses lignes, plus sa part des
/// lignes communes (plus fort reste à poids égaux, premières parts servies d'abord) ; le total
/// à répartir (`total`, remises de ticket déduites) l'est au prorata des sous-totaux, au plus
/// fort reste. `Σ parts == total` (I-RES-01). Rend un montant par couvert (1..=couverts).
pub fn parts_par_couvert(
    lignes: &[LigneCouvert],
    couverts: u16,
    total: Montant,
) -> Result<Vec<Montant>, ErreurRestauration> {
    if !(1..=PARTS_MAX).contains(&couverts) {
        return Err(partage(format!("de 1 à {PARTS_MAX} couverts")));
    }
    if total.est_negatif() {
        return Err(partage("total négatif"));
    }
    let n = usize::from(couverts);
    let mut sous_totaux = vec![0_i64; n];
    let mut commun = 0_i64;
    for l in lignes {
        if l.ttc.est_negatif() {
            return Err(partage(format!("ligne {} négative", l.num)));
        }
        match l.couvert {
            None => {
                commun = commun
                    .checked_add(l.ttc.centimes())
                    .ok_or(ErreurCalcul::Depassement)?;
            }
            Some(c) => {
                let s = usize::from(c)
                    .checked_sub(1)
                    .and_then(|i| sous_totaux.get_mut(i))
                    .ok_or_else(|| partage(format!("ligne {} : couvert {c} hors table", l.num)))?;
                *s = s
                    .checked_add(l.ttc.centimes())
                    .ok_or(ErreurCalcul::Depassement)?;
            }
        }
    }
    let communs = plus_fort_reste(commun, &vec![1_i64; n])?;
    for (s, c) in sous_totaux.iter_mut().zip(communs) {
        *s = s.checked_add(c).ok_or(ErreurCalcul::Depassement)?;
    }
    if sous_totaux.iter().all(|s| *s == 0) {
        return parts_egales(total, couverts);
    }
    montants(plus_fort_reste(total.centimes(), &sous_totaux)?)
}

/// Part demandée d'une scission (partage **par article**, N tickets) : ligne et quantité.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartScission {
    /// Numéro de ligne.
    pub num: u32,
    /// Quantité prise (millièmes, `0 < q ≤` quantité de la ligne).
    pub quantite_milli: i64,
}

/// Contrôle une scission (F-RES-04 par article, MET § 2.12.5) : lignes connues, sans doublon,
/// quantités dans `]0, quantité de la ligne]`, et au moins une ligne **reste** dans la commande
/// (sinon c'est l'addition entière : la valider telle quelle). `lignes` : `(num, quantité)`.
pub fn verifier_scission(
    lignes: &[(u32, i64)],
    demande: &[PartScission],
) -> Result<(), ErreurRestauration> {
    let refus = |d: String| ErreurRestauration::Scission(d);
    if demande.is_empty() {
        return Err(refus("aucune ligne choisie".to_owned()));
    }
    let mut vues = BTreeSet::new();
    let mut prises_entieres = 0_usize;
    for p in demande {
        if !vues.insert(p.num) {
            return Err(refus(format!("ligne {} choisie deux fois", p.num)));
        }
        let q = lignes
            .iter()
            .find(|(n, _)| *n == p.num)
            .map(|(_, q)| *q)
            .ok_or_else(|| refus(format!("ligne {} inconnue", p.num)))?;
        if p.quantite_milli <= 0 || p.quantite_milli > q {
            return Err(refus(format!(
                "ligne {} : quantité entre 0 et {q} millièmes",
                p.num
            )));
        }
        if p.quantite_milli == q {
            prises_entieres = prises_entieres.saturating_add(1);
        }
    }
    if prises_entieres == lignes.len() {
        return Err(refus(
            "toutes les lignes sont prises : valider l'addition entière".to_owned(),
        ));
    }
    Ok(())
}

/// Version publiée du plan de salle, transmise aux postes avec la file des commandes à table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSalleVersionDto {
    /// Version (≥ 1, contiguë).
    pub version: u32,
    /// Empreinte SHA-512 (hex) du contenu JSON stocké.
    pub hash_contenu: String,
    /// Plan.
    pub plan: PlanSalle,
}

/// Bon de préparation transmis par un poste au serveur (écran de cuisine, F-RES-07). Non
/// fiscal ; l'identifiant est stable (`<source>:<commande>:<rang>:<poste>`) pour qu'un renvoi soit
/// idempotent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BonPreparationDto {
    /// Identifiant stable.
    pub bon_id: String,
    /// Commande (identifiant du panier de la table).
    pub commande: String,
    /// Table.
    #[serde(default)]
    pub table: Option<String>,
    /// Couverts.
    #[serde(default)]
    pub couverts: Option<u16>,
    /// Poste de préparation (code).
    pub poste_preparation: String,
    /// Libellé du poste de préparation.
    pub libelle_poste: String,
    /// Nature.
    pub nature: NatureBon,
    /// Rang du bon dans la commande.
    pub rang: u32,
    /// Lignes.
    pub lignes: Vec<LigneBon>,
    /// Serveur (nom affiché).
    #[serde(default)]
    pub serveur: Option<String>,
    /// Émission (RFC 3339).
    pub emis_le: String,
}

/// État d'un bon à l'écran de cuisine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatBon {
    /// Reçu, à préparer.
    Recu,
    /// Prêt (à servir).
    Pret,
    /// Servi : n'est plus affiché.
    Servi,
}

impl EtatBon {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            EtatBon::Recu => "RECU",
            EtatBon::Pret => "PRET",
            EtatBon::Servi => "SERVI",
        }
    }

    /// État lu depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        [EtatBon::Recu, EtatBon::Pret, EtatBon::Servi]
            .into_iter()
            .find(|e| e.code() == code)
    }
}

/// Bon affiché par l'écran de cuisine : bon d'un poste, ou commande d'une borne de table
/// (ADR 0005) routée par le plan de salle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BonCuisineDto {
    /// Identifiant (bon du poste, ou `BORNE:<commande_id>:<poste>`).
    pub bon_id: String,
    /// Origine : `POSTE` ou `BORNE`.
    pub origine: String,
    /// Source (poste) ou numéro de commande de borne.
    pub source: String,
    /// Table.
    pub table: Option<String>,
    /// Couverts.
    pub couverts: Option<u16>,
    /// Poste de préparation (code).
    pub poste_preparation: String,
    /// Libellé du poste de préparation.
    pub libelle_poste: String,
    /// Nature.
    pub nature: NatureBon,
    /// Rang.
    pub rang: u32,
    /// Lignes.
    pub lignes: Vec<LigneBon>,
    /// Émission (RFC 3339).
    pub emis_le: String,
    /// État.
    pub etat: EtatBon,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    fn m(c: i64) -> Montant {
        Montant::depuis_centimes(c).unwrap()
    }

    fn plan_demo() -> PlanSalle {
        PlanSalle {
            zones: vec![Zone {
                code: "SALLE".into(),
                libelle: "Salle".into(),
                ordre: 1,
            }],
            tables: vec![TableSalle {
                code: "T1".into(),
                zone: "SALLE".into(),
                couverts: 4,
                x: 10,
                y: 10,
                forme: FormeTable::Carree,
            }],
            postes_preparation: vec![
                PostePreparation {
                    code: "BAR".into(),
                    libelle: "Bar".into(),
                    categories: vec!["BOISSONS".into()],
                    articles: vec!["CAFE".into()],
                    sortie: SortiePreparation::ImprimantePoste,
                    defaut: false,
                },
                PostePreparation {
                    code: "CUISINE".into(),
                    libelle: "Cuisine".into(),
                    categories: vec!["PLATS".into()],
                    articles: vec![],
                    sortie: SortiePreparation::Ecran,
                    defaut: true,
                },
            ],
        }
    }

    fn l(num: u32, code: &str, cat: &str, q: i64) -> LigneAEnvoyer {
        LigneAEnvoyer {
            num,
            code_article: code.into(),
            libelle: code.into(),
            categorie: cat.into(),
            quantite_milli: q,
            poste: None,
        }
    }

    fn lc(num: u32, couvert: Option<u16>, ttc: i64) -> LigneCouvert {
        LigneCouvert {
            num,
            couvert,
            ttc: m(ttc),
        }
    }

    fn ps(num: u32, quantite_milli: i64) -> PartScission {
        PartScission {
            num,
            quantite_milli,
        }
    }

    #[test]
    fn plan_valide_et_incoherences_refusees() {
        let p = plan_demo();
        p.valider().unwrap();
        let mut x = p.clone();
        x.tables[0].zone = "TERRASSE".into();
        assert!(x.valider().is_err());
        let mut x = p.clone();
        x.postes_preparation[1].categories.push("BOISSONS".into());
        assert!(x.valider().is_err(), "catégorie routée deux fois");
        let mut x = p.clone();
        x.postes_preparation[0].defaut = true;
        assert!(x.valider().is_err(), "deux postes par défaut");
        let mut x = p.clone();
        x.tables[0].couverts = 0;
        assert!(x.valider().is_err());
        let mut x = p;
        x.postes_preparation[0].sortie = SortiePreparation::ImprimanteReseau {
            adresse: "cuisine".into(),
        };
        assert!(x.valider().is_err());
    }

    #[test]
    fn routage_article_puis_categorie_puis_defaut() {
        let p = plan_demo();
        assert_eq!(p.poste_pour("DESSERTS", "CAFE").unwrap().code, "BAR");
        assert_eq!(p.poste_pour("BOISSONS", "COCA").unwrap().code, "BAR");
        assert_eq!(
            p.poste_pour("DESSERTS", "TIRAMISU").unwrap().code,
            "CUISINE"
        );
    }

    #[test]
    fn envoi_differentiel_et_annulation() {
        let p = plan_demo();
        let lignes = vec![l(1, "COCA", "BOISSONS", 2000), l(2, "PIZZA", "PLATS", 1000)];
        let bons = bons_differentiels(&lignes, &BTreeMap::new(), Some(&p));
        assert_eq!(bons.len(), 2);
        assert_eq!(bons[0].poste, "BAR");
        assert_eq!(bons[1].poste, "CUISINE");
        let envoye: BTreeMap<u32, LigneAEnvoyer> =
            lignes.iter().map(|x| (x.num, x.clone())).collect();
        // Rien de nouveau : aucun bon (F-RES-02, seules les lignes non envoyées partent).
        assert!(bons_differentiels(&lignes, &envoye, Some(&p)).is_empty());
        // Une pizza de plus, coca supprimé, tiramisu ajouté.
        let apres = vec![
            l(2, "PIZZA", "PLATS", 2000),
            l(3, "TIRAMISU", "DESSERTS", 1000),
        ];
        let bons = bons_differentiels(&apres, &envoye, Some(&p));
        assert_eq!(bons.len(), 2);
        assert_eq!(bons[0].poste, "BAR");
        assert_eq!(bons[0].nature, NatureBon::Annulation);
        assert_eq!(bons[0].lignes[0].quantite_milli, 2000);
        assert_eq!(bons[1].poste, "CUISINE");
        assert_eq!(bons[1].nature, NatureBon::Envoi);
        assert_eq!(bons[1].lignes.len(), 2);
        assert_eq!(bons[1].lignes[0].quantite_milli, 1000);
        // Sans plan : tout part au poste par défaut.
        let bons = bons_differentiels(&lignes, &BTreeMap::new(), None);
        assert_eq!(bons.len(), 1);
        assert_eq!(bons[0].poste, POSTE_PAR_DEFAUT);
    }

    /// F-RES-02 : la cuisine qui prépare une ligne reçoit son annulation, même si le plan a changé
    /// depuis l'envoi.
    #[test]
    fn annulation_au_poste_qui_a_recu_l_envoi() {
        let avant = plan_demo();
        let lignes = [l(1, "PIZZA", "PLATS", 1000)];
        let envoye = etat_envoye(&lignes, &BTreeMap::new(), Some(&avant));
        // Les plats passent au bar.
        let mut apres = avant.clone();
        apres.postes_preparation[1].categories.clear();
        apres.postes_preparation[0].categories.push("PLATS".into());
        let bons = bons_differentiels(&[], &envoye, Some(&apres));
        assert_eq!(bons.len(), 1);
        assert_eq!(
            (bons[0].poste.as_str(), bons[0].nature),
            ("CUISINE", NatureBon::Annulation)
        );
        // Une quantité augmentée reste au même poste ; une ligne nouvelle suit le nouveau plan.
        let suite = [l(1, "PIZZA", "PLATS", 2000), l(2, "PIZZA", "PLATS", 1000)];
        let bons = bons_differentiels(&suite, &envoye, Some(&apres));
        let vus: Vec<_> = bons
            .iter()
            .map(|b| (b.poste.as_str(), b.lignes[0].num))
            .collect();
        assert_eq!(vus, [("BAR", 2), ("CUISINE", 1)]);
        // Poste retiré du plan : l'annulation part encore vers lui, un ajout suit le plan.
        apres.postes_preparation.remove(1);
        let bons = bons_differentiels(&[], &envoye, Some(&apres));
        assert_eq!(bons[0].poste, "CUISINE");
        let bons = bons_differentiels(&suite, &envoye, Some(&apres));
        assert_eq!((bons.len(), bons[0].poste.as_str()), (1, "BAR"));
        let envoye = etat_envoye(&suite, &envoye, Some(&apres));
        assert_eq!(
            bons_differentiels(&[], &envoye, Some(&apres))[0].poste,
            "BAR"
        );
        // État enregistré avant ce champ : il se relit, et suit le plan courant comme avant.
        let ancien: LigneAEnvoyer = serde_json::from_str(
            r#"{"num":1,"code_article":"PIZZA","libelle":"P","categorie":"PLATS","quantite_milli":1000}"#,
        )
        .unwrap();
        let bons = bons_differentiels(&[], &BTreeMap::from([(1, ancien)]), Some(&avant));
        assert_eq!(bons[0].poste, "CUISINE");
    }

    #[test]
    fn parts_egales_premieres_parts_servies() {
        assert_eq!(
            parts_egales(m(10_000), 3).unwrap(),
            vec![m(3334), m(3333), m(3333)]
        );
        assert_eq!(parts_egales(m(2), 3).unwrap(), vec![m(1), m(1), m(0)]);
        assert!(parts_egales(m(100), 0).is_err());
        assert!(parts_egales(m(100), PARTS_MAX + 1).is_err());
    }

    #[test]
    fn parts_par_montants_avec_reste() {
        assert_eq!(
            parts_par_montants(m(5000), &[m(2000), m(1000)]).unwrap(),
            vec![m(2000), m(1000), m(2000)]
        );
        assert_eq!(
            parts_par_montants(m(3000), &[m(2000), m(1000)]).unwrap(),
            vec![m(2000), m(1000)]
        );
        assert!(parts_par_montants(m(1000), &[m(2000)]).is_err());
        assert!(parts_par_montants(m(1000), &[m(0)]).is_err());
    }

    #[test]
    fn parts_par_couvert_avec_ligne_commune() {
        let lignes = [lc(1, Some(1), 1200), lc(2, Some(2), 1500), lc(3, None, 901)];
        let parts = parts_par_couvert(&lignes, 2, m(3601)).unwrap();
        assert_eq!(parts, vec![m(1651), m(1950)]);
        // Remise de ticket : total réduit, réparti au prorata.
        let parts = parts_par_couvert(&lignes, 2, m(3241)).unwrap();
        assert_eq!(parts.iter().map(|x| x.centimes()).sum::<i64>(), 3241);
        assert!(parts_par_couvert(&[lc(1, Some(3), 1)], 2, m(1)).is_err());
    }

    #[test]
    fn scission_controlee() {
        let lignes = [(1, 2000), (2, 1000)];
        verifier_scission(&lignes, &[ps(1, 1000)]).unwrap();
        verifier_scission(&lignes, &[ps(2, 1000)]).unwrap();
        assert!(verifier_scission(&lignes, &[]).is_err());
        assert!(verifier_scission(&lignes, &[ps(3, 1)]).is_err());
        assert!(verifier_scission(&lignes, &[ps(1, 3000)]).is_err());
        assert!(verifier_scission(&lignes, &[ps(1, 2000), ps(2, 1000)]).is_err());
        assert!(verifier_scission(&lignes, &[ps(1, 1000), ps(1, 1000)]).is_err());
    }

    proptest::proptest! {
        /// I-RES-01 : la somme des parts égales est le total exact, les parts diffèrent d'au plus
        /// un centime et sont décroissantes (premières parts servies).
        #[test]
        fn parts_egales_exactes(total in 0_i64..10_000_000, n in 1_u16..=PARTS_MAX) {
            let parts = parts_egales(m(total), n).unwrap();
            proptest::prop_assert_eq!(parts.len(), usize::from(n));
            proptest::prop_assert_eq!(parts.iter().map(|x| x.centimes()).sum::<i64>(), total);
            let max = parts.iter().map(|x| x.centimes()).max().unwrap();
            let min = parts.iter().map(|x| x.centimes()).min().unwrap();
            proptest::prop_assert!(max - min <= 1);
            proptest::prop_assert!(parts.windows(2).all(|w| w[0] >= w[1]));
        }

        /// I-RES-01 : partage par couvert exact quel que soit le mélange de lignes.
        #[test]
        fn parts_par_couvert_exactes(
            lignes in proptest::collection::vec((0_u16..=4, 0_i64..50_000), 1..20),
            remise in 0_i64..1_000,
        ) {
            let couverts = 4;
            let ls: Vec<LigneCouvert> = lignes
                .iter()
                .enumerate()
                .map(|(i, (c, t))| lc(
                    u32::try_from(i).unwrap() + 1,
                    if *c == 0 { None } else { Some(*c) },
                    *t,
                ))
                .collect();
            let brut: i64 = lignes.iter().map(|(_, t)| *t).sum();
            let total = (brut - remise).max(0);
            let parts = parts_par_couvert(&ls, couverts, m(total)).unwrap();
            proptest::prop_assert_eq!(parts.len(), usize::from(couverts));
            proptest::prop_assert_eq!(parts.iter().map(|x| x.centimes()).sum::<i64>(), total);
            proptest::prop_assert!(parts.iter().all(|x| !x.est_negatif()));
        }

        /// F-RES-02 : appliquer les bons à l'état envoyé redonne l'état courant (aucune ligne
        /// perdue ni envoyée deux fois).
        #[test]
        fn envoi_differentiel_conservatif(
            avant in proptest::collection::btree_map(1_u32..10, 1_i64..5_000, 0..8),
            apres in proptest::collection::btree_map(1_u32..10, 1_i64..5_000, 0..8),
        ) {
            let p = plan_demo();
            let cat = |n: u32| if n.is_multiple_of(2) { "BOISSONS" } else { "PLATS" };
            let envoye: BTreeMap<u32, LigneAEnvoyer> = avant
                .iter()
                .map(|(n, q)| (*n, l(*n, "A", cat(*n), *q)))
                .collect();
            let courant: Vec<LigneAEnvoyer> =
                apres.iter().map(|(n, q)| l(*n, "A", cat(*n), *q)).collect();
            let mut etat: BTreeMap<u32, i64> = avant.clone();
            for b in bons_differentiels(&courant, &envoye, Some(&p)) {
                for x in b.lignes {
                    let e = etat.entry(x.num).or_insert(0);
                    match b.nature {
                        NatureBon::Envoi => *e += x.quantite_milli,
                        NatureBon::Annulation => *e -= x.quantite_milli,
                    }
                }
            }
            etat.retain(|_, q| *q != 0);
            proptest::prop_assert_eq!(etat, apres);
        }
    }
}
