// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue au back-office : chaque formulaire produit une **nouvelle version**
//! (ajout seul, LEG-INALT-01), calculée ici et dans `tilo_referentiel::edition`, puis écrite par
//! `DepotPg::importer_catalogue` avec son JET (`PARAM_MODIFIE`, ou `PARAM_FISCAL_MODIFIE` après
//! double validation). Jamais d'ORM pour le catalogue, jamais de flottant : les montants saisis
//! (« 1,80 ») sont convertis en centimes par arithmétique entière.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use tilo_fiscal::hachage::sha512;
use tilo_referentiel::edition::{
    FENETRE_REFERENCE_MS, chronologie_prix, chronologie_taux, date_de, derniere_version,
    etablissements_connus, instant_texte, prix_reference_30j, prochaine_version, serie_prix,
    verifier_codes_barres_uniques, verifier_reduction_annoncee,
};
use tilo_referentiel::import::FichierCatalogue;
use tilo_referentiel::modele::{
    Base, CategorieUntdid, CiblePromotion, CodeTaux, Contenu, ContenuArticle, ContenuCategorie,
    ContenuClasse, ContenuListe, ContenuPrix, ContenuPromotion, ContenuRegleTva, ContenuTaux,
    Domaine, EntreeTva, MethodeReference, ModeQuantite, NatureArticle, NatureOperation,
    PeriodePrix, PeriodeTaux, PrixReferencePromotion, Regime, Territoire, TypeListe, Unite,
    ValeurPromotion, VersionCatalogue, normaliser_portee,
};
use tilo_referentiel::{JeuCatalogue, VersionScellee};

use crate::services::programmation::{Etape, appliquer, en_vigueur, reporter};

/// Saisie refusée (message affiché sous le champ concerné).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ErreurSaisie(pub String);

fn refus(m: impl Into<String>) -> ErreurSaisie {
    ErreurSaisie(m.into())
}

impl From<tilo_referentiel::ErreurCatalogue> for ErreurSaisie {
    fn from(e: tilo_referentiel::ErreurCatalogue) -> Self {
        ErreurSaisie(e.to_string())
    }
}

/// Nouvel identifiant d'objet (UUID v4 minuscule).
#[must_use]
pub fn nouvel_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Décimal saisi (`12`, `1,8`, `1.80`) → entier à `decimales` décimales, sans flottant.
pub fn decimal_fixe(texte: &str, decimales: u32) -> Result<i64, ErreurSaisie> {
    let t = texte.trim().replace(['\u{202F}', '\u{a0}', ' '], "");
    let (entier, fraction) = match t.split_once([',', '.']) {
        Some((e, f)) => (e, f),
        None => (t.as_str(), ""),
    };
    let chiffres = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !chiffres(entier) || (!fraction.is_empty() && !chiffres(fraction)) {
        return Err(refus(format!("« {texte} » : nombre positif attendu")));
    }
    let longueur = u32::try_from(fraction.len()).map_err(|_| refus("trop de décimales"))?;
    if longueur > decimales {
        return Err(refus(format!(
            "« {texte} » : {decimales} décimale(s) au plus"
        )));
    }
    let echelle = 10i64
        .checked_pow(decimales)
        .ok_or_else(|| refus("échelle hors plage"))?;
    let e: i64 = entier.parse().map_err(|_| refus("nombre hors plage"))?;
    let f: i64 = if fraction.is_empty() {
        0
    } else {
        let brut: i64 = fraction.parse().map_err(|_| refus("nombre hors plage"))?;
        brut.checked_mul(10i64.pow(decimales - longueur))
            .ok_or_else(|| refus("nombre hors plage"))?
    };
    e.checked_mul(echelle)
        .and_then(|v| v.checked_add(f))
        .ok_or_else(|| refus("nombre hors plage"))
}

/// Montant en euros saisi → centimes.
pub fn centimes(texte: &str) -> Result<i64, ErreurSaisie> {
    decimal_fixe(texte, 2)
}

/// Pourcentage saisi (`12,5`) → points de base (≤ 100 %).
pub fn points_de_base(texte: &str) -> Result<u16, ErreurSaisie> {
    let bp = decimal_fixe(texte, 2)?;
    u16::try_from(bp)
        .ok()
        .filter(|b| *b <= 10_000)
        .ok_or_else(|| refus("pourcentage entre 0 et 100 attendu"))
}

/// Quantité saisie → millièmes.
pub fn milliemes(texte: &str) -> Result<i64, ErreurSaisie> {
    decimal_fixe(texte, 3)
}

/// Lit un code d'énumération du canon (`"PIECE"`, `"ES"`…).
pub fn code<T: serde::de::DeserializeOwned>(texte: &str, champ: &str) -> Result<T, ErreurSaisie> {
    serde_json::from_value(serde_json::Value::String(texte.to_owned()))
        .map_err(|_| refus(format!("{champ} : valeur « {texte} » inconnue")))
}

/// Instant RFC 3339 saisi (ou `None` : maintenant).
pub fn instant(texte: Option<&str>, maintenant_ms: i64) -> Result<i64, ErreurSaisie> {
    match texte.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(maintenant_ms),
        Some(t) => tilo_referentiel::modele::instant_ms(t).map_err(ErreurSaisie::from),
    }
}

fn version(
    id: String,
    numero: u32,
    maintenant_ms: i64,
    effet: String,
    contenu: Contenu,
) -> Result<VersionScellee, ErreurSaisie> {
    Ok(VersionScellee::nouvelle(VersionCatalogue {
        id,
        version: numero,
        valide_depuis: instant_texte(maintenant_ms)?,
        effet,
        contenu,
    })?)
}

fn effet(saisi: Option<&str>, maintenant_ms: i64) -> Result<String, ErreurSaisie> {
    let aujourd_hui = date_de(maintenant_ms)?.en_texte();
    match saisi.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(aujourd_hui),
        Some(d) => {
            let d = tilo_referentiel::modele::date(d)?.en_texte();
            if d < aujourd_hui {
                Err(refus(
                    "date d'effet passée : rétroactivité interdite (I-CAT-06)",
                ))
            } else {
                Ok(d)
            }
        }
    }
}

fn existe(versions: &[VersionScellee], domaine: Domaine, id: &str) -> bool {
    derniere_version(versions, domaine, id).is_some()
}

/// Nouvelles versions d'un objet : `premier` à la date `effet`, puis chaque changement programmé
/// ensuite, réémis à sa date avec le contenu reporté (numéros successifs).
fn emettre(
    versions: &[VersionScellee],
    domaine: Domaine,
    id: &str,
    maintenant_ms: i64,
    premier: (String, Contenu),
    suite: Vec<(String, Contenu)>,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let mut numero = prochaine_version(versions, domaine, id)?;
    let mut sortie = Vec::with_capacity(suite.len().saturating_add(1));
    for (effet, contenu) in core::iter::once(premier).chain(suite) {
        sortie.push(version(
            id.to_owned(),
            numero,
            maintenant_ms,
            effet,
            contenu,
        )?);
        numero = numero
            .checked_add(1)
            .ok_or_else(|| refus("numéro de version épuisé"))?;
    }
    Ok(sortie)
}

/// Dates des changements programmés, avec leurs contenus reportés.
fn dates(futures: &[Etape<'_>], contenus: Vec<Contenu>) -> Vec<(String, Contenu)> {
    futures
        .iter()
        .map(|f| f.depuis.clone())
        .zip(contenus)
        .collect()
}

/// Modification d'un objet à la date `effet`. Seuls les champs changés par rapport à la version
/// `lue` (celle affichée ; à défaut, celle en vigueur à l'effet) sont appliqués à la version en
/// vigueur à cette date ; les changements programmés ensuite sont conservés et la reçoivent
/// (TECH-CAT-04, I-CAT-06).
fn modifier(
    versions: &[VersionScellee],
    domaine: Domaine,
    id: &str,
    lue: Option<u32>,
    effet: String,
    maintenant_ms: i64,
    saisir: impl FnOnce(&Contenu) -> Result<Contenu, ErreurSaisie>,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let (base, futures) =
        en_vigueur(versions, domaine, id, &effet).ok_or_else(|| refus("objet inconnu"))?;
    let affiche = match lue {
        None => base,
        Some(n) => versions
            .iter()
            .find(|v| {
                v.version.domaine() == domaine && v.version.id == id && v.version.version == n
            })
            .ok_or_else(|| refus(format!("version {n} inconnue")))?,
    };
    let saisi = saisir(&affiche.version.contenu)?;
    let contenu = appliquer(&affiche.version.contenu, &saisi, &base.version.contenu)?;
    let suite = dates(
        &futures,
        reporter(&base.version.contenu, &contenu, &futures)?,
    );
    emettre(
        versions,
        domaine,
        id,
        maintenant_ms,
        (effet, contenu),
        suite,
    )
}

/// Article saisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesArticle {
    /// Code (figé après création).
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Libellé court du ticket.
    pub libelle_ticket: Option<String>,
    /// Catégorie (UUID).
    pub categorie: String,
    /// Classe fiscale (UUID).
    pub classe_fiscale: String,
    /// Nature (`STANDARD`…).
    pub nature: String,
    /// Nature d'opération (`BIEN`, `SERVICE`).
    pub nature_operation: String,
    /// Unité.
    pub unite: String,
    /// Mode de quantité.
    pub mode_quantite: String,
    /// Prix libre.
    pub prix_libre: bool,
    /// Actif.
    pub actif: bool,
    /// Codes-barres.
    pub codes_barres: Vec<String>,
    /// Portée d'établissements (codes ; D-CAT-31) : `Some(vec![])` = tous les établissements ;
    /// `None` = portée de la version précédente (tous, pour une création).
    pub etablissements: Option<Vec<String>>,
    /// Date d'effet (`AAAA-MM-JJ`, défaut : aujourd'hui).
    pub effet: Option<String>,
    /// Version affichée à la saisie : seuls les champs qui en diffèrent sont modifiés. `None` :
    /// la saisie est l'état complet voulu à la date d'effet.
    pub lue: Option<u32>,
}

/// Nouvelle version d'un article (`id = None` : création, version 1), suivie des changements
/// déjà programmés, réémis avec cette modification.
// F-CAT-01 : Articles versionnés.
pub fn version_article(
    versions: &[VersionScellee],
    id: Option<&str>,
    d: &DonneesArticle,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let code_saisi = d.code.trim();
    if let Some(id) = id {
        let Some(derniere) = derniere_version(versions, Domaine::Article, id) else {
            return Err(refus("article inconnu"));
        };
        if matches!(&derniere.version.contenu, Contenu::Article(a) if a.code != code_saisi) {
            return Err(refus("le code d'un article est figé (CAT § 4.2)"));
        }
    } else if versions
        .iter()
        .any(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == code_saisi))
    {
        return Err(refus(format!("code {code_saisi} déjà utilisé")));
    }
    if !existe(versions, Domaine::Categorie, &d.categorie) {
        return Err(refus("catégorie inconnue"));
    }
    if !existe(versions, Domaine::ClasseFiscale, &d.classe_fiscale) {
        return Err(refus("classe fiscale inconnue"));
    }
    let saisir = |precedent: Option<&Contenu>| -> Result<Contenu, ErreurSaisie> {
        Ok(Contenu::Article(ContenuArticle {
            code: code_saisi.to_owned(),
            libelle: d.libelle.trim().to_owned(),
            libelle_ticket: d
                .libelle_ticket
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            categorie: d.categorie.clone(),
            classe_fiscale: d.classe_fiscale.clone(),
            nature: code::<NatureArticle>(&d.nature, "nature")?,
            nature_operation: code::<NatureOperation>(&d.nature_operation, "nature d'opération")?,
            unite: code::<Unite>(&d.unite, "unité")?,
            mode_quantite: code::<ModeQuantite>(&d.mode_quantite, "mode de quantité")?,
            prix_libre: d.prix_libre,
            actif: d.actif,
            codes_barres: d
                .codes_barres
                .iter()
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty())
                .collect(),
            etablissements: match (&d.etablissements, precedent) {
                (Some(codes), _) => normaliser_portee(codes)?,
                (None, Some(Contenu::Article(a))) => a.etablissements.clone(),
                (None, _) => Vec::new(),
            },
        }))
    };
    let effet = effet(d.effet.as_deref(), maintenant_ms)?;
    let nouvelles = match id {
        None => vec![version(
            nouvel_id(),
            1,
            maintenant_ms,
            effet,
            saisir(None)?,
        )?],
        Some(id) => modifier(
            versions,
            Domaine::Article,
            id,
            d.lue,
            effet,
            maintenant_ms,
            |precedent| saisir(Some(precedent)),
        )?,
    };
    for v in &nouvelles {
        if let Contenu::Article(a) = &v.version.contenu {
            verifier_codes_barres_uniques(versions, &v.version.id, &a.codes_barres)?;
        }
    }
    Ok(nouvelles)
}

/// Réservation en lot (D-CAT-31) : sélection des catégories par code exact, par UUID ou par
/// préfixe de code terminé par `*` (`EP_*`), sous-catégories comprises.
pub fn categories_selectionnees(
    versions: &[VersionScellee],
    selecteur: &str,
) -> Result<BTreeSet<String>, ErreurSaisie> {
    let selecteur = selecteur.trim();
    if selecteur.is_empty() || selecteur == "*" {
        return Err(refus(
            "catégorie : code, UUID ou préfixe terminé par * (« EP_* ») attendu",
        ));
    }
    // Dernière version de chaque catégorie : (code, parent).
    let mut categories: BTreeMap<&str, (&str, Option<&str>)> = BTreeMap::new();
    for v in versions {
        if let Contenu::Categorie(c) = &v.version.contenu
            && derniere_version(versions, Domaine::Categorie, &v.version.id)
                .is_some_and(|d| d.version.version == v.version.version)
        {
            categories.insert(&v.version.id, (&c.code, c.parent.as_deref()));
        }
    }
    let correspond = |id: &str, code: &str| match selecteur.strip_suffix('*') {
        Some(prefixe) => code.starts_with(prefixe),
        None => code == selecteur || id == selecteur,
    };
    let mut retenues: BTreeSet<String> = categories
        .iter()
        .filter(|(id, (code, _))| correspond(id, code))
        .map(|(id, _)| (*id).to_owned())
        .collect();
    if retenues.is_empty() {
        return Err(refus(format!(
            "aucune catégorie ne correspond à « {selecteur} »"
        )));
    }
    // Sous-catégories (profondeur bornée : CAT § 5, 4 niveaux).
    for _ in 0..PROFONDEUR_MAX_CATEGORIES {
        let filles: Vec<String> = categories
            .iter()
            .filter(|(id, (_, parent))| {
                parent.is_some_and(|p| retenues.contains(p)) && !retenues.contains(**id)
            })
            .map(|(id, _)| (*id).to_owned())
            .collect();
        if filles.is_empty() {
            break;
        }
        retenues.extend(filles);
    }
    Ok(retenues)
}

/// Bilan d'une réservation en lot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reservation {
    /// Catégories retenues (codes).
    pub categories: Vec<String>,
    /// Articles qui reçoivent une nouvelle version (codes).
    pub articles: Vec<String>,
    /// Articles déjà dans la portée demandée (aucune version créée).
    pub inchanges: Vec<String>,
}

/// Réservation en lot des articles d'une sélection de catégories à des établissements
/// (D-CAT-31) : une **nouvelle version** de chaque article dont la portée diffère (ajout seul,
/// LEG-INALT-01), contenu inchangé hormis la portée ; `etablissements` vide lève la réservation.
/// Chaque article part de sa version en vigueur à l'effet ; ses changements programmés restent.
/// Les articles retirés reçoivent aussi la portée (cohérence de l'historique publié).
pub fn versions_reservation(
    versions: &[VersionScellee],
    selecteur: &str,
    etablissements: &[String],
    effet_saisi: Option<&str>,
    maintenant_ms: i64,
) -> Result<(Vec<VersionScellee>, Reservation), ErreurSaisie> {
    let portee = normaliser_portee(etablissements)?;
    let categories = categories_selectionnees(versions, selecteur)?;
    let effet = effet(effet_saisi, maintenant_ms)?;
    let mut nouvelles = Vec::new();
    let mut bilan = Reservation {
        categories: Vec::new(),
        articles: Vec::new(),
        inchanges: Vec::new(),
    };
    for v in versions {
        match &v.version.contenu {
            Contenu::Categorie(c) if categories.contains(&v.version.id) => {
                if !bilan.categories.contains(&c.code) {
                    bilan.categories.push(c.code.clone());
                }
            }
            Contenu::Article(_) => {}
            _ => continue,
        }
        // Une fois par article : à sa dernière version.
        let id = &v.version.id;
        if derniere_version(versions, Domaine::Article, id)
            .is_none_or(|d| d.version.version != v.version.version)
        {
            continue;
        }
        let Some((base, _)) = en_vigueur(versions, Domaine::Article, id, &effet) else {
            continue;
        };
        let Contenu::Article(a) = &base.version.contenu else {
            continue;
        };
        if !categories.contains(&a.categorie) {
            continue;
        }
        if a.etablissements == portee {
            bilan.inchanges.push(a.code.clone());
            continue;
        }
        nouvelles.extend(modifier(
            versions,
            Domaine::Article,
            id,
            None,
            effet.clone(),
            maintenant_ms,
            |_| {
                Ok(Contenu::Article(ContenuArticle {
                    etablissements: portee.clone(),
                    ..a.clone()
                }))
            },
        )?);
        bilan.articles.push(a.code.clone());
    }
    bilan.categories.sort();
    bilan.articles.sort();
    bilan.inchanges.sort();
    Ok((nouvelles, bilan))
}

/// Code d'objet du catalogue (`^[A-Z0-9_-]{1,40}$`, contrainte des tables de versions).
fn code_objet(texte: &str) -> Result<String, ErreurSaisie> {
    let code = texte.trim().to_owned();
    let valide = (1..=40).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if valide {
        Ok(code)
    } else {
        Err(refus(format!(
            "code « {} » : 1 à 40 caractères [A-Z0-9_-]",
            code
        )))
    }
}

/// Libellé obligatoire, 80 caractères au plus (CAT § 5).
fn libelle_obligatoire(texte: &str) -> Result<String, ErreurSaisie> {
    let libelle = texte.trim().to_owned();
    if libelle.is_empty() || libelle.chars().count() > 80 {
        return Err(refus("libellé obligatoire, 80 caractères au plus"));
    }
    Ok(libelle)
}

/// Profondeur maximale de l'arborescence des catégories (CAT § 5, `categorie_version`).
pub const PROFONDEUR_MAX_CATEGORIES: usize = 4;

/// Catégorie saisie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesCategorie {
    /// Code (figé après création).
    pub code: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Catégorie parente (UUID).
    pub parent: Option<String>,
    /// Ordre d'affichage.
    pub ordre: Option<u16>,
    /// Date d'effet (`AAAA-MM-JJ`, défaut : aujourd'hui).
    pub effet: Option<String>,
}

fn parent_de(versions: &[VersionScellee], id: &str) -> Option<String> {
    match derniere_version(versions, Domaine::Categorie, id).map(|v| &v.version.contenu) {
        Some(Contenu::Categorie(c)) => c.parent.clone(),
        _ => None,
    }
}

/// Nouvelle version d'une catégorie (`id = None` : création, version 1), suivie de ses
/// changements déjà programmés. Le code est figé ;
/// le parent doit exister, sans cycle et sans dépasser [`PROFONDEUR_MAX_CATEGORIES`] niveaux.
pub fn version_categorie(
    versions: &[VersionScellee],
    id: Option<&str>,
    d: &DonneesCategorie,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let code = code_objet(&d.code)?;
    let id = id.filter(|i| !i.is_empty());
    match id.map(|i| derniere_version(versions, Domaine::Categorie, i)) {
        None => {
            if versions
                .iter()
                .any(|v| matches!(&v.version.contenu, Contenu::Categorie(c) if c.code == code))
            {
                return Err(refus(format!("catégorie {code} déjà existante")));
            }
        }
        Some(None) => return Err(refus("catégorie inconnue")),
        Some(Some(derniere)) => {
            if matches!(&derniere.version.contenu, Contenu::Categorie(c) if c.code != code) {
                return Err(refus("le code d'une catégorie est figé (CAT § 5)"));
            }
        }
    }
    let parent = d
        .parent
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    if let Some(p) = &parent {
        if !existe(versions, Domaine::Categorie, p) {
            return Err(refus("catégorie parente inconnue"));
        }
        // Remontée des ancêtres : ni cycle, ni profondeur excessive.
        let mut profondeur = 2usize;
        let mut courant = Some(p.clone());
        while let Some(c) = courant {
            if Some(c.as_str()) == id {
                return Err(refus("une catégorie ne peut pas être sa propre ancêtre"));
            }
            if profondeur > PROFONDEUR_MAX_CATEGORIES {
                return Err(refus(format!(
                    "arborescence limitée à {PROFONDEUR_MAX_CATEGORIES} niveaux"
                )));
            }
            courant = parent_de(versions, &c);
            profondeur = profondeur.saturating_add(1);
        }
    }
    let contenu = Contenu::Categorie(ContenuCategorie {
        code,
        parent,
        libelle: Some(libelle_obligatoire(&d.libelle)?),
        ordre: d.ordre,
    });
    let effet = effet(d.effet.as_deref(), maintenant_ms)?;
    match id {
        None => Ok(vec![version(
            nouvel_id(),
            1,
            maintenant_ms,
            effet,
            contenu,
        )?]),
        Some(id) => modifier(
            versions,
            Domaine::Categorie,
            id,
            None,
            effet,
            maintenant_ms,
            |_| Ok(contenu),
        ),
    }
}

/// Liste de prix saisie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesListe {
    /// Code (figé).
    pub code: String,
    /// Libellé (jamais le nom d'une personne, TECH-CAT-22).
    pub libelle: String,
    /// Type : `BASE`, `ETABLISSEMENT` ou `CANAL` (vente en ligne seulement).
    pub type_liste: String,
    /// Base des prix : `TTC` ou `HT`.
    pub base_prix: String,
    /// Priorité (0 à 999).
    pub priorite: i32,
    /// Établissements visés (codes) ; obligatoires pour une liste d'établissement.
    pub etablissements: Vec<String>,
    /// Devise (`EUR` seule utilisable, REF § 7.1).
    pub devise: String,
}

/// Nouvelle liste de prix (version 1). Une seule liste `BASE`, en TTC et de priorité 0
/// (I-CAT-20, CP-05 ; prix affichés TTC, LEG-CAT-08) ; une liste d'établissement vise au moins un
/// établissement ; une liste de canal est celle de la vente en ligne (F-WEB-01), en TTC : `WEB`
/// pour tous les sites, ou `WEB-<site>`, qui vise l'établissement du site.
pub fn version_liste(
    versions: &[VersionScellee],
    d: &DonneesListe,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let code_liste = code_objet(&d.code)?;
    if versions
        .iter()
        .any(|v| matches!(&v.version.contenu, Contenu::ListePrix(l) if l.code == code_liste))
    {
        return Err(refus(format!("liste de prix {code_liste} déjà existante")));
    }
    if d.devise.trim() != "EUR" {
        return Err(refus("devise : EUR seule utilisable (REF § 7.1)"));
    }
    let type_liste = code::<TypeListe>(d.type_liste.trim(), "type de liste")?;
    let base_prix = code::<Base>(d.base_prix.trim(), "base des prix")?;
    if !(0..=999).contains(&d.priorite) {
        return Err(refus("priorité entre 0 et 999"));
    }
    let etablissements: BTreeSet<String> = d
        .etablissements
        .iter()
        .map(|e| e.trim().to_owned())
        .filter(|e| !e.is_empty())
        .collect();
    match type_liste {
        TypeListe::Base => {
            if base_prix != Base::Ttc || d.priorite != 0 || !etablissements.is_empty() {
                return Err(refus(
                    "liste BASE : prix TTC, priorité 0, sans établissement (CP-05, LEG-CAT-08)",
                ));
            }
            if versions.iter().any(|v| {
                matches!(&v.version.contenu, Contenu::ListePrix(l) if l.type_liste == TypeListe::Base)
            }) {
                return Err(refus("une seule liste BASE (I-CAT-20)"));
            }
        }
        TypeListe::Etablissement => {
            if etablissements.is_empty() {
                return Err(refus("liste d'établissement : au moins un établissement"));
            }
        }
        TypeListe::Canal => {
            let site = code_liste.strip_prefix("WEB-");
            let site_valide = site.is_some_and(|s| {
                (1..=16).contains(&s.len())
                    && s.bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            });
            if code_liste != "WEB" && !site_valide {
                return Err(refus(
                    "liste de canal : code WEB (tous les sites) ou WEB-<site> ([A-Z0-9], 16 au plus)",
                ));
            }
            // La résolution ne connaît que le canal et l'établissement : sans lui, la liste d'un
            // site s'appliquerait à tous les autres.
            if site.is_some() && etablissements.is_empty() {
                return Err(refus(format!(
                    "liste {code_liste} : établissement du site obligatoire"
                )));
            }
            if base_prix != Base::Ttc {
                return Err(refus("liste de canal : prix TTC (LEG-CAT-08)"));
            }
        }
        _ => {
            return Err(refus(
                "type de liste : BASE, ETABLISSEMENT ou CANAL (seuls publiés)",
            ));
        }
    }
    let contenu = Contenu::ListePrix(ContenuListe {
        code: code_liste,
        libelle: Some(libelle_obligatoire(&d.libelle)?),
        type_liste,
        base_prix,
        priorite: d.priorite,
        actif: true,
        etablissements: etablissements.into_iter().collect(),
    });
    version(
        nouvel_id(),
        1,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        contenu,
    )
}

/// Changement de prix saisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesPrix {
    /// Liste de prix (UUID).
    pub liste: String,
    /// Prix unitaire (centimes, dans la base de la liste).
    pub montant: i64,
    /// Palier (millièmes).
    pub palier_milli: i64,
    /// Début (ms ; défaut : maintenant).
    pub debut_ms: i64,
    /// Fin exclue (ms).
    pub fin_ms: Option<i64>,
}

/// Nouvelle version de la série de prix (liste, article) : chronologie non rétroactive. Sans fin,
/// le nouveau prix remplace aussi les prix de même palier prévus après son début. Une version à
/// effet futur (fichier importé) est conservée et reçoit le même changement.
pub fn version_prix(
    versions: &[VersionScellee],
    article: &str,
    d: &DonneesPrix,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    if !existe(versions, Domaine::Article, article) {
        return Err(refus("article inconnu"));
    }
    if !existe(versions, Domaine::ListePrix, &d.liste) {
        return Err(refus("liste de prix inconnue"));
    }
    let nouvelle = PeriodePrix {
        palier_milli: d.palier_milli,
        debut: instant_texte(d.debut_ms)?,
        fin: d.fin_ms.map(instant_texte).transpose()?,
        montant: d.montant,
    };
    let aujourd_hui = effet(None, maintenant_ms)?;
    let changer = |contenu: Option<&Contenu>| -> Result<Contenu, ErreurSaisie> {
        let existantes = match contenu {
            Some(Contenu::Prix(p)) => p.periodes.as_slice(),
            _ => &[],
        };
        Ok(Contenu::Prix(ContenuPrix {
            liste: d.liste.clone(),
            article: article.to_owned(),
            actif: true,
            periodes: chronologie_prix(existantes, &nouvelle, maintenant_ms)?,
        }))
    };
    let Some(serie) = serie_prix(versions, &d.liste, article) else {
        let premiere = version(nouvel_id(), 1, maintenant_ms, aujourd_hui, changer(None)?)?;
        return Ok(vec![premiere]);
    };
    let id = &serie.version.id;
    changer_serie(
        versions,
        Domaine::Prix,
        id,
        maintenant_ms,
        aujourd_hui,
        changer,
    )
}

/// Applique un changement à une série datée : à sa version en vigueur aujourd'hui, puis à chacune
/// de ses versions à effet futur, réémise à sa date.
fn changer_serie(
    versions: &[VersionScellee],
    domaine: Domaine,
    id: &str,
    maintenant_ms: i64,
    aujourd_hui: String,
    changer: impl Fn(Option<&Contenu>) -> Result<Contenu, ErreurSaisie>,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let (base, futures) =
        en_vigueur(versions, domaine, id, &aujourd_hui).ok_or_else(|| refus("série inconnue"))?;
    let contenus = futures
        .iter()
        .map(|f| changer(Some(&f.version.version.contenu)))
        .collect::<Result<Vec<_>, _>>()?;
    let premier = (aujourd_hui, changer(Some(&base.version.contenu))?);
    let suite = dates(&futures, contenus);
    emettre(versions, domaine, id, maintenant_ms, premier, suite)
}

/// Promotion saisie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesPromotion {
    /// Code (unique).
    pub code: String,
    /// Libellé imprimé.
    pub libelle: String,
    /// Valeur.
    pub valeur: ValeurPromotion,
    /// Début (ms).
    pub debut_ms: i64,
    /// Fin exclue (ms).
    pub fin_ms: Option<i64>,
    /// Établissements (vide : partout).
    pub etablissements: Vec<String>,
    /// Articles ciblés (UUID).
    pub articles: Vec<String>,
    /// Quantité minimale (millièmes).
    pub quantite_min_milli: i64,
    /// Cumulable.
    pub cumulable: bool,
    /// Priorité.
    pub priorite: i32,
    /// Annonce de réduction (prix barré) : prix de référence 30 jours calculé ici.
    pub annonce_reduction: bool,
}

/// Nouvelle promotion (version 1) ; avec annonce de réduction, prix de référence figé pour chaque
/// article ciblé (plus bas prix pratiqué des 30 jours précédents, LEG-CAT-11, I-CAT-23).
pub fn version_promotion(
    versions: &[VersionScellee],
    d: &DonneesPromotion,
    etablissement_defaut: Option<&str>,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let code = d.code.trim();
    if versions
        .iter()
        .any(|v| matches!(&v.version.contenu, Contenu::ReglePrix(r) if r.code == code))
    {
        return Err(refus(format!("code de promotion {code} déjà utilisé")));
    }
    promotion_saisie(versions, None, d, etablissement_defaut, maintenant_ms)
}

/// Création, ou nouvelle version d'une promotion pas encore commencée (`existante`) : contenu
/// entièrement ressaisi, prix de référence recalculés, réduction annoncée vérifiée.
fn promotion_saisie(
    versions: &[VersionScellee],
    existante: Option<&str>,
    d: &DonneesPromotion,
    etablissement_defaut: Option<&str>,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    if d.articles.is_empty() {
        return Err(refus("au moins un article ciblé"));
    }
    if let Some(a) = d
        .articles
        .iter()
        .find(|a| !existe(versions, Domaine::Article, a))
    {
        return Err(refus(format!("article {a} inconnu")));
    }
    if d.debut_ms < maintenant_ms {
        return Err(refus("début passé : rétroactivité interdite (I-CAT-06)"));
    }
    if d.fin_ms.is_some_and(|f| f <= d.debut_ms) {
        return Err(refus("fin antérieure ou égale au début"));
    }
    let id = existante.map_or_else(nouvel_id, str::to_owned);
    // Hors de la version corrigée elle-même : elle n'a encore rien pratiqué.
    let mut connues: Vec<VersionScellee> = versions
        .iter()
        .filter(|v| v.version.domaine() != Domaine::ReglePrix || v.version.id != id)
        .cloned()
        .collect();
    let etablissements = etablissements_connus(versions, etablissement_defaut);
    let mut prix_reference = Vec::new();
    if d.annonce_reduction {
        let jeu = JeuCatalogue::construire(connues.clone())?;
        let etabs = if d.etablissements.is_empty() {
            &etablissements
        } else {
            &d.etablissements
        };
        let fenetre_debut = instant_texte(
            d.debut_ms
                .checked_sub(FENETRE_REFERENCE_MS)
                .ok_or_else(|| refus("instant hors plage"))?,
        )?;
        let fenetre_fin = instant_texte(d.debut_ms)?;
        for a in &d.articles {
            prix_reference.push(PrixReferencePromotion {
                article: a.clone(),
                montant: prix_reference_30j(&jeu, a, etabs, d.debut_ms)?,
                methode: MethodeReference::PlusBas30j,
                fenetre_debut: fenetre_debut.clone(),
                fenetre_fin: fenetre_fin.clone(),
            });
        }
    }
    let contenu = Contenu::ReglePrix(ContenuPromotion {
        code: d.code.trim().to_owned(),
        libelle: d.libelle.trim().to_owned(),
        valeur: d.valeur.clone(),
        debut: instant_texte(d.debut_ms)?,
        fin: d.fin_ms.map(instant_texte).transpose()?,
        etablissements: d.etablissements.clone(),
        cibles: d
            .articles
            .iter()
            .map(|a| CiblePromotion::Article(a.clone()))
            .collect(),
        exclusions: Vec::new(),
        quantite_min_milli: d.quantite_min_milli,
        cumulable: d.cumulable,
        priorite: d.priorite,
        actif: true,
        annonce_reduction: d.annonce_reduction,
        prix_reference,
    });
    let nouvelle = version(
        id.clone(),
        prochaine_version(versions, Domaine::ReglePrix, &id)?,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        contenu,
    )?;
    if d.annonce_reduction {
        // LEG-CAT-11 : le prix demandé doit être inférieur au prix de référence annoncé.
        connues.push(nouvelle.clone());
        verifier_reduction_annoncee(&JeuCatalogue::construire(connues)?, &id, &etablissements)?;
    }
    Ok(nouvelle)
}

/// Valeur de promotion saisie : type (`PRIX_FIXE`, `REMISE_POURCENT`, `REMISE_MONTANT`) et nombre.
pub fn valeur_promotion(type_valeur: &str, valeur: &str) -> Result<ValeurPromotion, ErreurSaisie> {
    match type_valeur {
        "PRIX_FIXE" => Ok(ValeurPromotion::PrixFixe(centimes(valeur)?)),
        "REMISE_POURCENT" => Ok(ValeurPromotion::RemisePourcent(points_de_base(valeur)?)),
        "REMISE_MONTANT" => Ok(ValeurPromotion::RemiseMontant(centimes(valeur)?)),
        autre => Err(refus(format!("type de valeur {autre} inconnu"))),
    }
}

impl DonneesPromotion {
    /// Saisie équivalente à une promotion existante, à corriger champ par champ.
    pub fn depuis(r: &ContenuPromotion) -> Result<Self, ErreurSaisie> {
        let ms = |t: &str| tilo_referentiel::modele::instant_ms(t);
        Ok(Self {
            code: r.code.clone(),
            libelle: r.libelle.clone(),
            valeur: r.valeur.clone(),
            debut_ms: ms(&r.debut)?,
            fin_ms: r.fin.as_deref().map(ms).transpose()?,
            etablissements: r.etablissements.clone(),
            articles: articles_cibles(r),
            quantite_min_milli: r.quantite_min_milli,
            cumulable: r.cumulable,
            priorite: r.priorite,
            annonce_reduction: r.annonce_reduction,
        })
    }
}

/// Articles visés nommément par une promotion.
#[must_use]
pub fn articles_cibles(r: &ContenuPromotion) -> Vec<String> {
    r.cibles
        .iter()
        .filter_map(|c| match c {
            CiblePromotion::Article(a) => Some(a.clone()),
            CiblePromotion::Categorie(_) => None,
        })
        .collect()
}

/// Où en est une promotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatPromotion {
    /// Pas encore commencée.
    AVenir,
    /// En cours.
    EnCours,
    /// Terminée, ou arrêtée après son début.
    Terminee,
    /// Annulée avant son début.
    Annulee,
}

/// État d'une promotion à un instant.
pub fn etat_promotion(
    r: &ContenuPromotion,
    maintenant_ms: i64,
) -> Result<EtatPromotion, ErreurSaisie> {
    let ms = |t: &str| tilo_referentiel::modele::instant_ms(t);
    let finie = match &r.fin {
        Some(f) => ms(f)? <= maintenant_ms,
        None => false,
    };
    Ok(if !r.actif {
        EtatPromotion::Annulee
    } else if finie {
        EtatPromotion::Terminee
    } else if ms(&r.debut)? > maintenant_ms {
        EtatPromotion::AVenir
    } else {
        EtatPromotion::EnCours
    })
}

fn promotion_modifiable<'a>(
    versions: &'a [VersionScellee],
    id: &str,
    maintenant_ms: i64,
) -> Result<(&'a ContenuPromotion, EtatPromotion), ErreurSaisie> {
    let Some(Contenu::ReglePrix(r)) =
        derniere_version(versions, Domaine::ReglePrix, id).map(|v| &v.version.contenu)
    else {
        return Err(refus("promotion inconnue"));
    };
    match etat_promotion(r, maintenant_ms)? {
        EtatPromotion::Terminee => Err(refus(format!("promotion {} déjà terminée", r.code))),
        EtatPromotion::Annulee => Err(refus(format!("promotion {} déjà arrêtée", r.code))),
        etat => Ok((r, etat)),
    }
}

/// Arrête une promotion par une nouvelle version (ajout seul, LEG-INALT-01) : sa fin devient
/// maintenant si elle a commencé, sinon elle est annulée.
pub fn arret_promotion(
    versions: &[VersionScellee],
    id: &str,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let (r, etat) = promotion_modifiable(versions, id, maintenant_ms)?;
    let mut contenu = r.clone();
    if etat == EtatPromotion::AVenir {
        contenu.actif = false;
    } else {
        contenu.fin = Some(instant_texte(maintenant_ms)?);
    }
    version(
        id.to_owned(),
        prochaine_version(versions, Domaine::ReglePrix, id)?,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        Contenu::ReglePrix(contenu),
    )
}

/// Corrige une promotion par une nouvelle version. Avant son début : tout sauf le code, prix de
/// référence recalculés. Une fois commencée : seulement le libellé et la fin, pour que le prix
/// barré déjà annoncé garde sa référence (LEG-CAT-11).
pub fn correction_promotion(
    versions: &[VersionScellee],
    id: &str,
    d: &DonneesPromotion,
    etablissement_defaut: Option<&str>,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let (r, etat) = promotion_modifiable(versions, id, maintenant_ms)?;
    if r.code != d.code.trim() {
        return Err(refus("le code d'une promotion est figé"));
    }
    let actuelles = articles_cibles(r);
    if etat == EtatPromotion::AVenir {
        if actuelles.len() != r.cibles.len() || !r.exclusions.is_empty() {
            return Err(refus(
                "promotion importée visant une catégorie ou des exclusions : l'arrêter et en créer \
                 une autre, ou importer un fichier corrigé",
            ));
        }
        return promotion_saisie(versions, Some(id), d, etablissement_defaut, maintenant_ms);
    }
    let ensemble = |l: &[String]| l.iter().cloned().collect::<BTreeSet<_>>();
    if d.valeur != r.valeur
        || ensemble(&d.articles) != ensemble(&actuelles)
        || ensemble(&d.etablissements) != ensemble(&r.etablissements)
        || d.quantite_min_milli != r.quantite_min_milli
        || d.cumulable != r.cumulable
        || d.priorite != r.priorite
        || d.annonce_reduction != r.annonce_reduction
        || d.debut_ms != tilo_referentiel::modele::instant_ms(&r.debut)?
    {
        return Err(refus(
            "promotion commencée : seuls le libellé et la fin se corrigent. Pour changer le reste, \
             arrêtez-la et créez-en une autre",
        ));
    }
    if d.fin_ms.is_some_and(|f| f < maintenant_ms) {
        return Err(refus("fin passée : rétroactivité interdite (I-CAT-06)"));
    }
    version(
        id.to_owned(),
        prochaine_version(versions, Domaine::ReglePrix, id)?,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        Contenu::ReglePrix(ContenuPromotion {
            libelle: d.libelle.trim().to_owned(),
            fin: d.fin_ms.map(instant_texte).transpose()?,
            ..r.clone()
        }),
    )
}

/// Classe fiscale proposée (création ou nouvelle version) : paramètre fiscal, double validation.
/// Les changements programmés de la classe sont conservés.
pub fn version_classe(
    versions: &[VersionScellee],
    id: Option<&str>,
    code: &str,
    actif: bool,
    effet_saisi: Option<&str>,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let code = code.trim().to_owned();
    let effet = effet(effet_saisi, maintenant_ms)?;
    let Some(id) = id.filter(|i| !i.is_empty()) else {
        if versions
            .iter()
            .any(|v| matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.code == code))
        {
            return Err(refus(format!("classe {code} déjà existante")));
        }
        let contenu = Contenu::ClasseFiscale(ContenuClasse { code, actif });
        return Ok(vec![version(
            nouvel_id(),
            1,
            maintenant_ms,
            effet,
            contenu,
        )?]);
    };
    match derniere_version(versions, Domaine::ClasseFiscale, id).map(|v| &v.version.contenu) {
        None => return Err(refus("classe fiscale inconnue")),
        Some(Contenu::ClasseFiscale(c)) if c.code != code => {
            return Err(refus("le code d'une classe fiscale est figé"));
        }
        Some(_) => {}
    }
    modifier(
        versions,
        Domaine::ClasseFiscale,
        id,
        None,
        effet,
        maintenant_ms,
        |_| Ok(Contenu::ClasseFiscale(ContenuClasse { code, actif })),
    )
}

/// Changement de taux saisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesTaux {
    /// Code de taux (`NORMAL`…).
    pub code_taux: String,
    /// Territoire (`METROPOLE`…).
    pub territoire: String,
    /// Début (`AAAA-MM-JJ`).
    pub debut: String,
    /// Fin exclue.
    pub fin: Option<String>,
    /// Taux (points de base).
    pub taux_bp: u16,
    /// Catégorie UNTDID (`S`, `Z`…).
    pub categorie: String,
    /// VATEX.
    pub vatex: Option<String>,
    /// Mention légale.
    pub mention: Option<String>,
}

/// Nouvelle version d'une série de taux (code, territoire) : paramètre fiscal, double validation.
/// Une version à effet futur est conservée et reçoit le même changement.
pub fn version_taux(
    versions: &[VersionScellee],
    d: &DonneesTaux,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let code_taux: CodeTaux = code(&d.code_taux, "code de taux")?;
    let territoire: Territoire = code(&d.territoire, "territoire")?;
    let nouvelle = PeriodeTaux {
        debut: d.debut.trim().to_owned(),
        fin: d
            .fin
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_owned),
        taux_bp: d.taux_bp,
        categorie: code::<CategorieUntdid>(&d.categorie, "catégorie UNTDID")?,
        vatex: d.vatex.clone().filter(|v| !v.trim().is_empty()),
        mention: d.mention.clone().filter(|m| !m.trim().is_empty()),
    };
    let serie = versions
        .iter()
        .filter(|v| {
            matches!(&v.version.contenu, Contenu::TauxTva(t) if t.code_taux == code_taux && t.territoire == territoire)
        })
        .max_by_key(|v| v.version.version);
    let aujourd_hui = date_de(maintenant_ms)?;
    let changer = |contenu: Option<&Contenu>| -> Result<Contenu, ErreurSaisie> {
        let existantes = match contenu {
            Some(Contenu::TauxTva(t)) => t.periodes.as_slice(),
            _ => &[],
        };
        Ok(Contenu::TauxTva(ContenuTaux {
            code_taux,
            territoire,
            periodes: chronologie_taux(existantes, &nouvelle, aujourd_hui)?,
        }))
    };
    let Some(serie) = serie else {
        let premiere = version(
            nouvel_id(),
            1,
            maintenant_ms,
            aujourd_hui.en_texte(),
            changer(None)?,
        )?;
        return Ok(vec![premiere]);
    };
    let mut nouvelles = changer_serie(
        versions,
        Domaine::TauxTva,
        &serie.version.id,
        maintenant_ms,
        aujourd_hui.en_texte(),
        changer,
    )?;
    // Une version ne porte aucune période antérieure à son effet (I-CAT-06).
    for v in &mut nouvelles {
        let mut rognee = v.version.clone();
        if let Contenu::TauxTva(t) = &mut rognee.contenu {
            t.periodes
                .retain(|p| p.fin.as_ref().is_none_or(|f| *f > rognee.effet));
            for p in &mut t.periodes {
                p.debut = p.debut.clone().max(rognee.effet.clone());
            }
        }
        *v = VersionScellee::nouvelle(rognee)?;
    }
    Ok(nouvelles)
}

/// Entrée saisie de la matrice de TVA (classe × régime → code de taux), à partir de l'effet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesEntreeTva {
    /// Classe fiscale (UUID).
    pub classe: String,
    /// Régime : `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET`.
    pub regime: String,
    /// Code de taux (`NORMAL`, `INTERMEDIAIRE`, `REDUIT`…).
    pub code_taux: String,
    /// Surcharge VATEX.
    pub vatex: Option<String>,
    /// Surcharge de mention.
    pub mention: Option<String>,
}

/// Changement de la matrice de TVA d'un territoire saisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DonneesRegleTva {
    /// Territoire (`METROPOLE`…).
    pub territoire: String,
    /// Date d'effet (`AAAA-MM-JJ`, jamais passée ; défaut : aujourd'hui).
    pub effet: Option<String>,
    /// Entrées (re)définies à partir de l'effet.
    pub entrees: Vec<DonneesEntreeTva>,
}

/// Nouvelle version de la matrice de TVA du territoire (portée `TERRITOIRE`) : paramètre fiscal,
/// double validation (TECH-CAT-04). Les entrées de la matrice en vigueur à l'effet sont reprises à
/// partir de celui-ci (non-rétroactivité, I-CAT-06) sauf les couples (classe, régime) redéfinis,
/// qui prennent le code saisi **jusqu'au prochain changement déjà programmé** pour ce couple ; pour
/// revenir sur un changement programmé, saisir le code voulu à sa date. Une matrice à effet futur
/// est réémise à sa date de la même façon. Chaque matrice obtenue doit rester **totale** pour
/// chaque classe active depuis son effet (TECH-CAT-02, I-CAT-17), et ne pas rendre impubliable un
/// catalogue qui l'était ; les classes et les séries de taux citées doivent déjà être inscrites.
pub fn version_regle_tva(
    versions: &[VersionScellee],
    d: &DonneesRegleTva,
    maintenant_ms: i64,
) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let territoire: Territoire = code(d.territoire.trim(), "territoire")?;
    let effet_texte = effet(d.effet.as_deref(), maintenant_ms)?;
    if d.entrees.is_empty() {
        return Err(refus("au moins une entrée de matrice"));
    }
    let mut nouvelles: Vec<EntreeTva> = Vec::with_capacity(d.entrees.len());
    for e in &d.entrees {
        let classe = e.classe.trim().to_owned();
        if !existe(versions, Domaine::ClasseFiscale, &classe) {
            return Err(refus(format!(
                "classe fiscale {classe} inconnue (une classe proposée doit d'abord être validée)"
            )));
        }
        let regime: Regime = code(e.regime.trim(), "régime")?;
        let code_taux: CodeTaux = code(e.code_taux.trim(), "code de taux")?;
        let serie_existe = versions.iter().any(|v| {
            matches!(&v.version.contenu, Contenu::TauxTva(t) if t.code_taux == code_taux && t.territoire == territoire)
        });
        if !serie_existe {
            return Err(refus(format!(
                "taux {} inconnu dans le territoire (un taux proposé doit d'abord être validé)",
                e.code_taux.trim()
            )));
        }
        if nouvelles
            .iter()
            .any(|n| n.classe == classe && n.regime == regime)
        {
            return Err(refus(format!(
                "entrée {classe} × {} en double",
                e.regime.trim()
            )));
        }
        nouvelles.push(EntreeTva {
            classe,
            regime,
            debut: effet_texte.clone(),
            fin: None,
            code_taux,
            vatex: e.vatex.clone().filter(|v| !v.trim().is_empty()),
            mention: e.mention.clone().filter(|m| !m.trim().is_empty()),
        });
    }
    let serie = versions
        .iter()
        .filter(|v| {
            matches!(&v.version.contenu, Contenu::RegleTva(r) if r.portee == "TERRITOIRE" && r.territoire == territoire)
        })
        .max_by_key(|v| v.version.version);
    let regle = |entrees: Vec<EntreeTva>| {
        Contenu::RegleTva(ContenuRegleTva {
            portee: "TERRITOIRE".to_owned(),
            territoire,
            actif: true,
            entrees,
        })
    };
    let Some(serie) = serie else {
        exiger_totale(versions, &nouvelles, &effet_texte)?;
        let premiere = version(nouvel_id(), 1, maintenant_ms, effet_texte, regle(nouvelles))?;
        return Ok(vec![premiere]);
    };
    let entrees_de = |c: &Contenu| match c {
        Contenu::RegleTva(r) => r.entrees.clone(),
        _ => Vec::new(),
    };
    let id = serie.version.id.as_str();
    let (base, futures) = en_vigueur(versions, Domaine::RegleTva, id, &effet_texte)
        .ok_or_else(|| refus("matrice inconnue"))?;
    let mut precedente = entrees_de(&base.version.contenu);
    let premiere = reprendre(&precedente, &nouvelles, &effet_texte);
    exiger_totale(versions, &premiere, &effet_texte)?;
    // Couples dont un changement programmé fixe déjà le code : il est gardé.
    let mut restantes = nouvelles;
    let mut suite = Vec::with_capacity(futures.len());
    for f in &futures {
        let future = entrees_de(&f.version.version.contenu);
        restantes.retain(|n| {
            entrees_couple(&precedente, n, &f.depuis) == entrees_couple(&future, n, &f.depuis)
        });
        let entrees = reprendre(&future, &restantes, &f.depuis);
        exiger_totale(versions, &entrees, &f.depuis)?;
        suite.push((f.depuis.clone(), regle(entrees)));
        precedente = future;
    }
    let sortie = emettre(
        versions,
        Domaine::RegleTva,
        id,
        maintenant_ms,
        (effet_texte, regle(premiere)),
        suite,
    )?;
    exiger_publiable(versions, &sortie, maintenant_ms)?;
    Ok(sortie)
}

/// Entrées du couple (classe, régime) de `n`, rognées à `[depuis, ∞)`, dans l'ordre des dates.
fn entrees_couple(entrees: &[EntreeTva], n: &EntreeTva, depuis: &str) -> Vec<EntreeTva> {
    let mut couple: Vec<EntreeTva> = entrees
        .iter()
        .filter(|e| e.classe == n.classe && e.regime == n.regime)
        .filter(|e| e.fin.as_deref().is_none_or(|f| f > depuis))
        .map(|e| EntreeTva {
            debut: e.debut.clone().max(depuis.to_owned()),
            ..e.clone()
        })
        .collect();
    couple.sort_by(|a, b| a.debut.cmp(&b.debut));
    couple
}

/// Matrice à partir de `depuis` : entrées existantes, et `nouvelles` jusqu'au prochain changement
/// que la matrice existante prévoit pour le même couple.
fn reprendre(existantes: &[EntreeTva], nouvelles: &[EntreeTva], depuis: &str) -> Vec<EntreeTva> {
    let redefini = |e: &EntreeTva| {
        nouvelles
            .iter()
            .any(|n| n.classe == e.classe && n.regime == e.regime)
    };
    let mut entrees: Vec<EntreeTva> = existantes
        .iter()
        .filter(|e| !redefini(e))
        .filter(|e| e.fin.as_deref().is_none_or(|f| f > depuis))
        .map(|e| EntreeTva {
            debut: e.debut.clone().max(depuis.to_owned()),
            ..e.clone()
        })
        .collect();
    for n in nouvelles {
        let mut programmees = entrees_couple(existantes, n, depuis);
        programmees.retain(|e| e.debut.as_str() > depuis);
        entrees.push(EntreeTva {
            debut: depuis.to_owned(),
            fin: programmees.first().map(|e| e.debut.clone()),
            ..n.clone()
        });
        entrees.extend(programmees);
    }
    entrees.sort_by(|a, b| (&a.classe, a.regime, &a.debut).cmp(&(&b.classe, b.regime, &b.debut)));
    entrees
}

/// Refuse une matrice qui, pour une classe active et un régime, laisse un jour sans taux à partir
/// de `depuis` (TECH-CAT-02, I-CAT-17).
fn exiger_totale(
    versions: &[VersionScellee],
    entrees: &[EntreeTva],
    depuis: &str,
) -> Result<(), ErreurSaisie> {
    let regimes = [
        Regime::SurPlace,
        Regime::AEmporter,
        Regime::Livraison,
        Regime::SansObjet,
    ];
    let classes: BTreeSet<&str> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::ClasseFiscale)
        .map(|v| v.version.id.as_str())
        .collect();
    let mut manquantes = Vec::new();
    for id_classe in classes {
        let Some(Contenu::ClasseFiscale(c)) =
            en_vigueur(versions, Domaine::ClasseFiscale, id_classe, depuis)
                .map(|(v, _)| &v.version.contenu)
        else {
            continue;
        };
        if !c.actif {
            continue;
        }
        for regime in regimes {
            let mut du_couple: Vec<&EntreeTva> = entrees
                .iter()
                .filter(|e| e.classe == id_classe && e.regime == regime)
                .collect();
            du_couple.sort_by(|a, b| a.debut.cmp(&b.debut));
            // Premier jour sans taux ; `None` : couverte sans fin.
            let mut decouvert = Some(depuis);
            for e in du_couple {
                if decouvert.is_some_and(|j| e.debut.as_str() <= j) {
                    decouvert = e.fin.as_deref();
                }
            }
            if let Some(jour) = decouvert {
                let r = serde_json::to_string(&regime).unwrap_or_default();
                manquantes.push(format!("{} × {} au {jour}", c.code, r.trim_matches('"')));
            }
        }
    }
    if manquantes.is_empty() {
        return Ok(());
    }
    Err(refus(format!(
        "matrice incomplète (TECH-CAT-02, I-CAT-17) : {}",
        manquantes.join(", ")
    )))
}

/// Refuse des versions qui rendraient impubliable un catalogue aujourd'hui publiable. Inscrites en
/// ajout seul, elles bloqueraient ensuite toute publication, prix compris.
fn exiger_publiable(
    versions: &[VersionScellee],
    nouvelles: &[VersionScellee],
    maintenant_ms: i64,
) -> Result<(), ErreurSaisie> {
    let jour = date_de(maintenant_ms)?;
    let etablissements = etablissements_connus(versions, None);
    let verifier = |versions: Vec<VersionScellee>| {
        let jeu = JeuCatalogue::construire(versions)?;
        if etablissements.is_empty() {
            return jeu.verifier_coherence("E01", maintenant_ms, jour);
        }
        etablissements
            .iter()
            .try_for_each(|e| jeu.verifier_coherence(e, maintenant_ms, jour))
    };
    if verifier(versions.to_vec()).is_err() {
        // Catalogue en construction ou déjà bloqué : rien à protéger.
        return Ok(());
    }
    verifier([versions, nouvelles].concat())
        .map_err(|e| refus(format!("cette matrice bloquerait toute publication : {e}")))
}

/// Sérialise des versions (proposition) et calcule leur empreinte : SHA-512 de la concaténation
/// des `hash_contenu`, revérifiée à la validation.
pub fn figer(versions: &[VersionScellee]) -> Result<(String, String), ErreurSaisie> {
    let fichier = FichierCatalogue {
        versions: versions.iter().map(|v| v.version.clone()).collect(),
    };
    let json = serde_json::to_string(&fichier).map_err(|e| refus(e.to_string()))?;
    Ok((json, empreinte(versions)))
}

/// Empreinte d'un ensemble de versions.
#[must_use]
pub fn empreinte(versions: &[VersionScellee]) -> String {
    let mut concat = Vec::with_capacity(versions.len().saturating_mul(64));
    for v in versions {
        concat.extend_from_slice(v.hash.octets());
    }
    sha512(&concat).en_hex()
}

/// Relit une proposition figée et revérifie son empreinte.
pub fn relire(json: &str, attendue: &str) -> Result<Vec<VersionScellee>, ErreurSaisie> {
    let versions = FichierCatalogue::depuis_json(json.as_bytes())?.versions_scellees()?;
    if empreinte(&versions) != attendue {
        return Err(refus("proposition altérée : empreinte différente"));
    }
    Ok(versions)
}

/// Libellé lisible d'une version (aperçu, propositions).
#[must_use]
pub fn libelle(versions: &[VersionScellee], v: &VersionCatalogue) -> String {
    let nom_article = |id: &str| match derniere_version(versions, Domaine::Article, id)
        .map(|v| &v.version.contenu)
    {
        Some(Contenu::Article(a)) => a.code.clone(),
        _ => id.to_owned(),
    };
    let nom_liste = |id: &str| match derniere_version(versions, Domaine::ListePrix, id)
        .map(|v| &v.version.contenu)
    {
        Some(Contenu::ListePrix(l)) => l.code.clone(),
        _ => id.to_owned(),
    };
    match &v.contenu {
        Contenu::Categorie(c) => format!("catégorie {}", c.code),
        Contenu::ClasseFiscale(c) => format!("classe fiscale {}", c.code),
        Contenu::Article(a) => format!("article {} — {}", a.code, a.libelle),
        Contenu::TauxTva(t) => format!(
            "taux {} / {}",
            serde_json::to_string(&t.code_taux)
                .unwrap_or_default()
                .trim_matches('"'),
            serde_json::to_string(&t.territoire)
                .unwrap_or_default()
                .trim_matches('"')
        ),
        Contenu::RegleTva(r) => format!("règle de TVA {}", r.portee),
        Contenu::ListePrix(l) => format!("liste de prix {}", l.code),
        Contenu::Prix(p) => format!(
            "prix de {} ({})",
            nom_article(&p.article),
            nom_liste(&p.liste)
        ),
        Contenu::ReglePrix(r) => format!("promotion {} — {}", r.code, r.libelle),
    }
}

/// Option de liste déroulante.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choix {
    /// Valeur (UUID ou code).
    pub valeur: String,
    /// Libellé.
    pub libelle: String,
}

/// Références du catalogue pour les formulaires (dernières versions).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct References {
    /// Catégories.
    pub categories: Vec<Choix>,
    /// Classes fiscales.
    pub classes: Vec<Choix>,
    /// Listes de prix.
    pub listes: Vec<Choix>,
    /// Articles.
    pub articles: Vec<Choix>,
    /// Établissements connus.
    pub etablissements: Vec<String>,
}

/// Construit les références (dernière version de chaque objet).
#[must_use]
pub fn references(versions: &[VersionScellee], etablissement: Option<&str>) -> References {
    let mut derniers: BTreeMap<(Domaine, &str), &VersionScellee> = BTreeMap::new();
    for v in versions {
        let e = derniers
            .entry((v.version.domaine(), v.version.id.as_str()))
            .or_insert(v);
        if e.version.version < v.version.version {
            *e = v;
        }
    }
    let mut r = References {
        categories: Vec::new(),
        classes: Vec::new(),
        listes: Vec::new(),
        articles: Vec::new(),
        etablissements: etablissements_connus(versions, etablissement),
    };
    for v in derniers.values() {
        let choix = |libelle: String| Choix {
            valeur: v.version.id.clone(),
            libelle,
        };
        match &v.version.contenu {
            Contenu::Categorie(c) => r.categories.push(choix(match &c.libelle {
                Some(l) => format!("{} — {l}", c.code),
                None => c.code.clone(),
            })),
            Contenu::ClasseFiscale(c) if c.actif => r.classes.push(choix(c.code.clone())),
            Contenu::ListePrix(l) if l.actif => {
                let type_liste = serde_json::to_string(&l.type_liste).unwrap_or_default();
                r.listes.push(choix(match &l.libelle {
                    Some(libelle) => {
                        format!("{} ({}) — {libelle}", l.code, type_liste.trim_matches('"'))
                    }
                    None => format!("{} ({})", l.code, type_liste.trim_matches('"')),
                }));
            }
            Contenu::Article(a) => r
                .articles
                .push(choix(format!("{} — {}", a.code, a.libelle))),
            _ => {}
        }
    }
    for liste in [
        &mut r.categories,
        &mut r.classes,
        &mut r.listes,
        &mut r.articles,
    ] {
        liste.sort_by(|a, b| a.libelle.cmp(&b.libelle));
    }
    r
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn catalogue() -> Vec<VersionScellee> {
        tilo_referentiel::exemple::catalogue_test()
            .and_then(|f| f.versions_scellees())
            .unwrap_or_default()
    }

    const MAINTENANT_MS: i64 = 1_798_761_600_000; // 2027-01-01T00:00:00Z

    #[test]
    fn reservation_en_lot_d_une_categorie_d_cat_31() {
        let mut versions = catalogue();
        let etabs = vec!["E01".to_owned()];
        let r = versions_reservation(&versions, "BOISSONS", &etabs, None, MAINTENANT_MS);
        let Ok((nouvelles, bilan)) = r else {
            panic!("réservation refusée : {r:?}")
        };
        assert_eq!(bilan.categories, ["BOISSONS"]);
        assert_eq!(bilan.articles, ["BIERE", "CAFE"]);
        assert!(nouvelles.iter().all(|v| v.version.version == 2
            && matches!(&v.version.contenu, Contenu::Article(a) if a.etablissements == etabs)));
        versions.extend(nouvelles);
        // Rejouée : rien de nouveau ; préfixe : même sélection.
        let r = versions_reservation(&versions, "BOI*", &etabs, None, MAINTENANT_MS);
        let Ok((nouvelles, bilan)) = r else {
            panic!("réservation refusée : {r:?}")
        };
        assert!(nouvelles.is_empty());
        assert_eq!(bilan.inchanges, ["BIERE", "CAFE"]);
        // Nouvelle version d'article sans portée précisée : portée conservée.
        let Some(cafe) = versions
            .iter()
            .find(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == "CAFE"))
        else {
            panic!("café absent")
        };
        let Contenu::Article(a) = &cafe.version.contenu else {
            panic!("article attendu")
        };
        let d = DonneesArticle {
            code: a.code.clone(),
            libelle: "Café serré".to_owned(),
            libelle_ticket: None,
            categorie: a.categorie.clone(),
            classe_fiscale: a.classe_fiscale.clone(),
            nature: "STANDARD".to_owned(),
            nature_operation: "BIEN".to_owned(),
            unite: "PIECE".to_owned(),
            mode_quantite: "ENTIERE".to_owned(),
            prix_libre: false,
            actif: true,
            codes_barres: Vec::new(),
            etablissements: None,
            effet: None,
            lue: None,
        };
        let id = cafe.version.id.clone();
        let v = version_article(&versions, Some(&id), &d, MAINTENANT_MS);
        assert!(
            matches!(v.as_deref(), Ok([v]) if v.version.version == 3
                && matches!(&v.version.contenu, Contenu::Article(a) if a.etablissements == etabs)),
            "{v:?}"
        );
        // Portée explicite invalide ou sélection vide : refus.
        let invalide = DonneesArticle {
            etablissements: Some(vec!["e01".to_owned()]),
            ..d
        };
        assert!(version_article(&versions, Some(&id), &invalide, MAINTENANT_MS).is_err());
        assert!(versions_reservation(&versions, "*", &etabs, None, MAINTENANT_MS).is_err());
        assert!(versions_reservation(&versions, "AUCUNE", &etabs, None, MAINTENANT_MS).is_err());
    }

    fn categorie(code: &str, parent: Option<&str>) -> DonneesCategorie {
        DonneesCategorie {
            code: code.to_owned(),
            libelle: format!("Libellé {code}"),
            parent: parent.map(str::to_owned),
            ordre: Some(3),
            effet: None,
        }
    }

    #[test]
    fn categorie_creee_puis_versionnee_code_fige_sans_cycle() {
        let mut versions = catalogue();
        let racine = version_categorie(&versions, None, &categorie("PLATS", None), MAINTENANT_MS)
            .map_err(|e| e.0);
        assert!(racine.is_ok(), "{racine:?}");
        let Ok(racine) = racine else { return };
        let id_racine = racine[0].version.id.clone();
        versions.extend(racine);
        assert!(
            version_categorie(&versions, None, &categorie("PLATS", None), MAINTENANT_MS).is_err(),
            "code en double"
        );
        assert!(
            version_categorie(&versions, None, &categorie("plats", None), MAINTENANT_MS).is_err()
        );
        let enfant = version_categorie(
            &versions,
            None,
            &categorie("PLATS-CHAUDS", Some(&id_racine)),
            MAINTENANT_MS,
        );
        let Ok(enfant) = enfant else {
            panic!("enfant refusé")
        };
        let id_enfant = enfant[0].version.id.clone();
        versions.extend(enfant);
        // Cycle : la racine ne peut pas devenir fille de sa fille.
        assert!(
            version_categorie(
                &versions,
                Some(&id_racine),
                &categorie("PLATS", Some(&id_enfant)),
                MAINTENANT_MS
            )
            .is_err()
        );
        // Code figé.
        assert!(
            version_categorie(
                &versions,
                Some(&id_racine),
                &categorie("AUTRE", None),
                MAINTENANT_MS
            )
            .is_err()
        );
        let v2 = version_categorie(
            &versions,
            Some(&id_racine),
            &categorie("PLATS", None),
            MAINTENANT_MS,
        );
        assert_eq!(v2.map(|v| v[0].version.version).ok(), Some(2));
    }

    #[test]
    fn liste_de_prix_base_unique_ttc_et_devise_eur() {
        let versions = catalogue();
        let liste = |type_liste: &str, base: &str, etabs: &[&str], devise: &str| DonneesListe {
            code: "ETAB-E03".to_owned(),
            libelle: "Établissement 3".to_owned(),
            type_liste: type_liste.to_owned(),
            base_prix: base.to_owned(),
            priorite: if type_liste == "BASE" { 0 } else { 10 },
            etablissements: etabs.iter().map(|e| (*e).to_owned()).collect(),
            devise: devise.to_owned(),
        };
        assert!(
            version_liste(
                &versions,
                &liste("ETABLISSEMENT", "TTC", &["E03"], "EUR"),
                MAINTENANT_MS
            )
            .is_ok()
        );
        // Le catalogue de test a déjà une liste BASE (I-CAT-20).
        assert!(
            version_liste(&versions, &liste("BASE", "TTC", &[], "EUR"), MAINTENANT_MS).is_err()
        );
        assert!(version_liste(&[], &liste("BASE", "HT", &[], "EUR"), MAINTENANT_MS).is_err());
        assert!(version_liste(&[], &liste("BASE", "TTC", &[], "EUR"), MAINTENANT_MS).is_ok());
        assert!(
            version_liste(
                &versions,
                &liste("ETABLISSEMENT", "TTC", &[], "EUR"),
                MAINTENANT_MS
            )
            .is_err()
        );
        assert!(
            version_liste(
                &versions,
                &liste("ETABLISSEMENT", "TTC", &["E03"], "USD"),
                MAINTENANT_MS
            )
            .is_err()
        );
        assert!(
            version_liste(
                &versions,
                &liste("CANAL", "TTC", &["E03"], "EUR"),
                MAINTENANT_MS
            )
            .is_err()
        );
    }

    /// F-WEB-01 : `WEB` vaut pour tous les sites, `WEB-<site>` nomme son établissement ; un autre
    /// code de canal ne s'appliquerait à aucune vente.
    #[test]
    fn liste_de_canal_reservee_a_la_vente_en_ligne() {
        let versions = catalogue();
        let creer = |code: &str, base: &str, etabs: &[&str]| {
            version_liste(
                &versions,
                &DonneesListe {
                    code: code.to_owned(),
                    libelle: "Prix du site".to_owned(),
                    type_liste: "CANAL".to_owned(),
                    base_prix: base.to_owned(),
                    priorite: 10,
                    etablissements: etabs.iter().map(|e| (*e).to_owned()).collect(),
                    devise: "EUR".to_owned(),
                },
                MAINTENANT_MS,
            )
        };
        assert!(creer("WEB", "TTC", &[]).is_ok());
        assert!(creer("WEB", "TTC", &["E01"]).is_ok());
        assert!(creer("WEB-LYON2", "TTC", &["E01"]).is_ok());
        for (code, base, etabs) in [
            ("C-1", "TTC", &["E01"][..]),
            ("WEBLYON", "TTC", &["E01"]),
            ("WEB-", "TTC", &["E01"]),
            ("WEB-A_B", "TTC", &["E01"]),
            ("WEB-ABCDEFGHIJKLMNOPQ", "TTC", &["E01"]),
            ("WEB-LYON2", "TTC", &[]),
            ("WEB", "HT", &[]),
        ] {
            assert!(creer(code, base, etabs).is_err(), "{code} {base} {etabs:?}");
        }
    }

    #[test]
    fn matrice_de_tva_totale_et_non_retroactive() {
        let mut versions = catalogue();
        let classe = version_classe(&versions, None, "NOUVELLE", true, None, MAINTENANT_MS);
        let Ok(classe) = classe else {
            panic!("classe refusée")
        };
        let id = classe[0].version.id.clone();
        versions.extend(classe);
        let entree = |regime: &str| DonneesEntreeTva {
            classe: id.clone(),
            regime: regime.to_owned(),
            code_taux: "INTERMEDIAIRE".to_owned(),
            vatex: None,
            mention: None,
        };
        let partielle = DonneesRegleTva {
            territoire: "METROPOLE".to_owned(),
            effet: None,
            entrees: vec![entree("SUR_PLACE")],
        };
        let refus = version_regle_tva(&versions, &partielle, MAINTENANT_MS).map_err(|e| e.0);
        assert!(
            refus.as_ref().is_err_and(|m| m.contains("NOUVELLE")),
            "{refus:?}"
        );
        let totale = DonneesRegleTva {
            entrees: ["SUR_PLACE", "A_EMPORTER", "LIVRAISON", "SANS_OBJET"]
                .into_iter()
                .map(entree)
                .collect(),
            ..partielle
        };
        let v = version_regle_tva(&versions, &totale, MAINTENANT_MS);
        let Ok(v) = v else {
            panic!("matrice refusée : {v:?}")
        };
        let [v] = v.as_slice() else {
            panic!("une seule version attendue")
        };
        assert_eq!(v.version.version, 2);
        let Contenu::RegleTva(r) = &v.version.contenu else {
            panic!("règle attendue")
        };
        // 16 entrées reprises (4 classes × 4 régimes) + 4 nouvelles, toutes depuis l'effet.
        assert_eq!(r.entrees.len(), 20);
        assert!(r.entrees.iter().all(|e| e.debut == v.version.effet));
    }

    const FEVRIER: &str = "2027-02-01";
    const LENDEMAIN_MS: i64 = MAINTENANT_MS + 86_400_000;

    fn id_de(versions: &[VersionScellee], code: &str) -> String {
        versions
            .iter()
            .find(|v| match &v.version.contenu {
                Contenu::Article(a) => a.code == code,
                Contenu::ClasseFiscale(c) => c.code == code,
                Contenu::Categorie(c) => c.code == code,
                _ => false,
            })
            .map(|v| v.version.id.clone())
            .unwrap()
    }

    /// Contenu appliqué à un objet un jour donné, selon la règle de lecture du noyau.
    fn au<'a>(versions: &'a [VersionScellee], id: &str, jour: &str) -> &'a Contenu {
        let jour = tilo_referentiel::modele::date(jour).unwrap();
        &versions
            .iter()
            .filter(|v| v.version.id == id && v.applicable(i64::MAX, jour))
            .max_by_key(|v| v.version.version)
            .unwrap()
            .version
            .contenu
    }

    fn article_au<'a>(versions: &'a [VersionScellee], id: &str, jour: &str) -> &'a ContenuArticle {
        let Contenu::Article(a) = au(versions, id, jour) else {
            panic!("article attendu")
        };
        a
    }

    fn formulaire(a: &ContenuArticle) -> DonneesArticle {
        let texte = |v: serde_json::Value| v.as_str().unwrap().to_owned();
        DonneesArticle {
            code: a.code.clone(),
            libelle: a.libelle.clone(),
            libelle_ticket: a.libelle_ticket.clone(),
            categorie: a.categorie.clone(),
            classe_fiscale: a.classe_fiscale.clone(),
            nature: texte(serde_json::to_value(a.nature).unwrap()),
            nature_operation: texte(serde_json::to_value(a.nature_operation).unwrap()),
            unite: texte(serde_json::to_value(a.unite).unwrap()),
            mode_quantite: texte(serde_json::to_value(a.mode_quantite).unwrap()),
            prix_libre: a.prix_libre,
            actif: a.actif,
            codes_barres: a.codes_barres.clone(),
            etablissements: Some(a.etablissements.clone()),
            effet: None,
            lue: None,
        }
    }

    /// Catalogue d'essai où le café change de classe fiscale au 1er février (v2).
    fn cafe_programme() -> (Vec<VersionScellee>, String, String, String) {
        let mut versions = catalogue();
        let id = id_de(&versions, "CAFE");
        let avant = article_au(&versions, &id, "2027-01-01").clone();
        let autre = versions
            .iter()
            .find(|v| {
                v.version.domaine() == Domaine::ClasseFiscale
                    && v.version.id != avant.classe_fiscale
            })
            .unwrap()
            .version
            .id
            .clone();
        let d = DonneesArticle {
            classe_fiscale: autre.clone(),
            effet: Some(FEVRIER.to_owned()),
            ..formulaire(&avant)
        };
        let v2 = version_article(&versions, Some(&id), &d, MAINTENANT_MS).unwrap();
        assert_eq!(v2.len(), 1);
        versions.extend(v2);
        (versions, id, avant.classe_fiscale, autre)
    }

    /// TECH-CAT-04, I-CAT-06 : corriger un libellé n'avance ni n'efface la classe programmée.
    #[test]
    fn modification_immediate_garde_la_classe_programmee() {
        let (mut versions, id, avant, apres) = cafe_programme();
        let d = DonneesArticle {
            libelle: "Café serré".to_owned(),
            lue: Some(1),
            ..formulaire(article_au(&versions, &id, "2027-01-02"))
        };
        let nouvelles = version_article(&versions, Some(&id), &d, LENDEMAIN_MS).unwrap();
        let numeros: Vec<_> = nouvelles
            .iter()
            .map(|v| (v.version.version, v.version.effet.as_str()))
            .collect();
        assert_eq!(numeros, [(3, "2027-01-02"), (4, FEVRIER)]);
        versions.extend(nouvelles);
        for (jour, classe) in [
            ("2027-01-02", &avant),
            ("2027-01-31", &avant),
            (FEVRIER, &apres),
        ] {
            let a = article_au(&versions, &id, jour);
            assert_eq!(
                (&a.classe_fiscale, a.libelle.as_str()),
                (classe, "Café serré")
            );
        }
    }

    /// Une saisie faite sur la version en vigueur, mais datée après le changement programmé, ne
    /// change que les champs touchés : la nouvelle classe reste.
    #[test]
    fn modification_datee_apres_le_changement_programme() {
        let (mut versions, id, avant, apres) = cafe_programme();
        let d = DonneesArticle {
            libelle: "Café de mars".to_owned(),
            effet: Some("2027-03-01".to_owned()),
            lue: Some(1),
            ..formulaire(article_au(&versions, &id, "2027-01-02"))
        };
        let nouvelles = version_article(&versions, Some(&id), &d, LENDEMAIN_MS).unwrap();
        assert_eq!(nouvelles.len(), 1);
        versions.extend(nouvelles);
        assert_eq!(
            article_au(&versions, &id, "2027-01-15").classe_fiscale,
            avant
        );
        assert_eq!(article_au(&versions, &id, FEVRIER).classe_fiscale, apres);
        let mars = article_au(&versions, &id, "2027-03-01");
        assert_eq!(
            (&mars.classe_fiscale, mars.libelle.as_str()),
            (&apres, "Café de mars")
        );
    }

    #[test]
    fn reservation_garde_la_classe_programmee() {
        let (mut versions, id, avant, apres) = cafe_programme();
        let e01 = ["E01".to_owned()];
        let (nouvelles, bilan) =
            versions_reservation(&versions, "BOISSONS", &e01, None, LENDEMAIN_MS).unwrap();
        assert_eq!(bilan.articles, ["BIERE", "CAFE"]);
        versions.extend(nouvelles);
        for (jour, classe) in [("2027-01-15", &avant), (FEVRIER, &apres)] {
            let a = article_au(&versions, &id, jour);
            assert_eq!(
                (&a.classe_fiscale, a.etablissements.as_slice()),
                (classe, &e01[..])
            );
        }
    }

    #[test]
    fn categorie_et_classe_gardent_leur_changement_programme() {
        let mut versions = catalogue();
        let id = id_de(&versions, "BOISSONS");
        let saisie = |libelle: &str, ordre, effet: Option<&str>| DonneesCategorie {
            code: "BOISSONS".to_owned(),
            libelle: libelle.to_owned(),
            parent: None,
            ordre: Some(ordre),
            effet: effet.map(str::to_owned),
        };
        for d in [
            saisie("Boissons", 1, None),
            saisie("Bar", 1, Some(FEVRIER)),
            saisie("Boissons", 7, None),
        ] {
            let v = version_categorie(&versions, Some(&id), &d, MAINTENANT_MS).unwrap();
            versions.extend(v);
        }
        for (jour, libelle) in [("2027-01-15", "Boissons"), (FEVRIER, "Bar")] {
            let Contenu::Categorie(c) = au(&versions, &id, jour) else {
                panic!("catégorie attendue")
            };
            assert_eq!((c.libelle.as_deref(), c.ordre), (Some(libelle), Some(7)));
        }

        let classe = version_classe(&versions, None, "BIO", true, None, MAINTENANT_MS).unwrap();
        let id = classe[0].version.id.clone();
        versions.extend(classe);
        for (actif, effet) in [(false, Some(FEVRIER)), (true, None)] {
            let v = version_classe(&versions, Some(&id), "BIO", actif, effet, MAINTENANT_MS);
            versions.extend(v.unwrap());
        }
        for (jour, actif) in [("2027-01-15", true), (FEVRIER, false)] {
            assert!(
                matches!(au(&versions, &id, jour), Contenu::ClasseFiscale(c) if c.actif == actif)
            );
        }
    }

    fn matrice_au(versions: &[VersionScellee], id: &str, jour: &str, classe: &str) -> CodeTaux {
        let Contenu::RegleTva(r) = au(versions, id, jour) else {
            panic!("matrice attendue")
        };
        let en_cours: Vec<_> = r
            .entrees
            .iter()
            .filter(|e| {
                e.classe == classe
                    && e.regime == Regime::SurPlace
                    && e.debut.as_str() <= jour
                    && e.fin.as_deref().is_none_or(|f| f > jour)
            })
            .collect();
        assert_eq!(en_cours.len(), 1, "{jour} : un seul taux par couple");
        en_cours[0].code_taux
    }

    /// TECH-CAT-02, I-CAT-17 : une matrice corrigée pendant qu'une autre est programmée laisse le
    /// catalogue publiable, et n'efface pas ce qui est programmé.
    #[test]
    fn matrice_corrigee_pendant_qu_une_autre_est_programmee() {
        let mut versions = catalogue();
        let (boisson, autre) = {
            let a = article_au(&versions, &id_de(&versions, "CAFE"), "2027-01-01");
            let b = a.classe_fiscale.clone();
            let autre = versions
                .iter()
                .find(|v| v.version.domaine() == Domaine::ClasseFiscale && v.version.id != b)
                .unwrap();
            (b, autre.version.id.clone())
        };
        let saisie = |classe: &str, taux: &str, effet: Option<&str>| DonneesRegleTva {
            territoire: "METROPOLE".to_owned(),
            effet: effet.map(str::to_owned),
            entrees: vec![DonneesEntreeTva {
                classe: classe.to_owned(),
                regime: "SUR_PLACE".to_owned(),
                code_taux: taux.to_owned(),
                vatex: None,
                mention: None,
            }],
        };
        let programmee = saisie(&boisson, "NORMAL", Some(FEVRIER));
        let v2 = version_regle_tva(&versions, &programmee, MAINTENANT_MS).unwrap();
        let id = v2[0].version.id.clone();
        let avant = matrice_au(&versions, &id, "2027-01-15", &boisson);
        assert_ne!(avant, CodeTaux::Normal);
        versions.extend(v2);
        // Correction immédiate d'une autre classe, puis de la même.
        for (classe, taux) in [(&autre, "INTERMEDIAIRE"), (&boisson, "REDUIT")] {
            let v = version_regle_tva(&versions, &saisie(classe, taux, None), LENDEMAIN_MS);
            let v = v.unwrap();
            assert_eq!(v.len(), 2);
            versions.extend(v);
        }
        let au = |jour, classe: &String| matrice_au(&versions, &id, jour, classe);
        assert_eq!(au("2027-01-15", &boisson), CodeTaux::Reduit);
        assert_eq!(au(FEVRIER, &boisson), CodeTaux::Normal);
        assert_eq!(au("2027-01-15", &autre), CodeTaux::Intermediaire);
        assert_eq!(au(FEVRIER, &autre), CodeTaux::Intermediaire);
        let jeu = JeuCatalogue::construire(versions.clone()).unwrap();
        let jour = date_de(LENDEMAIN_MS).unwrap();
        jeu.verifier_coherence("E01", LENDEMAIN_MS, jour).unwrap();
        // Revenir sur le changement programmé : le code voulu, à sa date.
        let retour = saisie(&boisson, "REDUIT", Some(FEVRIER));
        let v = version_regle_tva(&versions, &retour, LENDEMAIN_MS).unwrap();
        let versions = [versions, v].concat();
        assert_eq!(
            matrice_au(&versions, &id, FEVRIER, &boisson),
            CodeTaux::Reduit
        );
    }

    /// Un trou entre l'effet et une entrée ultérieure est refusé, même si la dernière est ouverte.
    #[test]
    fn matrice_a_trou_refusee() {
        let versions = catalogue();
        let classe = id_de(&versions, "CAFE");
        let classe = article_au(&versions, &classe, "2027-01-01")
            .classe_fiscale
            .clone();
        let entree = |debut: &str, fin: Option<&str>| EntreeTva {
            classe: classe.clone(),
            regime: Regime::SurPlace,
            debut: debut.to_owned(),
            fin: fin.map(str::to_owned),
            code_taux: CodeTaux::Normal,
            vatex: None,
            mention: None,
        };
        let trou = [
            entree("2027-01-01", Some("2027-01-10")),
            entree(FEVRIER, None),
        ];
        let e = exiger_totale(&versions, &trou, "2027-01-01").unwrap_err().0;
        assert!(e.contains("SUR_PLACE au 2027-01-10"), "{e}");
    }

    fn promotion(
        versions: &[VersionScellee],
        debut_ms: i64,
        fin_ms: Option<i64>,
    ) -> DonneesPromotion {
        DonneesPromotion {
            code: "SOLDES".to_owned(),
            libelle: "Soldes".to_owned(),
            valeur: ValeurPromotion::RemisePourcent(5000),
            debut_ms,
            fin_ms,
            etablissements: Vec::new(),
            articles: vec![id_de(versions, "CAFE")],
            quantite_min_milli: 0,
            cumulable: false,
            priorite: 0,
            annonce_reduction: true,
        }
    }

    /// F-CAT, LEG-INALT-01 : arrêter ou corriger une promotion crée une version, sans toucher à
    /// la précédente ; une promotion commencée ne change plus que de libellé et de fin.
    #[test]
    fn promotion_corrigee_puis_arretee_par_de_nouvelles_versions() {
        let mut versions = catalogue();
        let d = promotion(&versions, LENDEMAIN_MS, None);
        let v1 = version_promotion(&versions, &d, Some("E01"), MAINTENANT_MS).unwrap();
        let id = v1.version.id.clone();
        versions.push(v1);
        // Avant le début : tout se corrige, sauf le code.
        let corrigee = DonneesPromotion {
            valeur: ValeurPromotion::RemisePourcent(2000),
            ..d.clone()
        };
        let v2 = correction_promotion(&versions, &id, &corrigee, Some("E01"), MAINTENANT_MS);
        let v2 = v2.unwrap();
        assert_eq!(v2.version.version, 2);
        assert!(
            correction_promotion(
                &versions,
                &id,
                &DonneesPromotion {
                    code: "AUTRE".to_owned(),
                    ..d.clone()
                },
                Some("E01"),
                MAINTENANT_MS
            )
            .is_err()
        );
        let annulee = arret_promotion(&versions, &id, MAINTENANT_MS).unwrap();
        assert!(matches!(&annulee.version.contenu, Contenu::ReglePrix(r) if !r.actif));
        versions.push(v2);
        // Commencée : la fin et le libellé seulement.
        let pendant = LENDEMAIN_MS + 3_600_000;
        let e = correction_promotion(&versions, &id, &d, Some("E01"), pendant).unwrap_err();
        assert!(e.0.contains("commencée"), "{e}");
        let prolongee = DonneesPromotion {
            fin_ms: Some(pendant + 86_400_000),
            ..corrigee
        };
        let v3 = correction_promotion(&versions, &id, &prolongee, Some("E01"), pendant).unwrap();
        versions.push(v3);
        let v4 = arret_promotion(&versions, &id, pendant).unwrap();
        let Contenu::ReglePrix(r) = &v4.version.contenu else {
            panic!("promotion attendue")
        };
        assert_eq!(v4.version.version, 4);
        assert_eq!(r.fin, Some(instant_texte(pendant).unwrap()));
        versions.push(v4);
        let e = arret_promotion(&versions, &id, pendant + 1).unwrap_err();
        assert!(e.0.contains("terminée"), "{e}");
    }

    /// LEG-CAT-11 : une « réduction » qui ne baisse pas le prix de référence est refusée.
    #[test]
    fn reduction_annoncee_sans_baisse_refusee() {
        let versions = catalogue();
        let d = DonneesPromotion {
            valeur: ValeurPromotion::PrixFixe(99_900),
            ..promotion(&versions, LENDEMAIN_MS, None)
        };
        assert!(version_promotion(&versions, &d, Some("E01"), MAINTENANT_MS).is_err());
        let simple = DonneesPromotion {
            annonce_reduction: false,
            ..d
        };
        assert!(version_promotion(&versions, &simple, Some("E01"), MAINTENANT_MS).is_ok());
    }

    #[test]
    fn saisie_decimale_sans_flottant() {
        assert_eq!(centimes("1,80"), Ok(180));
        assert_eq!(centimes("1.8"), Ok(180));
        assert_eq!(centimes("12"), Ok(1200));
        assert_eq!(centimes(" 1\u{202F}234,50 "), Ok(123_450));
        assert!(centimes("1,805").is_err());
        assert!(centimes("-1").is_err());
        assert!(centimes("abc").is_err());
        assert_eq!(points_de_base("5,5"), Ok(550));
        assert_eq!(points_de_base("100"), Ok(10_000));
        assert!(points_de_base("100,01").is_err());
        assert_eq!(milliemes("1,5"), Ok(1500));
    }
}
