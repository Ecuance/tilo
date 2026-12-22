// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Écritures de fichiers **durables** du poste (états de travail non fiscaux, sauvegardes) :
//! temporaire synchronisé, renommage atomique, puis synchronisation du répertoire. Sans la
//! synchronisation, une coupure de courant peut laisser un fichier vide ou l'ancien contenu
//! alors que l'opération a été annoncée réussie.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Force l'écriture sur disque d'un fichier existant.
pub fn synchroniser_fichier(chemin: &Path) -> std::io::Result<()> {
    // Ouverture en écriture : exigée par Windows pour `FlushFileBuffers`.
    std::fs::OpenOptions::new()
        .write(true)
        .open(chemin)?
        .sync_all()
}

/// Force l'écriture sur disque des entrées d'un répertoire (créations et renommages). Sans
/// effet hors Unix : NTFS journalise les renommages et un répertoire ne s'y ouvre pas ainsi.
pub fn synchroniser_repertoire(repertoire: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(repertoire)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = repertoire;
    Ok(())
}

/// Répertoire contenant `chemin` (`.` pour un nom seul).
fn parent(chemin: &Path) -> &Path {
    chemin
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Renomme `de` en `vers`, puis synchronise le répertoire de destination.
pub fn renommer_durable(de: &Path, vers: &Path) -> std::io::Result<()> {
    std::fs::rename(de, vers)?;
    synchroniser_repertoire(parent(vers))
}

/// Remplace le contenu de `chemin` de façon atomique et durable : après un retour sans erreur,
/// le nouveau contenu survit à une coupure ; sinon l'ancien contenu reste entier.
pub fn ecrire_durable(chemin: &Path, octets: &[u8]) -> std::io::Result<()> {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(".tmp");
    let tmp = PathBuf::from(nom);
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(octets)?;
    f.sync_all()?;
    drop(f);
    renommer_durable(&tmp, chemin)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn remplacement_atomique_sans_temporaire_residuel() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("etat.json");
        ecrire_durable(&f, b"un").unwrap();
        ecrire_durable(&f, b"deux").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"deux");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
