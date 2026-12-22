// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Publication du jeu de catalogue courant pour les postes de l'établissement, par le service
//! commun `DepotPg::publier_catalogue` (cohérence vérifiée à chaque bascule, JET
//! `REFERENTIEL_PUBLIE` doublement signé ML-DSA-87 + ECDSA P-384 dans la même transaction, avec
//! son auteur : compte, rôle, origine `BACKOFFICE`, second facteur vérifié, LEG-INALT-02).

use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::imports_catalogue::exiger_gestionnaire;
use crate::models::Compte;
use crate::services::auteur::auteur_session;
use crate::services::catalogue;
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;

/// Publie le jeu courant (périmètre `POSTE`).
pub async fn store(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Redirect> {
    exiger_gestionnaire(&compte)?;
    service.exiger(&session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let etab = registre.etablissement().unwrap_or_default();
    let message = match catalogue::publier(&registre, &auteur).await? {
        Ok(p) if p.nouvelle => format!("Jeu publié pour {etab} ({} versions).", p.nb_versions),
        Ok(p) => format!(
            "Jeu inchangé, déjà publié pour {etab} ({} versions).",
            p.nb_versions
        ),
        Err(motif) => {
            inertia::flash("erreur", format!("Publication de {etab} refusée : {motif}"))?;
            return Ok(Redirect::to("/catalogue"));
        }
    };
    inertia::flash("succes", message)?;
    Ok(Redirect::to("/catalogue"))
}
