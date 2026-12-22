// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Page « Cuisine » (F-RES-07, F-WEB-03) : temps et capacités des postes, préparateurs, tâches
//! d'avance (en lecture : elles se créent aux écrans de cuisine). Droit `CATALOGUE_GERER`, comme
//! le plan de salle (D-RES-04) ; second facteur pour toute écriture, inscrite au JET (D-REF-06).

use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tilo_preparation::{CapacitePoste, ParametresPreparation, TempsPreparation};

use crate::http::handlers::{exiger_droit, non_vide};
use crate::models::{Compte, Droit};
use crate::services::auteur::auteur_session;
use crate::services::cuisine::{self, ErreurCuisine};
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;

/// Établissement affiché.
#[laravel::query]
pub struct Choisi {
    /// Code ; absent : le premier connu.
    pub etablissement: Option<String>,
}

/// Page « Cuisine ».
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(choisi): Query<Choisi>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::CatalogueGerer)?;
    let etablissements = registre.etablissements().await?;
    let etablissement = match non_vide(choisi.etablissement.as_deref()) {
        Some(e) if !etablissements.iter().any(|c| c == e) => return Err(laravel::abort(404)),
        Some(e) => Some(e.to_owned()),
        None => etablissements.first().cloned(),
    };
    let vue = match &etablissement {
        Some(e) => Some(cuisine::vue(&registre, e).await?),
        None => None,
    };
    let ecriture_possible = registre.serveur().is_ok();
    Ok(inertia::render(
        "Cuisine/Index",
        props! { etablissements, cuisine => vue, ecriture_possible },
    ))
}

fn exiger_ecriture(
    registre: &Registre,
    service: &SecondFacteur,
    session: &Session,
    compte: &Compte,
) -> laravel::Result<()> {
    exiger_droit(compte, Droit::CatalogueGerer)?;
    service.exiger(session, compte)?;
    registre.serveur()?;
    Ok(())
}

/// Retour à la page, ou motif du refus sous le formulaire.
fn conclure<T>(
    resultat: Result<T, ErreurCuisine>,
    etablissement: &str,
    message: &str,
) -> laravel::Result<Redirect> {
    match resultat {
        Ok(_) => {
            inertia::flash("succes", message)?;
            Ok(Redirect::to(format!(
                "/cuisine?etablissement={etablissement}"
            )))
        }
        Err(ErreurCuisine::Saisie(motif)) => invalid!(formulaire => motif),
        Err(e) => Err(e.into()),
    }
}

/// Temps d'un poste.
#[laravel::input]
pub struct LignePoste {
    /// Code du poste.
    #[validate(required, max_length(16))]
    code: String,
    /// Tâches menées de front.
    #[validate(max_length(5))]
    capacite: String,
    /// Durée fixe (`5`, `1:30`).
    #[validate(max_length(10))]
    fixe: Option<String>,
    /// Durée par unité.
    #[validate(max_length(10))]
    par_unite: Option<String>,
}

/// Temps d'un article.
#[laravel::input]
pub struct LigneArticle {
    /// Code de l'article.
    #[validate(required, max_length(64))]
    code: String,
    /// Durée fixe.
    #[validate(max_length(10))]
    fixe: Option<String>,
    /// Durée par unité.
    #[validate(max_length(10))]
    par_unite: Option<String>,
}

/// Temps et capacités (remplacement complet).
#[laravel::input]
#[validate(authenticated)]
pub struct FormTemps {
    /// Établissement.
    #[validate(required, max_length(16))]
    etablissement: String,
    /// Version affichée (0 : jamais réglés).
    version: u32,
    /// Délai visé sans heure promise.
    #[validate(required, max_length(10))]
    delai: String,
    /// Postes.
    postes: Vec<LignePoste>,
    /// Articles.
    articles: Vec<LigneArticle>,
}

fn temps(fixe: Option<&str>, unite: Option<&str>) -> Result<TempsPreparation, ErreurCuisine> {
    Ok(TempsPreparation {
        fixe_s: cuisine::duree(fixe.unwrap_or_default())?,
        par_unite_s: cuisine::duree(unite.unwrap_or_default())?,
    })
}

impl FormTemps {
    fn parametres(&self) -> Result<ParametresPreparation, ErreurCuisine> {
        let mut postes = BTreeMap::new();
        for p in &self.postes {
            let capacite = CapacitePoste {
                capacite: cuisine::capacite(&p.code, &p.capacite)?,
                temps: temps(p.fixe.as_deref(), p.par_unite.as_deref())?,
            };
            cuisine::inserer_unique(&mut postes, p.code.clone(), capacite)?;
        }
        let mut articles = BTreeMap::new();
        for a in &self.articles {
            let t = temps(a.fixe.as_deref(), a.par_unite.as_deref())?;
            cuisine::inserer_unique(&mut articles, a.code.clone(), t)?;
        }
        Ok(ParametresPreparation {
            postes,
            articles,
            delai_sans_promesse_s: cuisine::duree(&self.delai)?,
        })
    }
}

/// Enregistre temps et capacités (nouvelle version).
pub async fn definir_temps(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormTemps>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let resultat = match form.parametres() {
        Ok(p) => {
            cuisine::definir_temps(
                &registre,
                &form.etablissement,
                &p,
                Some(form.version),
                &auteur,
            )
            .await
        }
        Err(e) => Err(e),
    };
    conclure(
        resultat,
        &form.etablissement,
        "Temps et capacités enregistrés.",
    )
}

/// Préparateur créé ou modifié.
#[laravel::input]
#[validate(authenticated)]
pub struct FormPreparateur {
    /// Établissement.
    #[validate(required, max_length(16))]
    etablissement: String,
    /// Prénom ou code.
    #[validate(required, max_length(24))]
    nom: String,
    /// Peut prendre des tâches (modification ; absent : inchangé).
    actif: Option<bool>,
}

/// Crée un préparateur.
pub async fn creer_preparateur(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormPreparateur>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = cuisine::creer_preparateur(&registre, &form.etablissement, &form.nom, &auteur).await;
    conclure(r, &form.etablissement, "Préparateur ajouté.")
}

/// Renomme, active ou désactive un préparateur.
pub async fn modifier_preparateur(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormPreparateur>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = cuisine::modifier_preparateur(
        &registre,
        &form.etablissement,
        &id,
        Some(&form.nom),
        form.actif,
        &auteur,
    )
    .await;
    conclure(r, &form.etablissement, "Préparateur modifié.")
}

/// Effacement confirmé dans la page.
#[laravel::input]
#[validate(authenticated)]
pub struct FormEffacement {
    /// Établissement.
    #[validate(required, max_length(16))]
    etablissement: String,
}

/// Efface le nom d'un préparateur (définitif, RGPD).
pub async fn effacer_preparateur(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormEffacement>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = cuisine::effacer_preparateur(&registre, &form.etablissement, &id, &auteur).await;
    conclure(r, &form.etablissement, "Préparateur effacé.")
}
