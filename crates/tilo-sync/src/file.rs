// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! File d'envoi du poste (MS § 3.7 : la base locale sert d'outbox).

use std::sync::Mutex;

use tilo_fiscal::accuse::AccuseReception;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::numerotation::SourceId;

/// File d'envoi d'une source : enregistrements scellés dans l'ordre de la chaîne et accusés
/// reçus. Une implémentation ne modifie ni ne supprime jamais un enregistrement (LEG-INALT-01) :
/// enregistrer un accusé est un **ajout** ; les enregistrements acquittés restent consultables
/// (le serveur peut demander un renvoi après restauration, MS § 6.5 : conservation 13 mois).
pub trait FileEnvoi: Send + Sync {
    /// Erreur de la file.
    type Erreur: std::error::Error + Send + Sync + 'static;

    /// Source dont la file porte la chaîne.
    fn source(&self) -> &SourceId;

    /// Dernier `seq` acquitté par un accusé vérifié (0 si aucun).
    fn dernier_acquitte(&self) -> Result<u64, Self::Erreur>;

    /// Au plus `max` enregistrements contigus à partir de `de_seq` (vide si la file s'arrête
    /// avant). Les lots non acquittés sont `enregistrements_depuis(dernier_acquitte() + 1, n)`.
    fn enregistrements_depuis(
        &self,
        de_seq: u64,
        max: usize,
    ) -> Result<Vec<EnregistrementScelle>, Self::Erreur>;

    /// Ajoute un accusé **déjà vérifié** (`tilo_fiscal::accuse::verifier_accuse`). Un accusé qui
    /// n'avance pas le dernier acquitté (renvoi) est conservé sans faire reculer celui-ci
    /// (INV-INALT-10 : pas de recul).
    fn enregistrer_accuse(
        &self,
        accuse: &EnregistrementScelle,
        contenu: &AccuseReception,
    ) -> Result<(), Self::Erreur>;

    /// Signale la **première** tentative d'envoi d'un lot qui échoue (réseau, serveur
    /// indisponible), sans attendre la fin des reprises, qui peut prendre plusieurs minutes.
    fn tentative_echouee(&self, _motif: &str) {}
}

/// Erreur de la file en mémoire.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurFileMemoire {
    /// Verrou empoisonné.
    #[error("verrou de la file empoisonné")]
    Verrou,
    /// Enregistrement non contigu ou d'une autre source.
    #[error("enregistrement refusé : {0}")]
    Refuse(String),
}

#[derive(Debug, Default)]
struct Contenu {
    enregistrements: Vec<EnregistrementScelle>,
    accuses: Vec<(EnregistrementScelle, AccuseReception)>,
    dernier_acquitte: u64,
}

/// File d'envoi en mémoire (tests).
#[derive(Debug)]
pub struct FileMemoire {
    source: SourceId,
    contenu: Mutex<Contenu>,
}

impl FileMemoire {
    /// File vide d'une source.
    #[must_use]
    pub fn nouvelle(source: SourceId) -> Self {
        FileMemoire {
            source,
            contenu: Mutex::new(Contenu::default()),
        }
    }

    fn verrou(&self) -> Result<std::sync::MutexGuard<'_, Contenu>, ErreurFileMemoire> {
        self.contenu.lock().map_err(|_| ErreurFileMemoire::Verrou)
    }

    /// Ajoute un enregistrement scellé ; il doit prolonger la file (même source, `seq` suivant).
    pub fn ajouter(&self, enregistrement: EnregistrementScelle) -> Result<(), ErreurFileMemoire> {
        let mut contenu = self.verrou()?;
        let attendu = u64::try_from(contenu.enregistrements.len())
            .map_err(|_| ErreurFileMemoire::Refuse("file trop longue".to_owned()))?
            .saturating_add(1);
        if enregistrement.en_tete.source_id != self.source
            || enregistrement.en_tete.seq.get() != attendu
        {
            return Err(ErreurFileMemoire::Refuse(format!(
                "{} / {} au lieu de {} / {attendu}",
                enregistrement.en_tete.source_id, enregistrement.en_tete.seq, self.source
            )));
        }
        contenu.enregistrements.push(enregistrement);
        Ok(())
    }

    /// Accusés enregistrés, dans l'ordre de réception.
    pub fn accuses(
        &self,
    ) -> Result<Vec<(EnregistrementScelle, AccuseReception)>, ErreurFileMemoire> {
        Ok(self.verrou()?.accuses.clone())
    }
}

impl FileEnvoi for FileMemoire {
    type Erreur = ErreurFileMemoire;

    fn source(&self) -> &SourceId {
        &self.source
    }

    fn dernier_acquitte(&self) -> Result<u64, Self::Erreur> {
        Ok(self.verrou()?.dernier_acquitte)
    }

    fn enregistrements_depuis(
        &self,
        de_seq: u64,
        max: usize,
    ) -> Result<Vec<EnregistrementScelle>, Self::Erreur> {
        let contenu = self.verrou()?;
        let debut = usize::try_from(de_seq.saturating_sub(1))
            .map_err(|_| ErreurFileMemoire::Refuse("seq hors plage".to_owned()))?;
        Ok(contenu
            .enregistrements
            .iter()
            .skip(debut)
            .take(max)
            .cloned()
            .collect())
    }

    fn enregistrer_accuse(
        &self,
        accuse: &EnregistrementScelle,
        contenu_accuse: &AccuseReception,
    ) -> Result<(), Self::Erreur> {
        let mut contenu = self.verrou()?;
        if contenu_accuse.source_id != self.source {
            return Err(ErreurFileMemoire::Refuse(
                "accusé d'une autre source".to_owned(),
            ));
        }
        let a_seq = contenu_accuse.a_seq.get();
        let detenu = contenu
            .enregistrements
            .get(usize::try_from(a_seq.saturating_sub(1)).unwrap_or(usize::MAX))
            .is_some_and(|e| e.hash == contenu_accuse.tete_hash);
        if !detenu {
            return Err(ErreurFileMemoire::Refuse(
                "accusé d'une tête absente de la file".to_owned(),
            ));
        }
        contenu.dernier_acquitte = contenu.dernier_acquitte.max(a_seq);
        contenu
            .accuses
            .push((accuse.clone(), contenu_accuse.clone()));
        Ok(())
    }
}
