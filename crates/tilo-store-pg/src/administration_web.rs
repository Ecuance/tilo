// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Administration d'un site de vente (F-WEB-01 à F-WEB-04, migration 0016) : ce que le back-office
//! lit et demande.
//!
//! Une vente payée en ligne s'annule en deux temps : le back-office, qui n'a pas les clés du site,
//! inscrit une **demande** (auteur, motif) ; le serveur demande le remboursement au prestataire
//! puis scelle le ticket d'annulation, inverse exact de la vente (LEG-INALT-02). Une commande à
//! payer au retrait n'a rien de scellé : elle s'annule aussitôt. Aucun ticket n'est modifié.

use sqlx::Row;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::jet::RefOperateur;
use tilo_fiscal::temps::Horodatage;

use crate::suivi_web::SuiteAlerte;
use crate::vente_en_ligne::{
    CommandeWeb, DefinitionSite, EtatCommandeWeb, ModePaiementWeb, RegleCreneau,
    SELECTION_COMMANDE, SiteWeb, ajouter_etat, commande_depuis, commande_verrouillee, horodatage,
    refus, utc,
};
use crate::{DepotPg, ErreurDepot, donnee, vers_u64};

/// Motifs de correction (INA § 4.3 règle 6, liste fermée).
pub const MOTIFS_CORRECTION: [&str; 7] = [
    "ERREUR_SAISIE",
    "ERREUR_MOYEN_PAIEMENT",
    "RETOUR_CLIENT",
    "PRODUIT_DEFECTUEUX",
    "GESTE_COMMERCIAL",
    "ANNULATION_CLIENT",
    "AUTRE",
];

/// Commandes traitées au plus par une passe.
const PASSE_MAX: i64 = 500;

/// Demande d'annulation, telle que saisie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeAnnulation {
    /// Code de [`MOTIFS_CORRECTION`].
    pub motif_code: String,
    /// Texte du motif (obligatoire, 200 caractères au plus).
    pub motif: String,
}

/// Issue d'une demande d'annulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueDemande {
    /// Commande annulée (sans vente à défaire, ou déjà annulée).
    Annulee,
    /// Remboursement et ticket d'annulation à venir, par le serveur.
    EnCours,
}

/// Demande d'annulation d'une vente en ligne qui attend son exécution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnulationAExecuter {
    /// Commande.
    pub commande_id: String,
    /// Paiement accepté de la vente. Plusieurs : un second paiement attend son alerte.
    pub debits: Vec<String>,
    /// Rang : le remboursement est `<paiement>-R<rang>`.
    pub rang: i32,
    /// Motif.
    pub demande: DemandeAnnulation,
    /// Auteur réel, inscrit au ticket d'annulation.
    pub auteur: RefOperateur,
}

/// État inscrit d'une commande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EtatInscrit {
    /// État.
    pub etat: EtatCommandeWeb,
    /// Instant.
    pub horodatage: Horodatage,
    /// Auteur (compte, poste ou site).
    pub acteur: String,
    /// Motif.
    pub motif: Option<String>,
}

/// Phase scellée d'un paiement ou d'un remboursement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhasePaiement {
    /// Transaction du prestataire.
    pub transaction_id: String,
    /// `DEBIT` ou `REMBOURSEMENT`.
    pub sens: String,
    /// Phase.
    pub phase: String,
    /// Montant (centimes).
    pub montant: i64,
    /// Instant.
    pub horodatage: Horodatage,
}

/// Demande d'annulation inscrite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeInscrite {
    /// Motif.
    pub demande: DemandeAnnulation,
    /// Auteur.
    pub auteur: String,
    /// Instant.
    pub horodatage: Horodatage,
    /// Remboursement refusé : une nouvelle demande est possible.
    pub refusee: bool,
}

/// Historique d'une commande.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SuiviCommandeWeb {
    /// États, dans l'ordre.
    pub etats: Vec<EtatInscrit>,
    /// Paiements et remboursements, dans l'ordre.
    pub paiements: Vec<PhasePaiement>,
    /// Demandes d'annulation, dans l'ordre.
    pub demandes: Vec<DemandeInscrite>,
    /// Poste qui a réservé l'encaissement.
    pub reservee_par: Option<String>,
}

/// Commandes listées.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FiltreCommandes {
    /// Toutes.
    Toutes,
    /// Ni retirées, ni expirées, ni annulées.
    EnCours,
    /// Retirées, expirées ou annulées.
    Closes,
}

/// Demande `d` refusée par le prestataire : son remboursement est scellé en échec.
const REFUSEE: &str = "EXISTS (SELECT 1 FROM web.paiement p JOIN web.paiement i \
     ON i.commande_id = p.commande_id AND i.sens = 'DEBIT' AND i.phase = 'ACCEPTEE' \
       AND p.transaction_id = i.transaction_id || '-R' || d.rang \
     WHERE p.commande_id = d.commande_id AND p.phase IN ('REFUSEE','ANNULEE','ABANDONNEE') \
       AND NOT EXISTS (SELECT 1 FROM web.alerte a WHERE a.nature = 'PAIEMENT_EN_DOUBLE' \
                       AND a.reference = i.transaction_id))";

fn controler(d: &DemandeAnnulation) -> Result<&str, ErreurDepot> {
    if !MOTIFS_CORRECTION.contains(&d.motif_code.as_str()) {
        return Err(refus(format!(
            "motif {} inconnu ({})",
            d.motif_code,
            MOTIFS_CORRECTION.join(", ")
        )));
    }
    let motif = d.motif.trim();
    if motif.is_empty() || motif.chars().count() > 200 {
        return Err(refus("motif obligatoire, 200 caractères au plus"));
    }
    Ok(motif)
}

/// Refuse si une annulation est en cours : la marchandise ne se remet pas pendant le remboursement.
pub(crate) async fn exiger_sans_annulation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    commande: &CommandeWeb,
) -> Result<(), ErreurDepot> {
    if annulation_en_cours(tx, &commande.commande_id).await? {
        return Err(refus(format!(
            "commande n° {} en cours d'annulation",
            commande.numero
        )));
    }
    Ok(())
}

async fn annulation_en_cours(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    commande_id: &str,
) -> Result<bool, ErreurDepot> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM web.annulation_demande d \
         WHERE d.commande_id = $1::uuid AND NOT {REFUSEE})"
    )))
    .bind(commande_id)
    .fetch_one(&mut **tx)
    .await?)
}

impl DepotPg {
    /// Version courante de chaque site, par code.
    pub async fn sites_web(&self) -> Result<Vec<SiteWeb>, ErreurDepot> {
        let mut sites = Vec::new();
        for l in sqlx::query(
            "SELECT DISTINCT ON (site) site, version, etablissement, libelle, actif, jet_seq \
             FROM web.site ORDER BY site, version DESC",
        )
        .fetch_all(&self.pool)
        .await?
        {
            let (site, version): (String, i32) = (l.try_get("site")?, l.try_get("version")?);
            let creneaux = sqlx::query_as::<_, (i16, i32, i32, i32, i32, i32)>(
                "SELECT jour_semaine, debut_min, fin_min, duree_min, capacite, delai_min \
                 FROM web.creneau_regle WHERE site = $1 AND version = $2 ORDER BY rang",
            )
            .bind(&site)
            .bind(version)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|(jour, debut, fin, duree, capacite, delai)| {
                let min = |v: i32| u16::try_from(v).map_err(donnee);
                Ok(RegleCreneau {
                    jour_semaine: u8::try_from(jour).map_err(donnee)?,
                    debut_min: min(debut)?,
                    fin_min: min(fin)?,
                    duree_min: min(duree)?,
                    capacite: min(capacite)?,
                    delai_min: min(delai)?,
                })
            })
            .collect::<Result<_, ErreurDepot>>()?;
            sites.push(SiteWeb {
                definition: DefinitionSite {
                    site,
                    etablissement: l.try_get("etablissement")?,
                    libelle: l.try_get("libelle")?,
                    actif: l.try_get("actif")?,
                    creneaux,
                },
                version: u32::try_from(version).map_err(donnee)?,
                jet_seq: vers_u64(l.try_get("jet_seq")?)?,
            });
        }
        Ok(sites)
    }

    /// Commandes d'un site, de la plus récente à la plus ancienne.
    pub async fn commandes_web_page(
        &self,
        site: &str,
        filtre: FiltreCommandes,
        decalage: u32,
        limite: u32,
    ) -> Result<Vec<CommandeWeb>, ErreurDepot> {
        let filtre = match filtre {
            FiltreCommandes::Toutes => "TRUE",
            FiltreCommandes::EnCours => "s.etat NOT IN ('RETIREE','EXPIREE','ANNULEE')",
            FiltreCommandes::Closes => "s.etat IN ('RETIREE','EXPIREE','ANNULEE')",
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT * FROM ({SELECTION_COMMANDE} WHERE c.site = $1) s WHERE {filtre} \
             ORDER BY s.numero DESC OFFSET $2 LIMIT $3"
        )))
        .bind(site)
        .bind(i64::from(decalage))
        .bind(i64::from(limite))
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(commande_depuis)
        .collect()
    }

    /// Historique d'une commande : états, paiements, demandes d'annulation, réservation.
    pub async fn suivi_commande_web(
        &self,
        commande_id: &str,
    ) -> Result<SuiviCommandeWeb, ErreurDepot> {
        let etats = sqlx::query(concat!(
            "SELECT etat, acteur, motif, ",
            utc!("horodatage"),
            " AS quand FROM web.commande_etat WHERE commande_id = $1::uuid ORDER BY rang"
        ))
        .bind(commande_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|l| {
            let etat: String = l.try_get("etat")?;
            Ok(EtatInscrit {
                etat: EtatCommandeWeb::depuis_code(&etat)
                    .ok_or_else(|| donnee(format!("état de commande inconnu : {etat}")))?,
                horodatage: horodatage(l, "quand")?,
                acteur: l.try_get("acteur")?,
                motif: l.try_get("motif")?,
            })
        })
        .collect::<Result<_, ErreurDepot>>()?;
        let paiements = sqlx::query(concat!(
            "SELECT transaction_id, sens, phase, montant, ",
            utc!("horodatage"),
            " AS quand FROM web.paiement WHERE commande_id = $1::uuid ORDER BY source_id, seq"
        ))
        .bind(commande_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|l| {
            Ok(PhasePaiement {
                transaction_id: l.try_get("transaction_id")?,
                sens: l.try_get("sens")?,
                phase: l.try_get("phase")?,
                montant: l.try_get("montant")?,
                horodatage: horodatage(l, "quand")?,
            })
        })
        .collect::<Result<_, ErreurDepot>>()?;
        let demandes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT d.motif_code, d.motif, d.auteur_libelle, {} AS quand, {REFUSEE} AS refusee \
             FROM web.annulation_demande d WHERE d.commande_id = $1::uuid ORDER BY d.rang",
            utc!("d.horodatage")
        )))
        .bind(commande_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|l| {
            Ok(DemandeInscrite {
                demande: DemandeAnnulation {
                    motif_code: l.try_get("motif_code")?,
                    motif: l.try_get("motif")?,
                },
                auteur: l.try_get("auteur_libelle")?,
                horodatage: horodatage(l, "quand")?,
                refusee: l.try_get("refusee")?,
            })
        })
        .collect::<Result<_, ErreurDepot>>()?;
        let reservation: Option<(String, String)> = sqlx::query_as(
            "SELECT nature, poste FROM web.retrait_reservation WHERE commande_id = $1::uuid \
             ORDER BY rang DESC LIMIT 1",
        )
        .bind(commande_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(SuiviCommandeWeb {
            etats,
            paiements,
            demandes,
            reservee_par: reservation.and_then(|(n, poste)| (n == "RESERVEE").then_some(poste)),
        })
    }

    /// Annule une commande à payer au retrait, ou inscrit la demande d'annulation d'une vente en
    /// ligne. Une demande déjà en cours est rendue sans écriture ; `None` : commande inconnue de
    /// ce site.
    pub async fn demander_annulation_web(
        &self,
        site: &str,
        commande_id: &str,
        demande: &DemandeAnnulation,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<Option<IssueDemande>, ErreurDepot> {
        let motif = controler(demande)?;
        let mut tx = self.pool.begin().await?;
        let Some(c) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.site == site)
        else {
            return Ok(None);
        };
        if c.etat == EtatCommandeWeb::Annulee {
            return Ok(Some(IssueDemande::Annulee));
        }
        if c.mode == ModePaiementWeb::AuRetrait {
            if c.ticket.is_some() {
                return Err(refus(format!(
                    "commande n° {} encaissée par un poste : la vente s'y annule",
                    c.numero
                )));
            }
            crate::retrait_web::exiger_non_reservee(&mut tx, &c).await?;
            ajouter_etat(
                &mut tx,
                &c,
                EtatCommandeWeb::Annulee,
                &auteur.libelle(),
                Some(motif),
                None,
                maintenant,
            )
            .await?;
            tx.commit().await?;
            return Ok(Some(IssueDemande::Annulee));
        }
        if c.ticket.is_none() {
            return Err(refus(format!(
                "commande n° {} non payée : elle expire d'elle-même",
                c.numero
            )));
        }
        if annulation_en_cours(&mut tx, commande_id).await? {
            return Ok(Some(IssueDemande::EnCours));
        }
        sqlx::query(
            "INSERT INTO web.annulation_demande (commande_id, rang, motif_code, motif, auteur, \
             auteur_libelle, horodatage) \
             SELECT $1::uuid, coalesce(max(rang), 0) + 1, $2, $3, $4, $5, $6::timestamptz \
             FROM web.annulation_demande WHERE commande_id = $1::uuid",
        )
        .bind(commande_id)
        .bind(&demande.motif_code)
        .bind(motif)
        .bind(&auteur.compte)
        .bind(auteur.libelle())
        .bind(maintenant.en_rfc3339())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(
            site,
            commande = commande_id,
            "annulation d'une vente en ligne demandée"
        );
        Ok(Some(IssueDemande::EnCours))
    }

    /// Demandes d'annulation d'un site à exécuter, des plus anciennes aux plus récentes.
    pub async fn annulations_web_a_executer(
        &self,
        site: &str,
    ) -> Result<Vec<AnnulationAExecuter>, ErreurDepot> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT d.commande_id::text AS commande_id, d.rang, d.motif_code, d.motif, d.auteur, \
               d.auteur_libelle, \
               ARRAY(SELECT i.transaction_id FROM web.paiement i \
                 WHERE i.commande_id = d.commande_id AND i.sens = 'DEBIT' \
                   AND i.phase = 'ACCEPTEE' \
                   AND NOT EXISTS (SELECT 1 FROM web.alerte a \
                     WHERE a.nature = 'PAIEMENT_EN_DOUBLE' AND a.reference = i.transaction_id) \
                 ORDER BY i.seq) AS debits \
             FROM web.annulation_demande d JOIN web.commande c USING (commande_id) \
             WHERE c.site = $1 AND NOT {REFUSEE} \
               AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                 WHERE e.commande_id = d.commande_id AND e.etat = 'ANNULEE') \
             ORDER BY d.horodatage, d.commande_id LIMIT {PASSE_MAX}"
        )))
        .bind(site)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|l| {
            Ok(AnnulationAExecuter {
                commande_id: l.try_get("commande_id")?,
                debits: l.try_get("debits")?,
                rang: l.try_get("rang")?,
                demande: DemandeAnnulation {
                    motif_code: l.try_get("motif_code")?,
                    motif: l.try_get("motif")?,
                },
                auteur: RefOperateur {
                    id: l.try_get("auteur")?,
                    nom_affiche: l.try_get("auteur_libelle")?,
                },
            })
        })
        .collect()
    }

    /// Clôt les commandes à payer au retrait que personne n'est venu chercher, `delai_min` minutes
    /// après la fin de la journée locale de leur créneau. Aucune écriture fiscale. Une commande
    /// réservée par un poste reste ouverte : il l'a peut-être vendue hors ligne ; un responsable
    /// lève d'abord sa réservation. Rend le nombre de commandes closes.
    pub async fn clore_retraits_oublies(
        &self,
        site: &str,
        delai_min: u32,
        maintenant: Horodatage,
    ) -> Result<u64, ErreurDepot> {
        let oubliees: Vec<String> = sqlx::query_scalar(
            // Les commandes encore ouvertes d'abord : l'historique clos n'est pas recalculé.
            "WITH ouvertes AS MATERIALIZED (SELECT c.* FROM web.commande c \
               WHERE c.site = $1 AND c.mode_paiement = 'AU_RETRAIT' \
                 AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                   WHERE e.commande_id = c.commande_id \
                     AND e.etat IN ('RETIREE','EXPIREE','ANNULEE'))) \
             SELECT c.commande_id::text FROM ouvertes c \
             JOIN web.creneau_reservation r USING (commande_id) \
             JOIN web.site s ON s.site = c.site AND s.version = c.site_version \
             WHERE (date_trunc('day', r.debut AT TIME ZONE s.fuseau) + interval '1 day') \
                   AT TIME ZONE s.fuseau + make_interval(mins => $2::integer) <= $3::timestamptz \
               AND (SELECT v.nature FROM web.retrait_reservation v \
                    WHERE v.commande_id = c.commande_id ORDER BY v.rang DESC LIMIT 1) \
                   IS DISTINCT FROM 'RESERVEE' \
             ORDER BY r.debut, c.numero LIMIT $4",
        )
        .bind(site)
        .bind(i32::try_from(delai_min).map_err(donnee)?)
        .bind(maintenant.en_rfc3339())
        .bind(PASSE_MAX)
        .fetch_all(&self.pool)
        .await?;
        let mut closes = 0_u64;
        for id in &oubliees {
            let r = self
                .changer_etat_commande_web(
                    site,
                    id,
                    EtatCommandeWeb::Annulee,
                    &format!("SITE:{site}"),
                    Some("Commande jamais retirée : close automatiquement"),
                    maintenant,
                )
                .await;
            match r {
                Ok(_) => closes = closes.saturating_add(1),
                // Réservée ou encaissée entre-temps, sous le verrou de la commande.
                Err(ErreurDepot::VenteEnLigne(motif)) => {
                    tracing::info!(site, commande = %id, motif, "commande non close");
                }
                Err(e) => return Err(e),
            }
        }
        Ok(closes)
    }

    /// Commandes d'un site dont l'annulation est demandée et pas encore faite : numéro par
    /// identifiant, et `true` si le remboursement de la dernière demande a été refusé.
    pub async fn annulations_web_ouvertes(
        &self,
        site: &str,
    ) -> Result<Vec<(String, i64, bool)>, ErreurDepot> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT c.commande_id::text, c.numero, {REFUSEE} \
             FROM web.annulation_demande d JOIN web.commande c USING (commande_id) \
             WHERE c.site = $1 \
               AND d.rang = (SELECT max(x.rang) FROM web.annulation_demande x \
                             WHERE x.commande_id = d.commande_id) \
               AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                 WHERE e.commande_id = d.commande_id AND e.etat = 'ANNULEE') \
             ORDER BY c.numero LIMIT {PASSE_MAX}"
        )))
        .bind(site)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Marque une alerte traitée, avec ce qui a été fait. Refusé tant que le serveur n'a pas
    /// l'issue de son remboursement : la marquer l'arrêterait. Sans effet si elle l'est déjà ;
    /// `false` : alerte inconnue de ce site.
    pub async fn traiter_alerte_web(
        &self,
        site: &str,
        alerte_id: i64,
        auteur: &AuteurAction,
        detail: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        let detail = detail.trim();
        if detail.is_empty() || detail.chars().count() > 200 {
            return Err(refus("suite donnée obligatoire, 200 caractères au plus"));
        }
        let en_attente: Option<bool> = sqlx::query_scalar(
            "SELECT a.nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE') \
               AND NOT EXISTS (SELECT 1 FROM web.alerte_suivi s WHERE s.alerte_id = a.alerte_id \
                 AND s.suite IN ('REMBOURSEE','REMBOURSEMENT_REFUSE','TRAITEE')) \
             FROM web.alerte a WHERE a.site = $1 AND a.alerte_id = $2",
        )
        .bind(site)
        .bind(alerte_id)
        .fetch_optional(&self.pool)
        .await?;
        match en_attente {
            None => return Ok(false),
            Some(true) => {
                return Err(refus(
                    "remboursement en cours : attendre la réponse du prestataire",
                ));
            }
            Some(false) => {}
        }
        self.suivre_alerte_web(
            alerte_id,
            SuiteAlerte::Traitee,
            &auteur.libelle(),
            Some(detail),
            maintenant,
        )
        .await?;
        Ok(true)
    }

    /// Version courante des textes d'un site ; 0 : jamais définis.
    pub async fn version_textes_site(&self, site: &str) -> Result<u32, ErreurDepot> {
        let v: i32 = sqlx::query_scalar(
            "SELECT coalesce(max(version), 0) FROM web.site_mentions WHERE site = $1",
        )
        .bind(site)
        .fetch_one(&self.pool)
        .await?;
        u32::try_from(v).map_err(donnee)
    }
}
