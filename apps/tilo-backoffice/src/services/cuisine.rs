// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Réglages de la cuisine (F-RES-07, F-WEB-03), communs au back-office et au serveur MCP : temps
//! et capacités des postes, préparateurs, tâches d'avance. Paramètres non fiscaux ; chaque
//! écriture passe par `tilo-store-pg`, qui l'inscrit au JET (`PARAM_MODIFIE`, TECH-JET-01).
//! Le prénom d'un préparateur n'entre jamais dans le JET ni dans les journaux techniques.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use laravel::errors::Status;
use serde::Serialize;
use tilo_domain::restauration::POSTE_PAR_DEFAUT;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::temps::DateMetier;
use tilo_preparation::{CapacitePoste, ParametresPreparation, TempsPreparation};
use tilo_referentiel::modele::Contenu;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::preparation::{
    Preparateur, PreparateurEnregistre, TacheAvanceDefinie, TempsEnregistres, TempsPreparationLus,
};

use crate::services::edition::Choix;
use crate::services::format;
use crate::services::registre::{ErreurRegistre, Registre, maintenant};

/// Erreur d'un réglage de la cuisine.
#[derive(Debug, thiserror::Error, Status)]
pub enum ErreurCuisine {
    /// Saisie refusée : motif à montrer.
    #[error("{0}")]
    #[status(422)]
    Saisie(String),
    /// Registre indisponible ou en erreur.
    #[error(transparent)]
    #[status(503)]
    Registre(#[from] ErreurRegistre),
}

impl From<ErreurDepot> for ErreurCuisine {
    fn from(e: ErreurDepot) -> Self {
        match e {
            ErreurDepot::Preparation(motif) => ErreurCuisine::Saisie(motif),
            autre => ErreurCuisine::Registre(autre.into()),
        }
    }
}

fn refus(motif: impl Into<String>) -> ErreurCuisine {
    ErreurCuisine::Saisie(motif.into())
}

/// Poste de préparation du plan de salle, avec sa capacité et ses temps en vigueur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosteCuisine {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Capacité et temps en vigueur.
    pub capacite: CapacitePoste,
    /// `false` : valeurs par défaut, jamais réglées.
    pub parametre: bool,
}

/// Réglages courants d'un établissement.
#[derive(Clone, Debug)]
pub struct Reglages {
    /// Version enregistrée ; `None` : jamais réglés.
    pub enregistres: Option<TempsPreparationLus>,
    /// Réglages en vigueur (valeurs par défaut comprises).
    pub parametres: ParametresPreparation,
    /// Postes du plan de salle, dans son ordre.
    pub postes: Vec<PosteCuisine>,
}

impl Reglages {
    /// Version courante ; 0 : jamais réglés.
    #[must_use]
    pub fn version(&self) -> u32 {
        self.enregistres.as_ref().map_or(0, |e| e.version)
    }
}

/// Refuse un établissement que la chaîne serveur ne connaît pas (faute de frappe).
async fn exiger_etablissement(registre: &Registre, etab: &str) -> Result<(), ErreurCuisine> {
    let connus = registre.etablissements().await?;
    if connus.iter().any(|e| e == etab) {
        Ok(())
    } else {
        Err(refus(format!(
            "établissement {etab} inconnu (connus : {})",
            connus.join(", ")
        )))
    }
}

/// Temps, capacités et postes d'un établissement.
pub async fn reglages(registre: &Registre, etab: &str) -> Result<Reglages, ErreurCuisine> {
    let depot = registre.depot();
    let enregistres = depot.temps_preparation(etab).await?;
    let parametres = enregistres
        .as_ref()
        .map(|e| e.parametres.clone())
        .unwrap_or_default();
    let mut du_plan: Vec<(String, String)> = Vec::new();
    // Sans poste par défaut au plan, les lignes non routées vont à `CUISINE`.
    let mut repli = true;
    if let Some(plan) = depot.plan_salle(etab).await? {
        for p in plan.version.plan.postes_preparation {
            repli &= !p.defaut && p.code != POSTE_PAR_DEFAUT;
            du_plan.push((p.code, p.libelle));
        }
    }
    if repli {
        du_plan.push((POSTE_PAR_DEFAUT.to_owned(), "Cuisine".to_owned()));
    }
    let postes = du_plan
        .into_iter()
        .map(|(code, libelle)| {
            let regle = parametres.postes.get(&code).copied();
            PosteCuisine {
                code,
                libelle,
                capacite: regle.unwrap_or(CapacitePoste::PAR_DEFAUT),
                parametre: regle.is_some(),
            }
        })
        .collect();
    Ok(Reglages {
        enregistres,
        parametres,
        postes,
    })
}

/// Articles du catalogue : code et libellé de la dernière version, par libellé.
async fn articles(registre: &Registre) -> Result<Vec<Choix>, ErreurCuisine> {
    let versions = registre.depot().versions_catalogue_completes().await?;
    let mut derniers = BTreeMap::new();
    for v in &versions {
        if let Contenu::Article(a) = &v.version.contenu {
            let e = derniers
                .entry(a.code.clone())
                .or_insert((v.version.version, &a.libelle));
            if e.0 < v.version.version {
                *e = (v.version.version, &a.libelle);
            }
        }
    }
    let mut choix: Vec<Choix> = derniers
        .into_iter()
        .map(|(valeur, (_, libelle))| Choix {
            valeur,
            libelle: libelle.clone(),
        })
        .collect();
    choix.sort_by(|a, b| a.libelle.cmp(&b.libelle));
    Ok(choix)
}

/// Enregistre temps et capacités (remplacement complet). `version_vue` : version affichée au
/// moment de la saisie ; refusé si quelqu'un l'a changée depuis.
pub async fn definir_temps(
    registre: &Registre,
    etab: &str,
    parametres: &ParametresPreparation,
    version_vue: Option<u32>,
    auteur: &AuteurAction,
) -> Result<TempsEnregistres, ErreurCuisine> {
    let serveur = registre.serveur()?;
    exiger_etablissement(registre, etab).await?;
    let depot = registre.depot();
    if let Some(vue) = version_vue {
        let courante = depot
            .temps_preparation(etab)
            .await?
            .map_or(0, |t| t.version);
        if courante != vue {
            return Err(refus(
                "réglages modifiés entre-temps par quelqu'un d'autre : rechargez la page",
            ));
        }
    }
    if !parametres.articles.is_empty() {
        let connus: BTreeSet<String> = articles(registre)
            .await?
            .into_iter()
            .map(|a| a.valeur)
            .collect();
        if let Some(inconnu) = parametres.articles.keys().find(|c| !connus.contains(*c)) {
            return Err(refus(format!("article {inconnu} absent du catalogue")));
        }
    }
    depot.enroler_serveur(serveur).await?;
    Ok(depot
        .definir_temps_preparation(serveur, etab, parametres, auteur, maintenant()?)
        .await?)
}

/// Crée un préparateur.
pub async fn creer_preparateur(
    registre: &Registre,
    etab: &str,
    nom: &str,
    auteur: &AuteurAction,
) -> Result<PreparateurEnregistre, ErreurCuisine> {
    let serveur = registre.serveur()?;
    exiger_etablissement(registre, etab).await?;
    registre.depot().enroler_serveur(serveur).await?;
    Ok(registre
        .depot()
        .definir_preparateur(serveur, etab, None, nom, true, auteur, maintenant()?)
        .await?)
}

/// Modifie un préparateur ; `nom` ou `actif` absent : conservé.
pub async fn modifier_preparateur(
    registre: &Registre,
    etab: &str,
    id: &str,
    nom: Option<&str>,
    actif: Option<bool>,
    auteur: &AuteurAction,
) -> Result<PreparateurEnregistre, ErreurCuisine> {
    let serveur = registre.serveur()?;
    let depot = registre.depot();
    let courant = depot
        .preparateurs(etab)
        .await?
        .into_iter()
        .find(|p| p.preparateur_id == id)
        .ok_or_else(|| refus(format!("préparateur {id} inconnu")))?;
    let nom = nom
        .map(str::to_owned)
        .or(courant.nom)
        .ok_or_else(|| refus(format!("préparateur {id} effacé")))?;
    let actif = actif.unwrap_or(courant.actif);
    Ok(depot
        .definir_preparateur(serveur, etab, Some(id), &nom, actif, auteur, maintenant()?)
        .await?)
}

/// Efface un préparateur (définitif, RGPD) : son nom est supprimé, ses tâches restent.
pub async fn effacer_preparateur(
    registre: &Registre,
    etab: &str,
    id: &str,
    auteur: &AuteurAction,
) -> Result<PreparateurEnregistre, ErreurCuisine> {
    let serveur = registre.serveur()?;
    Ok(registre
        .depot()
        .effacer_preparateur(serveur, etab, id, auteur, maintenant()?)
        .await?)
}

/// Tâches d'avance encore prévues à partir de `date` (défaut : aujourd'hui, en temps universel :
/// une tâche de la veille peut rester listée peu après minuit).
pub async fn taches_avance(
    registre: &Registre,
    etab: &str,
    date: Option<DateMetier>,
) -> Result<Vec<TacheAvanceDefinie>, ErreurCuisine> {
    let date = match date {
        Some(d) => d,
        None => {
            let texte = maintenant()?.en_rfc3339();
            DateMetier::depuis_texte(texte.get(..10).unwrap_or_default())
                .map_err(|e| ErreurRegistre::Horloge(e.to_string()))?
        }
    };
    Ok(registre.depot().taches_avance_definies(etab, date).await?)
}

// ---------------------------------------------------------------------------------------------
// Durées saisies et affichées
// ---------------------------------------------------------------------------------------------

/// Durée saisie : minutes (`5`) ou minutes et secondes (`1:30`) ; vide : zéro.
pub fn duree(texte: &str) -> Result<u32, ErreurCuisine> {
    let texte = texte.trim();
    let entier = |t: &str| {
        t.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| t.parse::<u32>().ok())
            .flatten()
    };
    let secondes = match texte.split_once(':') {
        _ if texte.is_empty() => Some(0),
        None => entier(texte).and_then(|m| m.checked_mul(60)),
        Some((m, s)) => match (entier(m), entier(s).filter(|n| s.len() == 2 && *n < 60)) {
            (Some(m), Some(s)) => m.checked_mul(60).and_then(|m| m.checked_add(s)),
            _ => None,
        },
    };
    secondes.ok_or_else(|| {
        refus(format!(
            "durée « {texte} » : minutes (5) ou minutes et secondes (1:30)"
        ))
    })
}

/// Durée affichée, relue par [`duree`] : `300` → `5`, `90` → `1:30`.
#[must_use]
pub fn duree_texte(secondes: u32) -> String {
    match secondes % 60 {
        0 => (secondes / 60).to_string(),
        s => format!("{}:{s:02}", secondes / 60),
    }
}

/// Capacité saisie.
pub fn capacite(poste: &str, texte: &str) -> Result<u16, ErreurCuisine> {
    texte.trim().parse().map_err(|_| {
        refus(format!(
            "poste {poste} : nombre de tâches de front attendu, reçu « {} »",
            texte.trim()
        ))
    })
}

/// Range le réglage d'un poste ou d'un article ; refuse un code saisi deux fois.
pub fn inserer_unique<T>(
    dans: &mut BTreeMap<String, T>,
    code: String,
    valeur: T,
) -> Result<(), ErreurCuisine> {
    match dans.entry(code) {
        Entry::Occupied(e) => Err(refus(format!("{} saisi deux fois", e.key()))),
        Entry::Vacant(e) => {
            e.insert(valeur);
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Page « Cuisine »
// ---------------------------------------------------------------------------------------------

/// Temps saisi ou affiché en texte.
#[derive(Debug, Serialize)]
pub struct VueTemps {
    /// Code du poste ou de l'article.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Durée fixe.
    pub fixe: String,
    /// Durée par unité.
    pub par_unite: String,
}

impl VueTemps {
    fn nouvelle(code: &str, libelle: &str, t: TempsPreparation) -> Self {
        VueTemps {
            code: code.to_owned(),
            libelle: libelle.to_owned(),
            fixe: duree_texte(t.fixe_s),
            par_unite: duree_texte(t.par_unite_s),
        }
    }
}

/// Poste affiché.
#[derive(Debug, Serialize)]
pub struct VuePoste {
    /// Code, libellé et temps.
    #[serde(flatten)]
    pub temps: VueTemps,
    /// Tâches menées de front.
    pub capacite: String,
    /// `false` : valeurs par défaut.
    pub parametre: bool,
}

/// Préparateur affiché.
#[derive(Debug, Serialize)]
pub struct VuePreparateur {
    /// Identifiant.
    pub id: String,
    /// Prénom ou code.
    pub nom: String,
    /// Peut prendre des tâches.
    pub actif: bool,
}

/// Tâche d'avance affichée.
#[derive(Debug, Serialize)]
pub struct VueTacheAvance {
    /// Identifiant.
    pub id: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité.
    pub quantite: String,
    /// Poste.
    pub poste: String,
    /// Heure d'échéance (`11:15`).
    pub echeance: String,
    /// Jours (« lundi, mardi », ou la date).
    pub jours: String,
}

/// Données de la page.
#[derive(Debug, Serialize)]
pub struct VueCuisine {
    /// Établissement affiché.
    pub etablissement: String,
    /// Version des réglages (0 : jamais réglés), renvoyée à l'enregistrement.
    pub version: u32,
    /// Délai visé sans heure promise.
    pub delai: String,
    /// Postes du plan de salle.
    pub postes: Vec<VuePoste>,
    /// Temps propres à un article.
    pub articles: Vec<VueTemps>,
    /// Articles proposés.
    pub choix_articles: Vec<Choix>,
    /// Préparateurs non effacés.
    pub preparateurs: Vec<VuePreparateur>,
    /// Tâches d'avance à venir.
    pub taches: Vec<VueTacheAvance>,
}

const JOURS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];

/// Jours d'une tâche d'avance, en toutes lettres.
#[must_use]
pub fn jours_texte(t: &TacheAvanceDefinie) -> String {
    let d = &t.definition;
    match d.jours.len() {
        0 => {
            let j = d.a_partir_du;
            format!("le {:02}/{:02}/{}", j.jour(), j.mois(), j.annee())
        }
        7 => "tous les jours".to_owned(),
        _ => d
            .jours
            .iter()
            .filter_map(|j| JOURS.get(usize::from(*j).checked_sub(1)?).copied())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Échéance `HH:MM`.
#[must_use]
pub fn heure_texte(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn vue_preparateur(p: Preparateur) -> Option<VuePreparateur> {
    Some(VuePreparateur {
        id: p.preparateur_id,
        nom: p.nom?,
        actif: p.actif,
    })
}

/// Assemble la page d'un établissement.
pub async fn vue(registre: &Registre, etab: &str) -> Result<VueCuisine, ErreurCuisine> {
    let r = reglages(registre, etab).await?;
    let choix_articles = articles(registre).await?;
    let libelle = |code: &str| {
        choix_articles
            .iter()
            .find(|a| a.valeur == code)
            .map_or_else(|| code.to_owned(), |a| a.libelle.clone())
    };
    Ok(VueCuisine {
        etablissement: etab.to_owned(),
        version: r.version(),
        delai: duree_texte(r.parametres.delai_sans_promesse_s),
        postes: r
            .postes
            .iter()
            .map(|p| VuePoste {
                temps: VueTemps::nouvelle(&p.code, &p.libelle, p.capacite.temps),
                capacite: p.capacite.capacite.to_string(),
                parametre: p.parametre,
            })
            .collect(),
        articles: r
            .parametres
            .articles
            .iter()
            .map(|(code, t)| VueTemps::nouvelle(code, &libelle(code), *t))
            .collect(),
        preparateurs: registre
            .depot()
            .preparateurs(etab)
            .await?
            .into_iter()
            .filter_map(vue_preparateur)
            .collect(),
        taches: taches_avance(registre, etab, None)
            .await?
            .into_iter()
            .map(|t| VueTacheAvance {
                jours: jours_texte(&t),
                id: t.tache_avance_id,
                quantite: format::quantite(t.definition.quantite_milli),
                echeance: heure_texte(t.definition.echeance_min),
                libelle: t.definition.libelle,
                poste: t.definition.poste,
            })
            .collect(),
        choix_articles,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn durees_en_minutes_et_secondes() {
        for (texte, secondes) in [
            ("", 0),
            ("5", 300),
            (" 1:30 ", 90),
            ("0:05", 5),
            ("90", 5400),
        ] {
            assert_eq!(duree(texte).unwrap(), secondes, "{texte}");
        }
        for texte in [
            "1:75",
            "1:5",
            ":30",
            "-1",
            "+5",
            "1,5",
            "abc",
            "1:2:03",
            "99999999999",
        ] {
            assert!(duree(texte).is_err(), "{texte}");
        }
        for s in [0, 5, 60, 90, 300, 86_400] {
            assert_eq!(duree(&duree_texte(s)).unwrap(), s);
        }
    }
}
