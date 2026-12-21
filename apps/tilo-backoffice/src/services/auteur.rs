// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Auteur des actions d'administration du back-office inscrit dans la chaîne fiscale
//! (LEG-INALT-02) : identifiant du compte, rôle, origine `BACKOFFICE` et second facteur vérifié
//! dans la session (WebAuthn, D-REF-06). Inscrit dans les JET `PARAM_MODIFIE`,
//! `PARAM_FISCAL_MODIFIE`, `REFERENTIEL_PUBLIE` et dans l'enregistrement `EXPORT`.

use laravel::prelude::Session;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};

use crate::models::Compte;
use crate::services::second_facteur;

/// Auteur d'une action d'un compte du back-office ; `second_facteur` : vérifié dans la session.
pub fn auteur(compte: &Compte, second_facteur: bool) -> laravel::Result<AuteurAction> {
    AuteurAction::nouveau(
        &compte.identifiant,
        &compte.role,
        OrigineAction::Backoffice,
        second_facteur,
    )
    .map_err(|e| laravel::Error::new(500, e))
}

/// Auteur d'une action d'un compte connecté, second facteur lu dans sa session.
pub fn auteur_session(session: &Session, compte: &Compte) -> laravel::Result<AuteurAction> {
    auteur(compte, second_facteur::est_verifie(session, compte))
}
