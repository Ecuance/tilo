// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Ré-horodatage périodique** des archives (RFC 4998 § 5.2 ; archivage.md § 10) : tâche à
//! lancer régulièrement (planificateur du serveur, `tilo-archivage rehorodater`).
//!
//! Pour chaque archive d'exercice d'un répertoire :
//!
//! 1. preuve initiale `<nom>.zip.ers.1` créée depuis `<nom>.zip.tsr` si elle manque (archives
//!    antérieures à la preuve initiale) ;
//! 2. la preuve la plus récente est **vérifiée** par `tilo-verify` (jamais d'allongement d'une
//!    preuve invalide) ;
//! 3. elle est **à renouveler** si son dernier horodatage a plus de `age_max_jours` (2 ans par
//!    défaut) ou si le certificat de sa TSA expire dans moins de `preavis_jours` (90 jours) ;
//! 4. les preuves à renouveler le sont **ensemble** (un jeton sur la racine d'un arbre de hachage,
//!    [`crate::ers::renouveler`]) ; les preuves allongées sont vérifiées puis écrites comme
//!    **nouveaux** fichiers `<nom>.zip.ers.<n+1>` (création exclusive, rien n'est écrasé) ;
//! 5. l'opération est inscrite au JET de `SRV-A` (`REHORODATAGE` : archives, fichiers, racine,
//!    TSA ; `ARCHIVE_ECHEC` en cas d'échec après la demande du jeton).
//!
//! [`deposer_preuve`] dépose ensuite chaque nouvelle preuve sur le stockage WORM (objet nouveau,
//! `If-None-Match: *`, même rétention que l'archive), puis la relit.

use std::path::{Path, PathBuf};

use tilo_fiscal::archive::ManifesteArchiveV1;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg};
use tilo_verify::archive::{Compagnons, chemins};
use tilo_verify::ers::{HorodatageVerifie, SUFFIXE, verifier};
use tilo_verify::serie::rang_archive;
use tilo_verify::zip::lire_zip;

use crate::ers::{preuve_initiale, renouveler};
use crate::s3::ClientS3;
use crate::tsa::Horodateur;
use crate::{ErreurArchivage, io};

/// Âge maximal du dernier horodatage d'une preuve avant renouvellement (2 ans, AR § 10).
pub const AGE_MAX_JOURS_DEFAUT: u32 = 730;
/// Préavis avant l'expiration du certificat de la TSA (AR § 10 : alerte à 90 jours).
pub const PREAVIS_JOURS_DEFAUT: u32 = 90;
const MS_JOUR: i64 = 86_400_000;

/// Paramètres du ré-horodatage.
#[derive(Debug, Clone, Copy)]
pub struct ParametresRehorodatage {
    /// Âge maximal du dernier horodatage, en jours.
    pub age_max_jours: u32,
    /// Préavis avant expiration du certificat de la TSA, en jours.
    pub preavis_jours: u32,
    /// Renouveler toutes les preuves, échues ou non.
    pub forcer: bool,
}

impl Default for ParametresRehorodatage {
    fn default() -> Self {
        ParametresRehorodatage {
            age_max_jours: AGE_MAX_JOURS_DEFAUT,
            preavis_jours: PREAVIS_JOURS_DEFAUT,
            forcer: false,
        }
    }
}

/// État de la preuve d'une archive.
#[derive(Debug, Clone)]
pub struct EtatPreuve {
    /// Chemin du ZIP.
    pub zip: PathBuf,
    /// Nom du ZIP.
    pub nom: String,
    /// Rang `n` de la preuve la plus récente (`<nom>.zip.ers.<n>`).
    pub rang: u32,
    /// Preuve la plus récente (DER).
    pub preuve: Vec<u8>,
    /// Horodatages vérifiés de la preuve.
    pub horodatages: Vec<HorodatageVerifie>,
    /// Renouvellement dû (ou forcé).
    pub a_renouveler: bool,
    /// Motif, en français.
    pub motif: String,
}

/// Preuve renouvelée et écrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreuveEcrite {
    /// Chemin du ZIP.
    pub zip: PathBuf,
    /// Chemin de la nouvelle preuve.
    pub chemin: PathBuf,
    /// Rang de la nouvelle preuve.
    pub rang: u32,
}

/// Bilan d'un passage de ré-horodatage.
#[derive(Debug, Clone, Default)]
pub struct BilanRehorodatage {
    /// Preuves allongées et écrites.
    pub renouvelees: Vec<PreuveEcrite>,
    /// Preuves initiales créées depuis le `.tsr`.
    pub initialisees: Vec<PathBuf>,
    /// Archives à jour (nom, motif).
    pub a_jour: Vec<(String, String)>,
    /// Racine horodatée (si un renouvellement a eu lieu).
    pub racine: Option<Empreinte512>,
    /// Événement `REHORODATAGE` inscrit dans `SRV-A`.
    pub evenement: Option<EnregistrementScelle>,
}

fn erreur(detail: impl Into<String>) -> ErreurArchivage {
    ErreurArchivage::Horodatage(detail.into())
}

fn chemin_preuve(zip: &Path, rang: u32) -> PathBuf {
    let mut c = zip.as_os_str().to_owned();
    c.push(format!("{SUFFIXE}{rang}"));
    PathBuf::from(c)
}

fn ecrire_nouveau(chemin: &Path, octets: &[u8]) -> Result<(), ErreurArchivage> {
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)
        .map_err(|e| io(chemin, e))?;
    f.write_all(octets).map_err(|e| io(chemin, e))?;
    f.sync_all().map_err(|e| io(chemin, e))
}

/// Archives d'exercice (`*-A-<rang>.zip`) d'un répertoire, par nom.
pub fn archives_du_repertoire(dossier: &Path) -> Result<Vec<PathBuf>, ErreurArchivage> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dossier)
        .map_err(|e| io(dossier, e))?
        .flatten()
        .filter(|e| rang_archive(&e.file_name().to_string_lossy()).is_some())
        .map(|e| e.path())
        .collect();
    v.sort();
    Ok(v)
}

/// Crée `<nom>.zip.ers.1` depuis `<nom>.zip.tsr` si l'archive n'a encore aucune preuve. Rend le
/// chemin créé.
pub fn initialiser_preuve(zip: &Path) -> Result<Option<PathBuf>, ErreurArchivage> {
    let compagnons =
        Compagnons::a_cote_de(zip).map_err(|e| ErreurArchivage::Verification(e.to_string()))?;
    if !compagnons.preuves.is_empty() {
        return Ok(None);
    }
    let jeton = compagnons.jeton.ok_or_else(|| {
        erreur(format!(
            "{} : ni preuve .ers.1 ni jeton .tsr",
            zip.display()
        ))
    })?;
    let chemin = chemin_preuve(zip, 1);
    ecrire_nouveau(&chemin, &preuve_initiale(&jeton)?)?;
    Ok(Some(chemin))
}

fn date(texte: &str) -> Result<Horodatage, ErreurArchivage> {
    Horodatage::depuis_rfc3339(texte).map_err(|e| erreur(format!("date {texte} : {e}")))
}

/// Lit et vérifie la preuve la plus récente de l'archive `zip` et dit si elle est à renouveler.
pub fn etat_preuve(
    zip: &Path,
    p: &ParametresRehorodatage,
    maintenant: Horodatage,
) -> Result<EtatPreuve, ErreurArchivage> {
    let octets = std::fs::read(zip).map_err(|e| io(zip, e))?;
    let nom = zip
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| erreur("chemin d'archive sans nom"))?;
    let compagnons =
        Compagnons::a_cote_de(zip).map_err(|e| ErreurArchivage::Verification(e.to_string()))?;
    let (rang, preuve) = compagnons
        .preuves
        .last()
        .cloned()
        .ok_or_else(|| erreur(format!("{nom} : aucune preuve RFC 4998")))?;
    let horodatages = verifier(&preuve, &sha512(&octets))
        .map_err(|e| ErreurArchivage::Verification(format!("{nom}{SUFFIXE}{rang} : {e}")))?;
    let dernier = horodatages
        .last()
        .ok_or_else(|| erreur(format!("{nom} : preuve sans horodatage")))?;
    let age = maintenant
        .ms_unix()
        .saturating_sub(date(&dernier.jeton.date)?.ms_unix());
    let reste = dernier
        .jeton
        .certificat_tsa_fin
        .as_deref()
        .map(date)
        .transpose()?
        .map(|fin| fin.ms_unix().saturating_sub(maintenant.ms_unix()));
    let (a_renouveler, motif) = if p.forcer {
        (true, "renouvellement forcé".to_owned())
    } else if age >= i64::from(p.age_max_jours).saturating_mul(MS_JOUR) {
        (
            true,
            format!(
                "dernier horodatage du {} : plus de {} jours",
                dernier.jeton.date, p.age_max_jours
            ),
        )
    } else if let Some(r) =
        reste.filter(|r| *r <= i64::from(p.preavis_jours).saturating_mul(MS_JOUR))
    {
        (
            true,
            format!(
                "certificat de la TSA expirant dans {} jour(s)",
                r.max(0) / MS_JOUR
            ),
        )
    } else {
        (
            false,
            format!("à jour (dernier horodatage du {})", dernier.jeton.date),
        )
    };
    Ok(EtatPreuve {
        zip: zip.to_path_buf(),
        nom,
        rang,
        preuve,
        horodatages,
        a_renouveler,
        motif,
    })
}

fn ch(t: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(t)
}

/// Ré-horodate les archives `zips` dont la preuve est échue (ou toutes avec `p.forcer`) ; voir
/// le module. `serveur` est la chaîne `SRV-A`.
pub async fn rehorodater<H: Horodateur>(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    horodateur: &H,
    zips: &[PathBuf],
    p: &ParametresRehorodatage,
    maintenant: Horodatage,
) -> Result<BilanRehorodatage, ErreurArchivage> {
    let mut bilan = BilanRehorodatage::default();
    let mut dues = Vec::new();
    for zip in zips {
        if let Some(c) = initialiser_preuve(zip)? {
            bilan.initialisees.push(c);
        }
        let etat = etat_preuve(zip, p, maintenant)?;
        if etat.a_renouveler {
            dues.push(etat);
        } else {
            bilan.a_jour.push((etat.nom, etat.motif));
        }
    }
    if dues.is_empty() {
        return Ok(bilan);
    }
    let resultat = renouveler_et_ecrire(horodateur, &dues).await;
    let (ecrites, racine, tsa) = match resultat {
        Ok(r) => r,
        Err(e) => {
            let details = vec![
                ("etape", ch("REHORODATAGE")),
                (
                    "motif",
                    ch(&e.to_string().chars().take(1000).collect::<String>()),
                ),
            ];
            if let Err(e2) = depot
                .jet_archive(serveur, CodeJet::ArchiveEchec, maintenant, details)
                .await
            {
                tracing::error!(erreur = %e2, "ARCHIVE_ECHEC non inscrit");
            }
            return Err(e);
        }
    };
    let noms = |f: &dyn Fn(&PreuveEcrite) -> String| {
        ValeurCanonique::Tableau(ecrites.iter().map(|e| ch(&f(e))).collect())
    };
    let nom_de = |c: &Path| {
        c.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut details = vec![
        ("archives", noms(&|e| nom_de(&e.zip))),
        ("fichiers", noms(&|e| nom_de(&e.chemin))),
        ("racine", ch(&racine.en_hex())),
        (
            "nb_archives",
            ValeurCanonique::Entier(i64::try_from(ecrites.len()).unwrap_or(i64::MAX)),
        ),
    ];
    if let Some(t) = tsa {
        details.push(("tsa_certificat", ch(&t.en_hex())));
    }
    let evenement = depot
        .jet_archive(serveur, CodeJet::Rehorodatage, maintenant, details)
        .await?;
    tracing::info!(nb = ecrites.len(), racine = %racine.en_hex(), "ré-horodatage RFC 4998 inscrit");
    bilan.renouvelees = ecrites;
    bilan.racine = Some(racine);
    bilan.evenement = Some(evenement);
    Ok(bilan)
}

async fn renouveler_et_ecrire<H: Horodateur>(
    horodateur: &H,
    dues: &[EtatPreuve],
) -> Result<(Vec<PreuveEcrite>, Empreinte512, Option<Empreinte512>), ErreurArchivage> {
    let preuves: Vec<Vec<u8>> = dues.iter().map(|d| d.preuve.clone()).collect();
    let (nouvelles, racine) = renouveler(&preuves, horodateur).await?;
    // Vérification complète des preuves allongées avant toute écriture.
    let mut tsa = None;
    for (d, n) in dues.iter().zip(&nouvelles) {
        let octets = std::fs::read(&d.zip).map_err(|e| io(&d.zip, e))?;
        let h = verifier(n, &sha512(&octets)).map_err(|e| {
            ErreurArchivage::Verification(format!("{} : preuve allongée : {e}", d.nom))
        })?;
        tsa = h.last().and_then(|x| x.jeton.certificat_tsa_sha512);
    }
    let mut ecrites = Vec::with_capacity(dues.len());
    for (d, n) in dues.iter().zip(&nouvelles) {
        let rang = d
            .rang
            .checked_add(1)
            .ok_or_else(|| erreur("rang de preuve hors plage"))?;
        let chemin = chemin_preuve(&d.zip, rang);
        ecrire_nouveau(&chemin, n)?;
        ecrites.push(PreuveEcrite {
            zip: d.zip.clone(),
            chemin,
            rang,
        });
    }
    Ok((ecrites, racine, tsa))
}

/// Dépose une nouvelle preuve sur le stockage WORM (objet neuf en `COMPLIANCE`, même rétention
/// que l'archive, lue dans son manifeste) puis la relit (mode, taille). Rend sa destination.
pub async fn deposer_preuve(
    s3: &ClientS3,
    preuve: &PreuveEcrite,
    maintenant: Horodatage,
) -> Result<String, ErreurArchivage> {
    let zip = std::fs::read(&preuve.zip).map_err(|e| io(&preuve.zip, e))?;
    let manifeste = lire_zip(&zip)
        .map_err(|e| ErreurArchivage::Verification(e.to_string()))?
        .into_iter()
        .find(|e| e.chemin == chemins::MANIFESTE)
        .ok_or_else(|| ErreurArchivage::Verification("manifeste absent".to_owned()))
        .and_then(|e| {
            ManifesteArchiveV1::depuis_canon(&e.contenu)
                .map_err(|e| ErreurArchivage::Verification(e.to_string()))
        })?;
    let octets = std::fs::read(&preuve.chemin).map_err(|e| io(&preuve.chemin, e))?;
    let nom = format!("{}{SUFFIXE}{}", manifeste.nom, preuve.rang);
    s3.deposer(&nom, &octets, manifeste.retain_until, maintenant)
        .await?;
    let etat = s3.etat(&nom, maintenant).await?;
    if etat.mode_verrou.as_deref() != Some("COMPLIANCE")
        || u64::try_from(octets.len()).ok() != Some(etat.taille)
    {
        return Err(ErreurArchivage::Depot(format!(
            "{nom} : relecture non conforme (verrou ou taille)"
        )));
    }
    Ok(s3.destination(&nom))
}
