// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! File d'envoi (outbox) vers le serveur (MS § 7.2, § 7.3).
//!
//! La base fiscale sert elle-même de file : un enregistrement est « à envoyer » tant qu'aucun
//! accusé de réception ne couvre son `seq`. Les accusés sont stockés **en ajout seul** (table
//! `accuse`) ; aucun statut n'est jamais mis à jour : l'état « acquitté » se déduit par jointure
//! (`seq ≤ max(seq_fin)`). La vérification cryptographique de l'accusé (signatures du
//! `LOT_INGESTION` serveur) incombe à l'appelant (agent de synchronisation) ; ce module en
//! garantit la cohérence avec la chaîne locale (hash identique, `seq_fin` croissant).

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::temps::Horodatage;

use crate::depot::{StoreLocal, empreinte, lire_enregistrements, vers_i64, vers_u64};
use crate::erreurs::{ErreurStoreLocal, donnee};

/// Bornes d'un lot sortant (défaut MS § 7.2 : 500 enregistrements ou 8 Mo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BornesLot {
    /// Nombre maximal d'enregistrements (au moins 1).
    pub max_enregistrements: usize,
    /// Taille maximale cumulée (canon + signatures), en octets ; un lot contient toujours au
    /// moins un enregistrement, même plus gros que cette borne.
    pub max_octets: usize,
}

impl Default for BornesLot {
    fn default() -> Self {
        BornesLot {
            max_enregistrements: 500,
            max_octets: 8 * 1024 * 1024,
        }
    }
}

/// Lot d'enregistrements non acquittés, contigus et triés par `seq`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LotSortant {
    /// Source.
    pub source_id: SourceId,
    /// Enregistrements (vide si tout est acquitté).
    pub enregistrements: Vec<EnregistrementScelle>,
}

impl LotSortant {
    /// Premier `seq` du lot.
    #[must_use]
    pub fn de_seq(&self) -> Option<Seq> {
        self.enregistrements.first().map(|e| e.en_tete.seq)
    }

    /// Dernier `seq` du lot.
    #[must_use]
    pub fn a_seq(&self) -> Option<Seq> {
        self.enregistrements.last().map(|e| e.en_tete.seq)
    }

    /// Vrai si rien n'est à envoyer.
    #[must_use]
    pub fn est_vide(&self) -> bool {
        self.enregistrements.is_empty()
    }
}

/// Accusé de réception du serveur, tel que reçu (preuve de dépôt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccuseReception {
    /// Source acquittée.
    pub source_id: SourceId,
    /// Dernier `seq` couvert.
    pub seq_fin: Seq,
    /// Hash de l'enregistrement `seq_fin` selon le serveur.
    pub hash_fin: Empreinte512,
    /// Référence du lot côté serveur (ex. `SRV-<etab>` + seq du `LOT_INGESTION`).
    pub lot_ref: String,
    /// Heure serveur de réception.
    pub recu_le: Horodatage,
    /// Canon de l'accusé (`LOT_INGESTION`), conservé tel quel.
    pub canon: Vec<u8>,
    /// Signatures serveur sérialisées par l'appelant, conservées telles quelles.
    pub signatures: Vec<u8>,
}

/// Issue de l'enregistrement d'un accusé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultatAccuse {
    /// Nouvel accusé enregistré.
    Enregistre,
    /// Accusé identique déjà enregistré (idempotence).
    DejaEnregistre,
    /// Accusé cohérent mais déjà couvert, par un accusé plus récent ou par un autre accusé du
    /// même enregistrement (serveur restauré qui signe de nouveau) : rien n'est écrit.
    DejaCouvert,
}

/// Opérations de file d'envoi exposées à l'agent de synchronisation.
pub trait FileEnvoi {
    /// Dernier `(seq, hash)` acquitté d'une source.
    fn dernier_acquitte(
        &self,
        source: &SourceId,
    ) -> Result<Option<(Seq, Empreinte512)>, ErreurStoreLocal>;
    /// Nombre d'enregistrements non acquittés.
    fn nb_en_attente(&self, source: &SourceId) -> Result<u64, ErreurStoreLocal>;
    /// Prochain lot d'enregistrements non acquittés, par ordre de `seq`, dans les bornes.
    fn prochain_lot(
        &self,
        source: &SourceId,
        bornes: BornesLot,
    ) -> Result<LotSortant, ErreurStoreLocal>;
    /// Enregistre un accusé (ajout seul, idempotent).
    fn enregistrer_accuse(
        &mut self,
        accuse: &AccuseReception,
    ) -> Result<ResultatAccuse, ErreurStoreLocal>;
}

fn taille(e: &EnregistrementScelle) -> usize {
    e.signatures
        .iter()
        .fold(e.canon.len(), |t, s| t.saturating_add(s.valeur.len()))
}

impl StoreLocal {
    /// `seq_fin` des accusés enregistrés au-delà de `apres`, dans l'ordre.
    pub fn accuses_apres(
        &self,
        source: &SourceId,
        apres: u64,
    ) -> Result<Vec<u64>, ErreurStoreLocal> {
        let mut stmt = self.conn.prepare(
            "SELECT seq_fin FROM accuse WHERE source_id = ?1 AND seq_fin > ?2 ORDER BY seq_fin",
        )?;
        let lignes = stmt
            .query_map(params![source.as_str(), vers_i64(apres)?], |r| {
                r.get::<_, i64>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        lignes.into_iter().map(vers_u64).collect()
    }
}

impl FileEnvoi for StoreLocal {
    fn dernier_acquitte(
        &self,
        source: &SourceId,
    ) -> Result<Option<(Seq, Empreinte512)>, ErreurStoreLocal> {
        let ligne: Option<(i64, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT seq_fin, hash_fin FROM accuse WHERE source_id = ?1 \
                 ORDER BY seq_fin DESC LIMIT 1",
                [source.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        ligne
            .map(|(s, h)| {
                Ok((
                    Seq::depuis_lecture(vers_u64(s)?).map_err(donnee)?,
                    empreinte(&h)?,
                ))
            })
            .transpose()
    }

    fn nb_en_attente(&self, source: &SourceId) -> Result<u64, ErreurStoreLocal> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM a_envoyer WHERE source_id = ?1",
            [source.as_str()],
            |r| r.get(0),
        )?;
        vers_u64(n)
    }

    fn prochain_lot(
        &self,
        source: &SourceId,
        bornes: BornesLot,
    ) -> Result<LotSortant, ErreurStoreLocal> {
        let de = self
            .dernier_acquitte(source)?
            .map_or(1, |(s, _)| s.get().saturating_add(1));
        let candidats =
            lire_enregistrements(&self.conn, source, de, bornes.max_enregistrements.max(1))?;
        let mut enregistrements = Vec::with_capacity(candidats.len());
        let mut cumul: usize = 0;
        for e in candidats {
            let t = taille(&e);
            if !enregistrements.is_empty() && cumul.saturating_add(t) > bornes.max_octets {
                break;
            }
            cumul = cumul.saturating_add(t);
            enregistrements.push(e);
        }
        Ok(LotSortant {
            source_id: source.clone(),
            enregistrements,
        })
    }

    fn enregistrer_accuse(
        &mut self,
        accuse: &AccuseReception,
    ) -> Result<ResultatAccuse, ErreurStoreLocal> {
        let source = accuse.source_id.as_str();
        let seq_fin = vers_i64(accuse.seq_fin.get())?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existant: Option<(Vec<u8>, Vec<u8>, Vec<u8>)> = tx
            .query_row(
                "SELECT hash_fin, accuse_canon, signatures FROM accuse \
                 WHERE source_id = ?1 AND seq_fin = ?2",
                params![source, seq_fin],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((hash, canon, signatures)) = existant {
            return if hash.as_slice() != accuse.hash_fin.octets().as_slice() {
                Err(ErreurStoreLocal::AccuseRefuse(format!(
                    "accusé d'un autre enregistrement que celui déjà acquitté pour {source} \
                     seq {seq_fin}"
                )))
            } else if canon == accuse.canon && signatures == accuse.signatures {
                Ok(ResultatAccuse::DejaEnregistre)
            } else {
                Ok(ResultatAccuse::DejaCouvert)
            };
        }
        let local: Option<Vec<u8>> = tx
            .query_row(
                "SELECT hash FROM enregistrement WHERE source_id = ?1 AND seq = ?2",
                params![source, seq_fin],
                |r| r.get(0),
            )
            .optional()?;
        match local {
            None => {
                return Err(ErreurStoreLocal::AccuseRefuse(format!(
                    "seq {seq_fin} au-delà de la tête locale de {source}"
                )));
            }
            Some(h) if h.as_slice() != accuse.hash_fin.octets().as_slice() => {
                // Divergence serveur / poste : à inscrire au JET (FORK_DETECTE côté serveur).
                return Err(ErreurStoreLocal::AccuseRefuse(format!(
                    "hash différent de l'enregistrement local {source} seq {seq_fin}"
                )));
            }
            Some(_) => {}
        }
        let max: Option<i64> = tx.query_row(
            "SELECT max(seq_fin) FROM accuse WHERE source_id = ?1",
            [source],
            |r| r.get(0),
        )?;
        if max.is_some_and(|m| m > seq_fin) {
            return Ok(ResultatAccuse::DejaCouvert);
        }
        tx.execute(
            "INSERT INTO accuse (source_id, seq_fin, hash_fin, lot_ref, recu_le_ms, accuse_canon, \
             signatures) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                source,
                seq_fin,
                accuse.hash_fin.octets().as_slice(),
                accuse.lot_ref,
                accuse.recu_le.ms_unix(),
                accuse.canon,
                accuse.signatures,
            ],
        )?;
        tx.commit()?;
        Ok(ResultatAccuse::Enregistre)
    }
}
