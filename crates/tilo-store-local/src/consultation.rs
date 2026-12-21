// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation **en lecture seule** des enregistrements stockés (écrans de consultation du
//! poste : tickets scellés, persistants après redémarrage). Aucune écriture : ces requêtes ne
//! font que des `SELECT` sur la table `enregistrement` (LEG-INALT-01) ; la preuve reste le
//! canon haché et signé, relu tel qu'il a été stocké, signatures comprises.

use rusqlite::{OptionalExtension, params};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::numerotation::{NumDoc, Seq, SourceId, TypeEnr};
use tilo_fiscal::temps::DateMetier;

use crate::depot::{StoreLocal, lire_enregistrements, vers_i64, vers_u64};
use crate::erreurs::ErreurStoreLocal;

/// Borne haute d'une page de consultation.
pub const LIMITE_MAX_CONSULTATION: usize = 500;

/// Filtre d'une consultation paginée, du plus récent au plus ancien (`seq` décroissant).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FiltreConsultation {
    /// Type d'enregistrement (`TICKET`…).
    pub type_enr: TypeEnr,
    /// Journée commerciale minimale (incluse).
    pub date_du: Option<DateMetier>,
    /// Journée commerciale maximale (incluse).
    pub date_au: Option<DateMetier>,
    /// Curseur de pagination : seulement les `seq` strictement inférieurs.
    pub avant_seq: Option<Seq>,
    /// Nombre maximal d'enregistrements (borné à [`LIMITE_MAX_CONSULTATION`]).
    pub limite: usize,
}

impl StoreLocal {
    /// Enregistrements d'une source correspondant au filtre, du plus récent au plus ancien,
    /// signatures comprises (lecture seule).
    pub fn consulter(
        &self,
        source: &SourceId,
        filtre: &FiltreConsultation,
    ) -> Result<Vec<EnregistrementScelle>, ErreurStoreLocal> {
        let limite = filtre.limite.min(LIMITE_MAX_CONSULTATION);
        if limite == 0 {
            return Ok(Vec::new());
        }
        let avant = match filtre.avant_seq {
            Some(s) => vers_i64(s.get())?,
            None => i64::MAX,
        };
        let seqs: Vec<i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT seq FROM enregistrement \
                 WHERE source_id = ?1 AND type_enr = ?2 AND seq < ?3 \
                   AND (?4 IS NULL OR date_metier >= ?4) \
                   AND (?5 IS NULL OR date_metier <= ?5) \
                 ORDER BY seq DESC LIMIT ?6",
            )?;
            stmt.query_map(
                params![
                    source.as_str(),
                    filtre.type_enr.as_str(),
                    avant,
                    filtre.date_du.map(|d| d.en_texte()),
                    filtre.date_au.map(|d| d.en_texte()),
                    i64::try_from(limite).unwrap_or(i64::MAX),
                ],
                |r| r.get(0),
            )?
            .collect::<Result<_, _>>()?
        };
        let mut resultat = Vec::with_capacity(seqs.len());
        for seq in seqs {
            resultat.extend(lire_enregistrements(&self.conn, source, vers_u64(seq)?, 1)?);
        }
        Ok(resultat)
    }

    /// Document d'un type donné par son numéro dans le compteur du type (`num_doc`), signatures
    /// comprises (lecture seule) ; `None` s'il n'existe pas.
    pub fn lire_document(
        &self,
        source: &SourceId,
        type_enr: &TypeEnr,
        num_doc: NumDoc,
    ) -> Result<Option<EnregistrementScelle>, ErreurStoreLocal> {
        let seq: Option<i64> = self
            .conn
            .query_row(
                "SELECT seq FROM enregistrement \
                 WHERE source_id = ?1 AND type_enr = ?2 AND num_doc = ?3",
                params![source.as_str(), type_enr.as_str(), vers_i64(num_doc.get())?],
                |r| r.get(0),
            )
            .optional()?;
        match seq {
            None => Ok(None),
            Some(s) => Ok(lire_enregistrements(&self.conn, source, vers_u64(s)?, 1)?
                .into_iter()
                .next()),
        }
    }
}
