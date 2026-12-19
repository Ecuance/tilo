//! Authentificateur WebAuthn simulé (tests) : clé ECDSA P-384 (aws-lc-rs), objets CBOR et COSE
//! construits par `coset`, réponses au format `PublicKeyCredential.toJSON()`.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use app::services::webauthn::{
    AssertionJson, AttestationJson, ReponseAuthentification, ReponseInscription, b64, depuis_b64,
};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P384_SHA384_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use coset::cbor::value::Value;
use coset::iana;
use coset::{CborSerializable as _, CoseKeyBuilder};

pub struct Authentificateur {
    pub paire: EcdsaKeyPair,
    pub identifiant: Vec<u8>,
    pub compteur: u32,
    pub rp_id: String,
    pub origine: String,
    /// Algorithme COSE annoncé (ES384 = -35 ; -7 pour simuler un authentificateur ES256).
    pub alg: i64,
}

impl Authentificateur {
    pub fn nouveau(rp_id: &str, origine: &str) -> Self {
        Authentificateur {
            paire: EcdsaKeyPair::generate(&ECDSA_P384_SHA384_ASN1_SIGNING).unwrap(),
            identifiant: {
                let mut id = vec![0u8; 32];
                aws_lc_rs::rand::fill(&mut id).unwrap();
                id
            },
            compteur: 0,
            rp_id: rp_id.to_owned(),
            origine: origine.to_owned(),
            alg: -35,
        }
    }

    fn client_data(&self, type_: &str, defi_b64: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "type": type_,
            "challenge": defi_b64,
            "origin": self.origine,
            "crossOrigin": false
        }))
        .unwrap()
    }

    fn auth_data(&self, drapeaux: u8, suite: &[u8]) -> Vec<u8> {
        let mut d = digest(&SHA256, self.rp_id.as_bytes()).as_ref().to_vec();
        d.push(drapeaux);
        d.extend_from_slice(&self.compteur.to_be_bytes());
        d.extend_from_slice(suite);
        d
    }

    /// Réponse d'enrôlement aux options `options` (JSON des options d'inscription).
    pub fn inscrire(&mut self, options: &serde_json::Value) -> ReponseInscription {
        let defi = options["challenge"].as_str().unwrap();
        let public = self.paire.public_key().as_ref().to_vec(); // 04 ‖ x ‖ y
        let (x, y) = public[1..].split_at(48);
        let mut cle =
            CoseKeyBuilder::new_ec2_pub_key(iana::EllipticCurve::P_384, x.to_vec(), y.to_vec());
        cle = if self.alg == -35 {
            cle.algorithm(iana::Algorithm::ES384)
        } else {
            cle.algorithm(iana::Algorithm::ES256)
        };
        let cle = cle.build().to_vec().unwrap();
        let mut suite = vec![0u8; 16];
        suite.extend_from_slice(&u16::try_from(self.identifiant.len()).unwrap().to_be_bytes());
        suite.extend_from_slice(&self.identifiant);
        suite.extend_from_slice(&cle);
        let auth_data = self.auth_data(0x01 | 0x04 | 0x40, &suite);
        let objet = Value::Map(vec![
            (Value::Text("fmt".into()), Value::Text("none".into())),
            (Value::Text("attStmt".into()), Value::Map(Vec::new())),
            (Value::Text("authData".into()), Value::Bytes(auth_data)),
        ]);
        let mut octets = Vec::new();
        coset::cbor::ser::into_writer(&objet, &mut octets).unwrap();
        ReponseInscription {
            raw_id: b64(&self.identifiant),
            type_: "public-key".to_owned(),
            response: AttestationJson {
                client_data_json: b64(&self.client_data("webauthn.create", defi)),
                attestation_object: b64(&octets),
            },
        }
    }

    /// Réponse d'authentification aux options `options` ; incrémente le compteur.
    pub fn authentifier(&mut self, options: &serde_json::Value) -> ReponseAuthentification {
        let defi = options["challenge"].as_str().unwrap();
        self.compteur += 1;
        let client_data = self.client_data("webauthn.get", defi);
        let auth_data = self.auth_data(0x01 | 0x04, &[]);
        let mut message = auth_data.clone();
        message.extend_from_slice(digest(&SHA256, &client_data).as_ref());
        let signature = self.paire.sign(&SystemRandom::new(), &message).unwrap();
        ReponseAuthentification {
            raw_id: b64(&self.identifiant),
            type_: "public-key".to_owned(),
            response: AssertionJson {
                client_data_json: b64(&client_data),
                authenticator_data: b64(&auth_data),
                signature: b64(signature.as_ref()),
            },
        }
    }
}

/// Défi d'options JSON (octets).
pub fn defi(options: &serde_json::Value) -> Vec<u8> {
    depuis_b64(options["challenge"].as_str().unwrap()).unwrap()
}
