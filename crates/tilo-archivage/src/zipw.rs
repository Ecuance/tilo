// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Écriture déterministe du conteneur `FR-TILO-ZIP/1` (AR § 7.3) : entrées `STORED`, ZIP64 sur
//! chaque entrée, date DOS fixe (1980-01-01 00:00), attributs Unix figés, entrées triées par
//! octets avec les trois `manifeste.*` en dernier, sans commentaire. Deux productions des mêmes
//! fichiers donnent les **mêmes octets**, relus par le lecteur strict de `tilo-verify`
//! ([`tilo_verify::zip::lire_zip`]), dont ce module reprend les constantes.

use tilo_verify::zip::{
    DATE_DOS, DRAPEAUX, EXTRA_ZIP64, HEURE_DOS, SIG_CENTRAL, SIG_FIN, SIG_FIN64, SIG_LOCAL,
    SIG_LOCALISATEUR64, VERSION_FAITE_PAR, VERSION_REQUISE, attributs, chemin_admis, cle_tri,
    crc32,
};

use crate::ErreurArchivage;

fn conteneur(detail: impl Into<String>) -> ErreurArchivage {
    ErreurArchivage::Conteneur(detail.into())
}

fn u16_de(n: usize, quoi: &str) -> Result<u16, ErreurArchivage> {
    u16::try_from(n).map_err(|_| conteneur(format!("{quoi} trop long")))
}

fn u64_de(n: usize) -> Result<u64, ErreurArchivage> {
    u64::try_from(n).map_err(|_| conteneur("taille hors de portée"))
}

struct Tampon(Vec<u8>);

impl Tampon {
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn octets(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
}

/// Produit le ZIP des entrées `(chemin, contenu)`, dans l'ordre normatif quel que soit l'ordre
/// donné. Refuse un chemin non admis ou en double.
pub fn ecrire_zip(entrees: &[(String, Vec<u8>)]) -> Result<Vec<u8>, ErreurArchivage> {
    let mut tri: Vec<&(String, Vec<u8>)> = entrees.iter().collect();
    tri.sort_by(|a, b| cle_tri(&a.0).cmp(&cle_tri(&b.0)));
    for paire in tri.windows(2) {
        if let [a, b] = paire
            && cle_tri(&a.0) == cle_tri(&b.0)
        {
            return Err(conteneur(format!("{} : entrée en double", a.0)));
        }
    }
    let mut sortie = Tampon(Vec::new());
    let mut central = Tampon(Vec::new());
    for (chemin, contenu) in tri {
        if !chemin_admis(chemin) {
            return Err(conteneur(format!("chemin refusé : {chemin:?}")));
        }
        let offset = u64_de(sortie.0.len())?;
        let taille = u64_de(contenu.len())?;
        let crc = crc32(contenu);
        let nom = chemin.as_bytes();
        let l_nom = u16_de(nom.len(), "nom d'entrée")?;
        // En-tête local (30 octets) + nom + champ ZIP64 (20 octets) + données.
        sortie.u32(SIG_LOCAL);
        sortie.u16(VERSION_REQUISE);
        sortie.u16(DRAPEAUX);
        sortie.u16(0);
        sortie.u16(HEURE_DOS);
        sortie.u16(DATE_DOS);
        sortie.u32(crc);
        sortie.u32(0xFFFF_FFFF);
        sortie.u32(0xFFFF_FFFF);
        sortie.u16(l_nom);
        sortie.u16(20);
        sortie.octets(nom);
        sortie.u16(EXTRA_ZIP64);
        sortie.u16(16);
        sortie.u64(taille);
        sortie.u64(taille);
        sortie.octets(contenu);
        // Entrée centrale (46 octets) + nom + champ ZIP64 (28 octets).
        central.u32(SIG_CENTRAL);
        central.u16(VERSION_FAITE_PAR);
        central.u16(VERSION_REQUISE);
        central.u16(DRAPEAUX);
        central.u16(0);
        central.u16(HEURE_DOS);
        central.u16(DATE_DOS);
        central.u32(crc);
        central.u32(0xFFFF_FFFF);
        central.u32(0xFFFF_FFFF);
        central.u16(l_nom);
        central.u16(28);
        central.u16(0);
        central.u16(0);
        central.u16(0);
        central.u32(attributs(chemin));
        central.u32(0xFFFF_FFFF);
        central.octets(nom);
        central.u16(EXTRA_ZIP64);
        central.u16(24);
        central.u64(taille);
        central.u64(taille);
        central.u64(offset);
    }
    let nb = u64_de(entrees.len())?;
    let offset_cd = u64_de(sortie.0.len())?;
    let taille_cd = u64_de(central.0.len())?;
    sortie.octets(&central.0);
    let offset_fin64 = u64_de(sortie.0.len())?;
    // Fin ZIP64 (56 octets), localisateur (20 octets), fin classique (22 octets).
    sortie.u32(SIG_FIN64);
    sortie.u64(44);
    sortie.u16(VERSION_FAITE_PAR);
    sortie.u16(VERSION_REQUISE);
    sortie.u32(0);
    sortie.u32(0);
    sortie.u64(nb);
    sortie.u64(nb);
    sortie.u64(taille_cd);
    sortie.u64(offset_cd);
    sortie.u32(SIG_LOCALISATEUR64);
    sortie.u32(0);
    sortie.u64(offset_fin64);
    sortie.u32(1);
    sortie.u32(SIG_FIN);
    sortie.u16(0);
    sortie.u16(0);
    sortie.u16(0xFFFF);
    sortie.u16(0xFFFF);
    sortie.u32(0xFFFF_FFFF);
    sortie.u32(0xFFFF_FFFF);
    sortie.u16(0);
    Ok(sortie.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use tilo_verify::zip::lire_zip;

    fn entrees() -> Vec<(String, Vec<u8>)> {
        vec![
            ("manifeste.tsr".to_owned(), b"jeton".to_vec()),
            ("donnees/enregistrements.jsonl".to_owned(), b"{}\n".to_vec()),
            ("manifeste.json".to_owned(), b"{\"a\":1}".to_vec()),
            ("outils/SOURCES.txt".to_owned(), b"sources".to_vec()),
            ("manifeste.sig.json".to_owned(), b"{}".to_vec()),
            ("LISEZMOI.txt".to_owned(), Vec::new()),
        ]
    }

    #[test]
    fn deterministe_et_relu_par_le_lecteur_strict() {
        let a = ecrire_zip(&entrees()).unwrap();
        let mut inverse = entrees();
        inverse.reverse();
        assert_eq!(
            a,
            ecrire_zip(&inverse).unwrap(),
            "ordre d'entrée sans effet"
        );
        let lues = lire_zip(&a).unwrap();
        let chemins: Vec<&str> = lues.iter().map(|e| e.chemin.as_str()).collect();
        assert_eq!(
            chemins,
            [
                "LISEZMOI.txt",
                "donnees/enregistrements.jsonl",
                "outils/SOURCES.txt",
                "manifeste.json",
                "manifeste.sig.json",
                "manifeste.tsr"
            ]
        );
        assert_eq!(lues[3].contenu, b"{\"a\":1}");
    }

    #[test]
    fn octet_modifie_detecte_par_le_crc() {
        let mut a = ecrire_zip(&entrees()).unwrap();
        let p = a.windows(7).position(|w| w == b"sources").unwrap();
        a[p] ^= 1;
        assert!(lire_zip(&a).is_err());
    }

    #[test]
    fn chemins_refuses() {
        for c in ["../x", "/abs", "a//b", "a\\b"] {
            assert!(ecrire_zip(&[(c.to_owned(), Vec::new())]).is_err(), "{c}");
        }
        let double = vec![("a".to_owned(), Vec::new()), ("a".to_owned(), Vec::new())];
        assert!(ecrire_zip(&double).is_err());
    }
}
