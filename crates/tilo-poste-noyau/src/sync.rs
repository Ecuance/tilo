// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Branchement de `tilo-sync` sur la file d'envoi de `tilo-store-local` et tâche de
//! synchronisation en arrière-plan (MS § 7).
//!
//! - [`FileOutbox`] implémente `tilo_sync::FileEnvoi` au-dessus de l'outbox de la base locale :
//!   lots lus par `seq`, accusés **déjà vérifiés** par `ClientSync` (`verifier_accuse` :
//!   signatures ML-DSA-87 + ECDSA P-384 du serveur, cohérence de la tête) puis enregistrés en
//!   **ajout seul** (table `accuse`, hash recoupé avec la chaîne locale, LEG-INALT-01).
//! - [`TacheSync`] synchronise périodiquement (ou sur demande) ; le verrou du noyau n'est pris
//!   que pour lire un lot ou enregistrer un accusé, jamais pendant l'échange réseau : la vente
//!   hors ligne n'est jamais bloquée.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tilo_api_types::EnregistrementDto;
use tilo_fiscal::accuse::AccuseReception as ContenuAccuse;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_store_local::{AccuseReception, FileEnvoi as FileLocale, StoreLocal};
use tilo_sync::{BilanSync, ClientSync, ErreurSync, FileEnvoi};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::erreurs::{ErreurNoyau, donnee};
use crate::noyau::{Coeur, ouvrir_figee, retenir_dernier_accuse, source_figee};

/// Taille maximale d'un lot sérialisé (MS § 7) : 8 Mio, sous la limite de corps du serveur.
const LOT_OCTETS_MAX: usize = 8 * 1024 * 1024;

/// Attente après un refus définitif du serveur : le même lot serait refusé de nouveau.
const SUSPENSION: Duration = Duration::from_secs(6 * 3600);

/// Taille des lots, partagée entre les clones d'une file.
#[derive(Debug)]
struct Gabarit {
    /// Borne courante en octets, réduite quand le serveur refuse un lot trop gros.
    borne: AtomicUsize,
    /// Dernier lot rendu : enregistrements et octets.
    dernier_nb: AtomicUsize,
    dernier_octets: AtomicUsize,
}

impl Gabarit {
    fn nouveau() -> Self {
        Gabarit {
            borne: AtomicUsize::new(LOT_OCTETS_MAX),
            dernier_nb: AtomicUsize::new(0),
            dernier_octets: AtomicUsize::new(0),
        }
    }

    /// Après un refus « lot trop gros » : divise la borne par deux. `false` si le lot ne
    /// comptait qu'un enregistrement : il ne peut pas être réduit, le renvoyer est inutile.
    fn reduire(&self) -> bool {
        if self.dernier_nb.load(Ordering::Relaxed) <= 1 {
            return false;
        }
        let moitie = self.dernier_octets.load(Ordering::Relaxed) / 2;
        self.borne.store(moitie.max(1), Ordering::Relaxed);
        true
    }

    /// Réduit un lot à la borne courante, mesurée sur la forme transmise (JSON). Le premier
    /// enregistrement est toujours rendu : la file ne peut pas paraître vide.
    fn borner(&self, lot: &mut Vec<EnregistrementScelle>) -> Result<(), ErreurNoyau> {
        let borne = self.borne.load(Ordering::Relaxed);
        let (mut nb, mut octets) = (0usize, 0usize);
        for e in lot.iter() {
            let taille = serde_json::to_vec(&EnregistrementDto::from(e))
                .map_err(donnee)?
                .len()
                .saturating_add(1);
            if nb > 0 && octets.saturating_add(taille) > borne {
                break;
            }
            nb = nb.saturating_add(1);
            octets = octets.saturating_add(taille);
        }
        lot.truncate(nb);
        self.dernier_nb.store(nb, Ordering::Relaxed);
        self.dernier_octets.store(octets, Ordering::Relaxed);
        Ok(())
    }
}

/// Accusé vérifié du serveur, tel qu'il est conservé dans la base locale.
fn preuve(
    source: &SourceId,
    accuse: &EnregistrementScelle,
    contenu: &ContenuAccuse,
) -> Result<AccuseReception, ErreurNoyau> {
    if contenu.source_id != *source {
        return Err(donnee("accusé d'une autre source"));
    }
    // Signatures du serveur conservées telles que reçues (forme de transport).
    let signatures =
        serde_json::to_vec(&EnregistrementDto::from(accuse).signatures).map_err(donnee)?;
    Ok(AccuseReception {
        source_id: contenu.source_id.clone(),
        seq_fin: contenu.a_seq,
        hash_fin: contenu.tete_hash,
        lot_ref: format!("{}-{}", accuse.en_tete.source_id, accuse.en_tete.seq),
        recu_le: contenu.horodatage,
        canon: accuse.canon.clone(),
        signatures,
    })
}

/// File d'envoi de la source réelle, adossée à la base locale du poste.
#[derive(Clone)]
pub struct FileOutbox {
    coeur: Arc<Mutex<Coeur>>,
    source: SourceId,
    gabarit: Arc<Gabarit>,
}

impl core::fmt::Debug for FileOutbox {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileOutbox")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl FileOutbox {
    pub(crate) fn nouvelle(coeur: Arc<Mutex<Coeur>>, source: SourceId) -> Self {
        FileOutbox {
            coeur,
            source,
            gabarit: Arc::new(Gabarit::nouveau()),
        }
    }

    /// Voir [`Gabarit::reduire`].
    pub(crate) fn reduire(&self) -> bool {
        self.gabarit.reduire()
    }

    fn verrou(&self) -> Result<MutexGuard<'_, Coeur>, ErreurNoyau> {
        self.coeur.lock().map_err(|_| ErreurNoyau::Verrou)
    }
}

impl FileEnvoi for FileOutbox {
    type Erreur = ErreurNoyau;

    fn source(&self) -> &SourceId {
        &self.source
    }

    fn dernier_acquitte(&self) -> Result<u64, Self::Erreur> {
        let coeur = self.verrou()?;
        Ok(coeur
            .reel
            .store
            .dernier_acquitte(&self.source)
            .map_err(ErreurNoyau::depuis_store)?
            .map_or(0, |(s, _)| s.get()))
    }

    fn enregistrements_depuis(
        &self,
        de_seq: u64,
        max: usize,
    ) -> Result<Vec<EnregistrementScelle>, Self::Erreur> {
        let de = Seq::depuis_lecture(de_seq).map_err(donnee)?;
        let mut lot = self
            .verrou()?
            .reel
            .store
            .lire_chaine(&self.source, de, max)
            .map_err(ErreurNoyau::depuis_store)?;
        // Mesuré hors verrou.
        self.gabarit.borner(&mut lot)?;
        Ok(lot)
    }

    fn enregistrer_accuse(
        &self,
        accuse: &EnregistrementScelle,
        contenu: &ContenuAccuse,
    ) -> Result<(), Self::Erreur> {
        let preuve = preuve(&self.source, accuse, contenu)?;
        let mut coeur = self.verrou()?;
        coeur.enregistrer_accuse(&preuve)?;
        // Copie hors de la base : plancher d'une restauration (TECH-NUM-01). Un échec sera
        // rattrapé à l'accusé suivant ou au démarrage.
        if let Err(e) = retenir_dernier_accuse(coeur.repertoire(), &coeur.reel.store, &self.source)
        {
            tracing::error!(erreur = %e, "copie du dernier accusé non écrite");
        }
        Ok(())
    }

    fn tentative_echouee(&self, motif: &str) {
        match self.verrou() {
            Ok(mut c) => c.signaler_coupure(motif),
            Err(e) => tracing::error!(erreur = %e, "coupure du réseau non prise en compte"),
        }
    }
}

/// File d'envoi d'une source **figée** (poste arrêté) : sa base restaurée est intègre jusqu'à sa
/// tête. Seuls des accusés y sont ajoutés, aucun enregistrement (ADR 0002).
struct FileFigee {
    store: Mutex<StoreLocal>,
    source: SourceId,
    repertoire: PathBuf,
    gabarit: Gabarit,
}

impl FileFigee {
    fn verrou(&self) -> Result<MutexGuard<'_, StoreLocal>, ErreurNoyau> {
        self.store.lock().map_err(|_| ErreurNoyau::Verrou)
    }
}

impl FileEnvoi for FileFigee {
    type Erreur = ErreurNoyau;

    fn source(&self) -> &SourceId {
        &self.source
    }

    fn dernier_acquitte(&self) -> Result<u64, Self::Erreur> {
        Ok(self
            .verrou()?
            .dernier_acquitte(&self.source)
            .map_err(ErreurNoyau::depuis_store)?
            .map_or(0, |(s, _)| s.get()))
    }

    fn enregistrements_depuis(
        &self,
        de_seq: u64,
        max: usize,
    ) -> Result<Vec<EnregistrementScelle>, Self::Erreur> {
        let de = Seq::depuis_lecture(de_seq).map_err(donnee)?;
        let mut lot = self
            .verrou()?
            .lire_chaine(&self.source, de, max)
            .map_err(ErreurNoyau::depuis_store)?;
        self.gabarit.borner(&mut lot)?;
        Ok(lot)
    }

    fn enregistrer_accuse(
        &self,
        accuse: &EnregistrementScelle,
        contenu: &ContenuAccuse,
    ) -> Result<(), Self::Erreur> {
        let preuve = preuve(&self.source, accuse, contenu)?;
        let mut store = self.verrou()?;
        store
            .enregistrer_accuse(&preuve)
            .map_err(ErreurNoyau::depuis_store)?;
        retenir_dernier_accuse(&self.repertoire, &store, &self.source)
    }
}

/// Envoie au serveur les enregistrements d'une source figée qu'il n'a pas encore acquittés (ADR
/// 0002, MS § 7.3). À faire **avant** l'enrôlement du successeur : le serveur n'accepte ensuite
/// plus rien de cette source. Le serveur refuse tout trou et toute divergence ; rien n'est
/// reconstitué. Peut être relancé sans risque.
pub async fn transmettre_source_figee(
    repertoire: &Path,
    source: &SourceId,
    client: &ClientSync,
) -> Result<BilanSync, ErreurNoyau> {
    if let Some(s) = source_figee(repertoire, source)?.and_then(|f| f.successeur) {
        return Err(ErreurNoyau::Interdit(format!(
            "{source} est déjà remplacée par {s} : le serveur n'en accepte plus rien"
        )));
    }
    let file = FileFigee {
        store: Mutex::new(ouvrir_figee(repertoire, source)?),
        source: source.clone(),
        repertoire: repertoire.to_path_buf(),
        gabarit: Gabarit::nouveau(),
    };
    loop {
        match client.synchroniser(&file).await {
            Ok(b) => return Ok(b),
            Err(e) if lot_trop_gros(&e) && file.gabarit.reduire() => {}
            Err(e) => return Err(ErreurNoyau::Synchronisation(message_operateur(&e))),
        }
    }
}

/// Lot refusé pour sa taille (HTTP 413).
fn lot_trop_gros(e: &ErreurSync) -> bool {
    matches!(e, ErreurSync::Protocole(m) if m.starts_with("statut 413"))
}

/// Statut HTTP d'une réponse refusée hors des cas typés (« statut 423 Locked : … »).
fn statut_refus(e: &ErreurSync) -> Option<u16> {
    match e {
        ErreurSync::Protocole(m) => m.strip_prefix("statut ")?.get(..3)?.parse().ok(),
        _ => None,
    }
}

/// Vrai si le serveur refuse **cette opération** (commande à table, bons de préparation) : la
/// renvoyer serait inutile. Un poste bloqué (423), un délai (408), une limite de débit (429) ou une
/// panne (5xx) ne la condamnent pas : elle reste en file.
pub(crate) fn operation_refusee(e: &ErreurSync) -> bool {
    statut_refus(e).is_some_and(|s| (400..500).contains(&s) && ![408, 423, 429].contains(&s))
}

/// Route inconnue du serveur (version antérieure). L'URL ne cite aucun objet : un 404 ne peut
/// venir que de là.
pub(crate) fn route_absente(e: &ErreurSync) -> bool {
    statut_refus(e) == Some(404)
}

/// Message affiché à l'opérateur : cause et conduite à tenir, puis détail technique. La vente
/// hors ligne n'est jamais arrêtée par ces refus (TECH-NUM-01).
pub(crate) fn message_operateur(e: &ErreurSync) -> String {
    let conduite = match e {
        ErreurSync::LotRefuse { code, .. } if code == "NON_PRIS_EN_CHARGE" => {
            "le serveur est plus ancien que ce poste : le mettre à jour, puis relancer l'envoi"
        }
        ErreurSync::SourceBloquee => "poste bloqué par le serveur : prévenir un responsable",
        ErreurSync::Protocole(_) if statut_refus(e) == Some(423) => {
            "poste bloqué par le serveur : prévenir un responsable"
        }
        ErreurSync::IdentiteRefusee(_) | ErreurSync::SourceInconnue => {
            "poste non reconnu par le serveur (enrôlement ou certificat) : prévenir un responsable"
        }
        _ => return e.to_string(),
    };
    format!("{conduite} ({e})")
}

/// Refus que la répétition du même envoi ne peut pas lever : motif affiché.
fn refus_definitif(e: &ErreurSync) -> Option<String> {
    match e {
        ErreurSync::LotRefuse { .. } | ErreurSync::SourceBloquee => Some(message_operateur(e)),
        e if lot_trop_gros(e) => Some(format!("enregistrement trop volumineux : {e}")),
        _ => None,
    }
}

/// Tâche de synchronisation en arrière-plan.
#[derive(Debug)]
pub struct TacheSync {
    arret: Arc<Notify>,
    reveil: Arc<Notify>,
    relance: Arc<Notify>,
    tache: JoinHandle<()>,
}

impl TacheSync {
    pub(crate) fn demarrer(
        coeur: Arc<Mutex<Coeur>>,
        file: FileOutbox,
        client: ClientSync,
        periode: Duration,
    ) -> Self {
        let arret = Arc::new(Notify::new());
        let reveil = Arc::new(Notify::new());
        let relance = Arc::new(Notify::new());
        let (a, r, rel) = (arret.clone(), reveil.clone(), relance.clone());
        let tache = tokio::spawn(async move {
            loop {
                let resultat = tokio::select! {
                    r = client.synchroniser(&file) => r,
                    () = a.notified() => break,
                };
                if let Err(e) = &resultat
                    && lot_trop_gros(e)
                    && file.reduire()
                {
                    tracing::warn!("lot trop gros pour le serveur : renvoi d'un lot réduit");
                    continue;
                }
                let suspendue = resultat.as_ref().err().and_then(refus_definitif);
                match &resultat {
                    Ok(b) if b.lots > 0 => {
                        tracing::info!(lots = b.lots, seq_a = ?b.seq_a, "synchronisation réussie");
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(erreur = %e, "synchronisation en échec"),
                }
                match coeur.lock() {
                    Ok(mut c) => {
                        c.consigner_sync(&resultat);
                        c.sync.suspendue.clone_from(&suspendue);
                    }
                    Err(_) => {
                        tracing::error!("verrou du noyau empoisonné : arrêt de la synchronisation");
                        break;
                    }
                }
                if suspendue.is_some() {
                    // Le lot refusé le serait encore : une vente ne relance pas l'envoi, seule
                    // une action de l'opérateur (ou un redémarrage) le fait avant l'échéance.
                    tokio::select! {
                        () = a.notified() => break,
                        () = rel.notified() => {}
                        () = tokio::time::sleep(SUSPENSION) => {}
                    }
                } else {
                    tokio::select! {
                        () = a.notified() => break,
                        () = r.notified() => {}
                        () = rel.notified() => {}
                        () = tokio::time::sleep(periode) => {}
                    }
                }
            }
        });
        TacheSync {
            arret,
            reveil,
            relance,
            tache,
        }
    }

    /// Reprend l'envoi à la demande de l'opérateur, même suspendu après un refus définitif.
    pub fn relancer(&self) {
        self.relance.notify_one();
    }

    /// Demande une synchronisation immédiate (après une vente, par exemple) ; sans effet pendant
    /// une suspension.
    pub fn declencher(&self) {
        self.reveil.notify_one();
    }

    /// Arrête la tâche et attend sa fin.
    pub async fn arreter(self) {
        self.arret.notify_one();
        if let Err(e) = self.tache.await {
            tracing::warn!(erreur = %e, "tâche de synchronisation interrompue");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statut(s: &str) -> ErreurSync {
        ErreurSync::Protocole(format!("statut {s} : motif"))
    }

    /// Un poste bloqué, une lenteur ou une panne du serveur ne font perdre aucune opération en
    /// file ; seul un refus de l'opération elle-même l'écarte.
    #[test]
    fn seul_un_refus_de_l_operation_l_ecarte() {
        for s in ["400 Bad Request", "404 Not Found", "409 Conflict", "422 X"] {
            assert!(operation_refusee(&statut(s)), "{s}");
        }
        for s in ["408 X", "423 Locked", "429 X", "500 X", "503 X"] {
            assert!(!operation_refusee(&statut(s)), "{s}");
        }
        assert!(!operation_refusee(&ErreurSync::Protocole(
            "réponse illisible".to_owned()
        )));
        assert!(!operation_refusee(&ErreurSync::IdentiteRefusee(
            String::new()
        )));
    }

    #[test]
    fn messages_de_refus_clairs() {
        let refus = |code: &str| ErreurSync::LotRefuse {
            code: code.to_owned(),
            seq: Some(4),
            motif: "type 99".to_owned(),
            invariant: None,
        };
        assert!(message_operateur(&refus("NON_PRIS_EN_CHARGE")).contains("mettre à jour"));
        assert!(!message_operateur(&refus("INVALIDE")).contains("mettre à jour"));
        assert!(refus_definitif(&refus("NON_PRIS_EN_CHARGE")).is_some());
        assert!(message_operateur(&statut("423 Locked")).contains("poste bloqué"));
        assert!(
            message_operateur(&ErreurSync::IdentiteRefusee("x".to_owned())).contains("non reconnu")
        );
    }
}
