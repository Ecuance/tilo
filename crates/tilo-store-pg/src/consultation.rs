//! Consultation **en lecture seule** du registre serveur pour le back-office (ADR 0004 § 2) :
//! listes d'enregistrements par type (tickets, clôtures, JET), relecture d'un enregistrement
//! scellé avec contrôle de son empreinte, canons des tickets d'une période (tableau de bord) et
//! versions du catalogue maître.
//!
//! Aucune requête de ce module n'écrit : uniquement des `SELECT` (LEG-INALT-01, CLAUDE.md règle 1).
//! Les montants restent dans les canons ; leur interprétation est faite en Rust par
//! `tilo-fiscal` (TECH-JET-01), jamais par SQL ni par l'IHM.

use sqlx::Row;
use tilo_fiscal::chaine::{EnregistrementScelle, hash_enregistrement};
use tilo_fiscal::temps::DateMetier;
use tilo_referentiel::VersionScellee;

use crate::catalogue::lire_version;
use crate::{DepotPg, ErreurDepot, charger_enregistrement, donnee, vers_i64};

/// Nombre maximal de lignes renvoyées par une page de liste.
pub const LIMITE_MAX: u32 = 500;

/// Résumé d'un enregistrement (colonnes d'en-tête, sans le canon).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeEnregistrement {
    /// Source émettrice.
    pub source_id: String,
    /// Position dans la chaîne de la source.
    pub seq: u64,
    /// Type d'enregistrement (`TICKET`, `CLOTURE`, `JET`…).
    pub type_enr: String,
    /// Numéro de document.
    pub num_doc: u64,
    /// Journée commerciale (`AAAA-MM-JJ`), si le canon la porte.
    pub date_metier: Option<String>,
    /// Horodatage d'émission (RFC 3339), si le canon le porte.
    pub horodatage: Option<String>,
    /// Empreinte SHA-512 en hexadécimal.
    pub hash_hex: String,
}

impl DepotPg {
    /// Liste les enregistrements d'un type, du plus récent au plus ancien (par réception puis
    /// position), éventuellement limités à une source. `limite` est bornée à [`LIMITE_MAX`].
    pub async fn lister_enregistrements(
        &self,
        type_enr: &str,
        source: Option<&str>,
        limite: u32,
        decalage: u32,
    ) -> Result<Vec<ResumeEnregistrement>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT source_id, seq, type_enr, num_doc, date_metier::text AS date_metier, \
             to_char(horodatage AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS horodatage, \
             hash FROM fiscal.enregistrement \
             WHERE type_enr = $1 AND ($2::text IS NULL OR source_id = $2) \
             ORDER BY recu_le DESC, source_id, seq DESC LIMIT $3 OFFSET $4",
        )
        .bind(type_enr)
        .bind(source)
        .bind(i64::from(limite.min(LIMITE_MAX)))
        .bind(i64::from(decalage))
        .fetch_all(&self.pool)
        .await?;
        lignes.iter().map(resume).collect()
    }

    /// Nombre d'enregistrements d'un type (éventuellement pour une source).
    pub async fn compter_enregistrements(
        &self,
        type_enr: &str,
        source: Option<&str>,
    ) -> Result<u64, ErreurDepot> {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM fiscal.enregistrement \
             WHERE type_enr = $1 AND ($2::text IS NULL OR source_id = $2)",
        )
        .bind(type_enr)
        .bind(source)
        .fetch_one(&self.pool)
        .await?;
        u64::try_from(n).map_err(|_| donnee("compte négatif"))
    }

    /// Relit un enregistrement scellé complet ; l'empreinte est recalculée depuis l'en-tête et
    /// le canon et doit égaler celle stockée (sinon : donnée altérée, INV-INALT-01).
    pub async fn lire_enregistrement(
        &self,
        source: &str,
        seq: u64,
    ) -> Result<Option<EnregistrementScelle>, ErreurDepot> {
        let seq = vers_i64(seq)?;
        let mut tx = self.pool.begin().await?;
        let present: Option<i64> = sqlx::query_scalar(
            "SELECT seq FROM fiscal.enregistrement WHERE source_id = $1 AND seq = $2",
        )
        .bind(source)
        .bind(seq)
        .fetch_optional(&mut *tx)
        .await?;
        if present.is_none() {
            tx.commit().await?;
            return Ok(None);
        }
        let enr = charger_enregistrement(&mut tx, source, seq).await?;
        tx.commit().await?;
        let recalcule = hash_enregistrement(&enr.en_tete, &enr.canon).map_err(donnee)?;
        if recalcule != enr.hash {
            return Err(donnee(format!(
                "{source} seq {seq} : empreinte recalculée différente (altération, INV-INALT-01)"
            )));
        }
        Ok(Some(enr))
    }

    /// Canons des tickets dont la journée commerciale est comprise entre `du` et `au` inclus
    /// (toutes sources ; le filtrage du mode formation est fait en Rust sur le canon décodé).
    pub async fn canons_tickets(
        &self,
        du: DateMetier,
        au: DateMetier,
    ) -> Result<Vec<Vec<u8>>, ErreurDepot> {
        Ok(sqlx::query_scalar(
            "SELECT canon FROM fiscal.enregistrement WHERE type_enr = 'TICKET' \
             AND date_metier BETWEEN $1::date AND $2::date ORDER BY source_id, seq",
        )
        .bind(du.en_texte())
        .bind(au.en_texte())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Toutes les versions du catalogue maître (canon strict, empreinte et clé revérifiées).
    pub async fn versions_catalogue_completes(&self) -> Result<Vec<VersionScellee>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT domaine, objet_id, version, canon, hash_contenu FROM referentiel.version_canon \
             ORDER BY domaine, objet_id, version",
        )
        .fetch_all(&self.pool)
        .await?;
        lignes.iter().map(lire_version).collect()
    }
}

fn resume(l: &sqlx::postgres::PgRow) -> Result<ResumeEnregistrement, ErreurDepot> {
    let seq: i64 = l.try_get("seq")?;
    let num_doc: i64 = l.try_get("num_doc")?;
    let hash: Vec<u8> = l.try_get("hash")?;
    Ok(ResumeEnregistrement {
        source_id: l.try_get("source_id")?,
        seq: u64::try_from(seq).map_err(|_| donnee("seq négatif"))?,
        type_enr: l.try_get("type_enr")?,
        num_doc: u64::try_from(num_doc).map_err(|_| donnee("num_doc négatif"))?,
        date_metier: l.try_get("date_metier")?,
        horodatage: l.try_get("horodatage")?,
        hash_hex: hash.iter().map(|o| format!("{o:02x}")).collect(),
    })
}
