// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Jetons de service (serveur MCP d'administration, D-MCP-01) : un agent non interactif agit
//! sous l'identité d'un **compte back-office** authentifié, dans la limite d'un **rôle plafond**.
//!
//! - Format : `tilo_mcp_<préfixe>_<secret>` ; préfixe public de 16 caractères hexadécimaux,
//!   secret de 32 octets aléatoires (`aws-lc-rs`, ADR 0001) encodé en base64url. Le jeton n'est
//!   affiché qu'une fois, à la création ; seule l'empreinte **Argon2id** du secret est stockée
//!   (mêmes paramètres que les mots de passe, D-INA-08).
//! - Droits effectifs : intersection des droits du compte (actif) et de ceux du rôle plafond
//!   (REF § 9.1), moins ceux réservés à une personne (`CORRECTION`, `RESPONSABLE`) ; un compte désactivé, un jeton révoqué ou expiré n'ont plus aucun droit.
//! - Le jeton ne remplace pas le second facteur WebAuthn (D-REF-06) : les écritures qui
//!   l'exigent au back-office restent soumises, côté agent, aux restrictions du serveur MCP
//!   (proposition seulement pour les paramètres fiscaux, publication désactivée par défaut).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::model::{create, update};
use laravel::time::Timestamp;

use crate::models::{Compte, Droit, JetonService, Role};
use crate::services::mots_de_passe;

/// Préfixe textuel des jetons.
pub const PREFIXE_JETON: &str = "tilo_mcp_";

/// Erreurs d'authentification par jeton (message volontairement uniforme vers l'extérieur).
#[derive(Debug, thiserror::Error)]
pub enum ErreurJeton {
    /// Jeton mal formé, inconnu, secret faux, révoqué, expiré ou compte inactif.
    #[error("jeton de service refusé")]
    Refuse,
    /// Aléa ou hachage indisponible.
    #[error("jeton de service : {0}")]
    Technique(String),
    /// Base du back-office.
    #[error("base du back-office : {0}")]
    Base(laravel::Error),
}

/// Identité authentifiée d'un agent : compte et jeton.
#[derive(Clone, Debug)]
pub struct Identite {
    /// Compte back-office.
    pub compte: Compte,
    /// Jeton utilisé.
    pub jeton: JetonService,
}

impl Identite {
    /// Rôle plafond du jeton (un code inconnu vaut lecture seule).
    #[must_use]
    pub fn role_plafond(&self) -> Role {
        Role::depuis_code(&self.jeton.role).unwrap_or(Role::Lecteur)
    }

    /// Vrai si le compte (actif) **et** le rôle plafond détiennent le droit, et s'il n'est pas
    /// réservé à une personne.
    #[must_use]
    pub fn a_droit(&self, droit: Droit) -> bool {
        !droit.reserve_a_une_personne()
            && self.compte.a_droit(droit)
            && self.role_plafond().droits().contains(&droit)
    }

    /// Droits effectifs.
    #[must_use]
    pub fn droits(&self) -> Vec<Droit> {
        Droit::TOUS
            .into_iter()
            .filter(|d| self.a_droit(*d))
            .collect()
    }
}

fn aleatoire<const N: usize>() -> Result<[u8; N], ErreurJeton> {
    use aws_lc_rs::rand::SecureRandom as _;
    let mut octets = [0u8; N];
    aws_lc_rs::rand::SystemRandom::new()
        .fill(&mut octets)
        .map_err(|_| ErreurJeton::Technique("aléa système indisponible".to_owned()))?;
    Ok(octets)
}

/// Découpe un jeton en (préfixe, secret).
#[must_use]
pub fn decouper(jeton: &str) -> Option<(&str, &str)> {
    let reste = jeton.trim().strip_prefix(PREFIXE_JETON)?;
    let (prefixe, secret) = reste.split_once('_')?;
    let valide = prefixe.len() == 16
        && prefixe.bytes().all(|b| b.is_ascii_hexdigit())
        && !secret.is_empty()
        && secret.len() <= 64;
    valide.then_some((prefixe, secret))
}

/// Jeton tiré, pas encore enregistré : son préfixe peut être inscrit au JET avant l'écriture.
/// Sans `Debug` : le secret ne doit pas arriver dans un journal.
pub struct JetonPrepare {
    /// Jeton en clair (à afficher une seule fois).
    clair: String,
    /// Préfixe public.
    pub prefixe: String,
    empreinte: String,
    compte_id: u64,
    role: Role,
}

/// Crée un jeton pour `compte` ; renvoie le jeton en clair (à afficher une seule fois) et son
/// enregistrement. Le rôle plafond ne peut pas dépasser le rôle du compte.
pub async fn creer(
    compte: &Compte,
    role: Role,
    libelle: &str,
    cree_par: &str,
    expire_le: Option<Timestamp>,
) -> Result<(String, JetonService), ErreurJeton> {
    let prepare = preparer(compte, role).await?;
    enregistrer(prepare, libelle, cree_par, expire_le).await
}

/// Tire un jeton pour `compte`, sans l'enregistrer. Le rôle plafond ne peut pas dépasser le rôle
/// du compte.
pub async fn preparer(compte: &Compte, role: Role) -> Result<JetonPrepare, ErreurJeton> {
    if !role
        .droits()
        .iter()
        .filter(|d| !d.reserve_a_une_personne())
        .all(|d| compte.droits().droits().contains(d))
    {
        return Err(ErreurJeton::Technique(format!(
            "le rôle plafond {} dépasse le rôle du compte ({})",
            role.code(),
            compte.role
        )));
    }
    let prefixe = hex::encode(aleatoire::<8>()?);
    let secret = URL_SAFE_NO_PAD.encode(aleatoire::<32>()?);
    let empreinte = mots_de_passe::hacher(&secret)
        .await
        .map_err(|e| ErreurJeton::Technique(e.to_string()))?;
    Ok(JetonPrepare {
        clair: format!("{PREFIXE_JETON}{prefixe}_{secret}"),
        prefixe,
        empreinte,
        compte_id: compte.id,
        role,
    })
}

/// Enregistre un jeton préparé ; renvoie le jeton en clair et son enregistrement.
pub async fn enregistrer(
    prepare: JetonPrepare,
    libelle: &str,
    cree_par: &str,
    expire_le: Option<Timestamp>,
) -> Result<(String, JetonService), ErreurJeton> {
    let jeton = create!(JetonService {
        compte_id: prepare.compte_id,
        prefixe: &prepare.prefixe,
        libelle: libelle.trim(),
        role: prepare.role.code(),
        empreinte: &prepare.empreinte,
        cree_par,
        expire_le,
        revoque_le: None::<Timestamp>,
    })
    .await?;
    Ok((prepare.clair, jeton))
}

fn valide(jeton: &JetonService, compte: &Compte) -> bool {
    let maintenant = Timestamp::now();
    jeton.revoque_le.is_none()
        && jeton.expire_le.is_none_or(|e| e > maintenant)
        && compte.actif
        && compte.id == jeton.compte_id
}

/// Authentifie un jeton : préfixe connu, secret vérifié en Argon2id (durée constante même pour
/// un préfixe inconnu), jeton ni révoqué ni expiré, compte actif.
pub async fn authentifier(jeton: &str) -> Result<Identite, ErreurJeton> {
    let Some((prefixe, secret)) = decouper(jeton) else {
        let _ = mots_de_passe::verifier(jeton, None).await;
        return Err(ErreurJeton::Refuse);
    };
    let enregistrement = JetonService::query()
        .filter(JetonService::prefixe.eq(prefixe))
        .first()
        .await?;
    let ok = mots_de_passe::verifier(
        secret,
        enregistrement.as_ref().map(|j| j.empreinte.as_str()),
    )
    .await;
    let Some(enregistrement) = enregistrement.filter(|_| ok) else {
        return Err(ErreurJeton::Refuse);
    };
    recharger(enregistrement.compte_id, enregistrement.id).await
}

/// Relit l'identité (révocation, expiration, désactivation et changement de rôle pris en compte
/// immédiatement), sans recalculer l'empreinte.
pub async fn recharger(compte_id: u64, jeton_id: u64) -> Result<Identite, ErreurJeton> {
    let jeton = JetonService::query()
        .filter(JetonService::id.eq(jeton_id))
        .first()
        .await?
        .ok_or(ErreurJeton::Refuse)?;
    let compte = Compte::query()
        .filter(Compte::id.eq(compte_id))
        .first()
        .await?
        .ok_or(ErreurJeton::Refuse)?;
    if !valide(&jeton, &compte) {
        return Err(ErreurJeton::Refuse);
    }
    Ok(Identite { compte, jeton })
}

/// Révoque définitivement un jeton par son préfixe ; `false` s'il est inconnu ou déjà révoqué.
pub async fn revoquer(prefixe: &str) -> Result<bool, ErreurJeton> {
    let Some(mut jeton) = JetonService::query()
        .filter(JetonService::prefixe.eq(prefixe))
        .first()
        .await?
    else {
        return Ok(false);
    };
    if jeton.revoque_le.is_some() {
        return Ok(false);
    }
    update!(jeton {
        revoque_le: Some(Timestamp::now())
    })
    .await?;
    Ok(true)
}

impl From<laravel::Error> for ErreurJeton {
    fn from(e: laravel::Error) -> Self {
        ErreurJeton::Base(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_du_jeton() {
        let j = "tilo_mcp_0123456789abcdef_c2VjcmV0";
        assert_eq!(decouper(j), Some(("0123456789abcdef", "c2VjcmV0")));
        assert!(decouper("tilo_mcp_0123_abc").is_none());
        assert!(decouper("autre_0123456789abcdef_abc").is_none());
        assert!(decouper("tilo_mcp_0123456789abcdeg_abc").is_none());
        assert!(decouper("tilo_mcp_0123456789abcdef_").is_none());
    }
}
