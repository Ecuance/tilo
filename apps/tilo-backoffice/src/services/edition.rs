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
    CategorieUntdid, CodeTaux, Contenu, ContenuArticle, ContenuClasse, ContenuPrix,
    ContenuPromotion, ContenuTaux, Domaine, MethodeReference, ModeQuantite, NatureArticle,
    NatureOperation, PeriodePrix, PeriodeTaux, PrixReferencePromotion, Territoire, Unite,
    ValeurPromotion, VersionCatalogue,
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
    /// Date d'effet (`AAAA-MM-JJ`, défaut : aujourd'hui).
    pub effet: Option<String>,
}

/// Nouvelle version d'un article (`id = None` : création, version 1).
pub fn version_article(
    versions: &[VersionScellee],
    id: Option<&str>,
    d: &DonneesArticle,
    maintenant_ms: i64,
) -> Result<VersionScellee, ErreurSaisie> {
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
            if let Contenu::Article(a) = &derniere.version.contenu
                && a.code != d.code.trim()
            {
                return Err(refus("le code d'un article est figé (CAT § 4.2)"));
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
    });
    version(
        id,
        numero,
        maintenant_ms,
        effet(d.effet.as_deref(), maintenant_ms)?,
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
            Contenu::Categorie(c) => r.categories.push(choix(c.code.clone())),
            Contenu::ClasseFiscale(c) if c.actif => r.classes.push(choix(c.code.clone())),
            Contenu::ListePrix(l) if l.actif => {
                r.listes.push(choix(format!(
                    "{} ({})",
                    l.code,
                    serde_json::to_string(&l.type_liste)
                        .unwrap_or_default()
                        .trim_matches('"')
                )));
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
mod tests {
    use super::*;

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
