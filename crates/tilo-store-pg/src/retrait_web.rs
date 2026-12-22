// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commandes du site remises au comptoir (F-WEB-03, D-FON-03 b) : file de l'établissement,
//! réservation exclusive par un poste, encaissement par son chemin de vente normal, remise.
//!
//! Une commande à payer au retrait n'est encaissée que par le poste qui l'a **réservée auprès du
//! serveur** : hors ligne, aucun poste n'obtient de réservation, et celui qui la détient peut
//! encaisser sans réseau. Le ticket est scellé dans la chaîne du poste ; la commande ne fait que le
//! citer. Un second ticket, possible seulement si un responsable a levé la réservation d'un poste
//! injoignable, n'est jamais perdu : il lève une alerte.

use sqlx::{Postgres, Transaction};
use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::temps::Horodatage;

use crate::suivi_web::{NatureAlerte, inscrire_alerte};
use crate::vente_en_ligne::{
    CommandeWeb, EtatCommandeWeb, ModePaiementWeb, SELECTION_COMMANDE, ajouter_etat,
    commande_depuis, commande_verrouillee, refus,
};
use crate::{DepotPg, ErreurDepot};

/// Commandes rendues au plus par la file.
const FILE_MAX: i64 = 500;

/// Commande à remettre au comptoir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retrait {
    /// Commande.
    pub commande: CommandeWeb,
    /// Poste qui a réservé l'encaissement.
    pub reservee_par: Option<String>,
}

/// Page de commandes à remettre.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileRetraits {
    /// Commandes.
    pub commandes: Vec<Retrait>,
    /// Vrai si d'autres commandes ne sont pas rendues : à signaler à l'écran.
    pub tronquee: bool,
}

/// Issue d'un encaissement au retrait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssueEncaissement {
    /// Commande remise, ticket cité.
    Encaissee(Box<CommandeWeb>),
    /// Déjà encaissée par ce ticket : une alerte est levée pour le second.
    DejaEncaissee(RefTicketDto),
}

async fn reservataire(
    tx: &mut Transaction<'_, Postgres>,
    commande_id: &str,
) -> Result<Option<String>, ErreurDepot> {
    let dernier: Option<(String, String)> = sqlx::query_as(
        "SELECT nature, poste FROM web.retrait_reservation WHERE commande_id = $1::uuid \
         ORDER BY rang DESC LIMIT 1",
    )
    .bind(commande_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(dernier.and_then(|(nature, poste)| (nature == "RESERVEE").then_some(poste)))
}

async fn inscrire_reservation(
    tx: &mut Transaction<'_, Postgres>,
    commande_id: &str,
    nature: &str,
    poste: &str,
    acteur: &str,
    maintenant: Horodatage,
) -> Result<(), ErreurDepot> {
    sqlx::query(
        "INSERT INTO web.retrait_reservation (commande_id, rang, nature, poste, acteur, horodatage) \
         SELECT $1::uuid, coalesce(max(rang), 0) + 1, $2, $3, $4, $5::timestamptz \
         FROM web.retrait_reservation WHERE commande_id = $1::uuid",
    )
    .bind(commande_id)
    .bind(nature)
    .bind(poste)
    .bind(acteur)
    .bind(maintenant.en_rfc3339())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Refuse une commande qui n'est pas à encaisser au comptoir.
fn exiger_a_encaisser(c: &CommandeWeb) -> Result<(), ErreurDepot> {
    if c.mode != ModePaiementWeb::AuRetrait {
        return Err(refus(format!(
            "commande n° {} payée en ligne : rien à encaisser",
            c.numero
        )));
    }
    if c.etat.est_close() {
        return Err(refus(format!(
            "commande n° {} déjà close ({})",
            c.numero,
            c.etat.code()
        )));
    }
    Ok(())
}

impl DepotPg {
    /// Commandes du site à remettre dans l'établissement (payées en ligne ou à encaisser), dont le
    /// créneau a commencé il y a moins de 24 heures ou est à venir, par créneau. Les plus anciennes
    /// sont rendues par [`DepotPg::retraits_anciens`] : elles ne chassent jamais celles du jour.
    pub async fn file_retraits(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<FileRetraits, ErreurDepot> {
        self.lire_retraits(
            etablissement,
            maintenant,
            "r.debut > $2::timestamptz - interval '24 hours'",
            "s.creneau_debut, s.numero",
        )
        .await
    }

    /// Commandes du site jamais remises, dont le créneau a commencé il y a 24 heures ou plus, de la
    /// plus récente à la plus ancienne. Rien ne les clôt d'office : une commande payée en ligne
    /// reste due au client, le personnel la remet ou l'annule.
    pub async fn retraits_anciens(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<FileRetraits, ErreurDepot> {
        self.lire_retraits(
            etablissement,
            maintenant,
            "r.debut <= $2::timestamptz - interval '24 hours' \
             AND c.commande_id = ANY (ARRAY(SELECT o.commande_id FROM web.commande o \
                   WHERE o.etablissement = $1 AND NOT EXISTS (SELECT 1 FROM web.commande_etat f \
                     WHERE f.commande_id = o.commande_id AND f.etat IN ('RETIREE','ANNULEE'))))",
            "s.creneau_debut DESC, s.numero DESC",
        )
        .await
    }

    async fn lire_retraits(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
        creneaux: &'static str,
        ordre: &'static str,
    ) -> Result<FileRetraits, ErreurDepot> {
        // Une ligne de plus que la page : elle dit que la file est tronquée.
        let lignes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT s.*, (SELECT CASE WHEN v.nature = 'RESERVEE' THEN v.poste END \
               FROM web.retrait_reservation v WHERE v.commande_id = s.commande_id::uuid \
               ORDER BY v.rang DESC LIMIT 1) AS reservee_par \
             FROM ({SELECTION_COMMANDE} \
               WHERE c.etablissement = $1 AND r.etablissement = $1 AND {creneaux}) s \
             WHERE s.etat IN ('PAYEE','PAYEE_A_RETIRER','EN_PREPARATION','PRETE') \
             ORDER BY {ordre} LIMIT {FILE_MAX} + 1"
        )))
        .bind(etablissement)
        .bind(maintenant.en_rfc3339())
        .fetch_all(&self.pool)
        .await?;
        let mut commandes = lignes
            .iter()
            .map(|l| {
                Ok(Retrait {
                    commande: commande_depuis(l)?,
                    reservee_par: sqlx::Row::try_get(l, "reservee_par")?,
                })
            })
            .collect::<Result<Vec<_>, ErreurDepot>>()?;
        let max = usize::try_from(FILE_MAX).map_err(crate::donnee)?;
        let tronquee = commandes.len() > max;
        commandes.truncate(max);
        Ok(FileRetraits {
            commandes,
            tronquee,
        })
    }

    /// Réserve l'encaissement d'une commande à un poste, et à lui seul ; renvoi du même poste
    /// accepté sans écriture. `None` : commande inconnue dans cet établissement.
    pub async fn reserver_retrait(
        &self,
        etablissement: &str,
        commande_id: &str,
        poste: &str,
        maintenant: Horodatage,
    ) -> Result<Option<Retrait>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let Some(commande) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.etablissement == etablissement)
        else {
            return Ok(None);
        };
        exiger_a_encaisser(&commande)?;
        match reservataire(&mut tx, commande_id).await? {
            Some(p) if p == poste => {}
            Some(autre) => {
                return Err(refus(format!(
                    "commande n° {} déjà réservée par le poste {autre}",
                    commande.numero
                )));
            }
            None => {
                inscrire_reservation(&mut tx, commande_id, "RESERVEE", poste, poste, maintenant)
                    .await?;
                tx.commit().await?;
            }
        }
        Ok(Some(Retrait {
            commande,
            reservee_par: Some(poste.to_owned()),
        }))
    }

    /// Lève la réservation de `poste`. `acteur` est ce poste, ou le responsable qui la lève pour
    /// un poste perdu. `false` : commande inconnue, ou non réservée par ce poste.
    pub async fn liberer_retrait(
        &self,
        etablissement: &str,
        commande_id: &str,
        poste: &str,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let connue = commande_verrouillee(&mut tx, commande_id)
            .await?
            .is_some_and(|c| c.etablissement == etablissement);
        if !connue || reservataire(&mut tx, commande_id).await?.as_deref() != Some(poste) {
            return Ok(false);
        }
        inscrire_reservation(&mut tx, commande_id, "LIBEREE", poste, acteur, maintenant).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Clôt une commande payée au retrait en citant le ticket scellé par le poste. Le même ticket
    /// est accepté sans écriture ; un autre, ou le ticket d'une commande close, lève une alerte.
    pub async fn encaisser_retrait(
        &self,
        etablissement: &str,
        commande_id: &str,
        ticket: &RefTicketDto,
        maintenant: Horodatage,
    ) -> Result<Option<IssueEncaissement>, ErreurDepot> {
        if ticket.numero.trim().is_empty()
            || ticket.seq == 0
            || Empreinte512::depuis_hex(&ticket.hash).is_err()
        {
            return Err(refus("référence de ticket invalide"));
        }
        let mut tx = self.pool.begin().await?;
        let Some(commande) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.etablissement == etablissement)
        else {
            return Ok(None);
        };
        if let Some(deja) = &commande.ticket
            && commande.mode == ModePaiementWeb::AuRetrait
        {
            if deja == ticket {
                return Ok(Some(IssueEncaissement::Encaissee(Box::new(commande))));
            }
            inscrire_alerte(
                &mut *tx,
                NatureAlerte::DoubleEncaissement,
                &commande,
                &ticket.numero,
                commande.total_ttc,
                maintenant,
            )
            .await?;
            tx.commit().await?;
            return Ok(Some(IssueEncaissement::DejaEncaissee(deja.clone())));
        }
        // Le poste a déjà scellé ce ticket : le refus laisse une trace à traiter.
        if let Err(e) = exiger_a_encaisser(&commande) {
            inscrire_alerte(
                &mut *tx,
                NatureAlerte::TicketSansCommande,
                &commande,
                &ticket.numero,
                commande.total_ttc,
                maintenant,
            )
            .await?;
            tx.commit().await?;
            return Err(e);
        }
        ajouter_etat(
            &mut tx,
            &commande,
            EtatCommandeWeb::Retiree,
            &ticket.source_id,
            None,
            Some(ticket),
            maintenant,
        )
        .await?;
        tx.commit().await?;
        Ok(self
            .commande_web(&commande.site, commande_id)
            .await?
            .map(|c| IssueEncaissement::Encaissee(Box::new(c))))
    }

    /// Remet au client une commande **payée en ligne**. `None` : commande inconnue dans cet
    /// établissement.
    pub async fn remettre_retrait(
        &self,
        etablissement: &str,
        commande_id: &str,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<Option<CommandeWeb>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let Some(commande) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.etablissement == etablissement)
        else {
            return Ok(None);
        };
        if commande.mode != ModePaiementWeb::EnLigne {
            return Err(refus(format!(
                "commande n° {} à encaisser avant la remise",
                commande.numero
            )));
        }
        if commande.etat != EtatCommandeWeb::Retiree {
            crate::administration_web::exiger_sans_annulation(&mut tx, &commande).await?;
            ajouter_etat(
                &mut tx,
                &commande,
                EtatCommandeWeb::Retiree,
                acteur,
                None,
                None,
                maintenant,
            )
            .await?;
            tx.commit().await?;
        }
        self.commande_web(&commande.site, commande_id).await
    }
}

/// Réservation en cours : l'annulation attend que le poste la rende.
pub(crate) async fn exiger_non_reservee(
    tx: &mut Transaction<'_, Postgres>,
    commande: &CommandeWeb,
) -> Result<(), ErreurDepot> {
    match reservataire(tx, &commande.commande_id).await? {
        None => Ok(()),
        Some(p) => Err(refus(format!(
            "commande n° {} en cours d'encaissement sur le poste {p}",
            commande.numero
        ))),
    }
}
