// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sauvegarde et restauration de la base fiscale du poste (F-ADM-04, F-SYN-08, LEG-ARCH-09).
//!
//! - **Sauvegarde en ligne cohérente** : `VACUUM INTO` lit la base dans une seule transaction de
//!   lecture (instantané cohérent, même en WAL et sous verrou exclusif, la connexion étant celle
//!   de la caisse) et écrit une copie compacte dans un fichier **partiel** ; la copie est ensuite
//!   rouverte et **entièrement revérifiée** (schéma, genèses, chaînes recalculées, double
//!   signature, accusés : [`StoreLocal::verifier_integrite`]) et ses têtes comparées à celles de
//!   la base vivante. Seule une copie vérifiée est renommée et déclarée réussie.
//! - **Restauration** : la sauvegarde est revérifiée ; elle est **refusée** si une chaîne de la
//!   base courante (lisible) est plus longue ou divergente, ou si elle est antérieure à un
//!   plancher connu (dernier accusé du serveur, ancrage) : une restauration ne fait **jamais**
//!   reculer un compteur (F-ADM-04, TECH-NUM-01, ADR 0002). La base remplacée n'est jamais
//!   supprimée : elle est renommée à côté (preuve). Le JET `RESTAURATION` est écrit par le noyau
//!   du poste au démarrage suivant.
//!
//! Une sauvegarde **n'est pas une archive fiscale** (LEG-ARCH-09) : elle sert à reprendre
//! l'exploitation, l'archive (`tilo-archivage`) à prouver dans la durée.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use tilo_fiscal::domaine::Mode;
use tilo_fiscal::numerotation::{Seq, SourceId};

use crate::depot::{OptionsOuverture, StoreLocal};
use crate::erreurs::{ErreurStoreLocal, donnee};
use crate::fichiers::{renommer_durable, synchroniser_fichier};

/// Tête de chaîne d'une source (numéro et empreinte SHA-512 en hexadécimal).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TeteSource {
    /// Source.
    pub source_id: String,
    /// Dernier numéro de séquence (0 : chaîne vide).
    pub seq: u64,
    /// Empreinte SHA-512 de l'enregistrement de tête (hexadécimal ; vide si chaîne vide).
    pub hash: String,
}

/// Compte rendu d'une sauvegarde vérifiée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RapportSauvegarde {
    /// Fichier de sauvegarde (vérifié).
    pub chemin: PathBuf,
    /// Taille en octets.
    pub octets: u64,
    /// Têtes contenues (identiques à celles de la base au moment de la sauvegarde).
    pub tetes: Vec<TeteSource>,
    /// Nombre d'enregistrements revérifiés dans la copie.
    pub enregistrements_verifies: u64,
}

/// Compte rendu d'une restauration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RapportRestauration {
    /// Base restaurée.
    pub cible: PathBuf,
    /// Têtes de la sauvegarde restaurée (point restauré).
    pub point_restaure: Vec<TeteSource>,
    /// Têtes de la base remplacée, si elle était lisible et intègre.
    pub tetes_avant: Option<Vec<TeteSource>>,
    /// Planchers effectivement comparés (base courante, accusés lus, plancher de l'appelant) :
    /// vide si aucun état antérieur n'est connu, donc si un recul n'a pas pu être exclu.
    pub planchers: Vec<TeteSource>,
    /// Motif du remplacement d'une base existante (`BASE_ALTEREE`, `BASE_ABSENTE`…).
    pub motif: String,
    /// Base remplacée, conservée sous ce nom (jamais supprimée).
    pub base_remplacee: Option<PathBuf>,
}

fn sauvegarde_refusee(detail: impl ToString) -> ErreurStoreLocal {
    ErreurStoreLocal::Sauvegarde(detail.to_string())
}

fn chemin_suffixe(chemin: &Path, suffixe: &str) -> PathBuf {
    let mut nom = chemin.as_os_str().to_owned();
    nom.push(suffixe);
    PathBuf::from(nom)
}

/// Supprime un fichier partiel et ses fichiers WAL (copie de travail non fiscale).
fn nettoyer_partiel(chemin: &Path) {
    for suffixe in ["", "-wal", "-shm", "-journal"] {
        let _ = std::fs::remove_file(chemin_suffixe(chemin, suffixe));
    }
}

impl StoreLocal {
    /// Têtes de toutes les sources de la base, triées par source.
    pub fn tetes(&self) -> Result<Vec<TeteSource>, ErreurStoreLocal> {
        let mut tetes = Vec::new();
        for source in self.sources()? {
            let etat = self.etat_chaine(&source)?;
            let (seq, hash) = match etat.tete() {
                Some((s, h)) => (s.get(), h.en_hex()),
                None => (0, String::new()),
            };
            tetes.push(TeteSource {
                source_id: source.as_str().to_owned(),
                seq,
                hash,
            });
        }
        tetes.sort();
        Ok(tetes)
    }

    /// Empreinte (hexadécimal) de l'enregistrement `seq` d'une source, s'il existe.
    fn hash_a(&self, source: &str, seq: u64) -> Result<Option<String>, ErreurStoreLocal> {
        if seq == 0 {
            return Ok(Some(String::new()));
        }
        let source = SourceId::nouveau(source).map_err(donnee)?;
        let depuis = Seq::depuis_lecture(seq).map_err(donnee)?;
        Ok(self
            .lire_chaine(&source, depuis, 1)?
            .first()
            .filter(|e| e.en_tete.seq.get() == seq)
            .map(|e| e.hash.en_hex()))
    }

    /// Sauvegarde en ligne cohérente vers `destination` (qui ne doit pas exister), **vérifiée
    /// par recalcul complet des chaînes** avant d'être déclarée réussie (F-ADM-04). En cas
    /// d'échec, aucun fichier n'est laissé à `destination`.
    pub fn sauvegarder(&self, destination: &Path) -> Result<RapportSauvegarde, ErreurStoreLocal> {
        self.copier_pour_sauvegarde(destination)?.verifier()
    }

    /// Première moitié d'une sauvegarde : copie cohérente dans un fichier **partiel**, seule
    /// étape qui utilise la base. La copie n'est pas une sauvegarde tant que
    /// [`SauvegardeAVerifier::verifier`], qui n'a pas besoin de la base, n'a pas réussi.
    pub fn copier_pour_sauvegarde(
        &self,
        destination: &Path,
    ) -> Result<SauvegardeAVerifier, ErreurStoreLocal> {
        if destination.exists() {
            return Err(sauvegarde_refusee(format!(
                "{} existe déjà : une sauvegarde n'en écrase jamais une autre",
                destination.display()
            )));
        }
        if let Some(parent) = destination.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(sauvegarde_refusee)?;
        }
        let partiel = chemin_suffixe(destination, ".partiel");
        nettoyer_partiel(&partiel);
        let chemin_sql = partiel
            .to_str()
            .ok_or_else(|| sauvegarde_refusee("chemin de sauvegarde non UTF-8"))?;
        // Instantané : les têtes et la copie sont lues sous le même verrou applicatif (la
        // connexion est unique et la caisse ne l'utilise pas pendant l'appel).
        let tetes = self.tetes()?;
        // `VACUUM INTO` attache la copie en interne : la garde de la connexion est levée pour cette
        // seule instruction, qui n'écrit pas dans la base.
        self.garde_levee.store(true, Ordering::SeqCst);
        let copie = self.conn.execute("VACUUM INTO ?1", [chemin_sql]);
        self.garde_levee.store(false, Ordering::SeqCst);
        if let Err(e) = copie {
            nettoyer_partiel(&partiel);
            return Err(e.into());
        }
        Ok(SauvegardeAVerifier {
            partiel,
            destination: destination.to_path_buf(),
            tetes,
            mode: self.mode(),
        })
    }
}

/// Copie d'une base pas encore vérifiée ; abandonnée sans vérification, elle ne laisse aucun
/// fichier.
#[derive(Debug)]
pub struct SauvegardeAVerifier {
    partiel: PathBuf,
    destination: PathBuf,
    tetes: Vec<TeteSource>,
    mode: Mode,
}

impl Drop for SauvegardeAVerifier {
    fn drop(&mut self) {
        // Sans effet après une vérification réussie (le fichier partiel a été renommé).
        nettoyer_partiel(&self.partiel);
    }
}

impl SauvegardeAVerifier {
    /// Vérifie entièrement la copie, compare ses têtes à celles de la base au moment de la
    /// copie, puis la rend durable à sa destination.
    pub fn verifier(self) -> Result<RapportSauvegarde, ErreurStoreLocal> {
        let (tetes_copie, enregistrements_verifies) = verifier_fichier(&self.partiel, self.mode)
            .map_err(|e| {
                sauvegarde_refusee(format!("copie non conforme, sauvegarde abandonnée : {e}"))
            })?;
        if tetes_copie != self.tetes {
            return Err(sauvegarde_refusee(
                "têtes de la copie différentes de celles de la base : sauvegarde abandonnée",
            ));
        }
        synchroniser_fichier(&self.partiel).map_err(sauvegarde_refusee)?;
        renommer_durable(&self.partiel, &self.destination).map_err(sauvegarde_refusee)?;
        let octets = std::fs::metadata(&self.destination)
            .map_err(sauvegarde_refusee)?
            .len();
        Ok(RapportSauvegarde {
            chemin: self.destination.clone(),
            octets,
            tetes: self.tetes.clone(),
            enregistrements_verifies,
        })
    }
}

/// Ouvre un fichier de base (sauvegarde) et le **vérifie entièrement** ; rend ses têtes et le
/// nombre d'enregistrements vérifiés. La connexion est refermée avant le retour.
pub fn verifier_fichier(
    chemin: &Path,
    mode: Mode,
) -> Result<(Vec<TeteSource>, u64), ErreurStoreLocal> {
    if !chemin.is_file() {
        return Err(sauvegarde_refusee(format!(
            "{} introuvable",
            chemin.display()
        )));
    }
    let store = StoreLocal::ouvrir(chemin, mode, OptionsOuverture::default())?;
    let rapports = store.verifier_integrite()?;
    let n = rapports.iter().map(|r| r.nb_enregistrements as u64).sum();
    let tetes = store.tetes()?;
    drop(store);
    Ok((tetes, n))
}

/// Derniers accusés du serveur lus **sans vérification** dans une base altérée ou illisible
/// (lecture seule) : borne basse d'une restauration. Vide si rien n'est lisible.
fn accuses_sans_verification(chemin: &Path) -> Vec<TeteSource> {
    let lire = || -> Result<Vec<TeteSource>, rusqlite::Error> {
        let conn = rusqlite::Connection::open_with_flags(
            chemin,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut stmt = conn
            .prepare("SELECT source_id, max(seq_fin), hash_fin FROM accuse GROUP BY source_id")?;
        let lignes = stmt.query_map([], |r| {
            Ok(TeteSource {
                source_id: r.get(0)?,
                seq: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                hash: tilo_fiscal::hachage::en_hex(&r.get::<_, Vec<u8>>(2)?),
            })
        })?;
        lignes.collect()
    };
    lire().unwrap_or_default()
}

/// Contrôle qu'une base `candidate` (sauvegarde) prolonge ou égale chaque tête de `reference`
/// (même enregistrement au même numéro) : jamais de recul ni de divergence.
fn controler_prolongement(
    candidate: &StoreLocal,
    tetes_candidate: &[TeteSource],
    reference: &[TeteSource],
    quoi: &str,
) -> Result<(), ErreurStoreLocal> {
    for r in reference {
        let Some(c) = tetes_candidate.iter().find(|c| c.source_id == r.source_id) else {
            return Err(sauvegarde_refusee(format!(
                "source {} absente de la sauvegarde ({quoi})",
                r.source_id
            )));
        };
        if c.seq < r.seq {
            return Err(sauvegarde_refusee(format!(
                "la sauvegarde s'arrête au n° {} de {} alors que {quoi} atteint le n° {} : \
                 restauration refusée (un compteur ne recule jamais ; source successeur requise)",
                c.seq, r.source_id, r.seq
            )));
        }
        if candidate.hash_a(&r.source_id, r.seq)?.as_deref() != Some(r.hash.as_str()) {
            return Err(sauvegarde_refusee(format!(
                "la sauvegarde diverge de {quoi} au n° {} de {} : restauration refusée",
                r.seq, r.source_id
            )));
        }
    }
    Ok(())
}

/// Restaure la sauvegarde `sauvegarde` à l'emplacement `cible` (base du poste, caisse
/// **arrêtée**). Refus (rien n'est modifié) si la sauvegarde est altérée, si la base courante
/// est lisible et plus longue ou divergente, ou si la sauvegarde ne prolonge pas `plancher`
/// (dernier accusé du serveur, ancrage). La base remplacée est renommée
/// `<cible>.remplacee-<ms>`, jamais supprimée.
pub fn restaurer(
    sauvegarde: &Path,
    cible: &Path,
    mode: Mode,
    plancher: &[TeteSource],
    horodatage_ms: i64,
) -> Result<RapportRestauration, ErreurStoreLocal> {
    restaurer_avec(sauvegarde, cible, mode, plancher, horodatage_ms, |_| Ok(()))
}

/// Comme [`restaurer`], avec une étape de l'appelant entre les contrôles et le remplacement :
/// `avant_remplacement` reçoit le compte rendu (rien n'est encore modifié) et peut écrire une
/// trace durable de l'opération, ou la refuser.
pub fn restaurer_avec<E: From<ErreurStoreLocal>>(
    sauvegarde: &Path,
    cible: &Path,
    mode: Mode,
    plancher: &[TeteSource],
    horodatage_ms: i64,
    avant_remplacement: impl FnOnce(&RapportRestauration) -> Result<(), E>,
) -> Result<RapportRestauration, E> {
    // 1. Sauvegarde vérifiée sur une copie de travail (le fichier d'origine reste intact).
    let travail = chemin_suffixe(cible, ".restauration");
    nettoyer_partiel(&travail);
    let prepare = preparer(sauvegarde, &travail, cible, mode, plancher, horodatage_ms)
        .map_err(E::from)
        .and_then(|r| avant_remplacement(&r).map(|()| r));
    let rapport = match prepare {
        Ok(r) => r,
        Err(e) => {
            nettoyer_partiel(&travail);
            return Err(e);
        }
    };
    // 4. Remplacement : l'ancienne base est conservée, jamais supprimée.
    if let Some(ancienne) = &rapport.base_remplacee {
        for suffixe in ["", "-wal", "-shm"] {
            let de = chemin_suffixe(cible, suffixe);
            if de.exists() {
                std::fs::rename(&de, chemin_suffixe(ancienne, suffixe)).map_err(|e| {
                    nettoyer_partiel(&travail);
                    sauvegarde_refusee(e)
                })?;
            }
        }
    }
    for suffixe in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(chemin_suffixe(&travail, suffixe));
    }
    renommer_durable(&travail, cible).map_err(sauvegarde_refusee)?;
    Ok(rapport)
}

/// Contrôles d'une restauration ; seule la copie de travail est écrite.
fn preparer(
    sauvegarde: &Path,
    travail: &Path,
    cible: &Path,
    mode: Mode,
    plancher: &[TeteSource],
    horodatage_ms: i64,
) -> Result<RapportRestauration, ErreurStoreLocal> {
    std::fs::copy(sauvegarde, travail).map_err(sauvegarde_refusee)?;
    let store = StoreLocal::ouvrir(travail, mode, OptionsOuverture::default())?;
    let point = store.tetes()?;
    // 2. Base courante : si elle est lisible et intègre, la sauvegarde doit la prolonger.
    let (tetes_avant, motif) = if cible.exists() {
        match StoreLocal::ouvrir(cible, mode, OptionsOuverture::default()) {
            Ok(courante) => {
                let t = courante.tetes()?;
                drop(courante);
                controler_prolongement(&store, &point, &t, "la base courante")?;
                (Some(t), "REMPLACEMENT_BASE_INTEGRE".to_owned())
            }
            Err(ErreurStoreLocal::BaseAlteree(a)) => (None, format!("BASE_ALTEREE : {a}")),
            Err(e) => (None, format!("BASE_ILLISIBLE : {e}")),
        }
    } else {
        (None, "BASE_ABSENTE".to_owned())
    };
    // 3. Plancher externe (dernier accusé du serveur, ancrage) et accusés encore lisibles
    //    dans une base altérée : jamais en dessous d'un numéro acquitté par le serveur.
    let mut planchers = tetes_avant.clone().unwrap_or_default();
    if tetes_avant.is_none() {
        let accuses = accuses_sans_verification(cible);
        controler_prolongement(&store, &point, &accuses, "un accusé du serveur")?;
        planchers.extend(accuses);
    }
    controler_prolongement(&store, &point, plancher, "le dernier état connu du serveur")?;
    planchers.extend_from_slice(plancher);
    drop(store);
    synchroniser_fichier(travail).map_err(sauvegarde_refusee)?;
    Ok(RapportRestauration {
        cible: cible.to_path_buf(),
        point_restaure: point,
        tetes_avant,
        planchers,
        motif,
        base_remplacee: cible
            .exists()
            .then(|| chemin_suffixe(cible, &format!(".remplacee-{horodatage_ms}"))),
    })
}
