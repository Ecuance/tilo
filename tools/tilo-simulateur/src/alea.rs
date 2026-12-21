// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Générateur pseudo-aléatoire **à graine** (SplitMix64) : une même graine rejoue exactement le
//! même service (tickets, articles, paiements). Aucun usage cryptographique : les clés et les
//! nonces viennent d'`aws-lc-rs` dans les crates fiscales. Entiers seulement (CLAUDE.md
//! règle 9 : jamais de flottant).

/// Générateur SplitMix64.
#[derive(Clone, Debug)]
pub struct Alea {
    etat: u64,
}

impl Alea {
    /// Générateur initialisé par `graine`.
    #[must_use]
    pub const fn nouveau(graine: u64) -> Self {
        Alea { etat: graine }
    }

    /// Valeur suivante (64 bits).
    pub fn suivant(&mut self) -> u64 {
        self.etat = self.etat.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.etat;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Entier dans `[0, n)` ; 0 si `n` est nul.
    pub fn sous(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.suivant() % n }
    }

    /// Entier dans `[a, b]` (bornes incluses ; `a` si `b < a`).
    pub fn entre(&mut self, a: u64, b: u64) -> u64 {
        if b <= a { a } else { a + self.sous(b - a + 1) }
    }

    /// Vrai avec une probabilité de `p` %.
    pub fn pourcent(&mut self, p: u64) -> bool {
        self.sous(100) < p
    }

    /// Élément tiré uniformément (`None` si la liste est vide).
    pub fn choisir<'a, T>(&mut self, liste: &'a [T]) -> Option<&'a T> {
        let n = u64::try_from(liste.len()).unwrap_or(u64::MAX);
        let i = usize::try_from(self.sous(n)).unwrap_or(0);
        liste.get(i)
    }

    /// Indice tiré selon des poids entiers (`None` si tous sont nuls).
    pub fn pondere(&mut self, poids: &[u64]) -> Option<usize> {
        let total: u64 = poids.iter().sum();
        if total == 0 {
            return None;
        }
        let mut tirage = self.sous(total);
        for (i, p) in poids.iter().enumerate() {
            if tirage < *p {
                return Some(i);
            }
            tirage -= p;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Alea;

    #[test]
    fn meme_graine_meme_suite() {
        let (mut a, mut b) = (Alea::nouveau(42), Alea::nouveau(42));
        let sa: Vec<u64> = (0..16).map(|_| a.suivant()).collect();
        let sb: Vec<u64> = (0..16).map(|_| b.suivant()).collect();
        assert_eq!(sa, sb);
        assert_ne!(Alea::nouveau(43).suivant(), Alea::nouveau(42).suivant());
    }

    #[test]
    fn bornes_respectees() {
        let mut a = Alea::nouveau(7);
        for _ in 0..1000 {
            let x = a.entre(3, 6);
            assert!((3..=6).contains(&x));
            assert!(a.sous(10) < 10);
        }
        assert_eq!(a.entre(5, 5), 5);
        assert_eq!(a.pondere(&[0, 0]), None);
        assert_eq!(a.pondere(&[0, 3]), Some(1));
    }
}
