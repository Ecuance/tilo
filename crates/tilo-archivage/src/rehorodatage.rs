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
//!    TSA ; `ARCHIVE_ECHEC` pour chaque archive en échec, qui n'arrête pas les autres, ou si la
//!    TSA échoue).
//!
//! [`deposer_preuves`] dépose ensuite sur le stockage WORM **toutes** les preuves locales qui
//! manquent au seau, y compris celles d'un passage précédent (objet nouveau,
//! `If-None-Match: *`, même rétention que l'archive), et relit chacune.

use std::collections::BTreeSet;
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
use crate::production::exiger_inscrite;
use crate::s3::ClientS3;
use crate::tsa::{Horodateur, exiger_certificats, exiger_origine};
use crate::{ErreurArchivage, io};

/// Âge maximal du dernier horodatage d'une preuve avant renouvellement (2 ans, AR § 10).
pub const AGE_MAX_JOURS_DEFAUT: u32 = 730;
/// Préavis avant l'expiration du certificat de la TSA (AR § 10 : alerte à 90 jours).
pub const PREAVIS_JOURS_DEFAUT: u32 = 90;
const MS_JOUR: i64 = 86_400_000;

/// Paramètres du ré-horodatage.
#[derive(Debug, Clone)]
pub struct ParametresRehorodatage {
    /// Âge maximal du dernier horodatage, en jours.
    pub age_max_jours: u32,
    /// Préavis avant expiration du certificat de la TSA, en jours.
    pub preavis_jours: u32,
    /// Renouveler toutes les preuves, échues ou non.
    pub forcer: bool,
    /// SHA-512 des certificats de TSA reconnus ; au moins un, sauf `derogation_tsa`.
    pub tsa_certificats: BTreeSet<Empreinte512>,
    /// Motif pour accepter un jeton dont l'origine n'est pas établie ; inscrit au JET.
    pub derogation_tsa: Option<String>,
}

impl Default for ParametresRehorodatage {
    fn default() -> Self {
        ParametresRehorodatage {
            age_max_jours: AGE_MAX_JOURS_DEFAUT,
            preavis_jours: PREAVIS_JOURS_DEFAUT,
            forcer: false,
            tsa_certificats: BTreeSet::new(),
            derogation_tsa: None,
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
    /// Archives en échec (nom, motif), chacune inscrite au JET (`ARCHIVE_ECHEC`).
    pub echecs: Vec<(String, String)>,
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

fn nom_fichier(c: &Path) -> String {
    c.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Inscrit `ARCHIVE_ECHEC` pour une archive (ou pour le passage entier si `nom` est absent).
async fn inscrire_echec(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    etape: &str,
    nom: Option<&str>,
    motif: &str,
    maintenant: Horodatage,
) -> Result<(), ErreurArchivage> {
    let mut details = vec![
        ("etape", ch(etape)),
        ("motif", ch(&motif.chars().take(1000).collect::<String>())),
    ];
    if let Some(n) = nom {
        details.push(("nom", ch(n)));
    }
    depot
        .jet_archive(serveur, CodeJet::ArchiveEchec, maintenant, details)
        .await?;
    Ok(())
}

/// Ré-horodate les archives `zips` dont la preuve est échue (ou toutes avec `p.forcer`) ; voir
/// le module. `serveur` est la chaîne `SRV-A`. Une archive en échec est inscrite au JET et
/// rendue dans [`BilanRehorodatage::echecs`], sans empêcher les autres.
pub async fn rehorodater<H: Horodateur>(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    horodateur: &H,
    zips: &[PathBuf],
    p: &ParametresRehorodatage,
    maintenant: Horodatage,
) -> Result<BilanRehorodatage, ErreurArchivage> {
    exiger_certificats(&p.tsa_certificats, p.derogation_tsa.as_deref())?;
    let mut bilan = BilanRehorodatage::default();
    let mut dues = Vec::new();
    for zip in zips {
        let etat = initialiser_preuve(zip).and_then(|c| {
            bilan.initialisees.extend(c);
            etat_preuve(zip, p, maintenant)
        });
        match etat {
            Ok(e) if e.a_renouveler => dues.push(e),
            Ok(e) => bilan.a_jour.push((e.nom, e.motif)),
            Err(e) => bilan.echecs.push((nom_fichier(zip), e.to_string())),
        }
    }
    let resultat = if dues.is_empty() {
        None
    } else {
        match renouveler_et_ecrire(horodateur, &dues, p).await {
            Ok((r, echecs)) => {
                bilan.echecs.extend(echecs);
                Some(r)
            }
            Err(e) => {
                let motif = e.to_string();
                if let Err(e2) =
                    inscrire_echec(depot, serveur, "REHORODATAGE", None, &motif, maintenant).await
                {
                    tracing::error!(erreur = %e2, "ARCHIVE_ECHEC non inscrit");
                }
                return Err(e);
            }
        }
    };
    for (nom, motif) in &bilan.echecs {
        inscrire_echec(depot, serveur, "REHORODATAGE", Some(nom), motif, maintenant).await?;
    }
    let Some((ecrites, racine, tsa)) = resultat.filter(|(e, _, _)| !e.is_empty()) else {
        return Ok(bilan);
    };
    let noms = |f: &dyn Fn(&PreuveEcrite) -> String| {
        ValeurCanonique::Tableau(ecrites.iter().map(|e| ch(&f(e))).collect())
    };
    let mut details = vec![
        ("archives", noms(&|e| nom_fichier(&e.zip))),
        ("fichiers", noms(&|e| nom_fichier(&e.chemin))),
        ("racine", ch(&racine.en_hex())),
        (
            "nb_archives",
            ValeurCanonique::Entier(i64::try_from(ecrites.len()).unwrap_or(i64::MAX)),
        ),
    ];
    if let Some(t) = tsa {
        details.push(("tsa_certificat", ch(&t.en_hex())));
    }
    if let Some(m) = &p.derogation_tsa {
        details.push(("derogation_tsa", ch(m)));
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

/// Preuves écrites, racine horodatée et certificat de la TSA.
type Renouvellement = (Vec<PreuveEcrite>, Empreinte512, Option<Empreinte512>);

/// Un jeton pour toutes les preuves dues, puis vérification et écriture archive par archive.
/// L'échec de la TSA, ou un jeton d'origine non établie, est global ; les autres sont rendus.
async fn renouveler_et_ecrire<H: Horodateur>(
    horodateur: &H,
    dues: &[EtatPreuve],
    p: &ParametresRehorodatage,
) -> Result<(Renouvellement, Vec<(String, String)>), ErreurArchivage> {
    let preuves: Vec<Vec<u8>> = dues.iter().map(|d| d.preuve.clone()).collect();
    let (nouvelles, racine) = renouveler(&preuves, horodateur).await?;
    // Vérification complète des preuves allongées avant toute écriture.
    let mut tsa = None;
    let mut echecs = Vec::new();
    let mut valides = Vec::with_capacity(dues.len());
    for (d, n) in dues.iter().zip(&nouvelles) {
        let h = std::fs::read(&d.zip)
            .map_err(|e| io(&d.zip, e))
            .and_then(|octets| {
                verifier(n, &sha512(&octets)).map_err(|e| {
                    ErreurArchivage::Verification(format!("{} : preuve allongée : {e}", d.nom))
                })
            });
        match h {
            Ok(h) => {
                let dernier = h
                    .last()
                    .ok_or_else(|| erreur(format!("{} : preuve sans horodatage", d.nom)))?;
                if p.derogation_tsa.is_none() {
                    exiger_origine(&dernier.jeton, &p.tsa_certificats)?;
                }
                tsa = dernier.jeton.certificat_tsa_sha512;
                valides.push((d, n));
            }
            Err(e) => echecs.push((d.nom.clone(), e.to_string())),
        }
    }
    let mut ecrites = Vec::with_capacity(valides.len());
    for (d, n) in valides {
        let ecrite = d
            .rang
            .checked_add(1)
            .ok_or_else(|| erreur("rang de preuve hors plage"))
            .and_then(|rang| {
                let chemin = chemin_preuve(&d.zip, rang);
                ecrire_nouveau(&chemin, n)?;
                Ok(PreuveEcrite {
                    zip: d.zip.clone(),
                    chemin,
                    rang,
                })
            });
        match ecrite {
            Ok(e) => ecrites.push(e),
            Err(e) => echecs.push((d.nom.clone(), e.to_string())),
        }
    }
    Ok(((ecrites, racine, tsa), echecs))
}

/// Bilan d'un passage de dépôt des preuves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BilanDepotPreuves {
    /// Destinations des preuves déposées à ce passage.
    pub deposees: Vec<String>,
    /// Archives en échec (nom, motif), chacune inscrite au JET (`ARCHIVE_ECHEC`).
    pub echecs: Vec<(String, String)>,
}

/// Dépose sur le stockage WORM les preuves locales des archives `zips` qui y manquent (AR § 10),
/// quel que soit le passage qui les a écrites. Chaque preuve est vérifiée avant l'envoi, puis
/// relue ; une preuve déjà au seau doit être identique et conforme. Une archive en échec
/// n'arrête pas les autres.
pub async fn deposer_preuves(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    s3: &ClientS3,
    zips: &[PathBuf],
    maintenant: Horodatage,
) -> Result<BilanDepotPreuves, ErreurArchivage> {
    let mut bilan = BilanDepotPreuves::default();
    for zip in zips {
        if let Err(e) =
            deposer_preuves_de(depot, serveur, s3, zip, maintenant, &mut bilan.deposees).await
        {
            let (nom, motif) = (nom_fichier(zip), e.to_string());
            inscrire_echec(
                depot,
                serveur,
                "DEPOT_PREUVE",
                Some(&nom),
                &motif,
                maintenant,
            )
            .await?;
            bilan.echecs.push((nom, motif));
        }
    }
    Ok(bilan)
}

async fn deposer_preuves_de(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    s3: &ClientS3,
    chemin: &Path,
    maintenant: Horodatage,
    deposees: &mut Vec<String>,
) -> Result<(), ErreurArchivage> {
    let verification = |e: &dyn std::fmt::Display| ErreurArchivage::Verification(e.to_string());
    let zip = std::fs::read(chemin).map_err(|e| io(chemin, e))?;
    exiger_inscrite(depot, serveur, &zip, &nom_fichier(chemin)).await?;
    let manifeste = lire_zip(&zip)
        .map_err(|e| verification(&e))?
        .into_iter()
        .find(|e| e.chemin == chemins::MANIFESTE)
        .ok_or_else(|| ErreurArchivage::Verification("manifeste absent".to_owned()))
        .and_then(|e| ManifesteArchiveV1::depuis_canon(&e.contenu).map_err(|e| verification(&e)))?;
    let preuves = Compagnons::a_cote_de(chemin)
        .map_err(|e| verification(&e))?
        .preuves;
    for (rang, octets) in preuves {
        let nom = format!("{}{SUFFIXE}{rang}", manifeste.nom);
        // Un objet verrouillé ne se retire pas : jamais de preuve invalide au seau.
        verifier(&octets, &sha512(&zip))
            .map_err(|e| ErreurArchivage::Verification(format!("{nom} : {e}")))?;
        let repris = s3
            .deposer_ou_reprendre(&nom, &octets, manifeste.retain_until, maintenant)
            .await?;
        if !repris {
            deposees.push(s3.destination(&nom));
        }
    }
    Ok(())
}
