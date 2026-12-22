// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Accès au back-office inscrits au JET de la chaîne serveur (LEG-SECU-01, TECH-JET-01, INA
//! § 6.4.2) : `CONNEXION`, `DECONNEXION`, `ECHEC_CONNEXION`, `COMPTE_VERROUILLE`,
//! `SECRET_UTILISATEUR_MODIFIE`, et `PARAM_MODIFIE` pour les comptes et jetons gérés en console.
//!
//! - **Jamais la saisie** : un échec cite le compte s'il existe, sinon `INCONNU` ; ni mot de
//!   passe, ni code, ni adresse IP (donnée personnelle, chaîne conservée 10 ans).
//! - **Échecs agrégés** (D-INA-09) : un événement par tentative jusqu'au seuil, puis seulement
//!   quand le nombre d'échecs a doublé. Tous les identifiants inconnus partagent une seule série.
//!   Une série s'achève par une connexion réussie ou après 24 heures sans échec.
//! - **Aucune session sans trace** : quand la trace est exigée ([`trace_exigee`]), une chaîne
//!   indisponible refuse la connexion (503). Hors production et sans chaîne configurée, l'absence
//!   de trace est signalée au journal technique.

use laravel::db;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::{CodeJet, RefOperateur};
use tilo_store_pg::{ChaineServeur, ErreurDepot};

use crate::config::tilo::TiloConfig;
use crate::models::Compte;
use crate::services::auteur::auteur;
use crate::services::registre::{ErreurRegistre, Registre, maintenant};

/// Échecs consécutifs inscrits un par un avant agrégation ; c'est aussi le nombre d'essais admis
/// avant le verrouillage du compte pour une adresse.
pub const SEUIL_ECHECS: u32 = 5;

/// Identifiant inscrit quand aucun compte ne correspond.
pub const INCONNU: &str = "INCONNU";

/// Moyen d'authentification inscrit au JET.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Methode {
    /// Mot de passe.
    MotDePasse,
    /// Clé WebAuthn, après le mot de passe.
    Webauthn,
    /// Code de secours, après le mot de passe.
    CodeSecours,
}

impl Methode {
    /// Code inscrit.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Methode::MotDePasse => "MOT_DE_PASSE",
            Methode::Webauthn => "WEBAUTHN",
            Methode::CodeSecours => "CODE_SECOURS",
        }
    }
}

/// Vrai si une action d'accès ne peut pas avoir lieu sans trace : en production, ou dès que la
/// chaîne serveur est configurée (même si elle est illisible).
#[must_use]
pub fn trace_exigee(production: bool, serveur_source: Option<&str>) -> bool {
    production || serveur_source.is_some_and(|s| !s.trim().is_empty())
}

/// [`trace_exigee`] pour l'application en cours.
#[must_use]
pub fn exigee() -> bool {
    let config = laravel::config();
    trace_exigee(
        config.app.env.is_production(),
        config.section::<TiloConfig>().serveur_source.as_deref(),
    )
}

/// Vrai si l'échec de rang `consecutifs` est inscrit : 1 à 5, puis 10, 20, 40…
#[must_use]
pub fn echec_inscrit(consecutifs: u64) -> bool {
    let seuil = u64::from(SEUIL_ECHECS);
    consecutifs <= seuil
        || (consecutifs.is_multiple_of(seuil)
            && consecutifs
                .checked_div(seuil)
                .is_some_and(u64::is_power_of_two))
}

/// Chaîne d'inscription ; `None` : pas de chaîne et trace non exigée.
fn chaine(registre: &Registre) -> Result<Option<&ChaineServeur>, ErreurRegistre> {
    match registre.serveur() {
        Ok(s) if s.source_id().as_str() == "SRV-A" => Err(ErreurRegistre::ServeurNonConfigure(
            "la chaîne d'archivage SRV-A n'accepte pas les accès utilisateurs : configurer \
             TILO_SERVEUR_SOURCE=SRV-<etablissement>"
                .to_owned(),
        )),
        Ok(s) => Ok(Some(s)),
        Err(e) if exigee() => Err(e),
        Err(e) => {
            tracing::warn!(motif = %e, "accès au back-office non inscrit au JET (développement)");
            Ok(None)
        }
    }
}

/// Enrôle la chaîne serveur à sa première utilisation. Deux premières connexions simultanées
/// peuvent l'enrôler en même temps : la perdante relit la source enrôlée par l'autre.
async fn enroler(registre: &Registre, serveur: &ChaineServeur) -> Result<(), ErreurRegistre> {
    match registre.depot().enroler_serveur(serveur).await {
        Err(ErreurDepot::Sql(e))
            if e.as_database_error()
                .is_some_and(|d| d.is_unique_violation()) =>
        {
            registre.depot().enroler_serveur(serveur).await?;
        }
        autre => {
            autre?;
        }
    }
    Ok(())
}

async fn inscrire(
    registre: &Registre,
    code: CodeJet,
    operateur: Option<RefOperateur>,
    details: Vec<(&str, ValeurCanonique)>,
) -> Result<(), ErreurRegistre> {
    let Some(serveur) = chaine(registre)? else {
        return Ok(());
    };
    enroler(registre, serveur).await?;
    registre
        .depot()
        .journaliser_administration(serveur, code, operateur, details, maintenant()?)
        .await?;
    Ok(())
}

fn operateur(auteur: &AuteurAction) -> RefOperateur {
    RefOperateur {
        id: auteur.compte.clone(),
        nom_affiche: auteur.libelle(),
    }
}

fn operateur_compte(compte: &Compte) -> laravel::Result<RefOperateur> {
    Ok(operateur(&auteur(compte, false)?))
}

fn cle(compte: Option<&Compte>) -> String {
    compte.map_or_else(|| INCONNU.to_owned(), |c| format!("compte:{}", c.id))
}

/// Inscrit l'ouverture d'une session. À appeler **avant** d'ouvrir la session : en cas d'erreur,
/// la connexion doit être refusée.
pub async fn connexion(
    registre: &Registre,
    compte: &Compte,
    methode: Methode,
) -> laravel::Result<()> {
    inscrire(
        registre,
        CodeJet::Connexion,
        Some(operateur_compte(compte)?),
        vec![
            ("methode", ValeurCanonique::chaine(methode.code())),
            (
                "role_effectif",
                ValeurCanonique::chaine(compte.droits().code()),
            ),
            ("terminal", ValeurCanonique::chaine("BACKOFFICE")),
        ],
    )
    .await?;
    let cle = cle(Some(compte));
    db::query!("DELETE FROM echecs_connexion WHERE cle = {cle}")
        .delete()
        .await?;
    Ok(())
}

/// Inscrit une déconnexion demandée par l'utilisateur. Une erreur n'empêche pas la fermeture de
/// la session : elle est rendue pour être signalée.
pub async fn deconnexion(registre: &Registre, compte: &Compte) -> laravel::Result<()> {
    inscrire(
        registre,
        CodeJet::Deconnexion,
        Some(operateur_compte(compte)?),
        vec![("motif", ValeurCanonique::chaine("MANUELLE"))],
    )
    .await?;
    Ok(())
}

/// Compte un échec et l'inscrit selon l'agrégation ; `compte` : compte visé s'il existe.
pub async fn echec(
    registre: &Registre,
    compte: Option<&Compte>,
    methode: Methode,
) -> laravel::Result<()> {
    let cle = cle(compte);
    let consecutifs = db::query!(
        "INSERT INTO echecs_connexion (cle, consecutifs, verrouille, dernier_le) \
         VALUES ({cle}, 1, false, now()) \
         ON CONFLICT (cle) DO UPDATE SET \
           consecutifs = CASE WHEN echecs_connexion.dernier_le < now() - interval '24 hours' \
                              THEN 1 ELSE echecs_connexion.consecutifs + 1 END, \
           verrouille = echecs_connexion.verrouille \
                        AND echecs_connexion.dernier_le >= now() - interval '24 hours', \
           dernier_le = now() \
         RETURNING consecutifs"
    )
    .insert_returning_as::<Serie>()
    .await?
    .map_or(1, |s| s.consecutifs);
    if !echec_inscrit(u64::try_from(consecutifs).unwrap_or(1)) {
        return Ok(());
    }
    let identifiant = compte.map_or(INCONNU, |c| c.identifiant.as_str());
    inscrire(
        registre,
        CodeJet::EchecConnexion,
        None,
        vec![
            ("methode", ValeurCanonique::chaine(methode.code())),
            ("identifiant", ValeurCanonique::chaine(identifiant)),
            ("echecs_consecutifs", ValeurCanonique::Entier(consecutifs)),
        ],
    )
    .await?;
    Ok(())
}

/// Ligne rendue par le compteur d'échecs.
#[derive(db::FromRow)]
struct Serie {
    consecutifs: i64,
}

/// Inscrit le verrouillage du compte pour l'adresse d'où viennent les échecs, une fois par série.
pub async fn verrouillage(
    registre: &Registre,
    compte: &Compte,
    duree_s: i64,
) -> laravel::Result<()> {
    let cle = cle(Some(compte));
    let premiere = db::query!(
        "UPDATE echecs_connexion SET verrouille = true WHERE cle = {cle} AND NOT verrouille"
    )
    .update()
    .await?
        == 1;
    if !premiere {
        return Ok(());
    }
    let inscrit = inscrire(
        registre,
        CodeJet::CompteVerrouille,
        None,
        vec![
            ("utilisateur", ValeurCanonique::chaine(&compte.identifiant)),
            ("action", ValeurCanonique::chaine("VERROUILLE")),
            (
                "motif",
                ValeurCanonique::chaine(
                    "échecs d'authentification répétés ; verrou limité à l'adresse d'origine, \
                     levé à son terme",
                ),
            ),
            ("duree_s", ValeurCanonique::Entier(duree_s)),
        ],
    )
    .await;
    if inscrit.is_err() {
        db::query!("UPDATE echecs_connexion SET verrouille = false WHERE cle = {cle}")
            .update()
            .await?;
    }
    Ok(inscrit?)
}

/// Inscrit le changement d'un secret (`MOT_DE_PASSE`, `CLE_WEBAUTHN`, `CODES_SECOURS`), jamais
/// sa valeur. À appeler avant la modification. `par` : `None` pour l'intéressé lui-même.
pub async fn secret_modifie(
    registre: &Registre,
    compte: &Compte,
    nature: &str,
    par: Option<&AuteurAction>,
) -> laravel::Result<()> {
    let operateur = match par {
        Some(a) => operateur(a),
        None => operateur_compte(compte)?,
    };
    let par = operateur.nom_affiche.clone();
    inscrire(
        registre,
        CodeJet::SecretUtilisateurModifie,
        Some(operateur),
        vec![
            ("utilisateur", ValeurCanonique::chaine(&compte.identifiant)),
            ("nature", ValeurCanonique::chaine(nature)),
            ("par", ValeurCanonique::chaine(&par)),
        ],
    )
    .await?;
    Ok(())
}

/// Registre pour une commande de la console ; `None` : registre non configuré et trace non
/// exigée (développement).
pub async fn registre_console() -> laravel::Result<Option<laravel::prelude::Inject<Registre>>> {
    match laravel::resolve::<Registre>().await {
        Ok(r) => Ok(Some(r)),
        Err(e) if exigee() => Err(e),
        Err(e) => {
            tracing::warn!(motif = %e, "action de la console non inscrite au JET (développement)");
            Ok(None)
        }
    }
}

/// Auteur des commandes de la console du serveur (l'accès au serveur vaut habilitation ; aucun
/// compte du back-office n'y est authentifié).
pub fn auteur_console() -> laravel::Result<AuteurAction> {
    AuteurAction::nouveau("console", "ADMIN", OrigineAction::Cli, false)
        .map_err(|e| laravel::Error::new(500, e))
}

/// Inscrit une action de la console sur un compte ou un jeton (`PARAM_MODIFIE`), avant la
/// modification. `contenu` : état après l'action, sans secret ; seule son empreinte est inscrite,
/// avec les `champs` du résumé.
pub async fn console_param(
    registre: &Registre,
    table: &str,
    objet: &str,
    operation: &str,
    contenu: &serde_json::Value,
    champs: Vec<(&str, ValeurCanonique)>,
) -> laravel::Result<()> {
    let auteur = auteur_console()?;
    let mut diff = vec![("operation", ValeurCanonique::chaine(operation))];
    diff.extend(champs);
    inscrire(
        registre,
        CodeJet::ParamModifie,
        Some(operateur(&auteur)),
        vec![
            ("domaine", ValeurCanonique::chaine("UTILISATEUR")),
            ("table", ValeurCanonique::chaine(table)),
            ("id", ValeurCanonique::chaine(objet)),
            // Comptes et jetons ne sont pas versionnés (écart provisoire à REF D2).
            ("version", ValeurCanonique::Entier(1)),
            (
                "hash_contenu",
                ValeurCanonique::chaine(&sha512(contenu.to_string().as_bytes()).en_hex()),
            ),
            (
                "resume_diff",
                ValeurCanonique::Tableau(vec![ValeurCanonique::objet(diff)]),
            ),
            ("auteur", auteur.en_valeur()),
        ],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_exigee_en_production_ou_chaine_configuree() {
        assert!(trace_exigee(true, None));
        assert!(trace_exigee(false, Some("SRV-E01")));
        assert!(!trace_exigee(false, None));
        assert!(!trace_exigee(false, Some(" ")));
    }

    #[test]
    fn echecs_agreges() {
        let inscrits: Vec<u64> = (1..=100).filter(|n| echec_inscrit(*n)).collect();
        assert_eq!(inscrits, [1, 2, 3, 4, 5, 10, 20, 40, 80]);
    }
}
