// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Second facteur des comptes back-office (D-REF-06) : politique, défis WebAuthn en session,
//! clés enrôlées et codes de secours (Argon2id, usage unique).
//!
//! Politique `DROITS_FISCAUX` (défaut) : un gestionnaire ou un administrateur ne peut écrire dans
//! le registre fiscal (import, édition, publication, validation d'une proposition) qu'après une
//! vérification WebAuthn (ou un code de secours) dans la session courante. Un compte qui a une clé
//! doit la présenter dès la connexion. `AUCUN` est réservé au développement.
//!
//! Amorçage : le premier enrôlement d'un compte est permis avec son seul mot de passe (il n'a pas
//! encore de facteur) ; les suivants exigent une session déjà vérifiée.

use laravel::db;
use laravel::errors::Status;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use tilo_fiscal::auteur::AuteurAction;

use crate::config::tilo::TiloConfig;
use crate::models::{CleWebauthn, CodeSecours, Compte};
use crate::services::journal_acces;
use crate::services::mots_de_passe;
use crate::services::registre::Registre;
use crate::services::webauthn::{
    self, AlgorithmeCle, CleConnue, DUREE_DEFI_MS, ErreurWebauthn, Rp,
};

/// Clé de session : compte dont le second facteur a été vérifié.
pub const SESSION_VERIFIE: &str = "second_facteur";
/// Clé de session : connexion en attente du second facteur.
pub const SESSION_ATTENTE: &str = "connexion_attente";
/// Clé de session : défi WebAuthn en cours.
pub const SESSION_DEFI: &str = "webauthn_defi";
/// Nombre de codes de secours générés.
pub const NB_CODES: usize = 10;
/// Alphabet des codes de secours (32 symboles sans ambiguïté : ni I, O, 0, 1).
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Politique d'exigence du second facteur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Politique {
    /// Exigé pour toute écriture fiscale.
    DroitsFiscaux,
    /// Jamais exigé (développement).
    Aucun,
}

impl Politique {
    /// Lit `TILO_SECOND_FACTEUR` ; `AUCUN` n'a d'effet que hors production.
    #[must_use]
    pub fn depuis_texte(texte: &str, production: bool) -> Self {
        if !texte.trim().eq_ignore_ascii_case("AUCUN") {
            return Politique::DroitsFiscaux;
        }
        if production {
            tracing::error!(
                "TILO_SECOND_FACTEUR=AUCUN refusé en production : second facteur exigé (D-REF-06)"
            );
            return Politique::DroitsFiscaux;
        }
        Politique::Aucun
    }
}

/// Service du second facteur (configuration).
#[derive(Clone, Debug)]
pub struct SecondFacteur {
    /// Relying party WebAuthn.
    pub rp: Rp,
    /// Politique.
    pub politique: Politique,
}

/// Champ d'erreur du refus « second facteur requis », affiché par toutes les pages.
pub const CHAMP_REQUIS: &str = "second_facteur";

/// Refus d'une écriture sans second facteur vérifié : une erreur de formulaire, pour que la
/// saisie reste à l'écran (422 pour un appel JSON).
#[must_use]
pub fn requis() -> InvalidInput {
    InvalidInput::new().with(
        CHAMP_REQUIS,
        "Rien n'est enregistré : vérifiez d'abord votre clé de sécurité, puis recommencez.",
    )
}

/// Refus lié au second facteur.
#[derive(Debug, thiserror::Error, Status)]
pub enum ErreurSecondFacteur {
    /// Cérémonie refusée.
    #[error(transparent)]
    #[status(422)]
    Webauthn(#[from] ErreurWebauthn),
    /// Hachage impossible.
    #[error(transparent)]
    #[status(500)]
    Hachage(#[from] mots_de_passe::ErreurMotDePasse),
    /// Horloge illisible.
    #[error("horloge système illisible")]
    #[status(500)]
    Horloge,
}

impl SecondFacteur {
    /// Lit la configuration (`TILO_SECOND_FACTEUR`, `TILO_WEBAUTHN_*`).
    ///
    /// `AUCUN` est ignoré en production (`APP_ENV=production`, valeur par défaut) : le second
    /// facteur reste exigé.
    #[must_use]
    pub fn depuis_config(config: &TiloConfig, production: bool) -> Self {
        let politique = Politique::depuis_texte(&config.second_facteur, production);
        if politique == Politique::Aucun {
            tracing::warn!(
                "second facteur désactivé (TILO_SECOND_FACTEUR=AUCUN) : développement seulement"
            );
        }
        SecondFacteur {
            rp: Rp {
                id: config.webauthn_rp_id.clone(),
                nom: "Tilo back-office".to_owned(),
                origine: config.webauthn_origine.clone(),
            },
            politique,
        }
    }

    /// Exige un second facteur vérifié dans la session avant une écriture fiscale.
    pub fn exiger(&self, session: &Session, compte: &Compte) -> Result<(), InvalidInput> {
        if self.politique == Politique::Aucun || est_verifie(session, compte) {
            Ok(())
        } else {
            Err(requis())
        }
    }
}

/// Vrai si le second facteur du compte a été vérifié dans cette session.
#[must_use]
pub fn est_verifie(session: &Session, compte: &Compte) -> bool {
    session.get::<u64>(SESSION_VERIFIE) == Some(compte.id)
}

/// Marque la session comme vérifiée pour le compte.
pub fn marquer_verifie(session: &Session, compte: &Compte) {
    session.put(SESSION_VERIFIE, compte.id);
}

/// Instant présent (ms Unix).
pub fn maintenant_ms() -> Result<i64, ErreurSecondFacteur> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ErreurSecondFacteur::Horloge)?
        .as_millis();
    i64::try_from(ms).map_err(|_| ErreurSecondFacteur::Horloge)
}

/// Défi WebAuthn conservé en session (usage unique, durée limitée).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Defi {
    usage: String,
    compte: u64,
    defi: String,
    expire: i64,
}

/// Tire un défi de 32 octets et le dépose en session pour `usage` (`inscription`,
/// `authentification`).
pub fn nouveau_defi(
    session: &Session,
    usage: &str,
    compte: u64,
) -> Result<[u8; 32], ErreurSecondFacteur> {
    let defi = webauthn::aleatoire::<32>()?;
    session.put(
        SESSION_DEFI,
        Defi {
            usage: usage.to_owned(),
            compte,
            defi: webauthn::b64(&defi),
            expire: maintenant_ms()?.saturating_add(DUREE_DEFI_MS),
        },
    );
    Ok(defi)
}

/// Retire le défi de la session (consommé même en cas d'échec : pas de rejeu).
pub fn consommer_defi(
    session: &Session,
    usage: &str,
    compte: u64,
) -> Result<Vec<u8>, ErreurSecondFacteur> {
    let defi: Option<Defi> = session.pull(SESSION_DEFI);
    let maintenant = maintenant_ms()?;
    match defi {
        Some(d) if d.usage == usage && d.compte == compte && d.expire >= maintenant => {
            Ok(webauthn::depuis_b64(&d.defi)?)
        }
        _ => {
            Err(ErreurWebauthn::Ceremonie("défi absent, expiré ou déjà utilisé".to_owned()).into())
        }
    }
}

/// Clés en service d'un compte : les seules proposées et acceptées à la connexion.
pub async fn cles(compte: &Compte) -> laravel::Result<Vec<CleWebauthn>> {
    let mut cles = toutes_les_cles(compte).await?;
    cles.retain(|c| c.revoquee_le.is_none());
    Ok(cles)
}

/// Clés d'un compte, retirées comprises.
pub async fn toutes_les_cles(compte: &Compte) -> laravel::Result<Vec<CleWebauthn>> {
    CleWebauthn::query()
        .filter(CleWebauthn::compte_id.eq(compte.id))
        .order_by(CleWebauthn::id)
        .get()
        .await
}

/// Retire une clé du compte : date de révocation, jamais d'effacement. `Err(motif)` : clé absente
/// ou déjà retirée, ou dernière clé en service (enrôler d'abord sa remplaçante). JET
/// `SECRET_UTILISATEUR_MODIFIE` avant le retrait (TECH-JET-01) ; `par` : `None` pour l'intéressé.
pub async fn revoquer_cle(
    registre: Option<&Registre>,
    compte: &Compte,
    cle_id: u64,
    par: Option<&AuteurAction>,
) -> laravel::Result<Result<(), &'static str>> {
    const ABSENTE: &str = "clé inconnue ou déjà retirée";
    const DERNIERE: &str = "dernière clé du compte : enrôlez d'abord sa remplaçante";
    let en_service = cles(compte).await?;
    if !en_service.iter().any(|c| c.id == cle_id) {
        return Ok(Err(ABSENTE));
    }
    if en_service.len() < 2 {
        return Ok(Err(DERNIERE));
    }
    if let Some(registre) = registre {
        journal_acces::secret_modifie(registre, compte, "CLE_WEBAUTHN", par).await?;
    }
    // Clés du compte verrouillées puis recomptées : deux retraits simultanés n'en laissent pas
    // un compte sans clé.
    let compte_id = compte.id;
    let retirees = db::query!(
        "WITH en_service AS (SELECT id FROM cles_webauthn \
           WHERE compte_id = {compte_id} AND revoquee_le IS NULL ORDER BY id FOR UPDATE) \
         UPDATE cles_webauthn SET revoquee_le = now() WHERE id = {cle_id} \
           AND id IN (SELECT id FROM en_service) AND (SELECT count(*) FROM en_service) > 1"
    )
    .update()
    .await?;
    Ok(if retirees == 1 { Ok(()) } else { Err(DERNIERE) })
}

/// Poignée d'utilisateur WebAuthn du compte (celle de sa première clé, sinon une nouvelle).
pub fn poignee(cles: &[CleWebauthn]) -> Result<Vec<u8>, ErreurSecondFacteur> {
    match cles.first() {
        Some(c) => Ok(c.poignee.clone()),
        None => Ok(webauthn::aleatoire::<32>()?.to_vec()),
    }
}

/// Vérifie une assertion pour le compte et met à jour le compteur de la clé utilisée.
pub async fn verifier_assertion(
    sf: &SecondFacteur,
    session: &Session,
    compte: &Compte,
    reponse: &str,
) -> laravel::Result<()> {
    let defi = consommer_defi(session, "authentification", compte.id)?;
    let reponse: webauthn::ReponseAuthentification = serde_json::from_str(reponse)
        .map_err(|e| ErreurSecondFacteur::from(ErreurWebauthn::Format(e.to_string())))?;
    let enrolees = cles(compte).await?;
    // Une clé d'algorithme hors politique (D-REF-06) n'est jamais proposée à la vérification.
    let (positions, connues): (Vec<usize>, Vec<CleConnue>) = enrolees
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let alg = AlgorithmeCle::depuis_cose(i64::from(c.alg))?;
            Some((
                i,
                CleConnue {
                    identifiant: c.identifiant.clone(),
                    alg,
                    point: c.cle_publique.clone(),
                    compteur: u32::try_from(c.compteur).unwrap_or(u32::MAX),
                },
            ))
        })
        .unzip();
    let (indice, compteur) = webauthn::verifier_authentification(&sf.rp, &defi, &reponse, &connues)
        .map_err(ErreurSecondFacteur::from)?;
    let position = positions.get(indice).copied();
    if let Some(cle) = position.and_then(|p| enrolees.get(p)) {
        // Compteur avancé seulement s'il n'a pas bougé depuis sa lecture : une même assertion
        // présentée deux fois en même temps n'est acceptée qu'une fois.
        let avances = CleWebauthn::query()
            .filter(CleWebauthn::id.eq(cle.id))
            .filter(CleWebauthn::compteur.eq(cle.compteur))
            .filter(CleWebauthn::revoquee_le.is_null())
            .update()
            .compteur(i64::from(compteur))
            .await?;
        if avances != 1 {
            return Err(ErreurSecondFacteur::from(ErreurWebauthn::Ceremonie(
                "clé utilisée ou retirée au même moment".to_owned(),
            ))
            .into());
        }
    }
    Ok(())
}

/// Génère un code de secours `XXXX-XXXX-XXXX` (60 bits d'aléa).
pub fn code_secours() -> Result<String, ErreurSecondFacteur> {
    let octets = webauthn::aleatoire::<12>()?;
    let mut code = String::with_capacity(14);
    for (i, o) in octets.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        let symbole = ALPHABET.get(usize::from(o & 31)).copied().unwrap_or(b'A');
        code.push(char::from(symbole));
    }
    Ok(code)
}

/// Normalise une saisie de code de secours (majuscules, tirets ajoutés), ou `None`.
#[must_use]
pub fn normaliser_code(saisie: &str) -> Option<String> {
    let brut: Vec<char> = saisie
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if brut.len() != 12
        || !brut
            .iter()
            .all(|c| c.is_ascii() && ALPHABET.contains(&(*c as u8)))
    {
        return None;
    }
    let mut code = String::with_capacity(14);
    for (i, c) in brut.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        code.push(*c);
    }
    Some(code)
}

/// Remplace les codes de secours du compte (les anciens sont marqués utilisés, jamais effacés)
/// et rend les nouveaux codes en clair, affichés une seule fois.
pub async fn regenerer_codes(compte: &Compte) -> laravel::Result<Vec<String>> {
    let anciens = CodeSecours::query()
        .filter(CodeSecours::compte_id.eq(compte.id))
        .filter(CodeSecours::utilise.eq(false))
        .get()
        .await?;
    for mut ancien in anciens {
        laravel::model::update!(ancien { utilise: true }).await?;
    }
    let mut codes = Vec::with_capacity(NB_CODES);
    for _ in 0..NB_CODES {
        let code = code_secours()?;
        let empreinte = mots_de_passe::hacher(&code)
            .await
            .map_err(ErreurSecondFacteur::from)?;
        let repere: String = code.chars().take(4).collect();
        create!(CodeSecours {
            compte_id: compte.id,
            repere: &repere,
            empreinte: &empreinte,
            utilise: false,
        })
        .await?;
        codes.push(code);
    }
    Ok(codes)
}

/// Consomme un code de secours : vrai s'il était valide et inutilisé.
pub async fn utiliser_code(compte: &Compte, saisie: &str) -> laravel::Result<bool> {
    let Some(code) = normaliser_code(saisie) else {
        return Ok(false);
    };
    let repere: String = code.chars().take(4).collect();
    let candidats = CodeSecours::query()
        .filter(CodeSecours::compte_id.eq(compte.id))
        .filter(CodeSecours::repere.eq(&repere))
        .filter(CodeSecours::utilise.eq(false))
        .get()
        .await?;
    if candidats.is_empty() {
        // Durée constante : un hachage factice.
        let _ = mots_de_passe::verifier(&code, None).await;
        return Ok(false);
    }
    for c in candidats {
        if mots_de_passe::verifier(&code, Some(&c.empreinte)).await {
            // Usage unique garanti par la base : une seule requête fait passer le code à utilisé.
            let consommes = CodeSecours::query()
                .filter(CodeSecours::id.eq(c.id))
                .filter(CodeSecours::utilise.eq(false))
                .update()
                .utilise(true)
                .await?;
            return Ok(consommes == 1);
        }
    }
    Ok(false)
}

/// Nombre de codes de secours encore utilisables.
pub async fn codes_restants(compte: &Compte) -> laravel::Result<u64> {
    CodeSecours::query()
        .filter(CodeSecours::compte_id.eq(compte.id))
        .filter(CodeSecours::utilise.eq(false))
        .count()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_facteur_toujours_exige_en_production() {
        assert_eq!(Politique::depuis_texte("AUCUN", false), Politique::Aucun);
        for texte in ["AUCUN", "aucun", " AUCUN ", "DROITS_FISCAUX", "", "?"] {
            assert_eq!(
                Politique::depuis_texte(texte, true),
                Politique::DroitsFiscaux
            );
        }
        assert_eq!(Politique::depuis_texte("", false), Politique::DroitsFiscaux);
    }

    #[test]
    fn codes_de_secours() {
        let c = code_secours().unwrap_or_default();
        assert_eq!(c.len(), 14);
        assert_eq!(normaliser_code(&c), Some(c.clone()));
        assert_eq!(
            normaliser_code(&c.to_lowercase().replace('-', " ")),
            Some(c.clone())
        );
        assert_eq!(normaliser_code("ABCD-EFGH-JKL"), None);
        assert_eq!(normaliser_code("ABCD-EFGH-JKL0"), None);
    }
}
