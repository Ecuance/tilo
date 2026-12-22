// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ancrage externe périodique des têtes de chaîne (F-FIS-15, LEG-INALT-02, TECH-JET-01).
//!
//! Lit la tête de chaque chaîne réelle du registre, fige le document `TILO-ANCRAGE/1`
//! ([`tilo_fiscal::ancrage`]), le fait horodater par une TSA RFC 3161 (SHA-512, ADR 0001),
//! vérifie le jeton, écrit `ancrage-<instant>.txt` et `.txt.tsr` sans jamais écraser, puis,
//! si un stockage WORM est configuré, dépose les deux fichiers en `COMPLIANCE` sous
//! `ancrages/`. Le contrôle hors ligne se fait par `tilo-verify export --ancrage`.

use std::path::{Path, PathBuf};

use tilo_fiscal::ancrage::{Ancrage, TeteAncree};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::DepotPg;
use tilo_verify::horodatage::verifier_jeton;

use crate::ErreurArchivage;
use crate::s3::{ClientS3, RecuDepot};
use crate::tsa::Horodateur;

/// Préfixe des objets d'ancrage dans le seau WORM.
pub const PREFIXE_DEPOT: &str = "ancrages/";

/// Ancrage produit et horodaté.
#[derive(Debug, Clone)]
pub struct AncrageProduit {
    /// Ancrage.
    pub ancrage: Ancrage,
    /// SHA-512 du document (empreinte horodatée).
    pub empreinte: Empreinte512,
    /// Date `genTime` du jeton RFC 3161.
    pub date_tsa: String,
    /// Document écrit.
    pub chemin: PathBuf,
    /// Jeton écrit (`<chemin>.tsr`).
    pub chemin_jeton: PathBuf,
}

fn io(chemin: &Path, erreur: std::io::Error) -> ErreurArchivage {
    ErreurArchivage::Io {
        chemin: chemin.display().to_string(),
        erreur,
    }
}

/// Écrit un fichier neuf (jamais d'écrasement : règle 1).
fn ecrire_neuf(chemin: &Path, contenu: &[u8]) -> Result<(), ErreurArchivage> {
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)
        .map_err(|e| io(chemin, e))?;
    f.write_all(contenu).map_err(|e| io(chemin, e))?;
    f.sync_all().map_err(|e| io(chemin, e))
}

/// Ancre `tetes` à l'instant `maintenant` : horodatage RFC 3161, vérification du jeton,
/// écriture dans `sortie`.
///
/// # Errors
/// Aucune tête, TSA indisponible ou jeton invalide, fichier existant ou E/S.
pub async fn produire_ancrage<H: Horodateur>(
    tetes: Vec<TeteAncree>,
    tsa: &H,
    sortie: &Path,
    maintenant: Horodatage,
) -> Result<AncrageProduit, ErreurArchivage> {
    let ancrage =
        Ancrage::nouveau(maintenant, tetes).map_err(|e| ErreurArchivage::Contenu(e.to_string()))?;
    let texte = ancrage.en_texte();
    let empreinte = ancrage.empreinte();
    let jeton = tsa.horodater(&empreinte).await?;
    let verifie = verifier_jeton(&jeton, &empreinte, None)
        .map_err(|e| ErreurArchivage::Horodatage(e.to_string()))?;
    std::fs::create_dir_all(sortie).map_err(|e| io(sortie, e))?;
    let nom = format!("ancrage-{}.txt", maintenant.ms_unix());
    let chemin = sortie.join(&nom);
    let chemin_jeton = sortie.join(format!("{nom}.tsr"));
    ecrire_neuf(&chemin, texte.as_bytes())?;
    ecrire_neuf(&chemin_jeton, &jeton)?;
    Ok(AncrageProduit {
        ancrage,
        empreinte,
        date_tsa: verifie.date,
        chemin,
        chemin_jeton,
    })
}

/// Ancre les têtes de toutes les chaînes réelles du registre.
///
/// # Errors
/// Celles de [`DepotPg::tetes_chaines`] et de [`produire_ancrage`].
pub async fn ancrer_registre<H: Horodateur>(
    depot: &DepotPg,
    tsa: &H,
    sortie: &Path,
    maintenant: Horodatage,
) -> Result<AncrageProduit, ErreurArchivage> {
    let tetes = depot
        .tetes_chaines()
        .await?
        .into_iter()
        .map(|(source_id, seq, hash)| TeteAncree {
            source_id,
            seq,
            hash,
        })
        .collect();
    produire_ancrage(tetes, tsa, sortie, maintenant).await
}

/// Dépose le document et son jeton dans le seau WORM (`ancrages/`), verrouillés jusqu'à
/// `retain_until` (conservation : règle 6). Chaque objet est relu : verrou `COMPLIANCE`, rétention
/// et contenu constatés, comme pour les archives.
///
/// # Errors
/// Lecture des fichiers, dépôt refusé ou verrou non constaté à la relecture.
pub async fn deposer_ancrage(
    s3: &ClientS3,
    produit: &AncrageProduit,
    retain_until: DateMetier,
    maintenant: Horodatage,
) -> Result<Vec<RecuDepot>, ErreurArchivage> {
    let mut recus = Vec::new();
    for chemin in [&produit.chemin, &produit.chemin_jeton] {
        let contenu = std::fs::read(chemin).map_err(|e| io(chemin, e))?;
        let nom = chemin
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| ErreurArchivage::Configuration("nom de fichier invalide".to_owned()))?;
        let cle = format!("{PREFIXE_DEPOT}{nom}");
        let recu = s3.deposer(&cle, &contenu, retain_until, maintenant).await?;
        // Un seau sans Object Lock peut accepter le dépôt sans appliquer le verrou demandé.
        s3.controler(&cle, &contenu, retain_until, maintenant)
            .await?;
        recus.push(recu);
    }
    Ok(recus)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::tsa::TsaSimulee;
    use tilo_fiscal::hachage::sha512;
    use tilo_fiscal::numerotation::{Seq, SourceId};

    #[tokio::test]
    async fn ancrage_horodate_ecrit_sans_ecrasement_et_relu() {
        let tsa = TsaSimulee::nouvelle().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tetes = vec![TeteAncree {
            source_id: SourceId::nouveau("P-1-1").unwrap(),
            seq: Seq::depuis_lecture(12).unwrap(),
            hash: sha512(b"tete"),
        }];
        let t = Horodatage::depuis_ms_unix(1_798_000_000_000).unwrap();
        let p = produire_ancrage(tetes.clone(), &tsa, dir.path(), t)
            .await
            .unwrap();
        let texte = std::fs::read_to_string(&p.chemin).unwrap();
        assert_eq!(Ancrage::depuis_texte(&texte).unwrap(), p.ancrage);
        let jeton = std::fs::read(&p.chemin_jeton).unwrap();
        assert!(verifier_jeton(&jeton, &sha512(texte.as_bytes()), None).is_ok());
        // Même instant : jamais d'écrasement.
        assert!(produire_ancrage(tetes, &tsa, dir.path(), t).await.is_err());
        // Aucune tête : refus.
        assert!(
            produire_ancrage(Vec::new(), &tsa, dir.path(), t)
                .await
                .is_err()
        );
    }
}
