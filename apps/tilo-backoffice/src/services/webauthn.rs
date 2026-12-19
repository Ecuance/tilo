//! Second facteur WebAuthn du back-office (D-REF-06) : partie « relying party » réduite au strict
//! nécessaire, **ES384 seulement** (ECDSA P-384 / SHA-384, ADR 0001).
//!
//! - Décodage : CBOR et clés COSE par `coset` / `ciborium` ; JSON du navigateur
//!   (`PublicKeyCredential.toJSON()`) par `serde`.
//! - Vérification : signature ECDSA P-384 par `aws-lc-rs` (implémentation retenue par l'ADR 0001).
//! - Cérémonies (WebAuthn niveau 3, § 7.1 et § 7.2) : type, défi et origine du `clientDataJSON`,
//!   empreinte de l'identifiant de RP, présence de l'utilisateur, compteur de signatures
//!   (détection des clones), identifiant de clé autorisé.
//! - Attestation : `none` demandée ; l'attestation éventuellement fournie n'est **pas** évaluée
//!   (aucune confiance accordée au fabricant). La confiance vient de l'enrôlement, réservé à un
//!   compte déjà authentifié.
//!
//! **Contraintes du protocole à documenter (addendum ADR 0001 proposé)** : WebAuthn impose
//! SHA-256 pour l'empreinte de l'identifiant de RP et du `clientDataJSON` ; aucun algorithme
//! post-quantique n'est disponible chez les authentificateurs du marché. Le second facteur
//! authentifie une session et ne produit aucune preuve fiscale conservée : il est hors du champ
//! des signatures probantes (ML-DSA-87 + ECDSA P-384) de l'ADR 0001.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{ECDSA_P384_SHA384_ASN1, UnparsedPublicKey};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use coset::cbor::value::Value;
use coset::iana::{self, EnumI64 as _};
use coset::{AsCborValue as _, CoseKey, KeyType, Label, RegisteredLabelWithPrivate};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Identifiant COSE d'ES384 (ECDSA P-384 / SHA-384), seul algorithme accepté.
pub const ALG_ES384: i64 = -35;

/// Durée de validité d'un défi (millisecondes).
pub const DUREE_DEFI_MS: i64 = 300_000;

/// Taille d'une coordonnée P-384 (octets).
const TAILLE_COORDONNEE: usize = 48;

/// Drapeaux des données d'authentificateur.
const UP: u8 = 0x01;
const UV: u8 = 0x04;
const AT: u8 = 0x40;

/// Paramètres de la RP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rp {
    /// Identifiant de RP (domaine, sans schéma ni port).
    pub id: String,
    /// Nom affiché par l'authentificateur.
    pub nom: String,
    /// Origine exacte attendue dans `clientDataJSON` (ex. `https://bo.exemple.fr`).
    pub origine: String,
}

/// Erreurs de cérémonie (messages destinés au journal technique, jamais au JET).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurWebauthn {
    /// Donnée mal formée.
    #[error("réponse WebAuthn mal formée : {0}")]
    Format(String),
    /// Contrôle de cérémonie en échec (défi, origine, RP, drapeaux, clé non autorisée).
    #[error("cérémonie WebAuthn refusée : {0}")]
    Ceremonie(String),
    /// Algorithme refusé par la politique (ES384 exigé, ADR 0001).
    #[error("algorithme refusé ({0}) : seule ES384 (ECDSA P-384) est acceptée (ADR 0001)")]
    Algorithme(String),
    /// Signature invalide.
    #[error("signature WebAuthn invalide")]
    Signature,
    /// Compteur de signatures non croissant (authentificateur cloné ?).
    #[error(
        "compteur de signatures non croissant ({stocke} puis {recu}) : clé possiblement clonée"
    )]
    Compteur {
        /// Compteur connu.
        stocke: u32,
        /// Compteur reçu.
        recu: u32,
    },
}

fn format(m: impl Into<String>) -> ErreurWebauthn {
    ErreurWebauthn::Format(m.into())
}

fn ceremonie(m: impl Into<String>) -> ErreurWebauthn {
    ErreurWebauthn::Ceremonie(m.into())
}

/// Encode en base64url sans remplissage (format WebAuthn).
#[must_use]
pub fn b64(octets: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(octets)
}

/// Décode du base64url (avec ou sans remplissage).
pub fn depuis_b64(texte: &str) -> Result<Vec<u8>, ErreurWebauthn> {
    URL_SAFE_NO_PAD
        .decode(texte.trim_end_matches('='))
        .map_err(|e| format(format!("base64url : {e}")))
}

/// Octets aléatoires (générateur d'AWS-LC).
pub fn aleatoire<const N: usize>() -> Result<[u8; N], ErreurWebauthn> {
    let mut o = [0u8; N];
    aws_lc_rs::rand::fill(&mut o).map_err(|_| format("aléa indisponible"))?;
    Ok(o)
}

/// Options d'enrôlement (`PublicKeyCredentialCreationOptionsJSON`), à passer à
/// `PublicKeyCredential.parseCreationOptionsFromJSON`.
#[must_use]
pub fn options_inscription(
    rp: &Rp,
    defi: &[u8],
    poignee: &[u8],
    identifiant: &str,
    nom: &str,
    exclues: &[Vec<u8>],
) -> serde_json::Value {
    json!({
        "rp": { "id": rp.id, "name": rp.nom },
        "user": { "id": b64(poignee), "name": identifiant, "displayName": nom },
        "challenge": b64(defi),
        "pubKeyCredParams": [{ "type": "public-key", "alg": ALG_ES384 }],
        "timeout": DUREE_DEFI_MS,
        "excludeCredentials": exclues
            .iter()
            .map(|id| json!({ "type": "public-key", "id": b64(id) }))
            .collect::<Vec<_>>(),
        "authenticatorSelection": {
            "residentKey": "discouraged",
            "userVerification": "preferred"
        },
        "attestation": "none"
    })
}

/// Options d'authentification (`PublicKeyCredentialRequestOptionsJSON`).
#[must_use]
pub fn options_authentification(rp: &Rp, defi: &[u8], cles: &[Vec<u8>]) -> serde_json::Value {
    json!({
        "challenge": b64(defi),
        "timeout": DUREE_DEFI_MS,
        "rpId": rp.id,
        "allowCredentials": cles
            .iter()
            .map(|id| json!({ "type": "public-key", "id": b64(id) }))
            .collect::<Vec<_>>(),
        "userVerification": "preferred"
    })
}

/// Partie `response` d'un enrôlement (`AuthenticatorAttestationResponseJSON`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttestationJson {
    /// `clientDataJSON` (base64url).
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    /// `attestationObject` (base64url).
    #[serde(rename = "attestationObject")]
    pub attestation_object: String,
}

/// Réponse d'enrôlement (`RegistrationResponseJSON`, champs utiles).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReponseInscription {
    /// Identifiant de clé (base64url).
    #[serde(rename = "rawId")]
    pub raw_id: String,
    /// Type (`public-key`).
    #[serde(rename = "type")]
    pub type_: String,
    /// Réponse de l'authentificateur.
    pub response: AttestationJson,
}

/// Partie `response` d'une authentification (`AuthenticatorAssertionResponseJSON`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssertionJson {
    /// `clientDataJSON` (base64url).
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    /// `authenticatorData` (base64url).
    #[serde(rename = "authenticatorData")]
    pub authenticator_data: String,
    /// Signature DER (base64url).
    pub signature: String,
}

/// Réponse d'authentification (`AuthenticationResponseJSON`, champs utiles).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReponseAuthentification {
    /// Identifiant de clé (base64url).
    #[serde(rename = "rawId")]
    pub raw_id: String,
    /// Type (`public-key`).
    #[serde(rename = "type")]
    pub type_: String,
    /// Réponse de l'authentificateur.
    pub response: AssertionJson,
}

/// Clé enrôlée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleEnrolee {
    /// Identifiant de clé.
    pub identifiant: Vec<u8>,
    /// Point public P-384 non compressé (`04 ‖ x ‖ y`, 97 octets).
    pub point: Vec<u8>,
    /// Compteur de signatures initial.
    pub compteur: u32,
    /// AAGUID de l'authentificateur (non vérifié, informatif).
    pub aaguid: [u8; 16],
    /// Vérification de l'utilisateur (PIN, biométrie) effectuée à l'enrôlement.
    pub uv: bool,
}

#[derive(Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    type_: String,
    challenge: String,
    origin: String,
    #[serde(rename = "crossOrigin", default)]
    cross_origin: bool,
}

fn verifier_client_data(
    rp: &Rp,
    brut: &[u8],
    type_attendu: &str,
    defi: &[u8],
) -> Result<(), ErreurWebauthn> {
    let cd: ClientData =
        serde_json::from_slice(brut).map_err(|e| format(format!("clientDataJSON : {e}")))?;
    if cd.type_ != type_attendu {
        return Err(ceremonie(format!(
            "type {} au lieu de {type_attendu}",
            cd.type_
        )));
    }
    if depuis_b64(&cd.challenge)? != defi {
        return Err(ceremonie("défi inattendu (rejeu ou cérémonie expirée)"));
    }
    if cd.origin != rp.origine {
        return Err(ceremonie(format!("origine {} non autorisée", cd.origin)));
    }
    if cd.cross_origin {
        return Err(ceremonie("cérémonie inter-origines refusée"));
    }
    Ok(())
}

/// Données d'authentificateur : empreinte de RP, drapeaux, compteur, reste.
struct DonneesAuth<'a> {
    drapeaux: u8,
    compteur: u32,
    reste: &'a [u8],
}

fn lire_donnees_auth<'a>(rp: &Rp, octets: &'a [u8]) -> Result<DonneesAuth<'a>, ErreurWebauthn> {
    let (hash_rp, suite) = octets
        .split_at_checked(32)
        .ok_or_else(|| format("authenticatorData trop court"))?;
    // SHA-256 imposé par WebAuthn (rpIdHash), hors champ des empreintes probantes (ADR 0001).
    if hash_rp != digest(&SHA256, rp.id.as_bytes()).as_ref() {
        return Err(ceremonie("empreinte d'identifiant de RP différente"));
    }
    let (&drapeaux, suite) = suite
        .split_first()
        .ok_or_else(|| format("authenticatorData trop court"))?;
    let (compteur, reste) = suite
        .split_first_chunk::<4>()
        .ok_or_else(|| format("authenticatorData trop court"))?;
    if drapeaux & UP == 0 {
        return Err(ceremonie("présence de l'utilisateur non constatée"));
    }
    Ok(DonneesAuth {
        drapeaux,
        compteur: u32::from_be_bytes(*compteur),
        reste,
    })
}

fn entier(v: &Value) -> Option<i128> {
    match v {
        Value::Integer(i) => Some(i128::from(*i)),
        _ => None,
    }
}

/// Point P-384 non compressé d'une clé COSE EC2 / ES384 / P-384 ; tout autre algorithme est refusé.
fn point_es384(cle: &CoseKey) -> Result<Vec<u8>, ErreurWebauthn> {
    let alg = match &cle.alg {
        Some(RegisteredLabelWithPrivate::Assigned(a)) => a.to_i64(),
        Some(RegisteredLabelWithPrivate::PrivateUse(a)) => *a,
        Some(RegisteredLabelWithPrivate::Text(t)) => {
            return Err(ErreurWebauthn::Algorithme(t.clone()));
        }
        None => return Err(ErreurWebauthn::Algorithme("absent".to_owned())),
    };
    if alg != ALG_ES384 {
        let nom = match alg {
            -7 => "ES256".to_owned(),
            -8 => "EdDSA".to_owned(),
            -257 => "RS256".to_owned(),
            autre => format!("COSE {autre}"),
        };
        return Err(ErreurWebauthn::Algorithme(nom));
    }
    if cle.kty != KeyType::Assigned(iana::KeyType::EC2) {
        return Err(ErreurWebauthn::Algorithme("type de clé non EC2".to_owned()));
    }
    let param = |l: i64| {
        cle.params
            .iter()
            .find(|(k, _)| *k == Label::Int(l))
            .map(|(_, v)| v)
    };
    if param(iana::Ec2KeyParameter::Crv.to_i64()).and_then(entier)
        != Some(i128::from(iana::EllipticCurve::P_384.to_i64()))
    {
        return Err(ErreurWebauthn::Algorithme(
            "courbe autre que P-384".to_owned(),
        ));
    }
    let coordonnee = |l: i64| match param(l) {
        Some(Value::Bytes(b)) if b.len() == TAILLE_COORDONNEE => Ok(b.clone()),
        _ => Err(format("coordonnée P-384 absente ou de mauvaise taille")),
    };
    let x = coordonnee(iana::Ec2KeyParameter::X.to_i64())?;
    let y = coordonnee(iana::Ec2KeyParameter::Y.to_i64())?;
    let mut point = Vec::with_capacity(1 + 2 * TAILLE_COORDONNEE);
    point.push(0x04);
    point.extend_from_slice(&x);
    point.extend_from_slice(&y);
    Ok(point)
}

/// Vérifie un enrôlement (WebAuthn § 7.1) pour le défi `defi`.
pub fn verifier_inscription(
    rp: &Rp,
    defi: &[u8],
    reponse: &ReponseInscription,
) -> Result<CleEnrolee, ErreurWebauthn> {
    if reponse.type_ != "public-key" {
        return Err(format("type de justificatif inattendu"));
    }
    let client_data = depuis_b64(&reponse.response.client_data_json)?;
    verifier_client_data(rp, &client_data, "webauthn.create", defi)?;
    let objet = depuis_b64(&reponse.response.attestation_object)?;
    let valeur: Value = coset::cbor::de::from_reader(objet.as_slice())
        .map_err(|e| format(format!("attestationObject : {e}")))?;
    let Value::Map(entrees) = valeur else {
        return Err(format("attestationObject : table attendue"));
    };
    let auth_data = entrees
        .iter()
        .find_map(|(k, v)| match (k, v) {
            (Value::Text(t), Value::Bytes(b)) if t == "authData" => Some(b.clone()),
            _ => None,
        })
        .ok_or_else(|| format("authData absent"))?;
    let donnees = lire_donnees_auth(rp, &auth_data)?;
    if donnees.drapeaux & AT == 0 {
        return Err(format("données de justificatif absentes"));
    }
    let (aaguid, suite) = donnees
        .reste
        .split_first_chunk::<16>()
        .ok_or_else(|| format("AAGUID absent"))?;
    let (longueur, suite) = suite
        .split_first_chunk::<2>()
        .ok_or_else(|| format("longueur d'identifiant absente"))?;
    let (identifiant, suite) = suite
        .split_at_checked(usize::from(u16::from_be_bytes(*longueur)))
        .ok_or_else(|| format("identifiant de clé tronqué"))?;
    if identifiant.is_empty() {
        return Err(format("identifiant de clé vide"));
    }
    if depuis_b64(&reponse.raw_id)? != identifiant {
        return Err(ceremonie("rawId différent de l'identifiant attesté"));
    }
    let mut lecteur = suite;
    let cle_cbor: Value = coset::cbor::de::from_reader(&mut lecteur)
        .map_err(|e| format(format!("clé COSE : {e}")))?;
    let cle =
        CoseKey::from_cbor_value(cle_cbor).map_err(|e| format(format!("clé COSE : {e:?}")))?;
    let point = point_es384(&cle)?;
    Ok(CleEnrolee {
        identifiant: identifiant.to_vec(),
        point,
        compteur: donnees.compteur,
        aaguid: *aaguid,
        uv: donnees.drapeaux & UV != 0,
    })
}

/// Clé connue, pour une authentification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleConnue {
    /// Identifiant de clé.
    pub identifiant: Vec<u8>,
    /// Point public P-384 non compressé.
    pub point: Vec<u8>,
    /// Dernier compteur connu.
    pub compteur: u32,
}

/// Vérifie une authentification (WebAuthn § 7.2) parmi `cles` ; renvoie l'indice de la clé
/// utilisée et son nouveau compteur.
pub fn verifier_authentification(
    rp: &Rp,
    defi: &[u8],
    reponse: &ReponseAuthentification,
    cles: &[CleConnue],
) -> Result<(usize, u32), ErreurWebauthn> {
    if reponse.type_ != "public-key" {
        return Err(format("type de justificatif inattendu"));
    }
    let identifiant = depuis_b64(&reponse.raw_id)?;
    let (indice, cle) = cles
        .iter()
        .enumerate()
        .find(|(_, c)| c.identifiant == identifiant)
        .ok_or_else(|| ceremonie("clé non enrôlée pour ce compte"))?;
    let client_data = depuis_b64(&reponse.response.client_data_json)?;
    verifier_client_data(rp, &client_data, "webauthn.get", defi)?;
    let auth_data = depuis_b64(&reponse.response.authenticator_data)?;
    let donnees = lire_donnees_auth(rp, &auth_data)?;
    let signature = depuis_b64(&reponse.response.signature)?;
    // Message signé : authenticatorData ‖ SHA-256(clientDataJSON) (SHA-256 imposé par WebAuthn).
    let mut message = auth_data.clone();
    message.extend_from_slice(digest(&SHA256, &client_data).as_ref());
    UnparsedPublicKey::new(&ECDSA_P384_SHA384_ASN1, &cle.point)
        .verify(&message, &signature)
        .map_err(|_| ErreurWebauthn::Signature)?;
    if (cle.compteur != 0 || donnees.compteur != 0) && donnees.compteur <= cle.compteur {
        return Err(ErreurWebauthn::Compteur {
            stocke: cle.compteur,
            recu: donnees.compteur,
        });
    }
    Ok((indice, donnees.compteur))
}
