// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Lots d'écriture atomiques : plusieurs enregistrements scellés et insérés dans une seule
//! transaction `BEGIN IMMEDIATE` (ADR 0002 ; CL § 6.3 ; INA § 5.4, § 6.3 règle 1).
//!
//! Usage : [`StoreLocal::lot`](crate::StoreLocal::lot), puis autant d'appels à
//! [`LotEcriture::sceller_et_ajouter`] que nécessaire (chaque scellement voit la tête **déjà
//! avancée** par les enregistrements précédents du lot), puis [`LotEcriture::valider`]. Sans
//! validation, la transaction est annulée à la destruction du lot : aucune écriture partielle,
//! aucun numéro consommé, que l'abandon vienne d'une erreur, d'une panique ou d'un arrêt brutal
//! du processus (SQLite en WAL, `synchronous = FULL` : une transaction non validée est ignorée à
//! la réouverture).

use std::collections::BTreeMap;

use rusqlite::Transaction;
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::politique::RegistrePolitiques;

use crate::depot::{Enrolement, Metadonnees, enroler_dans, inserer, lire_etat};
use crate::erreurs::ErreurStoreLocal;

/// Lot d'écriture atomique ouvert par [`StoreLocal::lot`](crate::StoreLocal::lot).
///
/// Après une erreur, le lot est **empoisonné** : toute nouvelle écriture et la validation sont
/// refusées ([`ErreurStoreLocal::LotAbandonne`]) ; il ne reste qu'à l'abandonner.
pub struct LotEcriture<'s> {
    pub(crate) tx: Transaction<'s>,
    mode: Mode,
    politiques: &'s RegistrePolitiques,
    /// Têtes des chaînes touchées, avancées en mémoire au fil du lot.
    etats: BTreeMap<SourceId, EtatChaine>,
    ecrits: Vec<EnregistrementScelle>,
    empoisonne: bool,
}

impl core::fmt::Debug for LotEcriture<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LotEcriture")
            .field("mode", &self.mode)
            .field("ecrits", &self.ecrits.len())
            .field("empoisonne", &self.empoisonne)
            .finish_non_exhaustive()
    }
}

impl<'s> LotEcriture<'s> {
    pub(crate) fn nouveau(
        tx: Transaction<'s>,
        mode: Mode,
        politiques: &'s RegistrePolitiques,
    ) -> Self {
        LotEcriture {
            tx,
            mode,
            politiques,
            etats: BTreeMap::new(),
            ecrits: Vec::new(),
            empoisonne: false,
        }
    }

    fn controler(&self) -> Result<(), ErreurStoreLocal> {
        if self.empoisonne {
            return Err(ErreurStoreLocal::LotAbandonne);
        }
        Ok(())
    }

    /// Exécute une étape ; toute erreur empoisonne le lot.
    pub(crate) fn etape<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, ErreurStoreLocal>,
    ) -> Result<T, ErreurStoreLocal> {
        self.controler()?;
        let r = f(self);
        if r.is_err() {
            self.empoisonne = true;
        }
        r
    }

    /// Enrôle une source **dans le lot** (genèse et clés), pour que la création de la source et
    /// son premier enregistrement (JET `CLE_ENROLEMENT`) soient atomiques. Rend la genèse et
    /// `true` si la source vient d'être créée ; idempotent pour une demande identique.
    pub fn enroler_source(
        &mut self,
        demande: &Enrolement,
    ) -> Result<(Empreinte512, bool), ErreurStoreLocal> {
        self.etape(|lot| {
            let r = enroler_dans(&lot.tx, lot.mode, demande)?;
            lot.etats.remove(&demande.source_id);
            Ok(r)
        })
    }

    /// Tête de la chaîne d'une source vue par le lot (relue sous le verrou à la première
    /// demande, puis avancée par chaque enregistrement ajouté).
    pub fn etat_chaine(&mut self, source: &SourceId) -> Result<&EtatChaine, ErreurStoreLocal> {
        self.controler()?;
        if source.mode() != self.mode {
            return Err(ErreurStoreLocal::SourceHorsMode {
                source_id: source.as_str().to_owned(),
                mode: self.mode.code(),
            });
        }
        if !self.etats.contains_key(source) {
            let etat = lire_etat(&self.tx, source, self.politiques)?;
            self.etats.insert(source.clone(), etat);
        }
        self.etats
            .get(source)
            .ok_or_else(|| ErreurStoreLocal::SourceInconnue(source.as_str().to_owned()))
    }

    /// Scelle et ajoute un enregistrement dans le lot : `sceller` reçoit la tête courante de la
    /// chaîne (avancée par les ajouts précédents du lot) ; l'enregistrement doit la prolonger
    /// exactement (`EtatChaine::avancer`, INV-01, INV-02), puis il est inséré avec ses
    /// signatures. Rien n'est durable avant [`LotEcriture::valider`].
    pub fn sceller_et_ajouter<F, E>(
        &mut self,
        source: &SourceId,
        meta: &Metadonnees,
        sceller: F,
    ) -> Result<EnregistrementScelle, ErreurStoreLocal>
    where
        F: FnOnce(&EtatChaine) -> Result<EnregistrementScelle, E>,
        E: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        self.etape(|lot| {
            let etat = lot.etat_chaine(source)?.clone();
            let enregistrement =
                sceller(&etat).map_err(|e| ErreurStoreLocal::Scellement(e.into()))?;
            let politique = lot
                .politiques
                .obtenir(&enregistrement.en_tete.politique_id)
                .ok_or_else(|| {
                    ErreurStoreLocal::PolitiqueInconnue(
                        enregistrement.en_tete.politique_id.as_str().to_owned(),
                    )
                })?;
            let mut suivant = etat;
            suivant.avancer(&enregistrement, politique)?;
            inserer(&lot.tx, &enregistrement, meta)?;
            lot.etats.insert(source.clone(), suivant);
            lot.ecrits.push(enregistrement.clone());
            Ok(enregistrement)
        })
    }

    /// Enregistrements ajoutés par le lot, dans l'ordre (pas encore durables).
    #[must_use]
    pub fn ecrits(&self) -> &[EnregistrementScelle] {
        &self.ecrits
    }

    /// Valide le lot (`COMMIT`, `synchronous = FULL`) et rend ses enregistrements, dans
    /// l'ordre. Les numéros ne sont acquis qu'après ce retour.
    pub fn valider(self) -> Result<Vec<EnregistrementScelle>, ErreurStoreLocal> {
        self.controler()?;
        self.tx.commit()?;
        Ok(self.ecrits)
    }

    /// Abandonne explicitement le lot (`ROLLBACK`) : rien n'est écrit. La destruction du lot
    /// sans validation a le même effet.
    pub fn abandonner(self) -> Result<(), ErreurStoreLocal> {
        self.tx.rollback()?;
        Ok(())
    }
}
