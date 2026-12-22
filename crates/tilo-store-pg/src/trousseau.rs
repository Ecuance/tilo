// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clés de vérification d'une source : **celles de sa genèse, et elles seules** (TECH-STO-03,
//! menace M8 de modele-stockage.md).
//!
//! `fiscal.cle_source` n'est qu'un registre où le rôle applicatif peut ajouter. La légitimité d'une
//! clé vient de la genèse de la chaîne, qui lie le SIREN, la source et ses deux clés : elle est
//! recalculée à chaque lecture. Une clé que la genèse ne lie pas est écartée et signalée ; un
//! enregistrement qu'elle signe est alors refusé comme signé d'une clé inconnue.
//!
//! La rotation (JET `CLE_ROTATION`) n'existe pas encore. Elle devra étendre cette règle, ici et
//! dans le trigger `fiscal.controler_cle` (migration 0018) : une nouvelle clé n'est légitime que si
//! un enregistrement de la chaîne, signé des clés précédentes, l'introduit.

use sqlx::{Postgres, Row, Transaction};
use tilo_fiscal::chaine::{ParametresGenese, genese};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};

use crate::{ErreurDepot, donnee, empreinte};

/// Têtes possibles relues par page (enrôlement antérieur à la migration 0018).
const PAGE: i64 = 1000;

/// Clés d'une source confrontées à sa genèse.
pub(crate) struct ClesSource {
    /// Paramètres qui reproduisent la genèse et les deux clés liées (ML-DSA-87, ECDSA P-384) ;
    /// `None` : aucune paire de clés ne la reproduit.
    pub(crate) liees: Option<(ParametresGenese, [CleVerification; 2])>,
    /// Clés que la genèse ne lie pas.
    pub(crate) ecartees: usize,
}

/// Trousseau d'ingestion de la source. Erreur si aucune paire de clés ne reproduit sa genèse.
pub(crate) async fn de_la_genese(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<Trousseau, ErreurDepot> {
    let Some((_, cles)) = cles_source(tx, source).await?.liees else {
        return Err(donnee(format!(
            "{source} : aucune paire de clés ne reproduit sa genèse (INV-INALT-03)"
        )));
    };
    let mut trousseau = Trousseau::new();
    for cle in cles {
        trousseau.ajouter(cle).map_err(donnee)?;
    }
    Ok(trousseau)
}

/// Lit les clés de la source et retient celles de sa genèse.
pub(crate) async fn cles_source(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<ClesSource, ErreurDepot> {
    let ligne = sqlx::query(
        "SELECT siren, genese_hash, source_precedente, tete_precedente FROM fiscal.source \
         WHERE source_id = $1",
    )
    .bind(source.as_str())
    .fetch_one(&mut **tx)
    .await?;
    let siren: String = ligne.try_get("siren")?;
    let siren = Siren::nouveau(&siren).map_err(donnee)?;
    let attendue: Vec<u8> = ligne.try_get("genese_hash")?;
    let attendue = empreinte(&attendue)?;
    let precedente: Option<String> = ligne.try_get("source_precedente")?;
    let tete: Option<Vec<u8>> = ligne.try_get("tete_precedente")?;
    let tete = tete.as_deref().map(empreinte).transpose()?;

    let (mut pq, mut cl, mut ecartees) = (Vec::new(), Vec::new(), 0_usize);
    let lignes: Vec<(i32, Vec<u8>)> = sqlx::query_as(
        "SELECT alg_id, spki_der FROM fiscal.cle_source WHERE source_id = $1 \
         ORDER BY ajoutee_le, key_id",
    )
    .bind(source.as_str())
    .fetch_all(&mut **tx)
    .await?;
    for (alg, spki) in lignes {
        // L'identifiant de clé est recalculé depuis le SPKI (SHA-512).
        let alg = AlgId::depuis_code(u16::try_from(alg).map_err(|_| donnee("alg_id hors plage"))?);
        let cle = CleVerification::nouvelle(alg, spki, Some(source.clone()));
        match alg {
            AlgId::ML_DSA_87 => pq.push(cle),
            AlgId::ECDSA_P384_SHA384 => cl.push(cle),
            _ => ecartees = ecartees.saturating_add(1),
        }
    }
    let total = pq.len().saturating_add(cl.len()).saturating_add(ecartees);
    let essai = Essai {
        siren,
        source,
        attendue,
        pq: &pq,
        cl: &cl,
    };
    let liees = match (precedente, tete) {
        (None, _) => essai.avec(None)?,
        (Some(_), Some(t)) => essai.avec(Some(t))?,
        (Some(p), None) => essai.chercher(tx, &p).await?,
    };
    let ecartees = total.saturating_sub(if liees.is_some() { 2 } else { 0 });
    if ecartees > 0 {
        tracing::error!(%source, ecartees,
            "clés étrangères à la genèse de la source : ignorées (TECH-STO-03)");
    }
    Ok(ClesSource { liees, ecartees })
}

/// Recherche de la paire de clés qui reproduit une genèse.
struct Essai<'a> {
    siren: Siren,
    source: &'a SourceId,
    attendue: Empreinte512,
    pq: &'a [CleVerification],
    cl: &'a [CleVerification],
}

type Liees = Option<(ParametresGenese, [CleVerification; 2])>;

impl Essai<'_> {
    fn avec(&self, tete_source_precedente: Option<Empreinte512>) -> Result<Liees, ErreurDepot> {
        for pq in self.pq {
            for cl in self.cl {
                let parametres = ParametresGenese {
                    siren: self.siren.clone(),
                    source_id: self.source.clone(),
                    key_id_pq: *pq.key_id(),
                    key_id_cl: *cl.key_id(),
                    tete_source_precedente,
                };
                if genese(&parametres).map_err(donnee)? == self.attendue {
                    return Ok(Some((parametres, [pq.clone(), cl.clone()])));
                }
            }
        }
        Ok(None)
    }

    /// Enrôlement antérieur à la migration 0018 : la tête de la source précédente n'a pas été
    /// conservée. Elle est l'un des hash de sa chaîne, le plus souvent le dernier, ou sa genèse.
    async fn chercher(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        precedente: &str,
    ) -> Result<Liees, ErreurDepot> {
        let mut avant = i64::MAX;
        loop {
            let page: Vec<(i64, Vec<u8>)> = sqlx::query_as(
                "SELECT seq, hash FROM fiscal.chaine_index WHERE source_id = $1 AND seq < $2 \
                 ORDER BY seq DESC LIMIT $3",
            )
            .bind(precedente)
            .bind(avant)
            .bind(PAGE)
            .fetch_all(&mut **tx)
            .await?;
            let Some((seq, _)) = page.last() else {
                break;
            };
            avant = *seq;
            for (_, hash) in &page {
                if let Some(liees) = self.avec(Some(empreinte(hash)?))? {
                    return Ok(Some(liees));
                }
            }
        }
        let genese: Vec<u8> =
            sqlx::query_scalar("SELECT genese_hash FROM fiscal.source WHERE source_id = $1")
                .bind(precedente)
                .fetch_one(&mut **tx)
                .await?;
        self.avec(Some(empreinte(&genese)?))
    }
}
