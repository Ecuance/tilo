// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Comptes admis dans une session du back-office : seulement les comptes actifs, relus à chaque
//! requête. Un compte désactivé perd aussitôt ses sessions ouvertes, sur toutes les routes, et
//! doit se reconnecter s'il est réactivé (F-SEC-05).

use laravel::auth::{RememberToken, UserProvider};
use laravel::hash::PasswordHash;

use crate::models::Compte;

/// Fournisseur des comptes de session.
#[derive(Clone, Copy, Debug, Default)]
pub struct ComptesActifs;

impl UserProvider for ComptesActifs {
    type User = Compte;

    async fn find(&self, id: &u64) -> laravel::Result<Option<Compte>> {
        Ok(Compte::find(*id).await?.filter(|c| c.actif))
    }

    async fn find_for_login(&self, identifiant: &str) -> laravel::Result<Option<Compte>> {
        Ok(Compte::query()
            .filter(Compte::identifiant.eq(identifiant))
            .first()
            .await?
            .filter(|c| c.actif))
    }

    async fn update_password(&self, compte: &Compte, hache: &PasswordHash) -> laravel::Result<()> {
        let mut compte = compte.clone();
        laravel::model::update!(compte {
            password: hache.clone()
        })
        .await
    }

    async fn update_remember_token(&self, compte: &Compte, jeton: &str) -> laravel::Result<()> {
        let mut compte = compte.clone();
        laravel::model::update!(compte {
            remember_token: Some(RememberToken::from(jeton.to_owned()))
        })
        .await
    }
}
