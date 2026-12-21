// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Import d'un fichier de catalogue (versions datées en ajout seul) par le service commun
//! `DepotPg::importer_catalogue` : chaque version est accompagnée de son JET `PARAM_MODIFIE` ou
//! `PARAM_FISCAL_MODIFIE` dans la même transaction (LEG-INALT-01, TECH-JET-01). Une donnée
//! fiscale (classe, taux, règle de TVA) exige **deux validateurs distincts** (REF § 1.5) : le
//! compte connecté et un second gestionnaire qui s'authentifie dans le même formulaire.

use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tilo_referentiel::import::FichierCatalogue;
use tilo_store_pg::ErreurDepot;

use crate::models::Compte;
use crate::services::auteur::auteur_session;
use crate::services::mots_de_passe;
use crate::services::registre::{Registre, maintenant};
use crate::services::second_facteur::SecondFacteur;

/// Formulaire d'import.
#[laravel::input]
#[validate(authenticated)]
pub struct ImportCatalogue {
    /// Fichier de catalogue (JSON `tilo-catalogue`), lu par le navigateur.
    #[validate(required, max_length(5_000_000))]
    catalogue: String,
    /// Identifiant du second validateur (données fiscales).
    #[validate(max_length(100))]
    second_validateur: Option<String>,
    /// Mot de passe du second validateur.
    mot_de_passe_validateur: Option<Password>,
}

/// Formulaire d'import.
pub async fn create(Authenticated(compte): Authenticated<Compte>) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    Ok(inertia::render("Catalogue/Import", props! {}))
}

/// Import.
pub async fn store(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<ImportCatalogue>,
) -> laravel::Result<Redirect> {
    exiger_gestionnaire(&compte)?;
    service.exiger(&session, &compte)?;

    let versions = match FichierCatalogue::depuis_json(form.catalogue.as_bytes())
        .and_then(|f| f.versions_scellees())
    {
        Ok(v) => v,
        Err(e) => invalid!(catalogue => format!("Fichier de catalogue refusé : {e}")),
    };

    let mut validateurs = Vec::new();
    if let Some(second) = form.second_validateur.as_deref().filter(|s| !s.is_empty()) {
        let mot_de_passe = form
            .mot_de_passe_validateur
            .as_ref()
            .map(Password::as_str)
            .unwrap_or_default();
        let validateur = second_validateur(&compte, second, mot_de_passe).await?;
        validateurs = vec![compte.identifiant.clone(), validateur.identifiant];
    }

    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    let bilan = match registre
        .depot()
        .importer_catalogue(
            serveur,
            &versions,
            &auteur_session(&session, &compte)?,
            &validateurs,
            maintenant()?,
        )
        .await
    {
        Ok(b) => b,
        Err(ErreurDepot::Referentiel(motif)) => invalid!(catalogue => motif),
        Err(e) => return Err(e.into()),
    };
    inertia::flash(
        "succes",
        format!(
            "{} version(s) importée(s), {} déjà présente(s).",
            bilan.inserees, bilan.deja_presentes
        ),
    )?;
    Ok(Redirect::to("/catalogue"))
}

/// Refuse un compte sans droit de gestion du catalogue (403).
pub fn exiger_gestionnaire(compte: &Compte) -> laravel::Result<()> {
    if compte.peut_gerer_catalogue() {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

/// Authentifie le second validateur : compte distinct, actif, gestionnaire, mot de passe Argon2id.
async fn second_validateur(
    compte: &Compte,
    identifiant: &str,
    mot_de_passe: &str,
) -> laravel::Result<Compte> {
    if identifiant == compte.identifiant {
        invalid!(second_validateur => "Le second validateur doit être un autre compte (double validation).");
    }
    let validateur = Compte::query()
        .filter(Compte::identifiant.eq(identifiant))
        .first()
        .await?;
    let valide = mots_de_passe::verifier(
        mot_de_passe,
        validateur.as_ref().map(|c| c.password.as_str()),
    )
    .await;
    match validateur {
        Some(v) if valide && v.peut_gerer_catalogue() => Ok(v),
        _ => {
            invalid!(second_validateur => "Second validateur inconnu, non habilité ou mot de passe incorrect.")
        }
    }
}
