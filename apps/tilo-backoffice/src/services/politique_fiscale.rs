// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Politique de validation des paramètres fiscaux (classes fiscales, taux, matrice de TVA),
//! D-MCP-02 tranchée le 2026-12-21 par l'utilisateur : « l'objectif du projet est un site
//! simple par pilotage IA ; les opérations manuelles et répétitives ne doivent pas avoir lieu ».
//!
//! - `HUMAIN` (défaut) : double validation (REF § 1.5, D-STO-10) ; l'agent MCP ne fait que
//!   proposer, un humain décide au back-office, une seule fois par lot.
//! - `AGENT_MANDATE` : l'agent MCP valide ses propres propositions par mandat de l'exploitant.
//!   Activation explicite seulement (`TILO_MCP_VALIDATION_FISCALE=AGENT_MANDATE`).
//!
//! La double validation n'est **pas** une obligation légale (BOI-TVA-DECLA-30-10-30 § 130 : la
//! sécurisation « ne vise pas la restriction des droits d'accès ») mais un choix de conception
//! (D-STO-10) ; la preuve fiscale reste l'inscription en ajout seul et le JET chaîné et
//! doublement signé (LEG-SECU-01, TECH-JET-01). Chaque changement de politique effectif est
//! inscrit au JET (`PARAM_MODIFIE`, table `mcp.politique_validation_fiscale`, version de la
//! politique, version logicielle) ; c'est cette trace que le back-office affiche.

use serde::Serialize;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::{CodeJet, EvenementJet, RefOperateur};
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, Selection};

use crate::services::registre::{ErreurRegistre, Registre, maintenant};

/// Variable de configuration du serveur MCP qui fixe la politique.
pub const VAR_POLITIQUE: &str = "TILO_MCP_VALIDATION_FISCALE";

/// Version du texte de la politique (règles appliquées par le logiciel) ; à incrémenter si la
/// portée du mandat change.
pub const POLITIQUE_V: u32 = 1;

/// Table citée par le JET `PARAM_MODIFIE` d'un changement de politique.
pub const TABLE_POLITIQUE: &str = "mcp.politique_validation_fiscale";

/// Politique de validation des paramètres fiscaux.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum PolitiqueValidation {
    /// Double validation humaine (défaut).
    #[default]
    Humain,
    /// L'agent MCP valide ses propres propositions par mandat.
    AgentMandate,
}

impl PolitiqueValidation {
    /// Lit la configuration : `AGENT_MANDATE` exactement ; toute autre valeur (ou l'absence)
    /// donne `HUMAIN` (activation explicite seulement).
    #[must_use]
    pub fn depuis_texte(texte: Option<&str>) -> Self {
        match texte.map(str::trim) {
            Some("AGENT_MANDATE") => PolitiqueValidation::AgentMandate,
            _ => PolitiqueValidation::Humain,
        }
    }

    /// Code inscrit au JET et affiché.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            PolitiqueValidation::Humain => "HUMAIN",
            PolitiqueValidation::AgentMandate => "AGENT_MANDATE",
        }
    }

    /// Explication affichée.
    #[must_use]
    pub const fn explication(self) -> &'static str {
        match self {
            PolitiqueValidation::Humain => {
                "Double validation : l'IA propose, un humain accepte ou refuse chaque lot en une \
                 seule décision."
            }
            PolitiqueValidation::AgentMandate => {
                "Validation par mandat : l'IA applique elle-même ses paramétrages fiscaux ; \
                 chaque changement est inscrit au JET avec la mention du mandat."
            }
        }
    }
}

/// Dernier changement de politique inscrit au JET.
#[derive(Clone, Debug, Serialize)]
pub struct PolitiqueTracee {
    /// Code (`HUMAIN` ou `AGENT_MANDATE`).
    pub politique: String,
    /// Numéro du changement (1, 2…).
    pub version: i64,
    /// Chaîne serveur.
    pub source: String,
    /// Position du JET.
    pub seq: u64,
    /// Horodatage (RFC 3339).
    pub horodatage: Option<String>,
    /// Opérateur (`MCP:<compte>`).
    pub auteur: Option<String>,
}

fn chaine(v: Option<&ValeurCanonique>) -> Option<String> {
    match v {
        Some(ValeurCanonique::Chaine(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Lit, dans la chaîne serveur, le dernier changement de politique (`None` : jamais changée,
/// donc `HUMAIN` ; ou chaîne serveur non configurée).
pub async fn derniere_tracee(
    registre: &Registre,
) -> Result<Option<PolitiqueTracee>, ErreurRegistre> {
    let Ok(serveur) = registre.serveur() else {
        return Ok(None);
    };
    let source = serveur.source_id().as_str().to_owned();
    let selection = Selection {
        source: Some(&source),
        ..Selection::default()
    };
    let mut decalage = 0u32;
    loop {
        let lignes = registre
            .depot()
            .lister_canons("JET", &selection, LIMITE_BALAYAGE, decalage)
            .await?;
        for l in &lignes {
            let Ok(e) = EvenementJet::depuis_canon(&l.canon) else {
                continue;
            };
            if e.code != CodeJet::ParamModifie
                || chaine(e.details.get("table")).as_deref() != Some(TABLE_POLITIQUE)
            {
                continue;
            }
            let apres = match e.details.get("resume_diff") {
                Some(ValeurCanonique::Tableau(t)) => match t.first() {
                    Some(ValeurCanonique::Objet(o)) => chaine(o.get("apres")),
                    _ => None,
                },
                _ => None,
            };
            let version = match e.details.get("version") {
                Some(ValeurCanonique::Entier(n)) => *n,
                _ => 0,
            };
            return Ok(Some(PolitiqueTracee {
                politique: apres.unwrap_or_else(|| "HUMAIN".to_owned()),
                version,
                source: l.resume.source_id.clone(),
                seq: l.resume.seq,
                horodatage: l.resume.horodatage.clone(),
                auteur: e.operateur.map(|o| o.nom_affiche),
            }));
        }
        if lignes.len() < LIMITE_BALAYAGE as usize {
            return Ok(None);
        }
        decalage = decalage.saturating_add(LIMITE_BALAYAGE);
    }
}

/// Inscrit au JET (`PARAM_MODIFIE`, chaîne serveur) la politique `politique` si elle diffère
/// de la dernière inscrite (`HUMAIN` implicite) ; `None` si rien n'a changé. Les détails
/// citent la politique avant et après, la version de la politique et la version logicielle
/// (CLAUDE.md règle 10 ; aussi portée par l'en-tête de l'événement).
pub async fn tracer_si_changee(
    registre: &Registre,
    politique: PolitiqueValidation,
    auteur: &AuteurAction,
    operateur: RefOperateur,
) -> Result<Option<EnregistrementScelle>, ErreurRegistre> {
    let serveur = registre.serveur()?;
    let derniere = derniere_tracee(registre).await?;
    let avant = derniere
        .as_ref()
        .map_or_else(|| "HUMAIN".to_owned(), |d| d.politique.clone());
    if avant == politique.code() {
        return Ok(None);
    }
    let version = derniere.as_ref().map_or(0, |d| d.version).saturating_add(1);
    let version_logicielle = serveur.version().as_str().to_owned();
    let canon = serde_json::json!({
        "variable": VAR_POLITIQUE,
        "politique": politique.code(),
        "politique_v": POLITIQUE_V,
        "version": version,
    });
    let empreinte = sha512(canon.to_string().as_bytes()).en_hex();
    registre.depot().enroler_serveur(serveur).await?;
    let enr = registre
        .depot()
        .journaliser_administration(
            serveur,
            CodeJet::ParamModifie,
            Some(operateur),
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_POLITIQUE)),
                ("id", ValeurCanonique::chaine(VAR_POLITIQUE)),
                ("version", ValeurCanonique::Entier(version)),
                ("hash_contenu", ValeurCanonique::chaine(&empreinte)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine("MODIFICATION")),
                        ("avant", ValeurCanonique::chaine(&avant)),
                        ("apres", ValeurCanonique::chaine(politique.code())),
                        (
                            "politique_v",
                            ValeurCanonique::Entier(i64::from(POLITIQUE_V)),
                        ),
                        (
                            "version_logicielle",
                            ValeurCanonique::chaine(&version_logicielle),
                        ),
                    ])]),
                ),
                ("auteur", auteur.en_valeur()),
            ],
            maintenant()?,
        )
        .await?;
    tracing::info!(
        avant = %avant,
        apres = politique.code(),
        version,
        "politique de validation fiscale inscrite au JET"
    );
    Ok(Some(enr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_explicite_seulement() {
        assert_eq!(
            PolitiqueValidation::depuis_texte(Some("AGENT_MANDATE")),
            PolitiqueValidation::AgentMandate
        );
        for autre in [
            None,
            Some(""),
            Some("agent_mandate"),
            Some("OUI"),
            Some("HUMAIN"),
        ] {
            assert_eq!(
                PolitiqueValidation::depuis_texte(autre),
                PolitiqueValidation::Humain
            );
        }
    }
}
