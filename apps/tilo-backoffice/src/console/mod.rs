//! Commandes : création d'un compte back-office (amorçage du premier administrateur).

use laravel::console::{Console, command};
use laravel::hash::PasswordHash;
use laravel::model::create;

use crate::models::{Compte, Role};
use crate::services::mots_de_passe;

/// Crée un compte back-office (mot de passe saisi masqué, haché en Argon2id).
#[command("compte:creer")]
pub async fn creer_compte(
    /// Identifiant de connexion.
    identifiant: String,
    /// Nom affiché.
    nom: String,
    /// Rôle : ADMIN, GESTIONNAIRE ou LECTEUR.
    #[arg(long, default_value = "LECTEUR")]
    role: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(role) = Role::depuis_code(&role) else {
        console.error("Rôle inconnu : ADMIN, GESTIONNAIRE ou LECTEUR.");
        return Ok(1);
    };
    let mot_de_passe = console.password("Mot de passe ?").required(true).await?;
    if mot_de_passe.chars().count() < mots_de_passe::LONGUEUR_MIN {
        console.error(format!(
            "Mot de passe trop court ({} caractères minimum).",
            mots_de_passe::LONGUEUR_MIN
        ));
        return Ok(1);
    }
    let hache = mots_de_passe::hacher(&mot_de_passe).await?;
    create!(Compte {
        identifiant: &identifiant,
        nom: &nom,
        role: role.code(),
        actif: true,
        password: PasswordHash::from(hache),
    })
    .await?;
    console.success(format!("Compte « {identifiant} » créé ({}).", role.code()));
    Ok(0)
}
