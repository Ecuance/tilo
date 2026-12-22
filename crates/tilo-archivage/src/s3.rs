// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Dépôt WORM sur stockage objet compatible S3 avec **Object Lock en mode `COMPLIANCE`**
//! (AR § 10 ; CLAUDE.md règles 6 et 7).
//!
//! Client minimal, écrit en interne sur le protocole documenté (API REST S3, signature AWS
//! Signature Version 4) : **dépôt**, **état** et **relecture** seulement. Ce client n'expose
//! **aucune** opération de suppression, d'écrasement ou de raccourcissement de rétention : un dépôt
//! porte `If-None-Match: *` (jamais d'écrasement), le mode `COMPLIANCE` et la date de fin de
//! rétention ([`crate::retention`]).
//!
//! Note cryptographique (ADR 0001) : SigV4 impose HMAC-SHA-256 et l'en-tête
//! `x-amz-content-sha256` ; ce sont des **exigences du protocole d'authentification** auprès du
//! stockage, pas des preuves. L'intégrité probante de l'archive repose sur SHA-512, ML-DSA-87 et
//! ECDSA P-384 (manifeste, sceau, fichier `.sha512`) et sur la relecture après dépôt. Écart
//! documenté : pas d'AWS SDK (dépendance lourde), URL de style chemin (`<point>/<seau>/<clé>`).

use std::collections::BTreeMap;

use aws_lc_rs::{digest, hmac};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tilo_fiscal::hachage::{en_hex, sha512};
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::ErreurArchivage;
use crate::retention::date_object_lock;

fn depot(detail: impl Into<String>) -> ErreurArchivage {
    ErreurArchivage::Depot(detail.into())
}

fn sha256_hex(octets: &[u8]) -> String {
    en_hex(digest::digest(&digest::SHA256, octets).as_ref())
}

/// Identifiants S3 (clé d'accès, secret, région).
#[derive(Clone)]
pub struct IdentifiantsS3 {
    /// Identifiant de clé d'accès.
    pub cle_acces: String,
    /// Secret (jamais journalisé).
    pub secret: String,
    /// Région de signature (ex. `fr-par`).
    pub region: String,
}

impl std::fmt::Debug for IdentifiantsS3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentifiantsS3")
            .field("cle_acces", &self.cle_acces)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// Encodage URI de SigV4 (caractères non réservés `A-Z a-z 0-9 - . _ ~` conservés ; `/` conservé
/// si `garder_barre`).
#[must_use]
pub fn encoder_uri(texte: &str, garder_barre: bool) -> String {
    let mut s = String::with_capacity(texte.len());
    for b in texte.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'.' | b'_' | b'~')
            || (garder_barre && b == b'/')
        {
            s.push(char::from(b));
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// Requête à signer (SigV4).
#[derive(Debug, Clone)]
pub struct RequeteSigV4<'a> {
    /// Méthode HTTP.
    pub methode: &'a str,
    /// Chemin URI déjà encodé.
    pub chemin: &'a str,
    /// Chaîne de requête canonique (vide si aucune).
    pub requete: &'a str,
    /// En-têtes signés : noms en minuscules, valeurs sans espaces de bord (`host`,
    /// `x-amz-date`, `x-amz-content-sha256` au moins).
    pub entetes: &'a BTreeMap<String, String>,
    /// SHA-256 hexadécimal de la charge (ou `UNSIGNED-PAYLOAD`).
    pub charge_sha256: &'a str,
    /// Date ISO 8601 de base (`AAAAMMJJTHHMMSSZ`).
    pub date: &'a str,
}

/// En-tête `Authorization` AWS Signature Version 4 pour le service `s3`.
pub fn autorisation_sigv4(
    r: &RequeteSigV4<'_>,
    ids: &IdentifiantsS3,
) -> Result<String, ErreurArchivage> {
    let jour = r
        .date
        .get(..8)
        .ok_or_else(|| depot("date SigV4 invalide"))?;
    let signes: Vec<&str> = r.entetes.keys().map(String::as_str).collect();
    let signes = signes.join(";");
    let mut canonique = format!("{}\n{}\n{}\n", r.methode, r.chemin, r.requete);
    for (k, v) in r.entetes {
        canonique.push_str(&format!("{k}:{}\n", v.trim()));
    }
    canonique.push_str(&format!("\n{signes}\n{}", r.charge_sha256));
    let portee = format!("{jour}/{}/s3/aws4_request", ids.region);
    let a_signer = format!(
        "AWS4-HMAC-SHA256\n{}\n{portee}\n{}",
        r.date,
        sha256_hex(canonique.as_bytes())
    );
    let mut cle = format!("AWS4{}", ids.secret).into_bytes();
    for morceau in [jour, ids.region.as_str(), "s3", "aws4_request"] {
        cle = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &cle), morceau.as_bytes())
            .as_ref()
            .to_vec();
    }
    let signature = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &cle),
        a_signer.as_bytes(),
    );
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={}/{portee}, SignedHeaders={signes}, Signature={}",
        ids.cle_acces,
        en_hex(signature.as_ref())
    ))
}

/// Date SigV4 (`AAAAMMJJTHHMMSSZ`) d'un horodatage.
#[must_use]
pub fn date_sigv4(h: Horodatage) -> String {
    let t = h.en_rfc3339(); // AAAA-MM-JJTHH:MM:SS.mmmZ
    let mut s: String = t
        .chars()
        .take(19)
        .filter(|c| *c != '-' && *c != ':')
        .collect();
    s.push('Z');
    s
}

/// Configuration du dépôt.
#[derive(Debug, Clone)]
pub struct ConfigS3 {
    /// Point d'accès (`https://s3.fr-par.exemple.fr`, sans barre finale).
    pub point_acces: String,
    /// Seau (créé avec Object Lock activé : vérifié à la relecture de chaque objet).
    pub seau: String,
    /// Préfixe des clés (ex. `archives/123456789/`), éventuellement vide.
    pub prefixe: String,
    /// Identifiants.
    pub identifiants: IdentifiantsS3,
}

/// Accusé de dépôt d'un objet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecuDepot {
    /// Clé de l'objet.
    pub cle: String,
    /// Identifiant de version rendu par le stockage, s'il y en a un.
    pub version_id: Option<String>,
}

/// État d'un objet relu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EtatObjet {
    /// Taille.
    pub taille: u64,
    /// Mode de verrouillage (`COMPLIANCE` attendu).
    pub mode_verrou: Option<String>,
    /// Fin de rétention annoncée (`x-amz-object-lock-retain-until-date`).
    pub retenu_jusqu_au: Option<String>,
}

/// Client S3 de dépôt WORM (sans suppression).
#[derive(Debug, Clone)]
pub struct ClientS3 {
    http: reqwest::Client,
    config: ConfigS3,
    hote: String,
}

impl ClientS3 {
    /// Client sur un `reqwest::Client` fourni (TLS configuré par l'appelant).
    pub fn nouveau(config: ConfigS3, http: reqwest::Client) -> Result<Self, ErreurArchivage> {
        let sans_schema = config
            .point_acces
            .strip_prefix("https://")
            .or_else(|| config.point_acces.strip_prefix("http://"))
            .ok_or_else(|| {
                ErreurArchivage::Configuration("point d'accès S3 : http(s):// attendu".to_owned())
            })?;
        let hote = sans_schema.split('/').next().unwrap_or_default().to_owned();
        if hote.is_empty() || config.seau.is_empty() {
            return Err(ErreurArchivage::Configuration(
                "point d'accès ou seau S3 vide".to_owned(),
            ));
        }
        Ok(ClientS3 { http, config, hote })
    }

    /// Clé complète d'un nom de fichier.
    #[must_use]
    pub fn cle(&self, nom: &str) -> String {
        format!("{}{nom}", self.config.prefixe)
    }

    /// Destination lisible (`s3://seau/clé`), inscrite au JET.
    #[must_use]
    pub fn destination(&self, nom: &str) -> String {
        format!("s3://{}/{}", self.config.seau, self.cle(nom))
    }

    fn requete(
        &self,
        methode: reqwest::Method,
        nom: &str,
        mut entetes: BTreeMap<String, String>,
        charge: &[u8],
        maintenant: Horodatage,
    ) -> Result<reqwest::RequestBuilder, ErreurArchivage> {
        let chemin = format!(
            "/{}/{}",
            encoder_uri(&self.config.seau, false),
            encoder_uri(&self.cle(nom), true)
        );
        let date = date_sigv4(maintenant);
        let charge_sha256 = sha256_hex(charge);
        entetes.insert("host".to_owned(), self.hote.clone());
        entetes.insert("x-amz-date".to_owned(), date.clone());
        entetes.insert("x-amz-content-sha256".to_owned(), charge_sha256.clone());
        let autorisation = autorisation_sigv4(
            &RequeteSigV4 {
                methode: methode.as_str(),
                chemin: &chemin,
                requete: "",
                entetes: &entetes,
                charge_sha256: &charge_sha256,
                date: &date,
            },
            &self.config.identifiants,
        )?;
        let url = format!("{}{chemin}", self.config.point_acces.trim_end_matches('/'));
        let mut r = self.http.request(methode, url);
        for (k, v) in &entetes {
            if k != "host" {
                r = r.header(k.as_str(), v.as_str());
            }
        }
        Ok(r.header("authorization", autorisation))
    }

    /// Dépose un objet **sans jamais écraser** (`If-None-Match: *`), verrouillé en
    /// `COMPLIANCE` jusqu'au lendemain de `retain_until`. Objet déjà présent : erreur.
    pub async fn deposer(
        &self,
        nom: &str,
        contenu: &[u8],
        retain_until: DateMetier,
        maintenant: Horodatage,
    ) -> Result<RecuDepot, ErreurArchivage> {
        self.poser(nom, contenu, retain_until, maintenant)
            .await?
            .ok_or_else(|| depot(format!("{nom} existe déjà dans le seau : jamais écrasé")))
    }

    /// Dépose un objet comme [`ClientS3::deposer`], ou **reprend** un dépôt interrompu : un objet
    /// déjà présent n'est accepté que s'il est identique et conforme ([`ClientS3::controler`]),
    /// et n'est jamais écrasé. Dans les deux cas l'objet est relu. Rend `true` pour une reprise.
    pub async fn deposer_ou_reprendre(
        &self,
        nom: &str,
        contenu: &[u8],
        retain_until: DateMetier,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurArchivage> {
        let repris = self
            .poser(nom, contenu, retain_until, maintenant)
            .await?
            .is_none();
        self.controler(nom, contenu, retain_until, maintenant)
            .await?;
        Ok(repris)
    }

    /// Relit un objet et exige : verrou `COMPLIANCE`, rétention au moins égale à celle demandée,
    /// contenu identique (SHA-512).
    pub async fn controler(
        &self,
        nom: &str,
        contenu: &[u8],
        retain_until: DateMetier,
        maintenant: Horodatage,
    ) -> Result<(), ErreurArchivage> {
        let etat = self.etat(nom, maintenant).await?;
        if etat.mode_verrou.as_deref() != Some("COMPLIANCE") {
            return Err(depot(format!("{nom} : verrou COMPLIANCE absent")));
        }
        let attendu = date_object_lock(retain_until)?;
        let retenu = etat.retenu_jusqu_au.unwrap_or_default();
        if retenu.get(..10).unwrap_or_default() < attendu.get(..10).unwrap_or_default() {
            return Err(depot(format!(
                "{nom} : rétention {retenu} inférieure à {attendu}"
            )));
        }
        if u64::try_from(contenu.len()).ok() != Some(etat.taille)
            || sha512(&self.lire(nom, maintenant).await?) != sha512(contenu)
        {
            return Err(depot(format!(
                "{nom} : contenu du seau différent du fichier local (jamais écrasé)"
            )));
        }
        Ok(())
    }

    /// Dépôt conditionnel ; `None` si l'objet existe déjà (HTTP 412).
    async fn poser(
        &self,
        nom: &str,
        contenu: &[u8],
        retain_until: DateMetier,
        maintenant: Horodatage,
    ) -> Result<Option<RecuDepot>, ErreurArchivage> {
        let mut entetes = BTreeMap::new();
        entetes.insert("if-none-match".to_owned(), "*".to_owned());
        entetes.insert("x-amz-object-lock-mode".to_owned(), "COMPLIANCE".to_owned());
        entetes.insert(
            "x-amz-object-lock-retain-until-date".to_owned(),
            date_object_lock(retain_until)?,
        );
        // Somme de contrôle de transport exigée par S3 pour un dépôt verrouillé (protocole).
        entetes.insert(
            "x-amz-checksum-sha256".to_owned(),
            STANDARD.encode(digest::digest(&digest::SHA256, contenu).as_ref()),
        );
        let reponse = self
            .requete(reqwest::Method::PUT, nom, entetes, contenu, maintenant)?
            .header("content-type", "application/octet-stream")
            .body(contenu.to_vec())
            .send()
            .await
            .map_err(|e| depot(format!("PUT {nom} : {e}")))?;
        let statut = reponse.status();
        if statut == reqwest::StatusCode::PRECONDITION_FAILED {
            return Ok(None);
        }
        if !statut.is_success() {
            return Err(depot(format!("PUT {nom} refusé : HTTP {statut}")));
        }
        let version_id = reponse
            .headers()
            .get("x-amz-version-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok(Some(RecuDepot {
            cle: self.cle(nom),
            version_id,
        }))
    }

    /// État d'un objet (`HEAD`).
    pub async fn etat(
        &self,
        nom: &str,
        maintenant: Horodatage,
    ) -> Result<EtatObjet, ErreurArchivage> {
        let reponse = self
            .requete(reqwest::Method::HEAD, nom, BTreeMap::new(), b"", maintenant)?
            .send()
            .await
            .map_err(|e| depot(format!("HEAD {nom} : {e}")))?;
        if !reponse.status().is_success() {
            return Err(depot(format!("HEAD {nom} : HTTP {}", reponse.status())));
        }
        let entete = |n: &str| {
            reponse
                .headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let taille = entete("content-length")
            .and_then(|t| t.parse::<u64>().ok())
            .ok_or_else(|| depot(format!("HEAD {nom} : taille absente")))?;
        Ok(EtatObjet {
            taille,
            mode_verrou: entete("x-amz-object-lock-mode"),
            retenu_jusqu_au: entete("x-amz-object-lock-retain-until-date"),
        })
    }

    /// Relit un objet (`GET`).
    pub async fn lire(
        &self,
        nom: &str,
        maintenant: Horodatage,
    ) -> Result<Vec<u8>, ErreurArchivage> {
        let reponse = self
            .requete(reqwest::Method::GET, nom, BTreeMap::new(), b"", maintenant)?
            .send()
            .await
            .map_err(|e| depot(format!("GET {nom} : {e}")))?;
        if !reponse.status().is_success() {
            return Err(depot(format!("GET {nom} : HTTP {}", reponse.status())));
        }
        reponse
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| depot(format!("GET {nom} : {e}")))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Vecteur de la documentation AWS (« Signature Calculations for the Authorization Header »,
    /// exemple GET Object).
    #[test]
    fn vecteur_aws_get_object() {
        let ids = IdentifiantsS3 {
            cle_acces: "AKIAIOSFODNN7EXAMPLE".to_owned(),
            secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_owned(),
            region: "us-east-1".to_owned(),
        };
        let vide = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let entetes: BTreeMap<String, String> = [
            ("host", "examplebucket.s3.amazonaws.com"),
            ("range", "bytes=0-9"),
            ("x-amz-content-sha256", vide),
            ("x-amz-date", "20130524T000000Z"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let a = autorisation_sigv4(
            &RequeteSigV4 {
                methode: "GET",
                chemin: "/test.txt",
                requete: "",
                entetes: &entetes,
                charge_sha256: vide,
                date: "20130524T000000Z",
            },
            &ids,
        )
        .unwrap();
        assert_eq!(
            a,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
        assert_eq!(sha256_hex(b""), vide);
    }

    #[test]
    fn encodage_et_date() {
        assert_eq!(encoder_uri("a b/é~", true), "a%20b/%C3%A9~");
        assert_eq!(encoder_uri("a/b", false), "a%2Fb");
        let h = Horodatage::depuis_rfc3339("2028-01-05T10:00:00.123Z").unwrap();
        assert_eq!(date_sigv4(h), "20280105T100000Z");
    }
}
