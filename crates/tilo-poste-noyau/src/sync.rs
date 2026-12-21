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

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tilo_api_types::EnregistrementDto;
use tilo_fiscal::accuse::AccuseReception as ContenuAccuse;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_store_local::{AccuseReception, FileEnvoi as FileLocale};
use tilo_sync::{ClientSync, FileEnvoi};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::erreurs::{ErreurNoyau, donnee};
use crate::noyau::Coeur;

/// File d'envoi de la source réelle, adossée à la base locale du poste.
#[derive(Clone)]
pub struct FileOutbox {
    coeur: Arc<Mutex<Coeur>>,
    source: SourceId,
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
        FileOutbox { coeur, source }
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
        let coeur = self.verrou()?;
        coeur
            .reel
            .store
            .lire_chaine(&self.source, de, max)
            .map_err(ErreurNoyau::depuis_store)
    }

    fn enregistrer_accuse(
        &self,
        accuse: &EnregistrementScelle,
        contenu: &ContenuAccuse,
    ) -> Result<(), Self::Erreur> {
        if contenu.source_id != self.source {
            return Err(donnee("accusé d'une autre source"));
        }
        // Signatures du serveur conservées telles que reçues (forme de transport).
        let signatures =
            serde_json::to_vec(&EnregistrementDto::from(accuse).signatures).map_err(donnee)?;
        let preuve = AccuseReception {
            source_id: contenu.source_id.clone(),
            seq_fin: contenu.a_seq,
            hash_fin: contenu.tete_hash,
            lot_ref: format!("{}-{}", accuse.en_tete.source_id, accuse.en_tete.seq),
            recu_le: contenu.horodatage,
            canon: accuse.canon.clone(),
            signatures,
        };
        let mut coeur = self.verrou()?;
        coeur
            .reel
            .store
            .enregistrer_accuse(&preuve)
            .map_err(ErreurNoyau::depuis_store)?;
        Ok(())
    }
}

/// Tâche de synchronisation en arrière-plan.
#[derive(Debug)]
pub struct TacheSync {
    arret: Arc<Notify>,
    reveil: Arc<Notify>,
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
        let (a, r) = (arret.clone(), reveil.clone());
        let tache = tokio::spawn(async move {
            loop {
                let resultat = tokio::select! {
                    r = client.synchroniser(&file) => r,
                    () = a.notified() => break,
                };
                match &resultat {
                    Ok(b) if b.lots > 0 => {
                        tracing::info!(lots = b.lots, seq_a = ?b.seq_a, "synchronisation réussie");
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(erreur = %e, "synchronisation en échec"),
                }
                match coeur.lock() {
                    Ok(mut c) => c.consigner_sync(&resultat),
                    Err(_) => {
                        tracing::error!("verrou du noyau empoisonné : arrêt de la synchronisation");
                        break;
                    }
                }
                tokio::select! {
                    () = a.notified() => break,
                    () = r.notified() => {}
                    () = tokio::time::sleep(periode) => {}
                }
            }
        });
        TacheSync {
            arret,
            reveil,
            tache,
        }
    }

    /// Demande une synchronisation immédiate (après une vente, par exemple).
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
