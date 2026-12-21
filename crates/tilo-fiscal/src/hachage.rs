//! Empreintes SHA-512 avec identifiant d'algorithme explicite (ADR 0001, crypto-agilité).
//!
//! `hash_alg = 1` = SHA-512 (FIPS 180-4), seul algorithme admis. SHA-256, SHA-1, MD5 et CRC sont
//! interdits pour l'intégrité (CLAUDE.md, critère cryptographique). Implémentation de production :
//! `aws-lc-rs` ; les tests la recoupent avec `sha2` (RustCrypto) et des vecteurs connus.

use aws_lc_rs::digest;

/// Taille d'une empreinte SHA-512 en octets.
pub const TAILLE_EMPREINTE: usize = 64;

/// Identifiant d'algorithme de hachage du registre crypto-agile (`hash_alg`, MS § 3.3).
///
/// La valeur brute est conservée telle quelle pour pouvoir signaler un algorithme inconnu lu
/// dans un enregistrement ; seul [`AlgoHachage::SHA512`] est pris en charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AlgoHachage(u16);

impl AlgoHachage {
    /// SHA-512 (registre : `1`).
    pub const SHA512: AlgoHachage = AlgoHachage(1);

    /// Construit un identifiant depuis sa valeur brute (lecture d'un enregistrement).
    #[must_use]
    pub const fn depuis_code(code: u16) -> Self {
        AlgoHachage(code)
    }

    /// Valeur brute du registre.
    #[must_use]
    pub const fn code(self) -> u16 {
        self.0
    }

    /// Vrai si l'algorithme est pris en charge par cette version du logiciel.
    #[must_use]
    pub const fn est_pris_en_charge(self) -> bool {
        self.0 == Self::SHA512.0
    }
}

impl core::fmt::Display for AlgoHachage {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            1 => write!(f, "1 (SHA-512)"),
            autre => write!(f, "{autre} (inconnu)"),
        }
    }
}

/// Empreinte SHA-512 de 64 octets.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Empreinte512([u8; TAILLE_EMPREINTE]);

/// Erreur de construction d'une empreinte.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurEmpreinte {
    /// Longueur différente de 64 octets.
    #[error("empreinte de {longueur} octets (64 attendus)")]
    Longueur {
        /// Longueur reçue.
        longueur: usize,
    },
    /// Hexadécimal mal formé (seules les minuscules sont admises).
    #[error("empreinte hexadécimale mal formée")]
    Hexadecimal,
}

impl Empreinte512 {
    /// Construit une empreinte depuis 64 octets.
    #[must_use]
    pub const fn depuis_octets(octets: [u8; TAILLE_EMPREINTE]) -> Self {
        Empreinte512(octets)
    }

    /// Construit une empreinte depuis une tranche, qui doit faire exactement 64 octets.
    pub fn depuis_tranche(octets: &[u8]) -> Result<Self, ErreurEmpreinte> {
        <[u8; TAILLE_EMPREINTE]>::try_from(octets)
            .map(Empreinte512)
            .map_err(|_| ErreurEmpreinte::Longueur {
                longueur: octets.len(),
            })
    }

    /// Construit une empreinte depuis 128 caractères hexadécimaux minuscules.
    pub fn depuis_hex(texte: &str) -> Result<Self, ErreurEmpreinte> {
        let octets = crate::hex::decoder(texte).ok_or(ErreurEmpreinte::Hexadecimal)?;
        Self::depuis_tranche(&octets)
    }

    /// Octets de l'empreinte.
    #[must_use]
    pub const fn octets(&self) -> &[u8; TAILLE_EMPREINTE] {
        &self.0
    }

    /// Représentation hexadécimale minuscule (128 caractères).
    #[must_use]
    pub fn en_hex(&self) -> String {
        crate::hex::encoder(&self.0)
    }
}

impl core::fmt::Debug for Empreinte512 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let hex = self.en_hex();
        write!(f, "Empreinte512({}…)", hex.get(..16).unwrap_or(&hex))
    }
}

/// Encode des octets en hexadécimal minuscule (MS § 4.1 règle 7) : forme unique des empreintes,
/// identifiants de clé et jetons dans tout Tilo (une seule implémentation, pas de copie locale).
#[must_use]
pub fn en_hex(octets: &[u8]) -> String {
    crate::hex::encoder(octets)
}

/// Calcule l'empreinte SHA-512 de `donnees` (implémentation `aws-lc-rs`).
#[must_use]
pub fn sha512(donnees: &[u8]) -> Empreinte512 {
    let condensat = digest::digest(&digest::SHA512, donnees);
    let mut octets = [0u8; TAILLE_EMPREINTE];
    for (destination, origine) in octets.iter_mut().zip(condensat.as_ref()) {
        *destination = *origine;
    }
    Empreinte512(octets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_aller_retour_et_longueur() {
        let e = sha512(b"tilo");
        assert_eq!(Empreinte512::depuis_hex(&e.en_hex()), Ok(e));
        assert_eq!(
            Empreinte512::depuis_tranche(&[0u8; 32]),
            Err(ErreurEmpreinte::Longueur { longueur: 32 })
        );
        assert!(AlgoHachage::SHA512.est_pris_en_charge());
        assert!(!AlgoHachage::depuis_code(2).est_pris_en_charge());
    }
}
