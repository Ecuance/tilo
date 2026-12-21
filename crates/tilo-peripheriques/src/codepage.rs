// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Pages de code des imprimantes ESC/POS : **CP858** (CP850 + euro en 0xD5, sélection
//! `ESC t 19`) et **PC437** (`ESC t 0`, sans euro). Les caractères absents de la page sont
//! translittérés (`€` → `EUR` en PC437, majuscules accentuées → non accentuées, `œ` → `oe`…),
//! sinon remplacés par `?` : un justificatif reste lisible, jamais tronqué en silence.
//!
//! Tables établies depuis la documentation publique des pages de code IBM 437 et 858.

use serde::{Deserialize, Serialize};

/// Page de code de l'imprimante.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PageCode {
    /// CP858 (Europe de l'Ouest, avec l'euro) : défaut.
    #[default]
    Cp858,
    /// PC437 (États-Unis) : sans euro ni majuscules accentuées.
    Pc437,
}

/// Moitié haute (0x80 à 0xFF) de la page 858.
const CP858: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', //
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', //
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»', //
    '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©', '╣', '║', '╗', '╝', '¢', '¥', '┐', //
    '└', '┴', '┬', '├', '─', '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦', '╠', '═', '╬', '¤', //
    'ð', 'Ð', 'Ê', 'Ë', 'È', '€', 'Í', 'Î', 'Ï', '┘', '┌', '█', '▄', '¦', 'Ì', '▀', //
    'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´', //
    '\u{AD}', '±', '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{A0}',
];

/// Moitié haute (0x80 à 0xFF) de la page 437.
const PC437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', //
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', //
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', //
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', //
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', //
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀', //
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', //
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{A0}',
];

/// Translittération d'un caractère absent de la page (ASCII seulement).
fn translitterer(c: char) -> &'static str {
    match c {
        '€' => "EUR",
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "A",
        'Ç' => "C",
        'È' | 'É' | 'Ê' | 'Ë' => "E",
        'Ì' | 'Í' | 'Î' | 'Ï' => "I",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => "O",
        'Ù' | 'Ú' | 'Û' | 'Ü' => "U",
        'Ý' | 'Ÿ' => "Y",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ç' => "c",
        'ñ' => "n",
        'ý' | 'ÿ' => "y",
        'Œ' => "OE",
        'œ' => "oe",
        'Æ' => "AE",
        'æ' => "ae",
        'ß' => "ss",
        '’' | '‘' | '‚' | '′' => "'",
        '“' | '”' | '„' | '″' => "\"",
        '–' | '—' | '‐' | '‑' | '−' => "-",
        '…' => "...",
        '\u{A0}' | '\u{202F}' | '\u{2009}' | '\t' => " ",
        '°' => "o",
        '«' => "<<",
        '»' => ">>",
        _ => "?",
    }
}

impl PageCode {
    /// Numéro de table de caractères de la commande `ESC t n` (jeu de commandes Epson).
    #[must_use]
    pub const fn numero_escpos(self) -> u8 {
        match self {
            PageCode::Cp858 => 19,
            PageCode::Pc437 => 0,
        }
    }

    fn table(self) -> &'static [char; 128] {
        match self {
            PageCode::Cp858 => &CP858,
            PageCode::Pc437 => &PC437,
        }
    }

    /// Octet d'un caractère dans la page, s'il y figure (ASCII imprimable compris).
    #[must_use]
    pub fn octet(self, c: char) -> Option<u8> {
        if (' '..='~').contains(&c) {
            return u8::try_from(u32::from(c)).ok();
        }
        let position = self.table().iter().position(|x| *x == c)?;
        u8::try_from(position).ok()?.checked_add(0x80)
    }

    /// Encode un texte : caractères de la page tels quels, sinon translittération, sinon `?`.
    /// Les caractères de contrôle ne passent jamais (aucune commande injectée par un libellé).
    #[must_use]
    pub fn encoder(self, texte: &str) -> Vec<u8> {
        let mut octets = Vec::with_capacity(texte.len());
        for c in texte.chars() {
            match self.octet(c) {
                Some(o) => octets.push(o),
                None => {
                    for t in translitterer(c).chars() {
                        octets.push(self.octet(t).unwrap_or(b'?'));
                    }
                }
            }
        }
        octets
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn tables_sans_doublon_ni_ascii() {
        for page in [PageCode::Cp858, PageCode::Pc437] {
            let t = page.table();
            for (i, c) in t.iter().enumerate() {
                assert!(!c.is_ascii(), "{page:?} {i}");
                assert_eq!(t.iter().filter(|x| *x == c).count(), 1, "{page:?} {c}");
            }
        }
    }

    #[test]
    fn euro_et_accents() {
        assert_eq!(PageCode::Cp858.encoder("€"), vec![0xD5]);
        assert_eq!(PageCode::Pc437.encoder("€"), b"EUR".to_vec());
        assert_eq!(
            PageCode::Cp858.encoder("éèêàçùÉÈÀ"),
            vec![0x82, 0x8A, 0x88, 0x85, 0x87, 0x97, 0x90, 0xD4, 0xB7]
        );
        assert_eq!(
            PageCode::Pc437.encoder("éèêàçùÉÈÀ"),
            vec![0x82, 0x8A, 0x88, 0x85, 0x87, 0x97, 0x90, b'E', b'A']
        );
        assert_eq!(PageCode::Cp858.encoder("n°"), vec![b'n', 0xF8]);
        assert_eq!(PageCode::Cp858.encoder("Œuf – 1"), b"OEuf - 1".to_vec());
    }

    #[test]
    fn controles_jamais_transmis() {
        assert_eq!(PageCode::Cp858.encoder("a\u{1b}@b\n"), b"a?@b?".to_vec());
    }
}
