// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Écriture et vues du catalogue partagées par le back-office web et le serveur MCP
//! d'administration (`tilo-mcp`) : une seule implémentation de l'écriture par le service commun
//! `DepotPg::importer_catalogue` (ajout seul, JET `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE`,
//! LEG-INALT-01, TECH-JET-01), des propositions de paramètres fiscaux (double validation,
//! REF § 1.5) et de la publication (`REFERENTIEL_PUBLIE` doublement signé). Les montants sont
//! formatés en Rust.

use std::collections::BTreeMap;

use laravel::model::create;
use serde::Serialize;
use tilo_domain::fuseau::Fuseau;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::edition::derniere_version;
use tilo_referentiel::modele::{Contenu, ContenuArticle, Domaine, PeriodePrix, ValeurPromotion};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::catalogue::{
    ApercuCatalogue, BilanImport, ConditionsImport, MandatValidation, PublicationCatalogue,
    ValidationFiscale, VersionAttendue,
};

use crate::models::{Compte, DecisionProposition, Proposition};
use crate::services::edition::{self, EtatPromotion, References};
use crate::services::format;
use crate::services::politique_fiscale::{POLITIQUE_V, PolitiqueValidation};
use crate::services::programmation::en_vigueur;
use crate::services::registre::{Registre, maintenant};

/// Motif d'un refus à montrer à la personne ; les autres erreurs restent techniques.
pub fn motif_refus(e: ErreurDepot) -> laravel::Result<String> {
    match e {
        ErreurDepot::Referentiel(motif) => Ok(motif),
        ErreurDepot::VersionPerimee { .. } => Ok(MODIFIE_ENTRE_TEMPS.to_owned()),
        ErreurDepot::PropositionDecidee { decision, .. } => Ok(format!(
            "une proposition a déjà été {} : rechargez la page",
            if decision == "VALIDEE" {
                "acceptée"
            } else {
                "refusée"
            }
        )),
        e => Err(e.into()),
    }
}

/// Quelqu'un d'autre a enregistré depuis l'affichage du formulaire.
pub const MODIFIE_ENTRE_TEMPS: &str =
    "modifié entre-temps par quelqu'un d'autre : rechargez la page avant de recommencer";

/// Écrit des versions non fiscales par le service commun ; `Err(motif)` pour un refus. Chaque
/// objet doit être encore à la version dont les nouvelles partent, contrôlée sous verrou : deux
/// modifications simultanées ne s'écrasent pas. `auteur` (compte, rôle, origine `BACKOFFICE` ou
/// `MCP:<compte>`, second facteur) est inscrit au JET (LEG-INALT-02).
pub async fn ecrire(
    registre: &Registre,
    versions: &[VersionScellee],
    auteur: &AuteurAction,
) -> laravel::Result<Result<BilanImport, String>> {
    let mut premieres: BTreeMap<(Domaine, &str), u32> = BTreeMap::new();
    for v in versions {
        let n = premieres
            .entry((v.version.domaine(), v.version.id.as_str()))
            .or_insert(v.version.version);
        *n = (*n).min(v.version.version);
    }
    let attendues: Vec<VersionAttendue> = premieres
        .into_iter()
        .map(|((domaine, id), premiere)| VersionAttendue {
            domaine,
            id: id.to_owned(),
            version: premiere.saturating_sub(1),
        })
        .collect();
    inscrire(registre, versions, auteur, &attendues).await
}

async fn inscrire(
    registre: &Registre,
    versions: &[VersionScellee],
    auteur: &AuteurAction,
    attendues: &[VersionAttendue],
) -> laravel::Result<Result<BilanImport, String>> {
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    let conditions = ConditionsImport {
        attendues,
        ..ConditionsImport::default()
    };
    match registre
        .depot()
        .importer_catalogue_sous_conditions(
            serveur,
            versions,
            auteur,
            ValidationFiscale::Validateurs(&[]),
            conditions,
            maintenant()?,
        )
        .await
    {
        Ok(b) => Ok(Ok(b)),
        Err(e) => motif_refus(e).map(Err),
    }
}

/// Publie le jeu courant (périmètre `POSTE`) ; `Err(motif)` pour un refus (jeu incohérent).
/// `auteur` est inscrit dans le JET `REFERENTIEL_PUBLIE` (LEG-INALT-02).
pub async fn publier(
    registre: &Registre,
    auteur: &AuteurAction,
) -> laravel::Result<Result<PublicationCatalogue, String>> {
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    match registre
        .depot()
        .publier_catalogue(serveur, "POSTE", maintenant()?, None, auteur)
        .await
    {
        Ok(p) => Ok(Ok(p)),
        Err(e) => motif_refus(e).map(Err),
    }
}

/// Publie le jeu d'un établissement explicite (`etablissement`, code `[A-Z0-9]{1,16}`) dans la
/// chaîne serveur `serveur` de cet établissement (`SRV-<etablissement>` : c'est la seule source
/// de publication que ses postes acceptent, schema-catalogue-prix § 6.4). Un motif de refus du
/// référentiel est rendu en `Err` interne.
pub async fn publier_pour(
    registre: &Registre,
    serveur: &tilo_store_pg::ChaineServeur,
    auteur: &AuteurAction,
    etablissement: &str,
) -> laravel::Result<Result<PublicationCatalogue, String>> {
    registre.depot().enroler_serveur(serveur).await?;
    match registre
        .depot()
        .publier_catalogue_etablissement(
            serveur,
            etablissement,
            "POSTE",
            maintenant()?,
            None,
            auteur,
        )
        .await
    {
        Ok(p) => Ok(Ok(p)),
        Err(e) => motif_refus(e).map(Err),
    }
}

/// Enregistre une proposition de paramètre fiscal (versions figées, empreinte SHA-512) ; rien
/// n'est écrit au registre fiscal avant la validation par un autre compte (REF § 1.5).
pub async fn proposer(
    compte_id: u64,
    auteur: &str,
    nature: &str,
    lot: Option<&str>,
    versions: &[VersionScellee],
    tout: &[VersionScellee],
) -> laravel::Result<Result<u64, String>> {
    let lot = lot
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.chars().take(120).collect::<String>());
    let (json, empreinte) = match edition::figer(versions) {
        Ok(f) => f,
        Err(e) => return Ok(Err(e.0)),
    };
    let resume = resume_versions(versions, tout);
    let p = create!(Proposition {
        compte_id,
        auteur,
        nature,
        lot: lot.as_deref(),
        resume: &resume,
        versions: &json,
        empreinte: &empreinte,
    })
    .await?;
    Ok(Ok(p.id))
}

/// Versions citées au plus dans le résumé d'une proposition.
const RESUME_MAX: usize = 40;

/// Résumé lisible de versions proposées. Les données fiscales viennent en premier : ce sont elles
/// que le second gestionnaire valide.
fn resume_versions(versions: &[VersionScellee], tout: &[VersionScellee]) -> String {
    let mut citees: Vec<&VersionScellee> = versions.iter().collect();
    citees.sort_by_key(|v| !v.version.domaine().est_fiscal());
    let mut resume = citees
        .iter()
        .take(RESUME_MAX)
        .map(|v| {
            format!(
                "{} (v{}, effet {})",
                edition::libelle(tout, &v.version),
                v.version.version,
                v.version.effet
            )
        })
        .collect::<Vec<_>>()
        .join(" ; ");
    let reste = versions.len().saturating_sub(RESUME_MAX);
    if reste > 0 {
        let fiscales = versions
            .iter()
            .filter(|v| v.version.domaine().est_fiscal())
            .count();
        resume.push_str(&format!(
            " ; et {reste} autre(s) version(s), sur {} dont {fiscales} fiscale(s)",
            versions.len()
        ));
    }
    resume
}

/// Issue d'un import de fichier.
#[derive(Clone, Debug)]
pub enum IssueImport {
    /// Versions écrites (aucune donnée fiscale nouvelle).
    Ecrit(BilanImport),
    /// Le fichier contient des données fiscales nouvelles : proposition à valider par un autre
    /// gestionnaire, rien n'est écrit.
    Propose(u64),
}

/// Importe un fichier de catalogue. Sans donnée fiscale nouvelle, il est écrit aussitôt ; sinon
/// le fichier entier devient une proposition (nature `FICHIER`), que valide un autre compte dans
/// sa propre session, avec son second facteur (double validation, REF § 1.5, D-REF-06).
pub async fn importer_fichier(
    registre: &Registre,
    compte_id: u64,
    auteur: &AuteurAction,
    versions: &[VersionScellee],
) -> laravel::Result<Result<IssueImport, String>> {
    let connues = registre
        .depot()
        .versions_catalogue_completes()
        .await
        .map_err(crate::services::registre::ErreurRegistre::from)?;
    let empreintes: BTreeMap<(&str, &str, u32), _> = connues
        .iter()
        .map(|v| {
            let cle = (
                v.version.domaine().code(),
                v.version.id.as_str(),
                v.version.version,
            );
            (cle, v.hash)
        })
        .collect();
    let mut fiscal = false;
    let mut a_ecrire = Vec::with_capacity(versions.len());
    let mut deja_presentes = 0_usize;
    for v in versions {
        let cle = (
            v.version.domaine().code(),
            v.version.id.as_str(),
            v.version.version,
        );
        match empreintes.get(&cle) {
            Some(h) if *h == v.hash => deja_presentes = deja_presentes.saturating_add(1),
            Some(_) => {
                return Ok(Err(format!(
                    "{} {} v{} déjà publiée avec un autre contenu : créer une nouvelle version \
                     (ajout seul, LEG-INALT-01)",
                    cle.0, cle.1, cle.2
                )));
            }
            None => {
                fiscal = fiscal || v.version.domaine().est_fiscal();
                a_ecrire.push(v.clone());
            }
        }
    }
    if fiscal {
        let (_, empreinte) = match edition::figer(versions) {
            Ok(f) => f,
            Err(e) => return Ok(Err(e.0)),
        };
        let lot = format!(
            "Import de fichier {}",
            empreinte.chars().take(12).collect::<String>()
        );
        let mut tout = connues;
        tout.extend(versions.iter().cloned());
        return Ok(proposer(
            compte_id,
            &auteur.compte,
            "FICHIER",
            Some(&lot),
            versions,
            &tout,
        )
        .await?
        .map(IssueImport::Propose));
    }
    Ok(inscrire(registre, &a_ecrire, auteur, &[])
        .await?
        .map(|mut b| {
            b.deja_presentes = b.deja_presentes.saturating_add(deja_presentes);
            IssueImport::Ecrit(b)
        }))
}

/// Période de prix affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VuePeriode {
    /// Liste.
    pub liste: String,
    /// Palier.
    pub palier: String,
    /// Début.
    pub debut: String,
    /// Fin exclue.
    pub fin: Option<String>,
    /// Montant formaté.
    pub montant: String,
}

/// Version historique.
#[derive(Clone, Debug, Serialize)]
pub struct VueVersion {
    /// Numéro.
    pub version: u32,
    /// Valide depuis.
    pub valide_depuis: String,
    /// Effet.
    pub effet: String,
    /// Empreinte (début).
    pub empreinte: String,
}

/// Changement programmé d'un article.
#[derive(Clone, Debug, Serialize)]
pub struct VueProgramme {
    /// Version.
    pub version: u32,
    /// Date d'application.
    pub depuis: String,
    /// Champs changés : libellé, valeur avant, valeur après.
    pub changements: Vec<(String, String, String)>,
}

/// Fiche d'un article : version en vigueur, changements programmés, périodes de prix, historique.
#[derive(Clone, Debug, Serialize)]
pub struct FicheArticle {
    /// Contenu de la version en vigueur au jour demandé (avec `id`, `version`, `effet`, et
    /// `derniere` : le plus grand numéro inscrit).
    pub article: serde_json::Value,
    /// Changements programmés après ce jour.
    pub programmes: Vec<VueProgramme>,
    /// Périodes de prix de chaque série, en vigueur et programmées.
    pub prix: Vec<VuePeriode>,
    /// Versions, de la plus récente à la plus ancienne.
    pub historique: Vec<VueVersion>,
}

/// Champs lisibles d'un article, dans l'ordre du formulaire.
fn champs_article(a: &ContenuArticle, references: &References) -> Vec<(&'static str, String)> {
    let nommer = |liste: &[edition::Choix], id: &str| {
        liste
            .iter()
            .find(|c| c.valeur == id)
            .map_or_else(|| id.to_owned(), |c| c.libelle.clone())
    };
    let code = |v: serde_json::Result<serde_json::Value>| {
        v.ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    let oui = |b: bool| if b { "oui" } else { "non" }.to_owned();
    let ou = |v: String, vide: &str| if v.is_empty() { vide.to_owned() } else { v };
    vec![
        ("Libellé", a.libelle.clone()),
        (
            "Libellé du ticket",
            ou(a.libelle_ticket.clone().unwrap_or_default(), "aucun"),
        ),
        ("Catégorie", nommer(&references.categories, &a.categorie)),
        (
            "Classe fiscale",
            nommer(&references.classes, &a.classe_fiscale),
        ),
        ("Nature", code(serde_json::to_value(a.nature))),
        (
            "Nature d'opération",
            code(serde_json::to_value(a.nature_operation)),
        ),
        ("Unité", code(serde_json::to_value(a.unite))),
        (
            "Mode de quantité",
            code(serde_json::to_value(a.mode_quantite)),
        ),
        ("Codes-barres", ou(a.codes_barres.join(" "), "aucun")),
        ("Établissements", ou(a.etablissements.join(" "), "tous")),
        ("Prix libre", oui(a.prix_libre)),
        ("Actif", oui(a.actif)),
    ]
}

/// Minuit à Paris du jour `AAAA-MM-JJ`, en RFC 3339.
fn minuit(jour: &str) -> Option<String> {
    let midi = tilo_referentiel::modele::instant_ms(&format!("{jour}T12:00:00.000Z")).ok()?;
    let ms = Fuseau::Paris.instant_mural(Fuseau::Paris.jour_local(midi)?, 0);
    Some(Horodatage::depuis_ms_unix(ms).ok()?.en_rfc3339())
}

/// Périodes d'une série de prix, celles de la version en vigueur le jour `jour` puis celles des
/// versions programmées, chacune bornée à la durée où sa version s'applique (TECH-CAT-04).
#[must_use]
pub fn periodes_prix(versions: &[VersionScellee], serie: &str, jour: &str) -> Vec<PeriodePrix> {
    let Some((courante, futures)) = en_vigueur(versions, Domaine::Prix, serie, jour) else {
        return Vec::new();
    };
    let bornes: Vec<Option<String>> = futures.iter().map(|f| minuit(&f.depuis)).collect();
    let etapes = std::iter::once((courante, None))
        .chain(
            futures
                .iter()
                .map(|f| f.version)
                .zip(bornes.iter().cloned()),
        )
        .zip(bornes.iter().cloned().chain(std::iter::once(None)));
    let mut periodes: Vec<PeriodePrix> = Vec::new();
    for ((version, depuis), jusqu_a) in etapes {
        let Contenu::Prix(p) = &version.version.contenu else {
            continue;
        };
        for periode in &p.periodes {
            let mut periode = periode.clone();
            if let Some(d) = &depuis {
                periode.debut = periode.debut.max(d.clone());
            }
            if let Some(j) = &jusqu_a {
                periode.fin = Some(periode.fin.map_or_else(|| j.clone(), |f| f.min(j.clone())));
            }
            if periode.fin.as_ref().is_some_and(|f| *f <= periode.debut) {
                continue;
            }
            // Même prix de part et d'autre d'un changement de version : une seule période.
            match periodes.iter_mut().find(|q| {
                q.palier_milli == periode.palier_milli
                    && q.montant == periode.montant
                    && q.fin.as_ref() == Some(&periode.debut)
            }) {
                Some(q) => q.fin = periode.fin,
                None => periodes.push(periode),
            }
        }
    }
    periodes
}

/// Construit la fiche d'un article au jour `jour` (`None` : article inconnu). La version affichée
/// est celle qui s'applique ce jour-là, jamais un changement encore à venir (TECH-CAT-04).
#[must_use]
pub fn fiche_article(
    versions: &[VersionScellee],
    references: &References,
    id: &str,
    jour: &str,
) -> Option<FicheArticle> {
    let derniere = derniere_version(versions, Domaine::Article, id)?;
    let (courante, futures) = en_vigueur(versions, Domaine::Article, id, jour)?;
    let mut article = serde_json::to_value(&courante.version.contenu)
        .ok()?
        .get("article")
        .cloned()
        .unwrap_or_default();
    if let Some(objet) = article.as_object_mut() {
        objet.insert("id".to_owned(), serde_json::json!(id));
        for (cle, valeur) in [
            ("version", serde_json::json!(courante.version.version)),
            ("effet", serde_json::json!(courante.version.effet)),
            ("derniere", serde_json::json!(derniere.version.version)),
        ] {
            objet.insert(cle.to_owned(), valeur);
        }
    }
    let mut programmes = Vec::with_capacity(futures.len());
    let mut precedente = courante;
    for f in futures {
        if let (Contenu::Article(a), Contenu::Article(b)) =
            (&precedente.version.contenu, &f.version.version.contenu)
        {
            programmes.push(VueProgramme {
                version: f.version.version.version,
                depuis: f.depuis,
                changements: champs_article(a, references)
                    .into_iter()
                    .zip(champs_article(b, references))
                    .filter(|((_, avant), (_, apres))| avant != apres)
                    .map(|((nom, avant), (_, apres))| (nom.to_owned(), avant, apres))
                    .collect(),
            });
        }
        precedente = f.version;
    }
    let nom_liste = |l: &str| {
        references
            .listes
            .iter()
            .find(|c| c.valeur == l)
            .map_or_else(|| l.to_owned(), |c| c.libelle.clone())
    };
    let mut prix = Vec::new();
    let mut series: Vec<&VersionScellee> = versions
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == id))
        .collect();
    series.sort_by_key(|v| (v.version.id.clone(), core::cmp::Reverse(v.version.version)));
    series.dedup_by(|a, b| a.version.id == b.version.id);
    for s in series {
        if let Contenu::Prix(p) = &s.version.contenu {
            for periode in periodes_prix(versions, &s.version.id, jour) {
                prix.push(VuePeriode {
                    liste: nom_liste(&p.liste),
                    palier: format::quantite(periode.palier_milli),
                    debut: periode.debut.clone(),
                    fin: periode.fin.clone(),
                    montant: format::montant(periode.montant),
                });
            }
        }
    }
    let mut historique: Vec<VueVersion> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::Article && v.version.id == id)
        .map(|v| VueVersion {
            version: v.version.version,
            valide_depuis: v.version.valide_depuis.clone(),
            effet: v.version.effet.clone(),
            empreinte: v.hash.en_hex().chars().take(16).collect(),
        })
        .collect();
    historique.sort_by_key(|v| core::cmp::Reverse(v.version));
    Some(FicheArticle {
        article,
        programmes,
        prix,
        historique,
    })
}

/// Promotion affichée (dernière version).
#[derive(Clone, Debug, Serialize)]
pub struct VuePromotion {
    /// Clé (UUID).
    pub id: String,
    /// Version.
    pub version: u32,
    /// Où elle en est.
    pub etat: EtatPromotion,
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Valeur lisible.
    pub valeur: String,
    /// Type de valeur (`REMISE_POURCENT`…).
    pub type_valeur: String,
    /// Valeur à corriger, comme on la saisit (« 12,50 »).
    pub valeur_saisie: String,
    /// Début.
    pub debut: String,
    /// Fin.
    pub fin: Option<String>,
    /// Établissements.
    pub etablissements: Vec<String>,
    /// Articles visés nommément (UUID).
    pub articles: Vec<String>,
    /// Quantité minimale (« 2 »).
    pub quantite_min: String,
    /// Cumulable.
    pub cumulable: bool,
    /// Priorité.
    pub priorite: i32,
    /// Annonce de réduction.
    pub annonce_reduction: bool,
    /// Prix de référence (article, montant formaté).
    pub prix_reference: Vec<(String, String)>,
}

/// Entier à `decimales` décimales → texte de saisie (« 12,50 »).
fn saisie_fixe(valeur: i64, decimales: u32) -> String {
    let echelle = 10_i64.saturating_pow(decimales);
    let largeur = usize::try_from(decimales).unwrap_or_default();
    let (entier, reste) = (
        valeur.checked_div(echelle).unwrap_or_default(),
        valeur.checked_rem(echelle).unwrap_or_default(),
    );
    if reste == 0 {
        entier.to_string()
    } else {
        format!("{entier},{reste:0largeur$}")
    }
}

/// Promotions du catalogue, une ligne chacune : en cours et à venir d'abord.
pub fn promotions(
    versions: &[VersionScellee],
    references: &References,
    maintenant_ms: i64,
) -> Result<Vec<VuePromotion>, edition::ErreurSaisie> {
    let nom_article = |a: &str| {
        references
            .articles
            .iter()
            .find(|c| c.valeur == a)
            .map_or_else(|| a.to_owned(), |c| c.libelle.clone())
    };
    let mut vues = Vec::new();
    for v in versions {
        let Contenu::ReglePrix(r) = &v.version.contenu else {
            continue;
        };
        if derniere_version(versions, Domaine::ReglePrix, &v.version.id)
            .is_none_or(|d| d.version.version != v.version.version)
        {
            continue;
        }
        let (type_valeur, valeur_saisie, valeur) = match &r.valeur {
            ValeurPromotion::PrixFixe(m) => (
                "PRIX_FIXE",
                saisie_fixe(*m, 2),
                format!("prix fixe {}", format::montant(*m)),
            ),
            ValeurPromotion::RemisePourcent(bp) => (
                "REMISE_POURCENT",
                saisie_fixe(i64::from(*bp), 2),
                format!("remise {}", format::taux(u32::from(*bp))),
            ),
            ValeurPromotion::RemiseMontant(m) => (
                "REMISE_MONTANT",
                saisie_fixe(*m, 2),
                format!("remise {}", format::montant(*m)),
            ),
        };
        vues.push(VuePromotion {
            id: v.version.id.clone(),
            version: v.version.version,
            etat: edition::etat_promotion(r, maintenant_ms)?,
            code: r.code.clone(),
            libelle: r.libelle.clone(),
            valeur,
            type_valeur: type_valeur.to_owned(),
            valeur_saisie,
            debut: r.debut.clone(),
            fin: r.fin.clone(),
            etablissements: r.etablissements.clone(),
            articles: edition::articles_cibles(r),
            quantite_min: saisie_fixe(r.quantite_min_milli, 3),
            cumulable: r.cumulable,
            priorite: r.priorite,
            annonce_reduction: r.annonce_reduction,
            prix_reference: r
                .prix_reference
                .iter()
                .map(|p| (nom_article(&p.article), format::montant(p.montant)))
                .collect(),
        });
    }
    vues.sort_by_key(|p| {
        let close = matches!(p.etat, EtatPromotion::Terminee | EtatPromotion::Annulee);
        (close, p.debut.clone(), p.code.clone())
    });
    Ok(vues)
}

/// Bascule affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueBascule {
    /// Objet.
    pub objet: String,
    /// Version.
    pub version: u32,
    /// Effet.
    pub effet: String,
}

/// Vue de l'aperçu du jeu que publierait la publication (lecture seule).
#[must_use]
pub fn apercu(versions: &[VersionScellee], a: &ApercuCatalogue, etab: &str) -> serde_json::Value {
    let nommer = |domaine: &str, id: &str, numero: u32| {
        versions
            .iter()
            .find(|v| {
                v.version.domaine().code() == domaine
                    && v.version.id == id
                    && v.version.version == numero
            })
            .map_or_else(
                || format!("{domaine} {id}"),
                |v| edition::libelle(versions, &v.version),
            )
    };
    let nouvelles: Vec<VueBascule> = a
        .nouvelles
        .iter()
        .map(|(d, id, n)| {
            let effet = versions
                .iter()
                .find(|v| v.version.id == *id && v.version.version == *n)
                .map(|v| v.version.effet.clone())
                .unwrap_or_default();
            VueBascule {
                objet: nommer(d, id, *n),
                version: *n,
                effet,
            }
        })
        .collect();
    let bascules: Vec<VueBascule> = a
        .bascules
        .iter()
        .map(|b| VueBascule {
            objet: nommer(&b.domaine, &b.objet_id, b.version),
            version: b.version,
            effet: b.effet.clone(),
        })
        .collect();
    serde_json::json!({
        "jeu": a.jeu_hash.en_hex().chars().take(16).collect::<String>(),
        "identique": a.identique,
        "nb_versions": a.nb_versions,
        "nouvelles": nouvelles,
        "bascules": bascules,
        "nb_bascules": a.nb_bascules,
        "erreur": a.coherence.clone().err(),
        "etablissement": etab,
    })
}

/// Proposition affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueProposition {
    /// Clé.
    pub id: u64,
    /// Auteur.
    pub auteur: String,
    /// Nature.
    pub nature: String,
    /// Résumé.
    pub resume: String,
    /// Empreinte (début).
    pub empreinte: String,
    /// Date.
    pub creee: String,
    /// Décision (`VALIDEE`, `REFUSEE`) ou `None` (en attente).
    pub decision: Option<String>,
    /// Validateur.
    pub validateur: Option<String>,
    /// Motif ou bilan.
    pub motif: Option<String>,
    /// Le compte `compte_id` peut décider (autre compte, proposition en attente).
    pub peut_decider: bool,
}

/// Propositions décidées gardées à l'affichage.
const HISTORIQUE_MAX: usize = 100;

/// Toutes les propositions en attente et les [`HISTORIQUE_MAX`] dernières décidées, de la plus
/// récente à la plus ancienne. Une décision inscrite au registre et absente d'ici (service arrêté
/// entre les deux écritures) est d'abord recopiée.
async fn en_attente_et_recentes(
    registre: &Registre,
) -> laravel::Result<Vec<(Proposition, Option<DecisionProposition>)>> {
    let mut decisions: BTreeMap<u64, DecisionProposition> = DecisionProposition::query()
        .get()
        .await?
        .into_iter()
        .map(|d| (d.proposition_id, d))
        .collect();
    let toutes = Proposition::query()
        .order_by(Proposition::id.desc())
        .get()
        .await?;
    let mut sortie = Vec::new();
    let mut decidees = 0_usize;
    for p in toutes {
        let decision = match decisions.remove(&p.id) {
            Some(d) => Some(d),
            None => recopier_decision(registre, &p).await?,
        };
        if decision.is_some() {
            decidees = decidees.saturating_add(1);
        }
        if decision.is_none() || decidees <= HISTORIQUE_MAX {
            sortie.push((p, decision));
        }
    }
    Ok(sortie)
}

/// Référence d'une proposition au registre : l'empreinte évite qu'un identifiant réutilisé après
/// une réinstallation passe pour déjà décidé.
fn reference(p: &Proposition) -> String {
    format!("{}:{}", p.id, p.empreinte)
}

/// Recopie ici la décision inscrite au registre, qui fait foi ; `None` : pas encore décidée.
async fn recopier_decision(
    registre: &Registre,
    p: &Proposition,
) -> laravel::Result<Option<DecisionProposition>> {
    let Some(d) = registre.depot().decision_proposition(&reference(p)).await? else {
        return Ok(None);
    };
    let agent = d.auteur.starts_with("MCP:");
    let identifiant = d.auteur.trim_start_matches("MCP:");
    let compte = Compte::query()
        .filter(Compte::identifiant.eq(identifiant))
        .first()
        .await?;
    let vers_i64 = |s: u64| i64::try_from(s).ok();
    let (source, premier, dernier) = match d.jets {
        Some((s, p, d)) => (Some(s), vers_i64(p), vers_i64(d)),
        None => (None, None, None),
    };
    let decision = create!(DecisionProposition {
        proposition_id: p.id,
        compte_id: compte.map_or(p.compte_id, |c| c.id),
        validateur: &d.auteur,
        decision: if d.validee { "VALIDEE" } else { "REFUSEE" },
        motif: Some(format!(
            "décision du {} relue au registre",
            d.decidee_le.en_rfc3339()
        )),
        mandat: Some(d.validee && agent),
        jet_source: source,
        jet_premier: premier,
        jet_dernier: dernier,
    })
    .await?;
    Ok(Some(decision))
}

/// Propositions en attente et dernières décidées, vues par le compte `compte_id`.
pub async fn propositions(
    registre: &Registre,
    compte_id: u64,
) -> laravel::Result<Vec<VueProposition>> {
    Ok(en_attente_et_recentes(registre)
        .await?
        .into_iter()
        .map(|(p, d)| {
            let d = d.as_ref();
            VueProposition {
                id: p.id,
                peut_decider: d.is_none() && p.compte_id != compte_id,
                auteur: p.auteur,
                nature: p.nature,
                resume: p.resume,
                empreinte: p.empreinte.chars().take(16).collect(),
                creee: p.created_at.to_string(),
                decision: d.map(|d| d.decision.clone()),
                validateur: d.map(|d| d.validateur.clone()),
                motif: d.and_then(|d| d.motif.clone()),
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------------------------
// Lots de propositions : une seule décision par opération cohérente (D-MCP-02)
// ---------------------------------------------------------------------------------------------

/// Libellé du lot d'une proposition : le lot nommé par son auteur, sinon « auteur, jour ».
#[must_use]
pub fn libelle_lot(p: &Proposition) -> String {
    match p.lot.as_deref().filter(|l| !l.trim().is_empty()) {
        Some(l) => l.to_owned(),
        None => {
            let jour: String = p.created_at.to_string().chars().take(10).collect();
            format!("Propositions du {jour}")
        }
    }
}

/// Clé de regroupement : même auteur et même lot.
#[must_use]
pub fn cle_lot(p: &Proposition) -> String {
    format!("{}|{}", p.auteur, libelle_lot(p))
}

fn nom_nature(nature: &str, n: usize) -> String {
    let pluriel = if n > 1 { "s" } else { "" };
    match nature {
        "CLASSE_FISCALE" => format!("{n} classe{pluriel} fiscale{pluriel}"),
        "TAUX_TVA" => format!("{n} taux"),
        "REGLE_TVA" => format!("{n} matrice{pluriel} de TVA"),
        "FICHIER" => format!("{n} fichier{pluriel}"),
        autre => format!("{n} {autre}"),
    }
}

/// Résumé d'un lot par nature (« 3 taux, 5 classes fiscales, 1 matrice de TVA »).
#[must_use]
pub fn resume_lot(propositions: &[&Proposition]) -> String {
    let mut natures: Vec<(String, usize)> = Vec::new();
    for p in propositions {
        match natures.iter_mut().find(|(n, _)| *n == p.nature) {
            Some((_, c)) => *c = c.saturating_add(1),
            None => natures.push((p.nature.clone(), 1)),
        }
    }
    natures
        .iter()
        .map(|(n, c)| nom_nature(n, *c))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Trace JET d'une décision (lien vers le journal).
#[derive(Clone, Debug, Serialize)]
pub struct VueTraceJet {
    /// Chaîne serveur.
    pub source: String,
    /// Premier JET.
    pub premier: i64,
    /// Dernier JET.
    pub dernier: i64,
}

/// Lot de propositions présenté pour une décision unique, ou entrée du journal des changements.
#[derive(Clone, Debug, Serialize)]
pub struct VueLot {
    /// Libellé (« TVA restauration »).
    pub libelle: String,
    /// Auteur (`MCP:<compte>` pour l'agent).
    pub auteur: String,
    /// Résumé par nature.
    pub resume: String,
    /// Détail lisible de chaque proposition.
    pub details: Vec<String>,
    /// Identifiants des propositions du lot.
    pub ids: Vec<u64>,
    /// Création de la première proposition.
    pub creee: String,
    /// `EN_ATTENTE`, `VALIDEE` ou `REFUSEE`.
    pub statut: String,
    /// Le compte courant peut décider (lot en attente proposé par un autre compte).
    pub peut_decider: bool,
    /// Auteur de la décision.
    pub decision_par: Option<String>,
    /// Date de la décision.
    pub decidee_le: Option<String>,
    /// Validation par mandat de l'agent.
    pub mandat: bool,
    /// Mention du mandat (JET).
    pub mention: Option<String>,
    /// Motif du refus ou bilan.
    pub motif: Option<String>,
    /// Trace JET de la validation.
    pub jet: Option<VueTraceJet>,
}

/// Lots en attente (tous) et journal des lots décidés (derniers), vus par le compte `compte_id`.
pub async fn lots(
    registre: &Registre,
    compte_id: u64,
) -> laravel::Result<(Vec<VueLot>, Vec<VueLot>)> {
    let liste = en_attente_et_recentes(registre).await?;
    let mut groupes: Vec<(String, Vec<&Proposition>, Option<&DecisionProposition>)> = Vec::new();
    for (p, d) in &liste {
        let d = d.as_ref();
        let cle = match d {
            None => format!("{}|EN_ATTENTE", cle_lot(p)),
            Some(d) => format!(
                "{}|{}|{}|{}",
                cle_lot(p),
                d.decision,
                d.validateur,
                d.jet_premier.unwrap_or_default()
            ),
        };
        match groupes.iter_mut().find(|(c, _, _)| *c == cle) {
            Some((_, ps, _)) => ps.push(p),
            None => groupes.push((cle, vec![p], d)),
        }
    }
    let mut en_attente = Vec::new();
    let mut journal = Vec::new();
    for (_, mut ps, d) in groupes {
        ps.sort_by_key(|p| p.id);
        let Some(premiere) = ps.first().copied() else {
            continue;
        };
        let mandat = d.and_then(|d| d.mandat).unwrap_or(false);
        let vue = VueLot {
            libelle: libelle_lot(premiere),
            auteur: premiere.auteur.clone(),
            resume: resume_lot(&ps),
            details: ps.iter().map(|p| p.resume.clone()).collect(),
            ids: ps.iter().map(|p| p.id).collect(),
            creee: premiere.created_at.to_string(),
            statut: d.map_or_else(|| "EN_ATTENTE".to_owned(), |d| d.decision.clone()),
            peut_decider: d.is_none() && ps.iter().all(|p| p.compte_id != compte_id),
            decision_par: d.map(|d| d.validateur.clone()),
            decidee_le: d.map(|d| d.created_at.to_string()),
            mandat,
            mention: mandat.then(|| tilo_store_pg::catalogue::MENTION_MANDAT.to_owned()),
            motif: d.and_then(|d| d.motif.clone()),
            jet: d.and_then(|d| {
                Some(VueTraceJet {
                    source: d.jet_source.clone()?,
                    premier: d.jet_premier?,
                    dernier: d.jet_dernier.or(d.jet_premier)?,
                })
            }),
        };
        if d.is_none() {
            en_attente.push(vue);
        } else {
            journal.push(vue);
        }
    }
    Ok((en_attente, journal))
}

/// Qui décide d'un lot.
#[derive(Clone, Debug)]
pub enum Decideur {
    /// Un humain du back-office, distinct de l'auteur (double validation, REF § 1.5).
    Humain {
        /// Compte.
        compte_id: u64,
        /// Identifiant (second validateur inscrit au JET).
        identifiant: String,
    },
    /// L'agent MCP, sur ses propres propositions, par mandat (politique `AGENT_MANDATE`).
    Mandat {
        /// Compte de service.
        compte_id: u64,
        /// Auteur `MCP:<compte>` (seul validateur inscrit).
        mandataire: String,
    },
}

impl Decideur {
    fn compte_id(&self) -> u64 {
        match self {
            Decideur::Humain { compte_id, .. } | Decideur::Mandat { compte_id, .. } => *compte_id,
        }
    }

    fn nom(&self) -> &str {
        match self {
            Decideur::Humain { identifiant, .. } => identifiant,
            Decideur::Mandat { mandataire, .. } => mandataire,
        }
    }
}

/// Bilan de la validation d'un lot.
#[derive(Clone, Debug, Serialize)]
pub struct BilanLot {
    /// Propositions validées.
    pub propositions: Vec<u64>,
    /// Versions inscrites.
    pub inserees: usize,
    /// Versions déjà présentes.
    pub deja_presentes: usize,
    /// Trace JET (`PARAM_FISCAL_MODIFIE`).
    pub jet: Option<VueTraceJet>,
    /// Validation par mandat.
    pub mandat: bool,
}

/// Propositions en attente parmi `ids` ; `Err(motif)` si l'une est inconnue ou décidée.
pub async fn en_attente(
    registre: &Registre,
    ids: &[u64],
) -> laravel::Result<Result<Vec<Proposition>, String>> {
    let mut sortie = Vec::new();
    for id in ids {
        let Some(p) = Proposition::query()
            .filter(Proposition::id.eq(*id))
            .first()
            .await?
        else {
            return Ok(Err(format!("proposition {id} inconnue")));
        };
        if DecisionProposition::query()
            .filter(DecisionProposition::proposition_id.eq(*id))
            .exists()
            .await?
            || recopier_decision(registre, &p).await?.is_some()
        {
            return Ok(Err(format!("proposition {id} déjà décidée")));
        }
        if !sortie.iter().any(|q: &Proposition| q.id == p.id) {
            sortie.push(p);
        }
    }
    sortie.sort_by_key(|p| p.id);
    Ok(Ok(sortie))
}

/// Valide un lot en **une** écriture (une transaction, ajout seul, un JET
/// `PARAM_FISCAL_MODIFIE` par version, une décision par proposition), puis recopie les décisions
/// ici pour l'affichage : un refus simultané ne peut plus contredire l'écriture (TECH-CAT-04).
/// Humain : auteur unique et distinct du décideur (validateurs : auteur puis décideur).
/// Mandat : propositions du seul compte de service, JET avec la mention du mandat et
/// l'empreinte de chaque proposition (D-MCP-02). `Err(motif)` : rien n'est écrit.
// F-SEC-06 : Double validation des paramètres fiscaux.
pub async fn valider_lot(
    registre: &Registre,
    propositions: &[Proposition],
    decideur: &Decideur,
    auteur: &AuteurAction,
) -> laravel::Result<Result<BilanLot, String>> {
    let Some(premiere) = propositions.first() else {
        return Ok(Err("aucune proposition en attente".to_owned()));
    };
    let mut versions = Vec::new();
    let mut empreintes = BTreeMap::new();
    for p in propositions {
        match decideur {
            Decideur::Humain { compte_id, .. } => {
                if p.compte_id == *compte_id {
                    return Ok(Err(format!(
                        "double validation : l'auteur ne peut pas valider sa propre proposition \
                         ({})",
                        p.id
                    )));
                }
                if p.auteur != premiere.auteur {
                    return Ok(Err(
                        "un lot ne réunit que les propositions d'un même auteur".to_owned(),
                    ));
                }
            }
            Decideur::Mandat {
                compte_id,
                mandataire,
            } => {
                // Même compte ne suffit pas : une proposition que la personne a saisie elle-même
                // au back-office attend un autre humain.
                if p.compte_id != *compte_id || p.auteur != *mandataire {
                    return Ok(Err(format!(
                        "proposition {} d'un autre auteur : le mandat ne couvre que les \
                         propositions de l'agent (validation humaine au back-office)",
                        p.id
                    )));
                }
            }
        }
        let vs = match edition::relire(&p.versions, &p.empreinte) {
            Ok(v) => v,
            Err(e) => return Ok(Err(format!("proposition {} : {}", p.id, e.0))),
        };
        for v in &vs {
            empreintes.insert(v.hash.en_hex(), p.empreinte.clone());
        }
        versions.extend(vs);
    }
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    let validateurs = vec![premiere.auteur.clone(), decideur.nom().to_owned()];
    let mandat = match decideur {
        Decideur::Mandat { mandataire, .. } => Some(MandatValidation {
            mandataire: mandataire.clone(),
            politique: PolitiqueValidation::AgentMandate.code().to_owned(),
            politique_v: POLITIQUE_V,
            empreintes_proposition: empreintes,
        }),
        Decideur::Humain { .. } => None,
    };
    let validation = match &mandat {
        Some(m) => ValidationFiscale::Mandat(m),
        None => ValidationFiscale::Validateurs(&validateurs),
    };
    let references: Vec<String> = propositions.iter().map(reference).collect();
    let conditions = ConditionsImport {
        propositions: &references,
        ..ConditionsImport::default()
    };
    let bilan = match registre
        .depot()
        .importer_catalogue_sous_conditions(
            serveur,
            &versions,
            auteur,
            validation,
            conditions,
            maintenant()?,
        )
        .await
    {
        Ok(b) => b,
        Err(e) => return motif_refus(e).map(Err),
    };
    let source = serveur.source_id().as_str().to_owned();
    let vers_i64 = |s: Option<u64>| s.and_then(|s| i64::try_from(s).ok());
    let (premier, dernier) = (vers_i64(bilan.jet_premier), vers_i64(bilan.jet_dernier));
    let mut texte = format!(
        "{} version(s) inscrite(s), {} déjà présente(s)",
        bilan.inserees, bilan.deja_presentes
    );
    if mandat.is_some() {
        texte.push_str(" ; ");
        texte.push_str(tilo_store_pg::catalogue::MENTION_MANDAT);
    }
    for p in propositions {
        create!(DecisionProposition {
            proposition_id: p.id,
            compte_id: decideur.compte_id(),
            validateur: decideur.nom(),
            decision: "VALIDEE",
            motif: Some(texte.clone()),
            mandat: Some(mandat.is_some()),
            jet_source: premier.map(|_| source.clone()),
            jet_premier: premier,
            jet_dernier: dernier,
        })
        .await?;
    }
    tracing::info!(
        decideur = decideur.nom(),
        propositions = propositions.len(),
        inserees = bilan.inserees,
        mandat = mandat.is_some(),
        "lot de propositions fiscales validé"
    );
    Ok(Ok(BilanLot {
        propositions: propositions.iter().map(|p| p.id).collect(),
        inserees: bilan.inserees,
        deja_presentes: bilan.deja_presentes,
        jet: premier.map(|premier| VueTraceJet {
            source,
            premier,
            dernier: dernier.unwrap_or(premier),
        }),
        mandat: mandat.is_some(),
    }))
}

/// Refuse un lot : une décision par proposition, inscrite d'abord au registre où elle exclut une
/// acceptation simultanée ; aucune version n'est écrite. `Err(motif)` si l'une est déjà décidée.
pub async fn refuser_lot(
    registre: &Registre,
    propositions: &[Proposition],
    auteur: &AuteurAction,
    compte_id: u64,
    decideur: &str,
    motif: &str,
) -> laravel::Result<Result<(), String>> {
    let references: Vec<String> = propositions.iter().map(reference).collect();
    if let Err(e) = registre
        .depot()
        .refuser_propositions(&references, auteur, maintenant()?)
        .await
    {
        return motif_refus(e).map(Err);
    }
    for p in propositions {
        create!(DecisionProposition {
            proposition_id: p.id,
            compte_id,
            validateur: decideur,
            decision: "REFUSEE",
            motif: Some(motif.trim().to_owned()),
            mandat: None,
            jet_source: None,
            jet_premier: None,
            jet_dernier: None,
        })
        .await?;
    }
    Ok(Ok(()))
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Le café passe de 1,80 à 1,90 € le 1er mars 2027 par une version programmée : l'écran montre
    /// les deux prix, bout à bout, et non le seul prix à venir.
    #[test]
    fn un_prix_programme_ne_cache_pas_le_prix_en_cours() {
        let versions = tilo_referentiel::exemple::catalogue_test()
            .and_then(|f| f.versions_scellees())
            .unwrap();
        let cafe = versions
            .iter()
            .find(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == "CAFE"))
            .unwrap();
        let serie = versions
            .iter()
            .find(
                |v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == cafe.version.id),
            )
            .unwrap();
        let prix = |jour: &str| -> Vec<(i64, String, Option<String>)> {
            periodes_prix(&versions, &serie.version.id, jour)
                .into_iter()
                .map(|p| (p.montant, p.debut, p.fin))
                .collect()
        };
        let bascule = "2027-02-28T23:00:00.000Z".to_owned();
        let avant = prix("2026-12-22");
        assert_eq!(avant.len(), 2, "{avant:?}");
        assert_eq!((avant[0].0, &avant[0].2), (180, &Some(bascule.clone())));
        assert_eq!(avant[1], (190, bascule, None));
        assert_eq!(prix("2027-03-02").len(), 1);
    }
}
