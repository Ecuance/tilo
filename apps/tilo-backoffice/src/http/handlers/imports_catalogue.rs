// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Import d'un fichier de catalogue (versions datées en ajout seul) par le service commun
//! `catalogue::importer_fichier` : chaque version est accompagnée de son JET `PARAM_MODIFIE` ou
//! `PARAM_FISCAL_MODIFIE` dans la même transaction (LEG-INALT-01, TECH-JET-01). Un fichier qui
//! apporte une donnée fiscale (classe, taux, règle de TVA) devient une proposition : un autre
//! gestionnaire la valide dans sa propre session (double validation, REF § 1.5).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tilo_referentiel::import::FichierCatalogue;

use crate::models::Compte;
use crate::services::auteur::auteur_session;
use crate::services::catalogue::{self, IssueImport};
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;

/// Formulaire d'import.
#[laravel::input]
#[validate(authenticated)]
pub struct ImportCatalogue {
    /// Fichier de catalogue (JSON `tilo-catalogue`), lu par le navigateur.
    #[validate(required, max_length(5_000_000))]
    catalogue: String,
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

    let auteur = auteur_session(&session, &compte)?;
    match catalogue::importer_fichier(&registre, compte.id, &auteur, &versions).await? {
        Ok(IssueImport::Ecrit(bilan)) => {
            inertia::flash(
                "succes",
                format!(
                    "{} version(s) importée(s), {} déjà présente(s).",
                    bilan.inserees, bilan.deja_presentes
                ),
            )?;
            Ok(Redirect::to("/catalogue"))
        }
        Ok(IssueImport::Propose(_)) => {
            inertia::flash(
                "succes",
                "Ce fichier contient des données fiscales : rien n'est encore importé, un autre \
                 gestionnaire doit accepter la proposition.",
            )?;
            Ok(Redirect::to("/catalogue/propositions"))
        }
        Err(motif) => invalid!(catalogue => motif),
    }
}

/// Refuse un compte sans droit de gestion du catalogue (403).
pub fn exiger_gestionnaire(compte: &Compte) -> laravel::Result<()> {
    if compte.peut_gerer_catalogue() {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}
