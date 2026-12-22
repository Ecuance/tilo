// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-api-types — protocole de synchronisation poste → serveur (MS § 7.2)
//!
//! Types `serde` échangés en JSON entre le poste (ou le module web) et le serveur, et leur
//! conversion **stricte** vers les types de `tilo-fiscal`. Le JSON n'est qu'un transport : la
//! preuve reste le canon, le hash et les signatures, recalculés et vérifiés par le serveur
//! (LEG-INALT-01, ADR 0001). Les octets binaires sont en base64 standard, les empreintes en
//! hexadécimal minuscule.
//!
//! Types d'échange **seuls** : la configuration TLS est dans `tilo-tls`, l'enrôlement des postes
//! dans `tilo-enrolement`.

pub mod referentiel;
pub mod web;

/// Commandes à table (F-RES-12) : types définis dans `tilo-domain` (partagés avec
/// `tilo-store-pg`, qui ne dépend pas du protocole), réexportés ici pour le transport.
pub use tilo_domain::commandes_table;

/// Restauration (F-RES-01, F-RES-02, F-RES-07) : plan de salle et bons de préparation, types
/// définis dans `tilo-domain` et réexportés pour le transport.
pub use tilo_domain::restauration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use tilo_fiscal::chaine::{EnTete, EnregistrementScelle};
use tilo_fiscal::hachage::{AlgoHachage, Empreinte512};
use tilo_fiscal::numerotation::{NumDoc, PolitiqueId, Seq, SourceId, TypeEnr};
use tilo_fiscal::signature::{AlgId, KeyId, RoleSignature, SignatureEnregistrement};

/// Nombre maximal d'enregistrements par lot (MS § 7.2).
pub const TAILLE_MAX_LOT: usize = 500;

/// Erreur de conversion d'un message reçu.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurProtocole {
    /// Champ mal formé.
    #[error("champ {champ} invalide : {detail}")]
    Champ {
        /// Champ en cause.
        champ: &'static str,
        /// Détail.
        detail: String,
    },
    /// Lot vide, trop grand ou incohérent.
    #[error("lot invalide : {0}")]
    Lot(String),
}

fn champ(champ: &'static str, detail: impl ToString) -> ErreurProtocole {
    ErreurProtocole::Champ {
        champ,
        detail: detail.to_string(),
    }
}

fn empreinte(nom: &'static str, texte: &str) -> Result<Empreinte512, ErreurProtocole> {
    Empreinte512::depuis_hex(texte).map_err(|e| champ(nom, e))
}

/// En-tête haché (MS § 3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnTeteDto {
    /// Source.
    pub source_id: String,
    /// Position.
    pub seq: u64,
    /// Type d'enregistrement.
    pub type_enr: String,
    /// Numéro par (source, type).
    pub num_doc: u64,
    /// Code de l'algorithme de hachage (1 = SHA-512).
    pub hash_alg: u16,
    /// Version du canonicaliseur.
    pub canon_v: u16,
    /// Politique déclarée.
    pub politique_id: String,
    /// Hash précédent (hex).
    pub prev_hash: String,
    /// Hash précédent du même type (hex), absent pour le premier.
    pub prev_type_hash: Option<String>,
}

/// Signature attachée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureDto {
    /// Rang de la signature dans l'enregistrement.
    pub idx: u16,
    /// Rôle (`EMETTEUR`, `SURSIGNATURE`, `TEMOIN`).
    pub role: String,
    /// Algorithme (0x0101 ML-DSA-87, 0x0201 ECDSA P-384).
    pub alg_id: u16,
    /// SHA-512 du SPKI DER (hex).
    pub key_id: String,
    /// Octets de signature (base64).
    pub valeur_b64: String,
}

/// Enregistrement scellé transporté.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnregistrementDto {
    /// En-tête.
    pub entete: EnTeteDto,
    /// Hash déclaré (hex) ; le serveur le recalcule.
    pub hash: String,
    /// Canon (base64).
    pub canon_b64: String,
    /// Signatures.
    pub signatures: Vec<SignatureDto>,
}

/// Corps de `POST /v1/sources/{source_id}/lots`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LotDto {
    /// Premier `seq` du lot.
    pub de_seq: u64,
    /// Dernier `seq` du lot.
    pub a_seq: u64,
    /// Enregistrements, dans l'ordre de la chaîne.
    pub enregistrements: Vec<EnregistrementDto>,
}

/// Réponse de `GET /v1/sources/{source_id}/tete`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeteDto {
    /// Source.
    pub source_id: String,
    /// Dernière position acceptée (0 : chaîne vide).
    pub dernier_seq: u64,
    /// Hash de la dernière position (ou genèse), hex.
    pub dernier_hash: String,
    /// Source bloquée (fork, révocation) : intervention humaine requise.
    pub bloquee: bool,
}

/// Accusé de réception d'un lot (200, MS § 7.2 étapes 5-6). La preuve est `accuse` :
/// l'enregistrement `ACCUSE_RECEPTION` de la chaîne serveur, doublement signé
/// (`tilo_fiscal::accuse`), que le poste **vérifie avant de l'enregistrer**. Les autres champs
/// ne sont qu'un résumé lisible, sans valeur probante.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccuseDto {
    /// Accusé signé (enregistrement de la chaîne serveur).
    pub accuse: EnregistrementDto,
    /// Source.
    pub source_id: String,
    /// Premier `seq` acquitté.
    pub de_seq: u64,
    /// Dernier `seq` acquitté.
    pub a_seq: u64,
    /// Hash de `a_seq`, hex.
    pub tete_hash: String,
    /// Lot (ou partie) déjà reçu à l'identique : aucun ajout.
    pub idempotent: bool,
}

/// 503 : une autre écriture occupe la chaîne ; réessayer dans quelques secondes. Rien n'a été écrit.
pub const CODE_OCCUPE: &str = "OCCUPE";
/// 503 : une anomalie d'intégrité relevée au démarrage bloque les écritures du serveur ; réessayer
/// après l'intervention de l'exploitant.
pub const CODE_LECTURE_SEULE: &str = "LECTURE_SEULE";

/// Refus (409, 404, 422, 423, 503).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusDto {
    /// Code stable : `TROU`, `INVALIDE`, `FORK`, `SOURCE_BLOQUEE`, `SOURCE_INCONNUE`, `REQUETE`,
    /// [`CODE_OCCUPE`], [`CODE_LECTURE_SEULE`].
    pub code: String,
    /// Message en français.
    pub motif: String,
    /// Prochain `seq` attendu (409).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendu_seq: Option<u64>,
    /// `seq` en cause (422).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// Exigence ou invariant concerné (ex. `INV-INALT-03`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invariant: Option<String>,
}

fn role_depuis_code(code: &str) -> Result<RoleSignature, ErreurProtocole> {
    match code {
        "EMETTEUR" => Ok(RoleSignature::Emetteur),
        "SURSIGNATURE" => Ok(RoleSignature::Sursignature),
        "TEMOIN" => Ok(RoleSignature::Temoin),
        autre => Err(champ("role", format!("rôle inconnu {autre:?}"))),
    }
}

impl From<&EnregistrementScelle> for EnregistrementDto {
    fn from(e: &EnregistrementScelle) -> Self {
        let h = &e.en_tete;
        EnregistrementDto {
            entete: EnTeteDto {
                source_id: h.source_id.as_str().to_owned(),
                seq: h.seq.get(),
                type_enr: h.type_enr.as_str().to_owned(),
                num_doc: h.num_doc.get(),
                hash_alg: h.hash_alg.code(),
                canon_v: h.canon_v,
                politique_id: h.politique_id.as_str().to_owned(),
                prev_hash: h.prev_hash.en_hex(),
                prev_type_hash: h.prev_type_hash.map(|p| p.en_hex()),
            },
            hash: e.hash.en_hex(),
            canon_b64: B64.encode(&e.canon),
            signatures: e
                .signatures
                .iter()
                .zip(0u16..)
                .map(|(s, idx)| SignatureDto {
                    idx,
                    role: s.role.code().to_owned(),
                    alg_id: s.alg_id.code(),
                    key_id: Empreinte512::depuis_octets(*s.key_id.octets()).en_hex(),
                    valeur_b64: B64.encode(&s.valeur),
                })
                .collect(),
        }
    }
}

impl TryFrom<&EnregistrementDto> for EnregistrementScelle {
    type Error = ErreurProtocole;

    fn try_from(d: &EnregistrementDto) -> Result<Self, Self::Error> {
        let h = &d.entete;
        let en_tete = EnTete {
            source_id: SourceId::nouveau(&h.source_id).map_err(|e| champ("source_id", e))?,
            seq: Seq::depuis_lecture(h.seq).map_err(|e| champ("seq", e))?,
            type_enr: TypeEnr::nouveau(&h.type_enr).map_err(|e| champ("type_enr", e))?,
            num_doc: NumDoc::depuis_lecture(h.num_doc).map_err(|e| champ("num_doc", e))?,
            hash_alg: AlgoHachage::depuis_code(h.hash_alg),
            canon_v: h.canon_v,
            politique_id: PolitiqueId::nouveau(&h.politique_id)
                .map_err(|e| champ("politique_id", e))?,
            prev_hash: empreinte("prev_hash", &h.prev_hash)?,
            prev_type_hash: h
                .prev_type_hash
                .as_deref()
                .map(|p| empreinte("prev_type_hash", p))
                .transpose()?,
        };
        let mut signatures = Vec::with_capacity(d.signatures.len());
        for (attendu, s) in (0u16..).zip(&d.signatures) {
            if s.idx != attendu {
                return Err(champ("signatures.idx", "rangs non contigus depuis 0"));
            }
            signatures.push(SignatureEnregistrement {
                alg_id: AlgId::depuis_code(s.alg_id),
                key_id: KeyId::depuis_octets(*empreinte("key_id", &s.key_id)?.octets()),
                role: role_depuis_code(&s.role)?,
                valeur: B64
                    .decode(&s.valeur_b64)
                    .map_err(|e| champ("valeur_b64", e))?,
            });
        }
        Ok(EnregistrementScelle {
            en_tete,
            canon: B64
                .decode(&d.canon_b64)
                .map_err(|e| champ("canon_b64", e))?,
            hash: empreinte("hash", &d.hash)?,
            signatures,
        })
    }
}

impl LotDto {
    /// Construit un lot à partir d'enregistrements contigus.
    #[must_use]
    pub fn depuis_enregistrements(enregistrements: &[EnregistrementScelle]) -> Self {
        LotDto {
            de_seq: enregistrements.first().map_or(0, |e| e.en_tete.seq.get()),
            a_seq: enregistrements.last().map_or(0, |e| e.en_tete.seq.get()),
            enregistrements: enregistrements
                .iter()
                .map(EnregistrementDto::from)
                .collect(),
        }
    }

    /// Décode et contrôle la forme du lot : non vide, au plus [`TAILLE_MAX_LOT`], une seule
    /// source (celle de l'URL), `seq` contigus de `de_seq` à `a_seq`. La validité fiscale
    /// (hash, chaînage, signatures) est contrôlée ensuite par le serveur.
    pub fn decoder(
        &self,
        source_attendue: &str,
    ) -> Result<Vec<EnregistrementScelle>, ErreurProtocole> {
        if self.enregistrements.is_empty() {
            return Err(ErreurProtocole::Lot("lot vide".to_owned()));
        }
        if self.enregistrements.len() > TAILLE_MAX_LOT {
            return Err(ErreurProtocole::Lot(format!(
                "plus de {TAILLE_MAX_LOT} enregistrements"
            )));
        }
        let mut sortie = Vec::with_capacity(self.enregistrements.len());
        let mut attendu = self.de_seq;
        for d in &self.enregistrements {
            let e = EnregistrementScelle::try_from(d)?;
            if e.en_tete.source_id.as_str() != source_attendue {
                return Err(ErreurProtocole::Lot(format!(
                    "enregistrement de la source {} dans le lot de {source_attendue}",
                    e.en_tete.source_id
                )));
            }
            if e.en_tete.seq.get() != attendu {
                return Err(ErreurProtocole::Lot(format!(
                    "seq {} au lieu de {attendu} (lot non contigu)",
                    e.en_tete.seq
                )));
            }
            attendu = attendu.saturating_add(1);
            sortie.push(e);
        }
        if attendu.saturating_sub(1) != self.a_seq {
            return Err(ErreurProtocole::Lot("a_seq incohérent".to_owned()));
        }
        Ok(sortie)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use tilo_fiscal::chaine::EtatChaine;
    use tilo_fiscal::politique::PolitiqueVerification;
    use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};

    fn lot(n: usize) -> Vec<EnregistrementScelle> {
        let source = SourceId::nouveau("P-E01-P03").unwrap();
        let pq = SignataireMlDsa87::generer().unwrap();
        let cl = SignataireEcdsaP384::generer().unwrap();
        let signataires: [&dyn Signataire; 2] = [&pq, &cl];
        let politique = PolitiqueVerification::pol_fr_2027_1();
        let mut etat = EtatChaine::depuis_genese(source, Empreinte512::depuis_octets([7; 64]));
        (0..n)
            .map(|_| {
                let e = etat
                    .sceller(
                        TypeEnr::TICKET,
                        br#"{"t":"TICKET","v":1}"#.to_vec(),
                        &politique,
                        &signataires,
                    )
                    .unwrap();
                etat.avancer(&e, &politique).unwrap();
                e
            })
            .collect()
    }

    #[test]
    fn aller_retour_json_exact() {
        let enrs = lot(3);
        let dto = LotDto::depuis_enregistrements(&enrs);
        let json = serde_json::to_vec(&dto).unwrap();
        let relu: LotDto = serde_json::from_slice(&json).unwrap();
        assert_eq!(relu.decoder("P-E01-P03").unwrap(), enrs);
    }

    #[test]
    fn formes_invalides_refusees() {
        let enrs = lot(3);
        let mut dto = LotDto::depuis_enregistrements(&enrs);
        assert!(dto.decoder("P-E01-P04").is_err(), "autre source");
        dto.enregistrements.swap(0, 1);
        assert!(dto.decoder("P-E01-P03").is_err(), "non contigu");
        let mut dto = LotDto::depuis_enregistrements(&enrs);
        dto.a_seq = 9;
        assert!(dto.decoder("P-E01-P03").is_err(), "a_seq");
        let mut dto = LotDto::depuis_enregistrements(&enrs);
        dto.enregistrements[0].signatures[1].idx = 5;
        assert!(dto.decoder("P-E01-P03").is_err(), "idx");
        let mut dto = LotDto::depuis_enregistrements(&enrs);
        dto.enregistrements[0].hash = "zz".to_owned();
        assert!(dto.decoder("P-E01-P03").is_err(), "hash");
        let vide = LotDto::depuis_enregistrements(&[]);
        assert!(vide.decoder("P-E01-P03").is_err(), "vide");
        let champ_inconnu = r#"{"de_seq":1,"a_seq":1,"enregistrements":[],"x":1}"#;
        assert!(serde_json::from_str::<LotDto>(champ_inconnu).is_err());
    }
}
