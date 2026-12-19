//! Structure de ré-horodatage **RFC 4998** (Evidence Record Syntax, AR § 9.4 et § 10.3).
//!
//! Un jeton RFC 3161 ne prouve que tant que l'algorithme de la TSA et son certificat restent sûrs.
//! RFC 4998 prolonge la preuve par une chaîne d'`ArchiveTimeStamp` :
//!
//! - **arbre de hachage** : plusieurs archives (feuilles = SHA-512 des ZIP) sont horodatées en un
//!   seul jeton ; chaque archive garde son **chemin réduit** (`reducedHashtree`) jusqu'à la racine ;
//! - **renouvellement d'horodatage** (avant l'expiration du certificat de la TSA) : on horodate le
//!   SHA-512 du dernier jeton ; le nouvel `ArchiveTimeStamp` s'ajoute à la même chaîne ;
//! - **renouvellement d'arbre** (affaiblissement de l'algorithme de hachage) : nouvelle chaîne
//!   ouverte sur le hachage des données **et** de la séquence de chaînes précédente.
//!
//! Ce module implémente l'arbre (nœud = SHA-512 de la concaténation **triée en ordre binaire** des
//! fils, RFC 4998 § 4.2), les chemins réduits, leur vérification et l'empreinte à horodater pour un
//! renouvellement. **Écart documenté** : l'encodage DER `EvidenceRecord` et la file de
//! ré-horodatage périodique (événement JET `REHORODATAGE`) restent à faire ; seul SHA-512 est admis
//! (ADR 0001).

use tilo_fiscal::hachage::{Empreinte512, sha512};

/// Identifiant d'algorithme de hachage des structures (RFC 4998 `digestAlgorithms`).
pub const ALGORITHME: &str = "SHA-512";

/// Nœud : SHA-512 de la concaténation des empreintes triées en ordre binaire croissant.
#[must_use]
pub fn noeud(empreintes: &[Empreinte512]) -> Empreinte512 {
    let mut tri: Vec<&Empreinte512> = empreintes.iter().collect();
    tri.sort_by(|a, b| a.octets().cmp(b.octets()));
    let mut concat = Vec::with_capacity(tri.len().saturating_mul(64));
    for e in tri {
        concat.extend_from_slice(e.octets());
    }
    sha512(&concat)
}

/// Chemin réduit d'une feuille : à chaque niveau, les frères à combiner avec l'empreinte courante
/// (`PartialHashtree` sans la valeur courante, qui est recalculée).
pub type CheminReduit = Vec<Vec<Empreinte512>>;

/// Arbre binaire sur des feuilles (un nœud impair est promu tel quel au niveau supérieur).
/// Rend la racine et le chemin réduit de chaque feuille. Une seule feuille : racine = feuille.
#[must_use]
pub fn construire(feuilles: &[Empreinte512]) -> Option<(Empreinte512, Vec<CheminReduit>)> {
    if feuilles.is_empty() {
        return None;
    }
    let mut chemins: Vec<CheminReduit> = vec![Vec::new(); feuilles.len()];
    // position courante de chaque feuille dans le niveau
    let mut positions: Vec<usize> = (0..feuilles.len()).collect();
    let mut niveau: Vec<Empreinte512> = feuilles.to_vec();
    while niveau.len() > 1 {
        let mut suivant = Vec::with_capacity(niveau.len().div_ceil(2));
        for paire in niveau.chunks(2) {
            match paire {
                [a, b] => suivant.push(noeud(&[*a, *b])),
                [a] => suivant.push(*a),
                _ => {}
            }
        }
        for (i, p) in positions.iter_mut().enumerate() {
            let frere = *p ^ 1;
            if let (Some(f), Some(c)) = (niveau.get(frere), chemins.get_mut(i)) {
                c.push(vec![*f]);
            }
            *p /= 2;
        }
        niveau = suivant;
    }
    niveau.first().map(|r| (*r, chemins))
}

/// Racine recalculée depuis une feuille et son chemin réduit.
#[must_use]
pub fn racine_depuis_chemin(feuille: &Empreinte512, chemin: &CheminReduit) -> Empreinte512 {
    let mut h = *feuille;
    for freres in chemin {
        let mut groupe = freres.clone();
        groupe.push(h);
        h = noeud(&groupe);
    }
    h
}

/// `ArchiveTimeStamp` : chemin réduit de l'objet et jeton RFC 3161 (DER) horodatant la racine
/// (ou, pour un renouvellement, le SHA-512 du jeton précédent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveTimeStamp {
    /// Chemin réduit (vide pour un renouvellement d'horodatage ou un arbre à une feuille).
    pub chemin: CheminReduit,
    /// Jeton `TimeStampToken` DER.
    pub jeton: Vec<u8>,
}

/// `ArchiveTimeStampChain` : horodatages successifs, chacun couvrant le précédent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChaineHorodatage(pub Vec<ArchiveTimeStamp>);

impl ChaineHorodatage {
    /// Empreinte à faire horodater pour un **renouvellement d'horodatage** : SHA-512 du dernier
    /// jeton de la chaîne (`None` si la chaîne est vide).
    #[must_use]
    pub fn empreinte_renouvellement(&self) -> Option<Empreinte512> {
        self.0.last().map(|a| sha512(&a.jeton))
    }
}

/// `EvidenceRecord` (version 1) d'une archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreuveArchive {
    /// Séquence de chaînes (une nouvelle chaîne par renouvellement d'arbre).
    pub chaines: Vec<ChaineHorodatage>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn chemins_reduits_verifies_pour_chaque_feuille() {
        for n in 1..=9u8 {
            let feuilles: Vec<Empreinte512> = (0..n).map(|i| sha512(&[i])).collect();
            let (racine, chemins) = construire(&feuilles).unwrap();
            for (f, c) in feuilles.iter().zip(&chemins) {
                assert_eq!(racine_depuis_chemin(f, c), racine, "n = {n}");
            }
            if n > 1 {
                assert_ne!(racine_depuis_chemin(&sha512(b"autre"), &chemins[0]), racine);
            }
        }
        assert!(construire(&[]).is_none());
    }

    #[test]
    fn noeud_independant_de_l_ordre() {
        let (a, b) = (sha512(b"a"), sha512(b"b"));
        assert_eq!(noeud(&[a, b]), noeud(&[b, a]));
        let chaine = ChaineHorodatage(vec![ArchiveTimeStamp {
            chemin: Vec::new(),
            jeton: b"jeton".to_vec(),
        }]);
        assert_eq!(chaine.empreinte_renouvellement(), Some(sha512(b"jeton")));
    }
}
