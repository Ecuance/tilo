// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Encodeur ESC/POS interne (jeu de commandes Epson publiquement documenté, repris par la
//! plupart des imprimantes thermiques) : initialisation, page de code, texte, gras, souligné,
//! tailles, alignement, avance, coupe, QR code (`GS ( k`), codes-barres (`GS k`) et impulsion
//! du tiroir-caisse (`ESC p`). Aucun pilote ni SDK de constructeur (CLAUDE.md, « Indépendance »).
//!
//! L'encodeur ne produit que des octets ; l'envoi relève d'un [`crate::transport::Transport`].

use serde::{Deserialize, Serialize};

use crate::ErreurPeripherique;
use crate::codepage::PageCode;

const ESC: u8 = 0x1B;
const GS: u8 = 0x1D;
const LF: u8 = 0x0A;

/// Longueur maximale des données d'un QR code (modèle 2, mode octet).
pub const QR_MAX_OCTETS: usize = 7089;

/// Alignement d'une ligne (`ESC a n`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignement {
    /// À gauche.
    #[default]
    Gauche,
    /// Centré.
    Centre,
    /// À droite.
    Droite,
}

/// Coupe du papier (`GS V m n`, avance puis coupe).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coupe {
    /// Coupe totale.
    Totale,
    /// Coupe partielle (un point de papier retenu).
    Partielle,
}

/// Niveau de correction d'erreur d'un QR code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionQr {
    /// L (7 %).
    L,
    /// M (15 %).
    M,
    /// Q (25 %).
    Q,
    /// H (30 %).
    H,
}

/// Symbologie d'un code-barres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbologie {
    /// CODE128, jeu B (ASCII imprimable).
    Code128,
    /// EAN-13 (12 ou 13 chiffres ; l'imprimante calcule la clé si 12).
    Ean13,
}

/// Broche du connecteur du tiroir-caisse (`ESC p m`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Broche {
    /// Broche 2 (`m = 0`) : cas usuel.
    #[default]
    #[serde(rename = "BROCHE_2")]
    Broche2,
    /// Broche 5 (`m = 1`) : second tiroir.
    #[serde(rename = "BROCHE_5")]
    Broche5,
}

/// Commande d'ouverture du tiroir : `ESC p m t1 t2`, impulsion de `impulsion_ms` (par pas de
/// 2 ms, bornée à 2..=510 ms) puis repos de 500 ms.
#[must_use]
pub fn commande_tiroir(broche: Broche, impulsion_ms: u16) -> [u8; 5] {
    let t1 = u8::try_from((impulsion_ms / 2).clamp(1, 255)).unwrap_or(u8::MAX);
    let m = match broche {
        Broche::Broche2 => 0,
        Broche::Broche5 => 1,
    };
    [ESC, b'p', m, t1, 250]
}

/// Flux d'octets ESC/POS en construction.
#[derive(Clone, Debug)]
pub struct Encodeur {
    octets: Vec<u8>,
    page: PageCode,
}

impl Encodeur {
    /// Nouveau flux : initialisation (`ESC @`) puis sélection de la page de code (`ESC t n`).
    #[must_use]
    pub fn nouveau(page: PageCode) -> Self {
        let mut e = Encodeur {
            octets: Vec::new(),
            page,
        };
        e.octets
            .extend_from_slice(&[ESC, b'@', ESC, b't', page.numero_escpos()]);
        e
    }

    /// Page de code du flux.
    #[must_use]
    pub const fn page(&self) -> PageCode {
        self.page
    }

    /// Texte encodé dans la page de code (sans saut de ligne).
    pub fn texte(&mut self, texte: &str) -> &mut Self {
        let encode = self.page.encoder(texte);
        self.octets.extend_from_slice(&encode);
        self
    }

    /// Texte suivi d'un saut de ligne.
    pub fn ligne(&mut self, texte: &str) -> &mut Self {
        self.texte(texte);
        self.octets.push(LF);
        self
    }

    /// Avance de `n` lignes (`ESC d n`).
    pub fn avance(&mut self, n: u8) -> &mut Self {
        self.octets.extend_from_slice(&[ESC, b'd', n]);
        self
    }

    /// Gras (`ESC E n`).
    pub fn gras(&mut self, actif: bool) -> &mut Self {
        self.octets.extend_from_slice(&[ESC, b'E', u8::from(actif)]);
        self
    }

    /// Souligné simple (`ESC - n`).
    pub fn souligne(&mut self, actif: bool) -> &mut Self {
        self.octets.extend_from_slice(&[ESC, b'-', u8::from(actif)]);
        self
    }

    /// Taille des caractères (`GS ! n`) : multiplicateurs de largeur et de hauteur, bornés à 1..=8.
    pub fn taille(&mut self, largeur: u8, hauteur: u8) -> &mut Self {
        let l = largeur.clamp(1, 8) - 1;
        let h = hauteur.clamp(1, 8) - 1;
        self.octets.extend_from_slice(&[GS, b'!', (l << 4) | h]);
        self
    }

    /// Alignement (`ESC a n`).
    pub fn alignement(&mut self, a: Alignement) -> &mut Self {
        let n = match a {
            Alignement::Gauche => 0,
            Alignement::Centre => 1,
            Alignement::Droite => 2,
        };
        self.octets.extend_from_slice(&[ESC, b'a', n]);
        self
    }

    /// Avance de 3 lignes puis coupe (`GS V 65|66 3`).
    pub fn coupe(&mut self, c: Coupe) -> &mut Self {
        let m = match c {
            Coupe::Totale => 65,
            Coupe::Partielle => 66,
        };
        self.octets.extend_from_slice(&[GS, b'V', m, 3]);
        self
    }

    /// QR code modèle 2 (`GS ( k`, fonctions 165, 167, 169, 180, 181) : données ASCII
    /// imprimables, taille de module 1..=16.
    pub fn qr(
        &mut self,
        donnees: &str,
        module: u8,
        correction: CorrectionQr,
    ) -> Result<&mut Self, ErreurPeripherique> {
        if donnees.is_empty()
            || donnees.len() > QR_MAX_OCTETS
            || !donnees.bytes().all(|b| (0x20..=0x7E).contains(&b))
        {
            return Err(ErreurPeripherique::Donnee(
                "QR code : 1 à 7089 caractères ASCII imprimables attendus".to_owned(),
            ));
        }
        let longueur = u16::try_from(donnees.len().saturating_add(3))
            .map_err(|_| ErreurPeripherique::Donnee("QR code trop long".to_owned()))?;
        let [pl, ph] = longueur.to_le_bytes();
        let ec = match correction {
            CorrectionQr::L => 48,
            CorrectionQr::M => 49,
            CorrectionQr::Q => 50,
            CorrectionQr::H => 51,
        };
        // Fonction 165 : modèle 2.
        self.octets
            .extend_from_slice(&[GS, b'(', b'k', 4, 0, 49, 65, 50, 0]);
        // Fonction 167 : taille du module.
        self.octets
            .extend_from_slice(&[GS, b'(', b'k', 3, 0, 49, 67, module.clamp(1, 16)]);
        // Fonction 169 : correction d'erreur.
        self.octets
            .extend_from_slice(&[GS, b'(', b'k', 3, 0, 49, 69, ec]);
        // Fonction 180 : stockage des données.
        self.octets
            .extend_from_slice(&[GS, b'(', b'k', pl, ph, 49, 80, 48]);
        self.octets.extend_from_slice(donnees.as_bytes());
        // Fonction 181 : impression.
        self.octets
            .extend_from_slice(&[GS, b'(', b'k', 3, 0, 49, 81, 48]);
        Ok(self)
    }

    /// Code-barres (`GS h`, `GS w`, `GS H`, puis `GS k m n d…`, format 2), texte lisible
    /// imprimé dessous.
    pub fn code_barres(
        &mut self,
        symbologie: Symbologie,
        donnees: &str,
    ) -> Result<&mut Self, ErreurPeripherique> {
        let (m, charge): (u8, Vec<u8>) = match symbologie {
            Symbologie::Ean13 => {
                if !matches!(donnees.len(), 12 | 13) || !donnees.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(ErreurPeripherique::Donnee(
                        "EAN-13 : 12 ou 13 chiffres attendus".to_owned(),
                    ));
                }
                (67, donnees.as_bytes().to_vec())
            }
            Symbologie::Code128 => {
                if donnees.is_empty()
                    || donnees.len() > 250
                    || !donnees
                        .bytes()
                        .all(|b| (0x20..=0x7E).contains(&b) && b != b'{')
                {
                    return Err(ErreurPeripherique::Donnee(
                        "CODE128 : 1 à 250 caractères ASCII imprimables (sans « { ») attendus"
                            .to_owned(),
                    ));
                }
                let mut c = b"{B".to_vec();
                c.extend_from_slice(donnees.as_bytes());
                (73, c)
            }
        };
        let n = u8::try_from(charge.len())
            .map_err(|_| ErreurPeripherique::Donnee("code-barres trop long".to_owned()))?;
        self.octets
            .extend_from_slice(&[GS, b'h', 80, GS, b'w', 2, GS, b'H', 2]);
        self.octets.extend_from_slice(&[GS, b'k', m, n]);
        self.octets.extend_from_slice(&charge);
        Ok(self)
    }

    /// Impulsion d'ouverture du tiroir-caisse (`ESC p`), voir [`commande_tiroir`].
    pub fn tiroir(&mut self, broche: Broche, impulsion_ms: u16) -> &mut Self {
        self.octets
            .extend_from_slice(&commande_tiroir(broche, impulsion_ms));
        self
    }

    /// Octets produits.
    #[must_use]
    pub fn octets(&self) -> &[u8] {
        &self.octets
    }

    /// Consomme l'encodeur et rend ses octets.
    #[must_use]
    pub fn terminer(self) -> Vec<u8> {
        self.octets
    }
}

/// Représentation lisible d'un flux d'octets (snapshots, journaux) : ASCII imprimable tel quel,
/// le reste en `\xHH`, un saut de ligne après chaque `LF`.
#[must_use]
pub fn lisible(octets: &[u8]) -> String {
    use core::fmt::Write as _;
    let mut s = String::new();
    for b in octets {
        match *b {
            LF => s.push_str("\\x0a\n"),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7E => s.push(char::from(*b)),
            autre => {
                let _ = write!(s, "\\x{autre:02x}");
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn commandes_de_base() {
        let mut e = Encodeur::nouveau(PageCode::Cp858);
        e.gras(true)
            .taille(2, 2)
            .alignement(Alignement::Centre)
            .ligne("Total 12,50 €")
            .souligne(true)
            .avance(2)
            .coupe(Coupe::Partielle);
        let o = e.terminer();
        assert_eq!(o.get(..5).unwrap(), &[0x1B, b'@', 0x1B, b't', 19]);
        assert!(o.windows(3).any(|w| w == [0x1D, b'!', 0x11]));
        assert!(o.windows(3).any(|w| w == [0x1B, b'a', 1]));
        assert!(o.windows(2).any(|w| w == [0xD5, 0x0A]), "euro en 0xD5");
        assert!(o.ends_with(&[0x1D, b'V', 66, 3]));
    }

    #[test]
    fn page_pc437() {
        let e = Encodeur::nouveau(PageCode::Pc437);
        assert_eq!(e.octets(), &[0x1B, b'@', 0x1B, b't', 0]);
    }

    #[test]
    fn tiroir_impulsion() {
        assert_eq!(
            commande_tiroir(Broche::Broche2, 100),
            [0x1B, b'p', 0, 50, 250]
        );
        assert_eq!(commande_tiroir(Broche::Broche5, 0), [0x1B, b'p', 1, 1, 250]);
        assert_eq!(
            commande_tiroir(Broche::Broche2, 9000),
            [0x1B, b'p', 0, 255, 250]
        );
    }

    #[test]
    fn qr_et_codes_barres() {
        let mut e = Encodeur::nouveau(PageCode::Cp858);
        e.qr("tilo:v1:P-E01-P01:1:ab", 4, CorrectionQr::M).unwrap();
        let o = e.octets().to_vec();
        // Fonction 180 : longueur = données + 3.
        assert!(
            o.windows(8)
                .any(|w| w == [0x1D, b'(', b'k', 25, 0, 49, 80, 48])
        );
        assert!(o.ends_with(&[0x1D, b'(', b'k', 3, 0, 49, 81, 48]));
        assert!(e.qr("é", 4, CorrectionQr::M).is_err());
        e.code_barres(Symbologie::Ean13, "3017620422003").unwrap();
        e.code_barres(Symbologie::Code128, "E01-P01-1").unwrap();
        assert!(e.octets().ends_with(b"{BE01-P01-1"));
        assert!(e.code_barres(Symbologie::Ean13, "12AB").is_err());
    }

    #[test]
    fn representation_lisible() {
        assert_eq!(
            lisible(&[0x1B, b'@', b'a', 0x0A, 0xD5]),
            "\\x1b@a\\x0a\n\\xd5"
        );
    }
}
