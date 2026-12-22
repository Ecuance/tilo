// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Horodatage **RFC 3161** (AR § 9.4) : requête en **SHA-512** (ADR 0001), client HTTP d'une
//! autorité d'horodatage (TSA) configurable, vérification immédiate de chaque jeton reçu par
//! [`tilo_verify::horodatage::verifier_jeton`] (le même code que celui du contrôleur), et TSA
//! **simulée** locale pour les tests (jamais en production).
//!
//! La TSA de production est un prestataire qualifié eIDAS (décision ouverte sur le choix du
//! prestataire) ; son URL se configure (`TILO_ARCHIVE_TSA_URL`). L'empreinte SHA-512 de son
//! certificat est remise au contrôleur hors archive (`tilo-verify archive --tsa-certificat`).

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

use aws_lc_rs::digest;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use aws_lc_rs::signature::{ECDSA_P384_SHA384_ASN1_SIGNING, EcdsaKeyPair};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{
    CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
};
use der::asn1::{Int, OctetString, SetOfVec};
use der::oid::ObjectIdentifier;
use der::{Any, Decode, Encode};
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_verify::horodatage::{
    EssCertIdV2, JetonVerifie, OID_ATTR_CONTENT_TYPE, OID_ATTR_MESSAGE_DIGEST,
    OID_ATTR_SIGNING_CERT_V2, OID_CT_TSTINFO, OID_ECDSA_SHA384, OID_SHA384, OID_SHA512,
    OID_SIGNED_DATA, SignatureTsa, SigningCertificateV2, jeton_depuis_reponse, verifier_jeton,
};
use x509_cert::Certificate;
use x509_cert::attr::Attribute;
use x509_cert::spki::AlgorithmIdentifierOwned;
use x509_tsp::cmpv2::status::{PkiStatus, PkiStatusInfo};
use x509_tsp::{
    GeneralizedTimeNanos, MessageImprint, TimeStampReq, TimeStampResp, TspVersion, TstInfo,
};

use crate::ErreurArchivage;

/// Politique d'horodatage de la TSA simulée (arc UUID `2.25` de X.667, valeur de test sans
/// signification : aucune TSA réelle ne l'emploie).
pub const POLITIQUE_SIMULEE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.25.1");

fn horo(detail: impl std::fmt::Display) -> ErreurArchivage {
    ErreurArchivage::Horodatage(detail.to_string())
}

fn alg(oid: ObjectIdentifier) -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid,
        parameters: None,
    }
}

/// Encodage DER minimal d'un entier positif big-endian (zéros de tête retirés, un zéro ajouté si
/// le bit de poids fort est à 1).
fn entier_minimal(octets: &[u8]) -> Vec<u8> {
    let debut = octets
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(octets.len().saturating_sub(1));
    let utile = octets.get(debut..).unwrap_or_default();
    if utile.first().is_some_and(|b| b & 0x80 != 0) {
        let mut v = vec![0];
        v.extend_from_slice(utile);
        v
    } else {
        utile.to_vec()
    }
}

/// Autorité d'horodatage : rend un jeton `TimeStampToken` (DER) **vérifié** sur une empreinte
/// SHA-512.
pub trait Horodateur: Send + Sync {
    /// Horodate `empreinte`.
    fn horodater(
        &self,
        empreinte: &Empreinte512,
    ) -> impl Future<Output = Result<Vec<u8>, ErreurArchivage>> + Send;
}

/// Nonce aléatoire de 16 octets, positif et en encodage minimal.
pub fn nonce() -> Result<Vec<u8>, ErreurArchivage> {
    let mut n = [0u8; 16];
    SystemRandom::new()
        .fill(&mut n)
        .map_err(|_| horo("aléa indisponible"))?;
    n[0] = (n[0] & 0x7F) | 0x01;
    Ok(n.to_vec())
}

/// Requête `TimeStampReq` DER : empreinte SHA-512, nonce, certificat de la TSA demandé.
pub fn requete_tsa(empreinte: &Empreinte512, nonce: &[u8]) -> Result<Vec<u8>, ErreurArchivage> {
    TimeStampReq {
        version: TspVersion::V1,
        message_imprint: MessageImprint {
            hash_algorithm: x509_cert::spki::AlgorithmIdentifier {
                oid: OID_SHA512,
                parameters: None,
            },
            hashed_message: OctetString::new(empreinte.octets().to_vec()).map_err(horo)?,
        },
        req_policy: None,
        nonce: Some(Int::new(nonce).map_err(horo)?),
        cert_req: true,
        extensions: None,
    }
    .to_der()
    .map_err(horo)
}

fn controler(
    jeton: &[u8],
    empreinte: &Empreinte512,
    nonce: Option<&[u8]>,
) -> Result<(), ErreurArchivage> {
    let v = verifier_jeton(jeton, empreinte, nonce).map_err(horo)?;
    if let SignatureTsa::NonVerifiee(motif) = v.signature {
        tracing::warn!(%motif, "signature de la TSA non vérifiable par cette version");
    }
    Ok(())
}

/// Exige que l'origine d'un jeton soit établie (AR § 9.4) : signature de la TSA vérifiée et
/// certificat parmi les certificats `reconnus`.
pub fn exiger_origine(
    jeton: &JetonVerifie,
    reconnus: &BTreeSet<Empreinte512>,
) -> Result<(), ErreurArchivage> {
    if let SignatureTsa::NonVerifiee(motif) = &jeton.signature {
        return Err(horo(format!("signature de la TSA non vérifiée : {motif}")));
    }
    if jeton
        .certificat_tsa_sha512
        .is_some_and(|c| reconnus.contains(&c))
    {
        Ok(())
    } else {
        Err(horo("certificat de la TSA absent des certificats reconnus"))
    }
}

/// Une dérogation porte un motif lisible, inscrit au JET.
pub(crate) fn controler_motif(motif: &str) -> Result<(), ErreurArchivage> {
    if motif.trim().is_empty() || motif.chars().count() > 500 {
        return Err(ErreurArchivage::Configuration(
            "motif de dérogation : 1 à 500 caractères".to_owned(),
        ));
    }
    Ok(())
}

/// Sans dérogation, refuse d'emblée une opération sans certificat de TSA reconnu.
pub(crate) fn exiger_certificats(
    reconnus: &BTreeSet<Empreinte512>,
    derogation: Option<&str>,
) -> Result<(), ErreurArchivage> {
    if let Some(m) = derogation {
        controler_motif(m)?;
    }
    if reconnus.is_empty() && derogation.is_none() {
        return Err(ErreurArchivage::Configuration(
            "aucun certificat de TSA reconnu (--tsa-certificat) : l'origine des jetons ne serait \
             pas établie"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Client HTTP d'une TSA (`application/timestamp-query`, RFC 3161 § 3.4).
#[derive(Debug, Clone)]
pub struct ClientTsa {
    http: reqwest::Client,
    url: String,
}

impl ClientTsa {
    /// Client sur l'URL de la TSA.
    #[must_use]
    pub fn nouveau(url: &str, http: reqwest::Client) -> Self {
        ClientTsa {
            http,
            url: url.to_owned(),
        }
    }
}

impl Horodateur for ClientTsa {
    async fn horodater(&self, empreinte: &Empreinte512) -> Result<Vec<u8>, ErreurArchivage> {
        let n = nonce()?;
        let corps = requete_tsa(empreinte, &n)?;
        let reponse = self
            .http
            .post(&self.url)
            .header("content-type", "application/timestamp-query")
            .body(corps)
            .send()
            .await
            .map_err(|e| horo(format!("TSA injoignable : {e}")))?;
        if !reponse.status().is_success() {
            return Err(horo(format!("TSA : HTTP {}", reponse.status())));
        }
        let octets = reponse.bytes().await.map_err(horo)?;
        let jeton = jeton_depuis_reponse(&octets).map_err(horo)?;
        controler(&jeton, empreinte, Some(&n))?;
        Ok(jeton)
    }
}

/// TSA simulée (tests et développement) : certificat auto-signé ECDSA P-384 portant l'usage
/// étendu `id-kp-timeStamping`, jetons signés en ECDSA P-384 / SHA-384 avec les attributs
/// `content-type`, `message-digest` et `signing-certificate-v2` (SHA-512). **Jamais en
/// production** : son certificat n'est reconnu par aucun contrôleur.
pub struct TsaSimulee {
    cle: EcdsaKeyPair,
    certificat: Certificate,
    certificat_der: Vec<u8>,
    serie: AtomicU64,
}

impl std::fmt::Debug for TsaSimulee {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TsaSimulee").finish_non_exhaustive()
    }
}

impl TsaSimulee {
    /// Nouvelle TSA (clé et certificat générés en mémoire).
    pub fn nouvelle() -> Result<Self, ErreurArchivage> {
        Self::avec_certificat(
            vec![rcgen::ExtendedKeyUsagePurpose::TimeStamping],
            (2020, 2060),
        )
    }

    /// TSA dont le certificat a les usages étendus `usages` et vaut du 1er janvier de la première
    /// année au 1er janvier de la seconde.
    fn avec_certificat(
        usages: Vec<rcgen::ExtendedKeyUsagePurpose>,
        (debut, fin): (i32, i32),
    ) -> Result<Self, ErreurArchivage> {
        let paire = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384).map_err(horo)?;
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).map_err(horo)?;
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "TSA simulee Tilo (tests)");
        params.extended_key_usages = usages;
        params.not_before = rcgen::date_time_ymd(debut, 1, 1);
        params.not_after = rcgen::date_time_ymd(fin, 1, 1);
        let cert = params.self_signed(&paire).map_err(horo)?;
        let certificat_der = cert.der().to_vec();
        let certificat = Certificate::from_der(&certificat_der).map_err(horo)?;
        let cle = EcdsaKeyPair::from_pkcs8(&ECDSA_P384_SHA384_ASN1_SIGNING, &paire.serialize_der())
            .map_err(|e| horo(format!("clé de la TSA simulée : {e}")))?;
        Ok(TsaSimulee {
            cle,
            certificat,
            certificat_der,
            serie: AtomicU64::new(1),
        })
    }

    /// SHA-512 du certificat (à fournir à `tilo-verify archive --tsa-certificat`).
    #[must_use]
    pub fn certificat_sha512(&self) -> Empreinte512 {
        sha512(&self.certificat_der)
    }

    fn maintenant() -> Result<std::time::Duration, ErreurArchivage> {
        let d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(horo)?;
        // Précision à la milliseconde (genTime sans zéros de fin superflus).
        Ok(std::time::Duration::from_millis(
            u64::try_from(d.as_millis()).map_err(horo)?,
        ))
    }

    /// Jeton `TimeStampToken` DER sur une empreinte SHA-512.
    pub fn jeton(
        &self,
        empreinte: &Empreinte512,
        nonce: Option<&[u8]>,
    ) -> Result<Vec<u8>, ErreurArchivage> {
        let serie = self.serie.fetch_add(1, Ordering::SeqCst);
        let tst = TstInfo {
            version: TspVersion::V1,
            policy: POLITIQUE_SIMULEE,
            message_imprint: MessageImprint {
                hash_algorithm: x509_cert::spki::AlgorithmIdentifier {
                    oid: OID_SHA512,
                    parameters: None,
                },
                hashed_message: OctetString::new(empreinte.octets().to_vec()).map_err(horo)?,
            },
            serial_number: Int::new(&entier_minimal(&serie.to_be_bytes())).map_err(horo)?,
            gen_time: GeneralizedTimeNanos::from_unix_duration(Self::maintenant()?)
                .map_err(horo)?,
            accuracy: None,
            ordering: false,
            nonce: nonce.map(Int::new).transpose().map_err(horo)?,
            tsa: None,
            extensions: None,
        };
        let tst_der = tst.to_der().map_err(horo)?;
        let condensat_tst = digest::digest(&digest::SHA384, &tst_der);
        let cert_hash = sha512(&self.certificat_der);
        let ess = SigningCertificateV2 {
            certs: vec![EssCertIdV2 {
                hash_algorithm: Some(alg(OID_SHA512)),
                cert_hash: OctetString::new(cert_hash.octets().to_vec()).map_err(horo)?,
                issuer_serial: None,
            }],
            policies: None,
        };
        let attribut = |oid: ObjectIdentifier, valeur: Any| -> Result<Attribute, ErreurArchivage> {
            Ok(Attribute {
                oid,
                values: SetOfVec::try_from(vec![valeur]).map_err(horo)?,
            })
        };
        let attrs = SetOfVec::try_from(vec![
            attribut(
                OID_ATTR_CONTENT_TYPE,
                Any::encode_from(&OID_CT_TSTINFO).map_err(horo)?,
            )?,
            attribut(
                OID_ATTR_MESSAGE_DIGEST,
                Any::encode_from(&OctetString::new(condensat_tst.as_ref().to_vec()).map_err(horo)?)
                    .map_err(horo)?,
            )?,
            attribut(
                OID_ATTR_SIGNING_CERT_V2,
                Any::encode_from(&ess).map_err(horo)?,
            )?,
        ])
        .map_err(horo)?;
        let a_signer = attrs.to_der().map_err(horo)?;
        let signature = self
            .cle
            .sign(&SystemRandom::new(), &a_signer)
            .map_err(|_| horo("signature de la TSA simulée"))?;
        let tbs = self.certificat.tbs_certificate();
        let signataire = SignerInfo {
            version: CmsVersion::V1,
            sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                issuer: tbs.issuer().clone(),
                serial_number: tbs.serial_number().clone(),
            }),
            digest_alg: alg(OID_SHA384),
            signed_attrs: Some(attrs),
            signature_algorithm: alg(OID_ECDSA_SHA384),
            signature: OctetString::new(signature.as_ref().to_vec()).map_err(horo)?,
            unsigned_attrs: None,
        };
        let sd = SignedData {
            version: CmsVersion::V3,
            digest_algorithms: SetOfVec::try_from(vec![alg(OID_SHA384)]).map_err(horo)?,
            encap_content_info: EncapsulatedContentInfo {
                econtent_type: OID_CT_TSTINFO,
                econtent: Some(
                    Any::encode_from(&OctetString::new(tst_der).map_err(horo)?).map_err(horo)?,
                ),
            },
            certificates: Some(CertificateSet(
                SetOfVec::try_from(vec![CertificateChoices::Certificate(
                    self.certificat.clone(),
                )])
                .map_err(horo)?,
            )),
            crls: None,
            signer_infos: SignerInfos(SetOfVec::try_from(vec![signataire]).map_err(horo)?),
        };
        ContentInfo {
            content_type: OID_SIGNED_DATA,
            content: Any::encode_from(&sd).map_err(horo)?,
        }
        .to_der()
        .map_err(horo)
    }

    /// Réponse `TimeStampResp` DER à une requête `TimeStampReq` DER (serveur HTTP de test).
    pub fn repondre(&self, requete: &[u8]) -> Result<Vec<u8>, ErreurArchivage> {
        let req = TimeStampReq::from_der(requete).map_err(horo)?;
        if req.message_imprint.hash_algorithm.oid != OID_SHA512 {
            return Err(horo("requête autre que SHA-512 refusée (ADR 0001)"));
        }
        let empreinte = Empreinte512::depuis_tranche(req.message_imprint.hashed_message.as_bytes())
            .map_err(horo)?;
        let jeton = self.jeton(&empreinte, req.nonce.as_ref().map(Int::as_bytes))?;
        TimeStampResp {
            status: PkiStatusInfo {
                status: PkiStatus::Accepted,
                status_string: None,
                fail_info: None,
            },
            time_stamp_token: Some(ContentInfo::from_der(&jeton).map_err(horo)?),
        }
        .to_der()
        .map_err(horo)
    }
}

impl Horodateur for TsaSimulee {
    async fn horodater(&self, empreinte: &Empreinte512) -> Result<Vec<u8>, ErreurArchivage> {
        let n = nonce()?;
        let jeton = self.jeton(empreinte, Some(&n))?;
        controler(&jeton, empreinte, Some(&n))?;
        Ok(jeton)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn jeton_simule_verifie_par_tilo_verify() {
        let tsa = TsaSimulee::nouvelle().unwrap();
        let h = sha512(b"manifeste");
        let n = nonce().unwrap();
        let jeton = tsa.jeton(&h, Some(&n)).unwrap();
        let v = verifier_jeton(&jeton, &h, Some(&n)).unwrap();
        assert_eq!(v.signature, SignatureTsa::Verifiee("ECDSA P-384 / SHA-384"));
        assert_eq!(v.certificat_tsa_sha512, Some(tsa.certificat_sha512()));
        assert_eq!(v.politique, "2.25.1");
        // Autre empreinte, autre nonce : refusés.
        assert!(verifier_jeton(&jeton, &sha512(b"autre"), None).is_err());
        assert!(verifier_jeton(&jeton, &h, Some(&[1, 2, 3])).is_err());
        // Octet du TSTInfo modifié : message-digest ou signature en échec.
        let p = jeton.windows(64).position(|w| w == h.octets()).unwrap();
        let mut altere = jeton.clone();
        altere[p] ^= 1;
        assert!(verifier_jeton(&altere, &sha512(b"manifeste"), None).is_err());
    }

    /// AR § 9.4, RFC 3161 § 2.3 : un certificat qui n'est pas celui d'une TSA, ou qui ne valait pas
    /// à la date du jeton, n'établit pas l'horodatage ; la production d'archive le refuse.
    #[test]
    fn certificat_sans_usage_ou_hors_validite_non_verifie() {
        use rcgen::ExtendedKeyUsagePurpose::{ServerAuth, TimeStamping};
        let h = sha512(b"manifeste");
        for (usages, annees, extrait) in [
            (vec![], (2020, 2060), "id-kp-timeStamping"),
            (vec![ServerAuth], (2020, 2060), "id-kp-timeStamping"),
            (vec![TimeStamping], (2020, 2021), "validité"),
            (vec![TimeStamping], (2059, 2060), "validité"),
        ] {
            let tsa = TsaSimulee::avec_certificat(usages, annees).unwrap();
            let jeton = tsa.jeton(&h, None).unwrap();
            // Jamais « altéré » : le jeton reste lisible, son origine n'est pas établie.
            let v = verifier_jeton(&jeton, &h, None).unwrap();
            let SignatureTsa::NonVerifiee(motif) = &v.signature else {
                panic!("{extrait} : {:?}", v.signature);
            };
            assert!(motif.contains(extrait), "{motif}");
            assert!(exiger_origine(&v, &BTreeSet::from([tsa.certificat_sha512()])).is_err());
        }
    }

    #[test]
    fn requete_et_reponse() {
        let tsa = TsaSimulee::nouvelle().unwrap();
        let h = sha512(b"zip");
        let n = nonce().unwrap();
        let reponse = tsa.repondre(&requete_tsa(&h, &n).unwrap()).unwrap();
        let jeton = jeton_depuis_reponse(&reponse).unwrap();
        verifier_jeton(&jeton, &h, Some(&n)).unwrap();
    }
}
