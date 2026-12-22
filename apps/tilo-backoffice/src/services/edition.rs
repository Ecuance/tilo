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
    instant_texte, prix_reference_30j, prochaine_version, serie_prix,
    verifier_codes_barres_uniques,
};
use tilo_referentiel::import::FichierCatalogue;
use tilo_referentiel::modele::{
    Base, CategorieUntdid, CodeTaux, Contenu, ContenuArticle, ContenuCategorie, ContenuClasse,
    ContenuListe, ContenuPrix, ContenuPromotion, ContenuRegleTva, ContenuTaux, Domaine, EntreeTva,
    MethodeReference, ModeQuantite, NatureArticle, NatureOperation, PeriodePrix, PeriodeTaux,
    PrixReferencePromotion, Regime, Territoire, TypeListe, Unite, ValeurPromotion,
    VersionCatalogue, normaliser_portee,
};
use tilo_referentiel::{JeuCatalogue, VersionScellee};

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
}

/// Nouvelle version d'un article (`id = None` : création, version 1).
// F-CAT-01 : Articles versionnés.
pub fn version_article(
    versions: &[VersionScellee],
    id: Option<&str>,
    d: &DonneesArticle,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let mut portee_precedente: Vec<String> = Vec::new();
    let (id, numero) = match id {
        None => {
            let deja = versions.iter().any(
                |v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == d.code.trim()),
            );
            if deja {
                return Err(refus(format!("code {} déjà utilisé", d.code.trim())));
            }
            (nouvel_id(), 1)
        }
        Some(id) => {
            let Some(derniere) = derniere_version(versions, Domaine::Article, id) else {
                return Err(refus("article inconnu"));
            };
            if let Contenu::Article(a) = &derniere.version.contenu {
                if a.code != d.code.trim() {
                    return Err(refus("le code d'un article est figé (CAT § 4.2)"));
                }
                portee_precedente.clone_from(&a.etablissements);
            }
            (
                id.to_owned(),
                prochaine_version(versions, Domaine::Article, id)?,
            )
        }
    };
    if !existe(versions, Domaine::Categorie, &d.categorie) {
        return Err(refus("catégorie inconnue"));
    }
    if !existe(versions, Domaine::ClasseFiscale, &d.classe_fiscale) {
        return Err(refus("classe fiscale inconnue"));
    }
    let codes_barres: Vec<String> = d
        .codes_barres
        .iter()
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .collect();
    verifier_codes_barres_uniques(versions, &id, &codes_barres)?;
    let contenu = Contenu::Article(ContenuArticle {
        code: d.code.trim().to_owned(),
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
        codes_barres,
        etablissements: match &d.etablissements {
            Some(codes) => normaliser_portee(codes)?,
            None => portee_precedente,
        },
    });
    version(
        id,
        numero,
        maintenant_ms,
        effet(d.effet.as_deref(), maintenant_ms)?,
        contenu,
    )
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
        let Some(derniere) = derniere_version(versions, Domaine::Article, &v.version.id) else {
            continue;
        };
        if derniere.version.version != v.version.version {
            continue;
        }
        let Contenu::Article(a) = &derniere.version.contenu else {
            continue;
        };
        if !categories.contains(&a.categorie) {
            continue;
        }
        if a.etablissements == portee {
            bilan.inchanges.push(a.code.clone());
            continue;
        }
        let contenu = Contenu::Article(ContenuArticle {
            etablissements: portee.clone(),
            ..a.clone()
        });
        nouvelles.push(version(
            v.version.id.clone(),
            prochaine_version(versions, Domaine::Article, &v.version.id)?,
            maintenant_ms,
            effet.clone(),
            contenu,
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

/// Nouvelle version d'une catégorie (`id = None` : création, version 1). Le code est figé ;
/// le parent doit exister, sans cycle et sans dépasser [`PROFONDEUR_MAX_CATEGORIES`] niveaux.
pub fn version_categorie(
    versions: &[VersionScellee],
    id: Option<&str>,
    d: &DonneesCategorie,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let code = code_objet(&d.code)?;
    let (id, numero) = match id.filter(|i| !i.is_empty()) {
        None => {
            if versions
                .iter()
                .any(|v| matches!(&v.version.contenu, Contenu::Categorie(c) if c.code == code))
            {
                return Err(refus(format!("catégorie {code} déjà existante")));
            }
            (nouvel_id(), 1)
        }
        Some(id) => {
            let Some(derniere) = derniere_version(versions, Domaine::Categorie, id) else {
                return Err(refus("catégorie inconnue"));
            };
            if let Contenu::Categorie(c) = &derniere.version.contenu
                && c.code != code
            {
                return Err(refus("le code d'une catégorie est figé (CAT § 5)"));
            }
            (
                id.to_owned(),
                prochaine_version(versions, Domaine::Categorie, id)?,
            )
        }
    };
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
            if c == id {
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
    version(
        id,
        numero,
        maintenant_ms,
        effet(d.effet.as_deref(), maintenant_ms)?,
        contenu,
    )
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

/// Nouvelle version de la série de prix (liste, article) : chronologie non rétroactive.
pub fn version_prix(
    versions: &[VersionScellee],
    article: &str,
    d: &DonneesPrix,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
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
    let (id, numero, existantes) = match serie_prix(versions, &d.liste, article) {
        Some(s) => {
            let periodes = match &s.version.contenu {
                Contenu::Prix(p) => p.periodes.clone(),
                _ => Vec::new(),
            };
            (
                s.version.id.clone(),
                prochaine_version(versions, Domaine::Prix, &s.version.id)?,
                periodes,
            )
        }
        None => (nouvel_id(), 1, Vec::new()),
    };
    let periodes = chronologie_prix(&existantes, &nouvelle, maintenant_ms)?;
    let contenu = Contenu::Prix(ContenuPrix {
        liste: d.liste.clone(),
        article: article.to_owned(),
        actif: true,
        periodes,
    });
    version(
        id,
        numero,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        contenu,
    )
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

/// Établissements connus du catalogue (portées des listes et promotions) et `defaut`.
#[must_use]
pub fn etablissements_connus(versions: &[VersionScellee], defaut: Option<&str>) -> Vec<String> {
    let mut e: BTreeSet<String> = defaut.map(str::to_owned).into_iter().collect();
    for v in versions {
        match &v.version.contenu {
            Contenu::ListePrix(l) => e.extend(l.etablissements.iter().cloned()),
            Contenu::ReglePrix(r) => e.extend(r.etablissements.iter().cloned()),
            _ => {}
        }
    }
    e.into_iter().collect()
}

/// Nouvelle promotion (version 1) ; avec annonce de réduction, prix de référence figé pour chaque
/// article ciblé (plus bas prix pratiqué des 30 jours précédents, LEG-CAT-11, I-CAT-23).
pub fn version_promotion(
    versions: &[VersionScellee],
    d: &DonneesPromotion,
    etablissement_defaut: Option<&str>,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let code = d.code.trim().to_owned();
    if versions
        .iter()
        .any(|v| matches!(&v.version.contenu, Contenu::ReglePrix(r) if r.code == code))
    {
        return Err(refus(format!("code de promotion {code} déjà utilisé")));
    }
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
    let mut prix_reference = Vec::new();
    if d.annonce_reduction {
        let jeu = JeuCatalogue::construire(versions.to_vec())?;
        let etabs = if d.etablissements.is_empty() {
            etablissements_connus(versions, etablissement_defaut)
        } else {
            d.etablissements.clone()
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
                montant: prix_reference_30j(&jeu, a, &etabs, d.debut_ms)?,
                methode: MethodeReference::PlusBas30j,
                fenetre_debut: fenetre_debut.clone(),
                fenetre_fin: fenetre_fin.clone(),
            });
        }
    }
    let contenu = Contenu::ReglePrix(ContenuPromotion {
        code,
        libelle: d.libelle.trim().to_owned(),
        valeur: d.valeur.clone(),
        debut: instant_texte(d.debut_ms)?,
        fin: d.fin_ms.map(instant_texte).transpose()?,
        etablissements: d.etablissements.clone(),
        cibles: d
            .articles
            .iter()
            .map(|a| tilo_referentiel::modele::CiblePromotion::Article(a.clone()))
            .collect(),
        exclusions: Vec::new(),
        quantite_min_milli: d.quantite_min_milli,
        cumulable: d.cumulable,
        priorite: d.priorite,
        actif: true,
        annonce_reduction: d.annonce_reduction,
        prix_reference,
    });
    version(
        nouvel_id(),
        1,
        maintenant_ms,
        effet(None, maintenant_ms)?,
        contenu,
    )
}

/// Classe fiscale proposée (création ou nouvelle version) : paramètre fiscal, double validation.
pub fn version_classe(
    versions: &[VersionScellee],
    id: Option<&str>,
    code: &str,
    actif: bool,
    effet_saisi: Option<&str>,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
    let code = code.trim().to_owned();
    let (id, numero) = match id.filter(|i| !i.is_empty()) {
        None => {
            if versions
                .iter()
                .any(|v| matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.code == code))
            {
                return Err(refus(format!("classe {code} déjà existante")));
            }
            (nouvel_id(), 1)
        }
        Some(id) => {
            let Some(d) = derniere_version(versions, Domaine::ClasseFiscale, id) else {
                return Err(refus("classe fiscale inconnue"));
            };
            if let Contenu::ClasseFiscale(c) = &d.version.contenu
                && c.code != code
            {
                return Err(refus("le code d'une classe fiscale est figé"));
            }
            (
                id.to_owned(),
                prochaine_version(versions, Domaine::ClasseFiscale, id)?,
            )
        }
    };
    version(
        id,
        numero,
        maintenant_ms,
        effet(effet_saisi, maintenant_ms)?,
        Contenu::ClasseFiscale(ContenuClasse { code, actif }),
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
pub fn version_taux(
    versions: &[VersionScellee],
    d: &DonneesTaux,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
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
    let (id, numero, existantes) = match serie {
        Some(s) => (
            s.version.id.clone(),
            prochaine_version(versions, Domaine::TauxTva, &s.version.id)?,
            match &s.version.contenu {
                Contenu::TauxTva(t) => t.periodes.clone(),
                _ => Vec::new(),
            },
        ),
        None => (nouvel_id(), 1, Vec::new()),
    };
    let periodes = chronologie_taux(&existantes, &nouvelle, aujourd_hui)?;
    version(
        id,
        numero,
        maintenant_ms,
        aujourd_hui.en_texte(),
        Contenu::TauxTva(ContenuTaux {
            code_taux,
            territoire,
            periodes,
        }),
    )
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
/// double validation (TECH-CAT-04). Les entrées existantes sont reprises à partir de l'effet
/// (non-rétroactivité, I-CAT-06) sauf les couples (classe, régime) redéfinis, qui prennent le code
/// saisi. La matrice obtenue doit rester **totale** pour chaque classe active (TECH-CAT-02,
/// I-CAT-17) ; les classes et les séries de taux citées doivent déjà être inscrites (validées).
pub fn version_regle_tva(
    versions: &[VersionScellee],
    d: &DonneesRegleTva,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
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
    let (id, numero, existantes) = match serie {
        Some(s) => (
            s.version.id.clone(),
            prochaine_version(versions, Domaine::RegleTva, &s.version.id)?,
            match &s.version.contenu {
                Contenu::RegleTva(r) => r.entrees.clone(),
                _ => Vec::new(),
            },
        ),
        None => (nouvel_id(), 1, Vec::new()),
    };
    // Reprise des entrées non redéfinies, rognées à [effet, ∞) (I-CAT-06).
    let mut entrees: Vec<EntreeTva> = Vec::new();
    for e in existantes {
        if nouvelles
            .iter()
            .any(|n| n.classe == e.classe && n.regime == e.regime)
        {
            continue;
        }
        if e.fin.as_ref().is_some_and(|f| *f <= effet_texte) {
            continue;
        }
        entrees.push(EntreeTva {
            debut: e.debut.clone().max(effet_texte.clone()),
            ..e
        });
    }
    entrees.extend(nouvelles);
    entrees.sort_by(|a, b| (&a.classe, a.regime, &a.debut).cmp(&(&b.classe, b.regime, &b.debut)));
    // Totalité pour chaque classe active (dernière version) et chaque régime : une entrée ouverte.
    let regimes = [
        Regime::SurPlace,
        Regime::AEmporter,
        Regime::Livraison,
        Regime::SansObjet,
    ];
    let mut manquantes = Vec::new();
    let classes: BTreeSet<&str> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::ClasseFiscale)
        .map(|v| v.version.id.as_str())
        .collect();
    for id_classe in classes {
        let Some(Contenu::ClasseFiscale(c)) =
            derniere_version(versions, Domaine::ClasseFiscale, id_classe)
                .map(|v| &v.version.contenu)
        else {
            continue;
        };
        if !c.actif {
            continue;
        }
        for regime in regimes {
            let couverte = entrees
                .iter()
                .any(|e| e.classe == id_classe && e.regime == regime && e.fin.is_none());
            if !couverte {
                let r = serde_json::to_string(&regime).unwrap_or_default();
                manquantes.push(format!("{} × {}", c.code, r.trim_matches('"')));
            }
        }
    }
    if !manquantes.is_empty() {
        return Err(refus(format!(
            "matrice incomplète (TECH-CAT-02, I-CAT-17) : {}",
            manquantes.join(", ")
        )));
    }
    version(
        id,
        numero,
        maintenant_ms,
        effet_texte,
        Contenu::RegleTva(ContenuRegleTva {
            portee: "TERRITOIRE".to_owned(),
            territoire,
            actif: true,
            entrees,
        }),
    )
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
#[allow(clippy::panic)]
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
        };
        let id = cafe.version.id.clone();
        let v = version_article(&versions, Some(&id), &d, MAINTENANT_MS);
        assert!(
            matches!(&v, Ok(v) if v.version.version == 3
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
        let id_racine = racine.version.id.clone();
        versions.push(racine);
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
        let id_enfant = enfant.version.id.clone();
        versions.push(enfant);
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
        assert_eq!(v2.map(|v| v.version.version).ok(), Some(2));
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
        let id = classe.version.id.clone();
        versions.push(classe);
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
        let Ok(v) = v else { panic!("matrice refusée") };
        assert_eq!(v.version.version, 2);
        let Contenu::RegleTva(r) = &v.version.contenu else {
            panic!("règle attendue")
        };
        // 16 entrées reprises (4 classes × 4 régimes) + 4 nouvelles, toutes depuis l'effet.
        assert_eq!(r.entrees.len(), 20);
        assert!(r.entrees.iter().all(|e| e.debut == v.version.effet));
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
