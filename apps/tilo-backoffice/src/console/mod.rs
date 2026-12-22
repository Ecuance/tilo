// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commandes : création d'un compte back-office (amorçage du premier administrateur), mot de
//! passe d'un compte, jetons de service du serveur MCP d'administration (D-MCP-01) et
//! génération des clés de signature de la chaîne serveur (PKCS#8, hors dépôt).
//!
//! Comptes, mots de passe et jetons sont inscrits au JET **avant** d'être modifiés
//! (`journal_acces`, TECH-JET-01) ; si la trace est exigée et impossible, rien n'est modifié.
//! `cles:generer` précède la chaîne serveur : elle n'est pas inscrite.

use laravel::console::{Console, command};
use laravel::hash::PasswordHash;
use laravel::model::create;

use tilo_fiscal::canon::ValeurCanonique;

use crate::models::{Compte, JetonService, Role};
use crate::services::{jetons, journal_acces, mots_de_passe, second_facteur};

/// Crée un compte back-office (mot de passe saisi masqué, ou lu dans `TILO_MOT_DE_PASSE` pour
/// un amorçage non interactif ; haché en Argon2id).
#[command("compte:creer")]
pub async fn creer_compte(
    /// Identifiant de connexion.
    identifiant: String,
    /// Nom affiché.
    nom: String,
    /// Rôle : ADMIN, GESTIONNAIRE, COMPTABLE, CONTROLEUR ou LECTEUR.
    #[arg(long, default_value = "LECTEUR")]
    role: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(role) = Role::depuis_code(&role) else {
        console.error("Rôle inconnu : ADMIN, GESTIONNAIRE, COMPTABLE, CONTROLEUR ou LECTEUR.");
        return Ok(1);
    };
    if Compte::query()
        .filter(Compte::identifiant.eq(identifiant.as_str()))
        .exists()
        .await?
    {
        console.error("Un compte porte déjà cet identifiant.");
        return Ok(1);
    }
    // Amorçage non interactif (Docker, base de développement) : mot de passe lu dans la
    // variable TILO_MOT_DE_PASSE, jamais en argument de ligne de commande (historique, ps).
    let mot_de_passe = match std::env::var("TILO_MOT_DE_PASSE") {
        Ok(m) if !m.is_empty() => m,
        _ => console.password("Mot de passe ?").required(true).await?,
    };
    if mot_de_passe.chars().count() < mots_de_passe::LONGUEUR_MIN {
        console.error(format!(
            "Mot de passe trop court ({} caractères minimum).",
            mots_de_passe::LONGUEUR_MIN
        ));
        return Ok(1);
    }
    let hache = mots_de_passe::hacher(&mot_de_passe).await?;
    if let Some(registre) = journal_acces::registre_console().await? {
        journal_acces::console_param(
            &registre,
            "backoffice.comptes",
            &identifiant,
            "CREATION",
            &serde_json::json!({
                "identifiant": identifiant, "nom": nom, "role": role.code(), "actif": true,
            }),
            vec![("role", ValeurCanonique::chaine(role.code()))],
        )
        .await?;
    }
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

/// Définit le mot de passe d'un compte (saisi masqué, haché en Argon2id) : comptes créés par le
/// serveur MCP (sans mot de passe utilisable) ou mot de passe perdu. Accès au serveur exigé.
#[command("compte:mot-de-passe")]
pub async fn mot_de_passe_compte(
    /// Identifiant de connexion.
    identifiant: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut compte) = Compte::query()
        .filter(Compte::identifiant.eq(identifiant.as_str()))
        .first()
        .await?
    else {
        console.error("Compte inconnu.");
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
    if let Some(registre) = journal_acces::registre_console().await? {
        let par = journal_acces::auteur_console()?;
        journal_acces::secret_modifie(&registre, &compte, "MOT_DE_PASSE", Some(&par)).await?;
    }
    laravel::model::update!(compte {
        password: PasswordHash::from(hache)
    })
    .await?;
    console.success(format!("Mot de passe de « {identifiant} » défini."));
    Ok(0)
}

/// Liste les clés de sécurité d'un compte, retirées comprises.
#[command("cle-securite:lister")]
pub async fn lister_cles_securite(
    /// Identifiant de connexion.
    identifiant: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(compte) = Compte::query()
        .filter(Compte::identifiant.eq(identifiant.as_str()))
        .first()
        .await?
    else {
        console.error("Compte inconnu.");
        return Ok(1);
    };
    for c in second_facteur::toutes_les_cles(&compte).await? {
        let etat = c
            .revoquee_le
            .map_or_else(|| "en service".to_owned(), |t| format!("retirée le {t}"));
        console.line(format!(
            "{} : {} (enrôlée le {}, {etat})",
            c.id, c.nom, c.created_at
        ));
    }
    Ok(0)
}

/// Retire une clé de sécurité perdue ou volée d'un compte (révocation datée, inscrite au JET). La
/// dernière clé en service ne se retire pas : son titulaire se connecte avec un code de secours
/// et enrôle d'abord sa remplaçante, ou le compte est désactivé.
#[command("cle-securite:retirer")]
pub async fn retirer_cle_securite(
    /// Identifiant de connexion.
    identifiant: String,
    /// Numéro de la clé (voir cle-securite:lister).
    cle: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(compte) = Compte::query()
        .filter(Compte::identifiant.eq(identifiant.as_str()))
        .first()
        .await?
    else {
        console.error("Compte inconnu.");
        return Ok(1);
    };
    let registre = journal_acces::registre_console().await?;
    let par = journal_acces::auteur_console()?;
    match second_facteur::revoquer_cle(registre.as_deref(), &compte, cle, Some(&par)).await? {
        Ok(()) => {
            console.success(format!("Clé {cle} de « {identifiant} » retirée."));
            Ok(0)
        }
        Err(motif) => {
            console.error(format!("Refusé : {motif}."));
            Ok(1)
        }
    }
}

/// Crée un jeton de service (serveur MCP d'administration) pour un compte existant et actif. Le
/// jeton n'est affiché qu'une fois : le placer dans `TILO_MCP_JETON` (gestionnaire de secrets,
/// jamais dans le dépôt). Le rôle plafond ne peut pas dépasser le rôle du compte.
#[command("jeton:creer")]
pub async fn creer_jeton(
    /// Identifiant du compte dont le jeton porte l'identité.
    identifiant: String,
    /// Libellé (usage du jeton).
    libelle: String,
    /// Rôle plafond : ADMIN, GESTIONNAIRE, COMPTABLE, CONTROLEUR ou LECTEUR.
    #[arg(long, default_value = "LECTEUR")]
    role: String,
    /// Durée de validité en jours (0 : sans échéance).
    #[arg(long, default_value = "90")]
    jours: u32,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(role) = Role::depuis_code(&role) else {
        console.error("Rôle inconnu : ADMIN, GESTIONNAIRE, COMPTABLE, CONTROLEUR ou LECTEUR.");
        return Ok(1);
    };
    let Some(compte) = Compte::query()
        .filter(Compte::identifiant.eq(identifiant.as_str()))
        .first()
        .await?
        .filter(|c| c.actif)
    else {
        console.error("Compte inconnu ou inactif.");
        return Ok(1);
    };
    let expire_le = if jours == 0 {
        None
    } else {
        use laravel::time::ToSpan as _;
        laravel::time::Timestamp::now()
            .checked_add(i64::from(jours).saturating_mul(24).hours())
            .ok()
    };
    let prepare = match jetons::preparer(&compte, role).await {
        Ok(p) => p,
        Err(e) => {
            console.error(e.to_string());
            return Ok(1);
        }
    };
    if let Some(registre) = journal_acces::registre_console().await? {
        journal_acces::console_param(
            &registre,
            "backoffice.jetons_service",
            &prepare.prefixe,
            "CREATION",
            &serde_json::json!({
                "prefixe": prepare.prefixe, "compte": compte.identifiant, "role": role.code(),
                "expire_le": expire_le.map(|t| t.to_string()),
            }),
            vec![
                ("compte", ValeurCanonique::chaine(&compte.identifiant)),
                ("role", ValeurCanonique::chaine(role.code())),
            ],
        )
        .await?;
    }
    match jetons::enregistrer(prepare, &libelle, "console", expire_le).await {
        Ok((jeton, enregistrement)) => {
            console.success(format!(
                "Jeton « {} » créé pour {identifiant} (rôle plafond {}, préfixe {}).",
                enregistrement.libelle,
                role.code(),
                enregistrement.prefixe
            ));
            console.warn("Affiché une seule fois ; à conserver hors du dépôt (TILO_MCP_JETON) :");
            console.line(jeton);
            Ok(0)
        }
        Err(e) => {
            console.error(e.to_string());
            Ok(1)
        }
    }
}

/// Révoque définitivement un jeton de service par son préfixe.
#[command("jeton:revoquer")]
pub async fn revoquer_jeton(
    /// Préfixe public du jeton (16 caractères hexadécimaux).
    prefixe: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let actif = JetonService::query()
        .filter(JetonService::prefixe.eq(prefixe.as_str()))
        .first()
        .await?
        .is_some_and(|j| j.revoque_le.is_none());
    if actif && let Some(registre) = journal_acces::registre_console().await? {
        journal_acces::console_param(
            &registre,
            "backoffice.jetons_service",
            &prefixe,
            "REVOCATION",
            &serde_json::json!({ "prefixe": prefixe, "revoque": true }),
            vec![],
        )
        .await?;
    }
    match jetons::revoquer(&prefixe).await {
        Ok(true) => {
            console.success(format!("Jeton {prefixe} révoqué."));
            Ok(0)
        }
        Ok(false) => {
            console.error("Jeton inconnu ou déjà révoqué.");
            Ok(1)
        }
        Err(e) => {
            console.error(e.to_string());
            Ok(1)
        }
    }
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
        if let Err(e) = tilo_tls::fichiers::creer_secret(&chemin, der.octets()) {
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
