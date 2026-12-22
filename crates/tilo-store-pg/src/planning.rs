// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Lectures du **planning de préparation** (F-RES-07, F-WEB-03) : bons des postes, commandes des
//! bornes et commandes du site d'un établissement, sans aucun prix ni coordonnée de client.
//!
//! Les documents clos récents sont rendus eux aussi : une annulation, un bon déjà « prêt » ou une
//! commande annulée changent le sort de tâches en cours.

use sqlx::Row;
use tilo_domain::commandes_table::{EtatCommandeTable, LigneCommandeTableDto};
use tilo_domain::restauration::{EtatBon, LigneBon, NatureBon};
use tilo_fiscal::temps::Horodatage;

use crate::vente_en_ligne::EtatCommandeWeb;
use crate::{DepotPg, ErreurDepot, donnee};

/// Documents reçus (ou à remettre, pour le site) à moins de 12 heures de l'instant demandé, comme
/// l'écran de cuisine : au-delà, une heure affichée sans date serait trompeuse.
const FENETRE: &str = "interval '12 hours'";

/// Bon d'un poste de caisse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BonPlanning {
    /// Identifiant.
    pub bon_id: String,
    /// Poste de caisse émetteur.
    pub source: String,
    /// Commande (panier de la table).
    pub commande: String,
    /// Table.
    pub table: Option<String>,
    /// Poste de préparation.
    pub poste: String,
    /// Libellé du poste de préparation.
    pub libelle_poste: String,
    /// Envoi ou annulation.
    pub nature: NatureBon,
    /// Rang dans la commande.
    pub rang: u32,
    /// Lignes.
    pub lignes: Vec<LigneBon>,
    /// Émission (ms Unix).
    pub emis_ms: i64,
    /// État.
    pub etat: EtatBon,
}

/// Commande d'une borne de table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandeBornePlanning {
    /// Identifiant (UUID).
    pub commande_id: String,
    /// Numéro d'affichage.
    pub numero: i64,
    /// Table.
    pub table: String,
    /// Lignes, numérotées à partir de 1.
    pub lignes: Vec<LigneBon>,
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// État.
    pub etat: EtatCommandeTable,
}

/// Commande du site de vente en ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandeSitePlanning {
    /// Identifiant (UUID).
    pub commande_id: String,
    /// Numéro d'affichage.
    pub numero: i64,
    /// Site.
    pub site: String,
    /// Lignes, numérotées à partir de 1.
    pub lignes: Vec<LigneBon>,
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// Heure promise : début du créneau de retrait (ms Unix).
    pub promise_ms: i64,
    /// État (jamais `EN_PAIEMENT` ni `EXPIREE` : rien à préparer).
    pub etat: EtatCommandeWeb,
}

/// Documents qui donnent des tâches de préparation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourcesPlanning {
    /// Bons des postes, par émission.
    pub bons: Vec<BonPlanning>,
    /// Commandes des bornes, par numéro.
    pub bornes: Vec<CommandeBornePlanning>,
    /// Commandes du site, par numéro.
    pub site: Vec<CommandeSitePlanning>,
}

/// Lignes d'une commande, sans les prix.
fn lignes_sans_prix(l: &sqlx::postgres::PgRow) -> Result<Vec<LigneBon>, ErreurDepot> {
    let contenu: serde_json::Value = l.try_get("lignes")?;
    let lignes: Vec<LigneCommandeTableDto> =
        serde_json::from_value(contenu).map_err(|e| donnee(format!("lignes de commande : {e}")))?;
    Ok((1..)
        .zip(lignes)
        .map(|(num, l)| LigneBon {
            num,
            code_article: l.code_article,
            libelle: l.libelle,
            quantite_milli: l.quantite_milli,
        })
        .collect())
}

fn ms_sql(colonne: &str) -> String {
    format!("(extract(epoch FROM {colonne}) * 1000)::bigint")
}

impl DepotPg {
    /// Documents à préparer d'un établissement autour de `maintenant`.
    pub async fn sources_planning(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<SourcesPlanning, ErreurDepot> {
        Ok(SourcesPlanning {
            bons: self.bons_planning(etablissement, maintenant).await?,
            bornes: self.bornes_planning(etablissement, maintenant).await?,
            site: self.site_planning(etablissement, maintenant).await?,
        })
    }

    async fn bons_planning(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<Vec<BonPlanning>, ErreurDepot> {
        let sql = format!(
            "SELECT b.bon_id, b.source_id, b.commande, b.table_code, b.poste_preparation, \
             b.libelle_poste, b.nature, b.rang, b.lignes, {} AS emis_ms, \
             (SELECT e.etat FROM restauration.bon_etat e WHERE e.bon_id = b.bon_id \
              ORDER BY e.rang DESC LIMIT 1) AS etat \
             FROM restauration.bon_preparation b \
             WHERE b.etablissement = $1 AND b.emis_le > $2::timestamptz - {FENETRE} \
             ORDER BY b.emis_le, b.bon_id",
            ms_sql("b.emis_le")
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(maintenant.en_rfc3339())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|l| {
                let nature: String = l.try_get("nature")?;
                let etat: Option<String> = l.try_get("etat")?;
                let lignes: serde_json::Value = l.try_get("lignes")?;
                let rang: i32 = l.try_get("rang")?;
                Ok(BonPlanning {
                    bon_id: l.try_get("bon_id")?,
                    source: l.try_get("source_id")?,
                    commande: l.try_get("commande")?,
                    table: l.try_get("table_code")?,
                    poste: l.try_get("poste_preparation")?,
                    libelle_poste: l.try_get("libelle_poste")?,
                    nature: NatureBon::depuis_code(&nature)
                        .ok_or_else(|| donnee(format!("nature de bon {nature}")))?,
                    rang: u32::try_from(rang).map_err(|_| donnee("rang de bon négatif"))?,
                    lignes: serde_json::from_value(lignes)
                        .map_err(|e| donnee(format!("lignes de bon : {e}")))?,
                    emis_ms: l.try_get("emis_ms")?,
                    etat: match etat {
                        None => EtatBon::Recu,
                        Some(e) => EtatBon::depuis_code(&e)
                            .ok_or_else(|| donnee(format!("état de bon {e}")))?,
                    },
                })
            })
            .collect()
    }

    async fn bornes_planning(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<Vec<CommandeBornePlanning>, ErreurDepot> {
        let sql = format!(
            "SELECT c.commande_id::text AS commande_id, c.numero, c.table_code, c.lignes, \
             {} AS recue_ms, \
             (SELECT e.etat FROM borne.commande_etat e WHERE e.commande_id = c.commande_id \
              ORDER BY e.rang DESC LIMIT 1) AS etat \
             FROM borne.commande c \
             WHERE c.etablissement = $1 AND c.recue_le > $2::timestamptz - {FENETRE} \
             ORDER BY c.numero",
            ms_sql("c.recue_le")
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(maintenant.en_rfc3339())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|l| {
                let etat: String = l.try_get("etat")?;
                Ok(CommandeBornePlanning {
                    commande_id: l.try_get("commande_id")?,
                    numero: l.try_get("numero")?,
                    table: l.try_get("table_code")?,
                    lignes: lignes_sans_prix(l)?,
                    recue_ms: l.try_get("recue_ms")?,
                    etat: EtatCommandeTable::depuis_code(&etat)
                        .ok_or_else(|| donnee(format!("état de commande {etat}")))?,
                })
            })
            .collect()
    }

    async fn site_planning(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<Vec<CommandeSitePlanning>, ErreurDepot> {
        let sql = format!(
            "SELECT * FROM (SELECT c.commande_id::text AS commande_id, c.numero, c.site, \
               c.lignes, {} AS recue_ms, {} AS promise_ms, \
               (SELECT e.etat FROM web.commande_etat e WHERE e.commande_id = c.commande_id \
                ORDER BY e.rang DESC LIMIT 1) AS etat \
               FROM web.commande c \
               JOIN web.creneau_reservation r ON r.commande_id = c.commande_id \
               WHERE c.etablissement = $1 \
                 AND r.debut > $2::timestamptz - {FENETRE} \
                 AND r.debut < $2::timestamptz + {FENETRE}) s \
             WHERE s.etat IN ('PAYEE','PAYEE_A_RETIRER','EN_PREPARATION','PRETE','RETIREE', \
                              'ANNULEE') \
             ORDER BY s.numero",
            ms_sql("c.recue_le"),
            ms_sql("r.debut")
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(maintenant.en_rfc3339())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|l| {
                let etat: String = l.try_get("etat")?;
                Ok(CommandeSitePlanning {
                    commande_id: l.try_get("commande_id")?,
                    numero: l.try_get("numero")?,
                    site: l.try_get("site")?,
                    lignes: lignes_sans_prix(l)?,
                    recue_ms: l.try_get("recue_ms")?,
                    promise_ms: l.try_get("promise_ms")?,
                    etat: EtatCommandeWeb::depuis_code(&etat)
                        .ok_or_else(|| donnee(format!("état de commande {etat}")))?,
                })
            })
            .collect()
    }
}
