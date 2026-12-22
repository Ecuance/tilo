// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Mots de passe des comptes back-office : **Argon2id** (RFC 9106, 2e jeu recommandé :
//! 64 Mio, 3 passes, 4 voies ; sel aléatoire de 16 octets), chaîne PHC stockée. Le hachage et la
//! vérification tournent sur le pool bloquant de Tokio.

use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use argon2::{Algorithm, Argon2, Params, Version};
use std::sync::{Arc, LazyLock};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Longueur minimale d'un mot de passe (caractères).
pub const LONGUEUR_MIN: usize = 12;

/// Mémoire (Kio), passes, voies.
const M_COST: u32 = 64 * 1024;
const T_COST: u32 = 3;
const P_COST: u32 = 4;

/// Calculs Argon2id simultanés : chacun occupe 64 Mio, une rafale de connexions ne doit pas
/// épuiser la mémoire du serveur. Les suivants attendent leur tour.
const CALCULS_SIMULTANES: usize = 4;

static PLACES: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(CALCULS_SIMULTANES)));

/// Place de calcul, rendue à la fin du calcul même si la requête qui l'attendait est abandonnée.
/// Le sémaphore n'est jamais fermé : `None` ne se produit pas.
async fn place() -> Option<OwnedSemaphorePermit> {
    PLACES.clone().acquire_owned().await.ok()
}

/// Erreur de hachage.
#[derive(Debug, thiserror::Error)]
pub enum ErreurMotDePasse {
    /// Paramètres ou hachage Argon2 refusés.
    #[error("hachage Argon2id impossible : {0}")]
    Hachage(String),
    /// Tâche bloquante interrompue.
    #[error("tâche de hachage interrompue")]
    Tache,
}

fn argon2id() -> Result<Argon2<'static>, ErreurMotDePasse> {
    let params = Params::new(M_COST, T_COST, P_COST, None)
        .map_err(|e| ErreurMotDePasse::Hachage(e.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hache un mot de passe (synchrone : réservé aux fabriques de test et aux tâches bloquantes).
pub fn hacher_sync(mot_de_passe: &str) -> Result<String, ErreurMotDePasse> {
    argon2id()?
        .hash_password(mot_de_passe.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| ErreurMotDePasse::Hachage(e.to_string()))
}

/// Hache un mot de passe en Argon2id (chaîne PHC `$argon2id$v=19$…`).
pub async fn hacher(mot_de_passe: &str) -> Result<String, ErreurMotDePasse> {
    let clair = mot_de_passe.to_owned();
    let place = place().await;
    tokio::task::spawn_blocking(move || {
        let _place = place;
        hacher_sync(&clair)
    })
    .await
    .map_err(|_| ErreurMotDePasse::Tache)?
}

/// Vérifie un mot de passe. Sans empreinte (compte inconnu) ou avec une empreinte qui n'est pas
/// Argon2id, un hachage factice est calculé pour que la durée ne révèle pas l'existence du compte.
pub async fn verifier(mot_de_passe: &str, empreinte: Option<&str>) -> bool {
    let clair = mot_de_passe.to_owned();
    let empreinte = empreinte
        .filter(|e| e.starts_with("$argon2id$"))
        .map(str::to_owned);
    let place = place().await;
    tokio::task::spawn_blocking(move || {
        let _place = place;
        verifier_sync(&clair, empreinte.as_deref())
    })
    .await
    .unwrap_or(false)
}

fn verifier_sync(mot_de_passe: &str, empreinte: Option<&str>) -> bool {
    let Ok(argon2) = argon2id() else {
        return false;
    };
    match empreinte.map(PasswordHash::new) {
        Some(Ok(phc)) => argon2
            .verify_password(mot_de_passe.as_bytes(), &phc)
            .is_ok(),
        _ => {
            let _ = argon2.hash_password(mot_de_passe.as_bytes());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hache_en_argon2id_et_verifie() {
        let h = hacher_sync("correct horse battery staple").unwrap_or_default();
        assert!(h.starts_with("$argon2id$v=19$m=65536,t=3,p=4$"));
        assert!(verifier_sync("correct horse battery staple", Some(&h)));
        assert!(!verifier_sync("mauvais", Some(&h)));
        assert!(!verifier_sync("x", None));
        assert!(!verifier_sync("x", Some("$2y$12$pas-un-argon2")));
    }
}
