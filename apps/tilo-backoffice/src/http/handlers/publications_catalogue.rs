//! Publication du jeu de catalogue courant pour les postes de l'établissement, par le service
//! commun `DepotPg::publier_catalogue` (cohérence vérifiée à chaque bascule, JET
//! `REFERENTIEL_PUBLIE` doublement signé ML-DSA-87 + ECDSA P-384 dans la même transaction).

use laravel::inertia;
use laravel::prelude::*;
use tilo_store_pg::ErreurDepot;

use crate::http::handlers::imports_catalogue::exiger_gestionnaire;
use crate::models::Compte;
use crate::services::registre::{Registre, maintenant};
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
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    let message = match registre
        .depot()
        .publier_catalogue(serveur, "POSTE", maintenant()?, None)
        .await
    {
        Ok(p) if p.nouvelle => format!("Jeu publié ({} versions).", p.nb_versions),
        Ok(p) => format!("Jeu inchangé, déjà publié ({} versions).", p.nb_versions),
        Err(ErreurDepot::Referentiel(motif)) => {
            inertia::flash("erreur", format!("Publication refusée : {motif}"))?;
            return Ok(Redirect::to("/catalogue"));
        }
        Err(e) => return Err(e.into()),
    };
    inertia::flash("succes", message)?;
    Ok(Redirect::to("/catalogue"))
}
