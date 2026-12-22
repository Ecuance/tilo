// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Fichiers de clés privées (signature, TLS) : créés en `0600`, refusés à la lecture si d'autres
//! comptes peuvent les lire (LEG-SECU-01 ; protection provisoire avant TPM / HSM, MS § 5.2).
//!
//! Sous Windows, les droits (ACL) ne sont pas contrôlés : le dossier doit être réservé au compte
//! du service.

use std::io::{self, Read as _, Write as _};
use std::path::Path;

/// Lit une clé privée. Droits admis : aucun droit pour le groupe et les autres (`0600`, `0400`),
/// ou lecture par le groupe si le fichier appartient à root (`0640`, `0440` : secrets montés par
/// un orchestrateur). Le contrôle porte sur le fichier ouvert, jamais sur son seul chemin.
pub fn lire_secret(chemin: &Path) -> io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(chemin)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let m = f.metadata()?;
        if !droits_admis(m.mode(), m.uid()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "clé privée lisible par d'autres comptes (droits {:04o}) : corriger avec \
                     « chmod 600 {} » ; si elle a pu être lue, la remplacer",
                    m.mode() & 0o7777,
                    chemin.display()
                ),
            ));
        }
    }
    let mut octets = Vec::new();
    f.read_to_end(&mut octets)?;
    Ok(octets)
}

#[cfg(unix)]
const fn droits_admis(mode: u32, uid: u32) -> bool {
    mode & 0o077 == 0 || (uid == 0 && mode & 0o037 == 0)
}

/// Crée un fichier de clé privée en `0600`, quel que soit l'umask ; jamais d'écrasement.
pub fn creer_secret(chemin: &Path, octets: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut f = options.open(chemin)?;
    f.write_all(octets)?;
    f.sync_all()
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn cle_trop_ouverte_refusee_avec_la_correction() {
        let dir = tempfile::tempdir().unwrap();
        let cle = dir.path().join("cle.pk8");
        creer_secret(&cle, b"secret").unwrap();
        assert_eq!(cle.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(lire_secret(&cle).unwrap(), b"secret");
        assert!(creer_secret(&cle, b"autre").is_err(), "jamais d'écrasement");
        for mode in [0o644, 0o604, 0o620] {
            std::fs::set_permissions(&cle, std::fs::Permissions::from_mode(mode)).unwrap();
            let e = lire_secret(&cle).unwrap_err().to_string();
            assert!(e.contains("chmod 600"), "{mode:o} : {e}");
        }
    }

    #[test]
    fn secret_d_orchestrateur_admis() {
        assert!(droits_admis(0o100_440, 0) && droits_admis(0o100_640, 0));
        assert!(!droits_admis(0o100_440, 1000));
        assert!(!droits_admis(0o100_444, 0) && !droits_admis(0o100_660, 0));
    }
}
