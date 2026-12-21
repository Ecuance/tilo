// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Production des preuves de conservation **RFC 4998** (Evidence Record Syntax, AR § 10) :
//! encodage DER des structures de [`tilo_verify::ers`] (le code de vérification remis au
//! contrôleur), preuve initiale et **renouvellement d'horodatage**.
//!
//! - **Preuve initiale** (`<nom>.zip.ers.1`, écrite avec l'archive) : un `ArchiveTimeStamp` sans
//!   chemin réduit dont le jeton est celui du ZIP (`<nom>.zip.tsr`, SHA-512 du ZIP) ; aucun jeton
//!   supplémentaire n'est demandé.
//! - **Renouvellement d'horodatage** (RFC 4998 § 5.2, au moins tous les deux ans et avant
//!   l'expiration du certificat de la TSA) : l'objet de chaque archive est le SHA-512 du DER du
//!   `timeStamp` de son dernier horodatage ; les objets de plusieurs archives forment les feuilles
//!   d'un **arbre de hachage** SHA-512 dont seule la racine est horodatée (un jeton par campagne) ;
//!   chaque archive reçoit son **chemin réduit** (`reducedHashtree` : première liste = son objet et
//!   ses frères, puis les frères de chaque ancêtre). Le nouvel `ArchiveTimeStamp` est ajouté à la
//!   chaîne ; la preuve allongée est écrite comme **nouveau** fichier `<nom>.zip.ers.<n+1>`.
//!
//! Arbre (RFC 4998 § 4.2) : nœud = SHA-512 de la concaténation des fils triés en ordre binaire ;
//! un nœud isolé en fin de niveau est haché seul (jamais promu tel quel, pour que chaque liste du
//! chemin réduit se recalcule). Seul SHA-512 est admis (ADR 0001) ; le renouvellement d'arbre
//! (changement d'algorithme) exigera un nouvel ADR.

use der::asn1::OctetString;
use der::{Any, Decode};
use tilo_fiscal::hachage::Empreinte512;
use tilo_verify::ers::{
    ArchiveTimeStamp, EvidenceRecord, PartialHashtree, VERSION_ERS, algorithme_sha512,
    controler_structure, empreinte_renouvellement, encoder, lire, noeud,
};

use crate::ErreurArchivage;
use crate::tsa::Horodateur;

fn erreur(detail: impl std::fmt::Display) -> ErreurArchivage {
    ErreurArchivage::Horodatage(format!("preuve RFC 4998 : {detail}"))
}

/// Chemin réduit d'une feuille au format RFC 4998 : listes successives (la première contient la
/// feuille).
pub type Listes = Vec<Vec<Empreinte512>>;

/// Arbre de hachage sur `feuilles` : racine et chemin réduit de chaque feuille (vide pour un
/// arbre à une seule feuille, dont la racine est la feuille elle-même). `None` sans feuille.
#[must_use]
pub fn arbre(feuilles: &[Empreinte512]) -> Option<(Empreinte512, Vec<Listes>)> {
    let mut chemins: Vec<Listes> = vec![Vec::new(); feuilles.len()];
    let mut positions: Vec<usize> = (0..feuilles.len()).collect();
    let mut niveau: Vec<Empreinte512> = feuilles.to_vec();
    let mut premier = true;
    while niveau.len() > 1 {
        for (p, chemin) in positions.iter_mut().zip(chemins.iter_mut()) {
            let debut = *p - *p % 2;
            let groupe: Vec<Empreinte512> = niveau
                .get(debut..niveau.len().min(debut.saturating_add(2)))
                .unwrap_or_default()
                .iter()
                .enumerate()
                .filter(|(i, _)| premier || debut.saturating_add(*i) != *p)
                .map(|(_, e)| *e)
                .collect();
            chemin.push(groupe);
            *p /= 2;
        }
        niveau = niveau.chunks(2).map(noeud).collect();
        premier = false;
    }
    niveau.first().map(|r| (*r, chemins))
}

fn horodatage(listes: &Listes, jeton: &[u8]) -> Result<ArchiveTimeStamp, ErreurArchivage> {
    let reduced_hashtree = if listes.is_empty() {
        None
    } else {
        Some(
            listes
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|e| OctetString::new(e.octets().to_vec()).map_err(erreur))
                        .collect::<Result<PartialHashtree, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?,
        )
    };
    Ok(ArchiveTimeStamp {
        digest_algorithm: Some(algorithme_sha512()),
        attributes: None,
        reduced_hashtree,
        time_stamp: Any::from_der(jeton).map_err(erreur)?,
    })
}

/// Preuve initiale (DER) d'une archive à partir du jeton RFC 3161 de son ZIP.
pub fn preuve_initiale(jeton_zip: &[u8]) -> Result<Vec<u8>, ErreurArchivage> {
    let ers = EvidenceRecord {
        version: VERSION_ERS,
        digest_algorithms: vec![algorithme_sha512()],
        crypto_infos: None,
        encryption_info: None,
        archive_time_stamp_sequence: vec![vec![horodatage(&Vec::new(), jeton_zip)?]],
    };
    encoder(&ers).map_err(erreur)
}

/// Objet d'un renouvellement : SHA-512 du `timeStamp` du dernier horodatage de la preuve.
pub fn objet_renouvellement(preuve: &[u8]) -> Result<Empreinte512, ErreurArchivage> {
    let ers = lire(preuve).map_err(erreur)?;
    let chaine = controler_structure(&ers).map_err(erreur)?;
    let dernier = chaine.last().ok_or_else(|| erreur("chaîne vide"))?;
    empreinte_renouvellement(dernier).map_err(erreur)
}

/// Renouvellement d'horodatage groupé : un seul jeton sur la racine de l'arbre des objets de
/// renouvellement de `preuves` (DER) ; rend les preuves allongées (même ordre) et la racine.
pub async fn renouveler<H: Horodateur>(
    preuves: &[Vec<u8>],
    horodateur: &H,
) -> Result<(Vec<Vec<u8>>, Empreinte512), ErreurArchivage> {
    let feuilles = preuves
        .iter()
        .map(|p| objet_renouvellement(p))
        .collect::<Result<Vec<_>, _>>()?;
    let (racine, chemins) = arbre(&feuilles).ok_or_else(|| erreur("aucune preuve à renouveler"))?;
    let jeton = horodateur.horodater(&racine).await?;
    let mut sorties = Vec::with_capacity(preuves.len());
    for (p, chemin) in preuves.iter().zip(&chemins) {
        let mut ers = lire(p).map_err(erreur)?;
        let ats = horodatage(chemin, &jeton)?;
        ers.archive_time_stamp_sequence
            .first_mut()
            .ok_or_else(|| erreur("aucune chaîne"))?
            .push(ats);
        sorties.push(encoder(&ers).map_err(erreur)?);
    }
    Ok((sorties, racine))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use tilo_fiscal::hachage::sha512;
    use tilo_verify::ers::racine_chemin;

    #[test]
    fn chemins_reduits_recalcules_par_tilo_verify() {
        for n in 1..=9u8 {
            let feuilles: Vec<Empreinte512> = (0..n).map(|i| sha512(&[i])).collect();
            let (racine, chemins) = arbre(&feuilles).unwrap();
            if n == 1 {
                assert_eq!(racine, feuilles[0]);
                assert!(chemins[0].is_empty());
                continue;
            }
            for (f, c) in feuilles.iter().zip(&chemins) {
                assert!(c[0].contains(f));
                assert_eq!(racine_chemin(f, c), Some(racine), "n = {n}");
            }
            assert_eq!(racine_chemin(&sha512(b"autre"), &chemins[0]), None);
        }
        assert!(arbre(&[]).is_none());
    }
}
