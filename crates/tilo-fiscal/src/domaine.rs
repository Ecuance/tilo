//! Séparation de domaine et encodage du cadre binaire (MS § 4.2).
//!
//! Toute entrée de hash ou de signature commence par une **étiquette de domaine** ASCII terminée
//! par `0x00`, puis des champs TLV à longueurs explicites, gros-boutistes : aucune ambiguïté de
//! concaténation. Le mode formation utilise un préfixe distinct (`FR-CAISSE-ECOLE/…`, MS § 9) :
//! un enregistrement de formation ne peut jamais être pris pour un enregistrement réel.
//!
//! Les étiquettes reprennent la conception (préfixe historique `FR-CAISSE`) : ce sont des
//! constantes de protocole, indépendantes du nom commercial « Tilo ».

/// Mode d'exploitation d'une source (CLAUDE.md règle 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// Exploitation réelle.
    Reel,
    /// Mode école / formation, strictement isolé (sources `F-*`).
    Formation,
}

impl Mode {
    /// Code canonique (`REEL` ou `FORMATION`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Mode::Reel => "REEL",
            Mode::Formation => "FORMATION",
        }
    }

    /// Lit un code canonique.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code {
            "REEL" => Some(Mode::Reel),
            "FORMATION" => Some(Mode::Formation),
            _ => None,
        }
    }
}

/// Domaine d'utilisation d'un condensat ou d'une signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Domaine {
    /// Hash d'un enregistrement (`FR-CAISSE/ENR/1\0`).
    Enregistrement,
    /// Hash de genèse d'une source (`FR-CAISSE/GENESE/1\0`).
    Genese,
    /// Message signé, TBS (`FR-CAISSE/SIG/1\0`).
    Signature,
}

impl Domaine {
    /// Étiquette de domaine, `0x00` final compris.
    #[must_use]
    pub const fn etiquette(self, mode: Mode) -> &'static [u8] {
        match (self, mode) {
            (Domaine::Enregistrement, Mode::Reel) => b"FR-CAISSE/ENR/1\0",
            (Domaine::Enregistrement, Mode::Formation) => b"FR-CAISSE-ECOLE/ENR/1\0",
            (Domaine::Genese, Mode::Reel) => b"FR-CAISSE/GENESE/1\0",
            (Domaine::Genese, Mode::Formation) => b"FR-CAISSE-ECOLE/GENESE/1\0",
            (Domaine::Signature, Mode::Reel) => b"FR-CAISSE/SIG/1\0",
            (Domaine::Signature, Mode::Formation) => b"FR-CAISSE-ECOLE/SIG/1\0",
        }
    }
}

/// Erreur d'encodage du cadre.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCadre {
    /// Un champ dépasse la capacité de son préfixe de longueur.
    #[error("champ de {taille} octets trop long pour un préfixe de longueur sur {bits} bits")]
    ChampTropLong {
        /// Taille du champ.
        taille: usize,
        /// Largeur du préfixe (16 ou 32).
        bits: u8,
    },
}

/// Constructeur de cadre : `etiquette ‖ be16 ‖ be64 ‖ lv16 ‖ lv32 …` (MS § 4.2, notation).
#[derive(Debug)]
pub(crate) struct Cadre(Vec<u8>);

impl Cadre {
    /// Commence un cadre par son étiquette de domaine.
    pub(crate) fn nouveau(domaine: Domaine, mode: Mode) -> Self {
        Cadre(domaine.etiquette(mode).to_vec())
    }

    /// Entier 16 bits gros-boutiste.
    pub(crate) fn be16(&mut self, valeur: u16) -> &mut Self {
        self.0.extend_from_slice(&valeur.to_be_bytes());
        self
    }

    /// Entier 64 bits gros-boutiste.
    pub(crate) fn be64(&mut self, valeur: u64) -> &mut Self {
        self.0.extend_from_slice(&valeur.to_be_bytes());
        self
    }

    /// `lv16(b) = be16(len(b)) ‖ b`.
    pub(crate) fn lv16(&mut self, octets: &[u8]) -> Result<&mut Self, ErreurCadre> {
        let longueur = u16::try_from(octets.len()).map_err(|_| ErreurCadre::ChampTropLong {
            taille: octets.len(),
            bits: 16,
        })?;
        self.0.extend_from_slice(&longueur.to_be_bytes());
        self.0.extend_from_slice(octets);
        Ok(self)
    }

    /// `lv32(b) = be32(len(b)) ‖ b`.
    pub(crate) fn lv32(&mut self, octets: &[u8]) -> Result<&mut Self, ErreurCadre> {
        let longueur = u32::try_from(octets.len()).map_err(|_| ErreurCadre::ChampTropLong {
            taille: octets.len(),
            bits: 32,
        })?;
        self.0.extend_from_slice(&longueur.to_be_bytes());
        self.0.extend_from_slice(octets);
        Ok(self)
    }

    /// Octets du cadre.
    pub(crate) fn fin(self) -> Vec<u8> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadre_tlv() -> Result<(), ErreurCadre> {
        let mut c = Cadre::nouveau(Domaine::Signature, Mode::Reel);
        c.be16(0x0101).be64(7).lv16(b"ab")?.lv32(b"c")?;
        let octets = c.fin();
        let mut attendu = b"FR-CAISSE/SIG/1\0".to_vec();
        attendu.extend_from_slice(&[
            0x01, 0x01, 0, 0, 0, 0, 0, 0, 0, 7, 0, 2, b'a', b'b', 0, 0, 0, 1, b'c',
        ]);
        assert_eq!(octets, attendu);
        Ok(())
    }

    #[test]
    fn champ_trop_long() {
        let mut c = Cadre::nouveau(Domaine::Genese, Mode::Formation);
        let gros = vec![0u8; 70_000];
        assert_eq!(
            c.lv16(&gros).map(|_| ()),
            Err(ErreurCadre::ChampTropLong {
                taille: 70_000,
                bits: 16
            })
        );
    }

    #[test]
    fn etiquettes_distinctes_en_formation() {
        for d in [Domaine::Enregistrement, Domaine::Genese, Domaine::Signature] {
            assert_ne!(d.etiquette(Mode::Reel), d.etiquette(Mode::Formation));
            assert_eq!(d.etiquette(Mode::Reel).last(), Some(&0u8));
        }
    }
}
