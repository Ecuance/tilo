//! Commandes : création d'un compte back-office (amorçage du premier administrateur) et
//! génération des clés de signature de la chaîne serveur (PKCS#8, hors dépôt).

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

/// Génère les deux clés de signature de la chaîne serveur (ML-DSA-87 et ECDSA P-384, clés
/// distinctes : ADR 0001) dans `dossier`, en PKCS#8 DER (`mldsa87.pk8`, `ecdsa-p384.pk8`).
/// Les fichiers ne sont jamais écrasés ; sous Unix ils sont créés en mode 0600. Le dossier doit
/// être **hors du dépôt** ; renseigner ensuite `TILO_CLE_MLDSA87` et `TILO_CLE_ECDSA_P384`.
#[command("cles:generer")]
pub async fn generer_cles(
    /// Dossier de destination (hors dépôt).
    dossier: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};

    let dossier = std::path::PathBuf::from(dossier);
    if let Err(e) = std::fs::create_dir_all(&dossier) {
        console.error(format!(
            "Création de {} impossible : {e}",
            dossier.display()
        ));
        return Ok(1);
    }
    let pq = SignataireMlDsa87::generer().and_then(|s| Ok((s.vers_pkcs8()?, s.key_id())));
    let cl = SignataireEcdsaP384::generer().and_then(|s| Ok((s.vers_pkcs8()?, s.key_id())));
    let (Ok((pq_der, pq_id)), Ok((cl_der, cl_id))) = (pq, cl) else {
        console.error("Génération des clés impossible.");
        return Ok(1);
    };
    for (nom, der) in [("mldsa87.pk8", &pq_der), ("ecdsa-p384.pk8", &cl_der)] {
        let chemin = dossier.join(nom);
        if let Err(e) = ecrire_secret(&chemin, der.octets()) {
            console.error(format!("Écriture de {} refusée : {e}", chemin.display()));
            return Ok(1);
        }
        console.info(format!("Clé écrite : {}", chemin.display()));
    }
    console.success(format!(
        "key_id ML-DSA-87 : {pq_id}\nkey_id ECDSA P-384 : {cl_id}\nConfigurer TILO_CLE_MLDSA87 et TILO_CLE_ECDSA_P384."
    ));
    Ok(0)
}

/// Crée un fichier secret sans jamais écraser (et en 0600 sous Unix).
fn ecrire_secret(chemin: &std::path::Path, octets: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(chemin)?;
    f.write_all(octets)?;
    f.sync_all()
}
