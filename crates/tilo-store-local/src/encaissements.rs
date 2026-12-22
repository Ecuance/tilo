// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Liens d'encaissement** (F-ENC-16) : table **non fiscale**, en ajout seul, qui relie une
//! référence d'exploitation (panier, commande de borne, remboursement au TPE) au ticket scellé
//! qui l'a soldée.
//!
//! Le lien est inséré dans la **transaction du ticket** : après une coupure, soit le ticket et
//! son lien existent, soit aucun des deux. Les états de travail tenus en fichiers (tables,
//! paniers en attente, commandes de borne) s'y comparent au démarrage, et la clé primaire refuse
//! qu'une même référence soit encaissée deux fois. Le canon des enregistrements n'est pas
//! concerné : la preuve reste la chaîne.

use rusqlite::{OptionalExtension, params};
use tilo_fiscal::numerotation::{Seq, SourceId};

use crate::depot::{StoreLocal, vers_i64, vers_u64};
use crate::erreurs::{ErreurStoreLocal, donnee};
use crate::lot::LotEcriture;

/// Migration 2 : table des liens d'encaissement.
pub(crate) const MIGRATION_ENCAISSEMENT: &str = r"
-- Lien d'exploitation (non fiscal) entre une référence encaissée et son ticket, écrit dans la
-- transaction du ticket : idempotence de la validation (F-ENC-16).
CREATE TABLE encaissement (
  source_id TEXT NOT NULL,
  reference TEXT NOT NULL CHECK (length(reference) BETWEEN 1 AND 255),
  seq INTEGER NOT NULL,
  PRIMARY KEY (source_id, reference),
  FOREIGN KEY (source_id, seq) REFERENCES enregistrement (source_id, seq)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER encaissement_no_upd BEFORE UPDATE ON encaissement
BEGIN SELECT RAISE(ABORT, 'ajout seul : UPDATE interdit sur encaissement'); END;
CREATE TRIGGER encaissement_no_del BEFORE DELETE ON encaissement
BEGIN SELECT RAISE(ABORT, 'ajout seul : DELETE interdit sur encaissement'); END;
";

impl LotEcriture<'_> {
    /// Relie `reference` à l'enregistrement `seq` du lot, dans la même transaction. Une référence
    /// déjà soldée fait échouer le lot entier : le second ticket n'est jamais écrit.
    pub fn noter_encaissement(
        &mut self,
        source: &SourceId,
        reference: &str,
        seq: Seq,
    ) -> Result<(), ErreurStoreLocal> {
        self.etape(|lot| {
            lot.tx.execute(
                "INSERT INTO encaissement (source_id, reference, seq) VALUES (?1, ?2, ?3)",
                params![source.as_str(), reference, vers_i64(seq.get())?],
            )?;
            Ok(())
        })
    }
}

impl StoreLocal {
    /// Enregistrement qui a soldé `reference`, s'il existe.
    pub fn encaissement(
        &self,
        source: &SourceId,
        reference: &str,
    ) -> Result<Option<Seq>, ErreurStoreLocal> {
        let seq: Option<i64> = self
            .conn
            .query_row(
                "SELECT seq FROM encaissement WHERE source_id = ?1 AND reference = ?2",
                params![source.as_str(), reference],
                |r| r.get(0),
            )
            .optional()?;
        seq.map(|s| Seq::depuis_lecture(vers_u64(s)?).map_err(donnee))
            .transpose()
    }
}
