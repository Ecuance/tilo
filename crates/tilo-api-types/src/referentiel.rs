// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Synchronisation descendante du référentiel (catalogue) : serveur → poste
//! (schema-catalogue-prix § 6.4, D-CAT-20). Le JSON n'est qu'un transport : la preuve est le JET
//! `REFERENTIEL_PUBLIE` doublement signé, le manifeste canonique et le SHA-512 de chaque version,
//! tous revérifiés par le poste avant usage.
//!
//! - `GET  /v1/etablissements/{etab}/referentiel/tete?perimetre=POSTE[&connu=<jeu_hash>]` →
//!   200 [`PublicationDto`], 304 si `connu` est le jeu courant, 404 si rien n'est publié ;
//! - `GET  /v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/manifeste` → 200
//!   [`ManifesteDto`], 404 si le jeu n'est pas publié pour cet établissement ;
//! - `POST /v1/etablissements/{etab}/referentiel/jeux/{jeu_hash}/versions` corps
//!   [`DemandeVersionsDto`] (≤ [`CLES_MAX_PAR_DEMANDE`] clés, toutes membres du manifeste) → 200
//!   [`VersionsDto`].
//!
//! Le poste (identité mTLS `P-<etab>-<poste>`) ne lit que les jeux de son établissement.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};

use crate::{EnregistrementDto, ErreurProtocole};

/// Nombre maximal de clés par demande de versions (CAT § 6.4 étape 4).
pub const CLES_MAX_PAR_DEMANDE: usize = 2_000;

/// Publication courante d'un établissement : le JET `REFERENTIEL_PUBLIE` scellé du serveur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationDto {
    /// Racine du jeu (hexadécimal), résumé sans valeur probante.
    pub jeu_hash: String,
    /// Enregistrement `REFERENTIEL_PUBLIE` de la chaîne `SRV-<etab>`.
    pub publication: EnregistrementDto,
}

/// Manifeste d'un jeu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifesteDto {
    /// Racine du jeu (hexadécimal).
    pub jeu_hash: String,
    /// Manifeste canonique (base64).
    pub manifeste_b64: String,
}

impl ManifesteDto {
    /// Octets du manifeste.
    pub fn octets(&self) -> Result<Vec<u8>, ErreurProtocole> {
        B64.decode(&self.manifeste_b64)
            .map_err(|e| crate::champ("manifeste_b64", e))
    }

    /// Construit le DTO.
    #[must_use]
    pub fn nouveau(jeu_hash: String, manifeste: &[u8]) -> Self {
        ManifesteDto {
            jeu_hash,
            manifeste_b64: B64.encode(manifeste),
        }
    }
}

/// Clé d'une version.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleVersionDto {
    /// Domaine (`ARTICLE`, `PRIX`…).
    pub domaine: String,
    /// Objet.
    pub objet_id: String,
    /// Version.
    pub version: u32,
}

/// Corps de `POST /v1/referentiel/versions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeVersionsDto {
    /// Clés demandées.
    pub cles: Vec<CleVersionDto>,
}

/// Version transportée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionDto {
    /// Domaine.
    pub domaine: String,
    /// Objet.
    pub objet_id: String,
    /// Version.
    pub version: u32,
    /// Canon (base64) ; le poste en recalcule le SHA-512.
    pub canon_b64: String,
}

impl VersionDto {
    /// Construit le DTO.
    #[must_use]
    pub fn nouveau(domaine: &str, objet_id: &str, version: u32, canon: &[u8]) -> Self {
        VersionDto {
            domaine: domaine.to_owned(),
            objet_id: objet_id.to_owned(),
            version,
            canon_b64: B64.encode(canon),
        }
    }

    /// Octets du canon.
    pub fn canon(&self) -> Result<Vec<u8>, ErreurProtocole> {
        B64.decode(&self.canon_b64)
            .map_err(|e| crate::champ("canon_b64", e))
    }
}

/// Réponse de `POST /v1/referentiel/versions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionsDto {
    /// Versions trouvées (les clés inconnues sont omises : le poste refuse alors le jeu).
    pub versions: Vec<VersionDto>,
}
