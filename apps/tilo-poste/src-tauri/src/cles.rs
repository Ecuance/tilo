// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Signataires **logiciels de développement** (ADR 0001 : ML-DSA-87 + ECDSA P-384, clés
//! distinctes par source), en attendant le conteneur matériel TPM / HSM (décision D-STO ouverte).
//!
//! Les clés sont générées au premier lancement et stockées **hors dépôt**, dans le répertoire de
//! données de l'application (`<données>/cles-developpement/`), en clair : elles n'ont **aucune
//! valeur probante** et l'IHM affiche en permanence « clés de développement ». Une source réelle
//! et une source de formation ont chacune leur jeu (CLAUDE.md règle 4).

use std::path::{Path, PathBuf};

use aws_lc_rs::signature::{ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_poste_noyau::SignatairesLogiciels;
use tilo_tls::fichiers::{creer_secret, lire_secret};

use crate::erreurs::ErreurDemarrage;

/// Sous-répertoire des clés de développement.
pub const DOSSIER: &str = "cles-developpement";

/// Nature des signataires branchés, affichée par l'IHM.
pub const NATURE_SIGNATAIRES: &str = "LOGICIELS_DEVELOPPEMENT";

const LISEZMOI: &str = "CLES DE DEVELOPPEMENT TILO - AUCUNE VALEUR PROBANTE\n\
Ces cles (graine ML-DSA-87 et cle PKCS#8 ECDSA P-384, en clair) ont ete generees par le poste\n\
Tilo en l'absence de conteneur materiel (TPM / HSM, decision D-STO ouverte). Ne pas utiliser en\n\
exploitation reelle. Ne jamais les copier dans le depot.\n";

fn cles(e: impl core::fmt::Display) -> ErreurDemarrage {
    ErreurDemarrage::Cles(e.to_string())
}

fn ecrire_nouveau(chemin: &Path, octets: &[u8]) -> Result<(), ErreurDemarrage> {
    creer_secret(chemin, octets).map_err(|e| cles(format!("{} : {e}", chemin.display())))
}

/// Nom du jeu de clés d'une source : `mode` (`reel`, `formation`) pour la première source du
/// poste, `mode-<poste>` pour une source successeur (une clé ne signe qu'une source, ADR 0002).
#[must_use]
pub fn jeu(repertoire: &Path, mode: &str, poste: &str, successeur: bool) -> String {
    let propre = format!("{mode}-{poste}");
    let existe = repertoire
        .join(DOSSIER)
        .join(format!("{propre}-ml-dsa-87.graine"))
        .exists();
    if successeur || existe {
        propre
    } else {
        mode.to_owned()
    }
}

fn fichiers(dossier: &Path, nom: &str) -> [PathBuf; 2] {
    [
        dossier.join(format!("{nom}-ml-dsa-87.graine")),
        dossier.join(format!("{nom}-ecdsa-p384.pk8")),
    ]
}

/// Refuse un jeu absent : les clés d'une source enrôlée au serveur ne sont jamais générées ici,
/// le serveur refuserait tout ce qu'elles signent.
pub fn exiger(repertoire: &Path, nom: &str) -> Result<(), ErreurDemarrage> {
    match fichiers(&repertoire.join(DOSSIER), nom)
        .iter()
        .find(|f| !f.exists())
    {
        Some(f) => Err(cles(format!(
            "{} absent : clé enrôlée au serveur, à reprendre du dossier de poste",
            f.display()
        ))),
        None => Ok(()),
    }
}

/// Reprend les clés du successeur `poste` depuis son dossier d'enrôlement. Peut être rejoué ;
/// jamais d'écrasement d'une clé différente.
pub fn installer(dossier: &Path, repertoire: &Path, poste: &str) -> Result<(), ErreurDemarrage> {
    let (de, vers) = (dossier.join(DOSSIER), repertoire.join(DOSSIER));
    std::fs::create_dir_all(&vers).map_err(cles)?;
    for mode in ["reel", "formation"] {
        let nom = format!("{mode}-{poste}");
        for (source, cible) in fichiers(&de, &nom).iter().zip(fichiers(&vers, &nom)) {
            let lire =
                |c: &Path| lire_secret(c).map_err(|e| cles(format!("{} : {e}", c.display())));
            let cle = lire(source)?;
            if !cible.exists() {
                ecrire_nouveau(&cible, &cle)?;
            } else if lire(&cible)?.as_slice() != cle.as_slice() {
                return Err(cles(format!(
                    "{} existe déjà avec une autre clé",
                    cible.display()
                )));
            }
        }
    }
    Ok(())
}

/// Charge le jeu de signataires `nom` (`reel`, `formation`), ou le génère s'il n'existe pas.
/// Un jeu incomplet (un seul des deux fichiers) est refusé : jamais de régénération silencieuse
/// d'une clé qui a déjà signé.
pub fn charger_ou_generer(
    repertoire: &Path,
    nom: &str,
) -> Result<SignatairesLogiciels, ErreurDemarrage> {
    let dossier = repertoire.join(DOSSIER);
    std::fs::create_dir_all(&dossier).map_err(cles)?;
    let lisezmoi = dossier.join("LISEZMOI.txt");
    if !lisezmoi.exists() {
        std::fs::write(&lisezmoi, LISEZMOI).map_err(cles)?;
    }
    let [graine, pkcs8] = fichiers(&dossier, nom);
    match (graine.exists(), pkcs8.exists()) {
        (true, true) => {}
        (false, false) => {
            let mut g = [0u8; 32];
            aws_lc_rs::rand::fill(&mut g).map_err(|_| cles("aléa indisponible"))?;
            let ec = EcdsaKeyPair::generate(&ECDSA_P384_SHA384_FIXED_SIGNING)
                .and_then(|k| k.to_pkcs8v1())
                .map_err(|_| cles("génération ECDSA P-384 impossible"))?;
            ecrire_nouveau(&graine, &g)?;
            ecrire_nouveau(&pkcs8, ec.as_ref())?;
            tracing::warn!(jeu = nom, "clés logicielles de développement générées");
        }
        _ => {
            return Err(cles(format!(
                "jeu « {nom} » incomplet dans {} : refus de régénérer une clé",
                dossier.display()
            )));
        }
    }
    let octets = lire_secret(&graine).map_err(cles)?;
    let g: [u8; 32] = octets
        .as_slice()
        .try_into()
        .map_err(|_| cles(format!("{} : 32 octets attendus", graine.display())))?;
    let pq = SignataireMlDsa87::depuis_graine(&g).map_err(cles)?;
    let cl =
        SignataireEcdsaP384::depuis_pkcs8(&lire_secret(&pkcs8).map_err(cles)?).map_err(cles)?;
    Ok(SignatairesLogiciels::depuis(pq, cl))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tilo_poste_noyau::JeuSignataires;

    #[test]
    fn cles_generees_puis_relues_a_l_identique() {
        let dir = tempfile::tempdir().unwrap();
        let a = charger_ou_generer(dir.path(), "reel").unwrap();
        let b = charger_ou_generer(dir.path(), "reel").unwrap();
        let f = charger_ou_generer(dir.path(), "formation").unwrap();
        assert_eq!(a.pq().key_id(), b.pq().key_id());
        assert_eq!(a.cl().key_id(), b.cl().key_id());
        assert_ne!(
            a.pq().key_id(),
            f.pq().key_id(),
            "clés distinctes par source"
        );
        assert_ne!(a.cl().key_id(), a.pq().key_id());
        assert!(dir.path().join(DOSSIER).join("LISEZMOI.txt").exists());
    }

    #[test]
    fn jeu_incomplet_refuse() {
        let dir = tempfile::tempdir().unwrap();
        charger_ou_generer(dir.path(), "reel").unwrap();
        std::fs::remove_file(dir.path().join(DOSSIER).join("reel-ecdsa-p384.pk8")).unwrap();
        assert_eq!(
            charger_ou_generer(dir.path(), "reel").unwrap_err().code(),
            "CLES"
        );
    }
}
