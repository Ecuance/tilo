// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation **en lecture seule** du registre serveur pour le back-office (ADR 0004 § 2) :
//! listes d'enregistrements par type (tickets, clôtures, JET), relecture d'un enregistrement
//! scellé avec contrôle de son empreinte, canons des tickets d'une période (tableau de bord),
//! versions du catalogue maître, canons d'un type sur une période (JET filtrable, archives :
//! F-FIS-04, F-BO-07) et état de synchronisation des sources (F-ADM-07, F-SYN-04).
//!
//! Aucune requête de ce module n'écrit : uniquement des `SELECT` (LEG-INALT-01, CLAUDE.md règle 1).
//! Les montants restent dans les canons ; leur interprétation est faite en Rust par
//! `tilo-fiscal` (TECH-JET-01), jamais par SQL ni par l'IHM.

use std::collections::BTreeMap;

use sqlx::Row;
use tilo_fiscal::chaine::{EnregistrementScelle, hash_enregistrement};
use tilo_fiscal::cloture::Agregats;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::impression::ImpressionCanonV1;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_referentiel::VersionScellee;

use crate::catalogue::lire_version;
use crate::{DepotPg, ErreurDepot, charger_enregistrement, donnee, vers_i64, vers_u64};

/// Nombre maximal de lignes renvoyées par une page de liste.
pub const LIMITE_MAX: u32 = 500;

/// Nombre maximal de canons relus par [`DepotPg::lister_canons`] (filtrage fait en Rust).
pub const LIMITE_BALAYAGE: u32 = 5_000;

/// Durée maximale d'une période agrégée par [`DepotPg::agreger_tickets`] (une année, bissextile
/// comprise). Au-delà, les clôtures signées font foi.
pub const JOURS_AGREGES_MAX: i32 = 366;

/// Tickets relus par page lors d'une agrégation.
const PAGE_TICKETS: i64 = 200;

/// Événements du JET de l'un des codes `$1`, source `$2`, journées `$3` à `$4`.
const FILTRE_CODES: &str = "type_enr = 'JET' AND fiscal.code_jet(canon) = ANY($1) \
     AND ($2::text IS NULL OR source_id = $2) \
     AND ($3::date IS NULL OR date_metier >= $3::date) \
     AND ($4::date IS NULL OR date_metier <= $4::date)";

fn noms(codes: &[CodeJet]) -> Vec<&'static str> {
    codes.iter().map(|c| c.nom()).collect()
}

/// Agrégats des tickets d'une période, par journée commerciale.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgregatsPeriode {
    /// Journées qui ont des tickets réels.
    pub jours: BTreeMap<DateMetier, Agregats>,
    /// Tickets de formation écartés (CLAUDE.md règle 4).
    pub nb_formation: u64,
}

/// Format SQL d'un instant UTC en RFC 3339 (millisecondes).
const FORMAT_INSTANT: &str = "YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"";

/// Critères de sélection des canons d'un type (bornes incluses ; `None` : pas de borne).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection<'a> {
    /// Source émettrice.
    pub source: Option<&'a str>,
    /// Première journée commerciale.
    pub du: Option<DateMetier>,
    /// Dernière journée commerciale.
    pub au: Option<DateMetier>,
}

/// Enregistrement d'une liste avec son canon (à décoder en Rust par `tilo-fiscal`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigneCanon {
    /// Colonnes d'en-tête.
    pub resume: ResumeEnregistrement,
    /// Canon tel que scellé.
    pub canon: Vec<u8>,
}

/// État d'une source (poste, site, chaîne serveur) vu par le serveur : tête de chaîne, blocage,
/// dernière réception. Le registre monotone `fiscal.tete_chaine` ne fait pas preuve (ADR 0002) :
/// c'est un indicateur de synchronisation, la preuve reste la chaîne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EtatSource {
    /// Source.
    pub source_id: String,
    /// Nature (`POSTE`, `WEB`, `SRV_ETAB`, `SRV_ASSUJETTI`, `FORMATION`).
    pub nature: String,
    /// Libellé.
    pub libelle: String,
    /// Enrôlement (RFC 3339).
    pub enrole_le: String,
    /// Dernière position acceptée (0 : chaîne vide).
    pub dernier_seq: u64,
    /// Source bloquée (fork, rollback, révocation : JET `SOURCE_BLOQUEE`).
    pub bloquee: bool,
    /// Motif du dernier blocage inscrit.
    pub motif_blocage: Option<String>,
    /// Dernière réception d'un enregistrement (RFC 3339).
    pub dernier_recu_le: Option<String>,
    /// Dernière réception, en millisecondes Unix (calcul du retard en Rust).
    pub dernier_recu_ms: Option<i64>,
    /// Dernier horodatage d'émission porté par un canon (RFC 3339).
    pub dernier_horodatage: Option<String>,
    /// Lots mis en quarantaine (fork, invalide).
    pub quarantaines: u64,
}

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

    /// Canons d'un type, du plus récent au plus ancien (comme [`DepotPg::lister_enregistrements`]),
    /// selon `selection` ; `limite` est bornée à [`LIMITE_BALAYAGE`]. Le filtrage sur le contenu
    /// (code JET, gravité…) est fait en Rust sur le canon décodé, jamais en SQL (TECH-JET-01).
    pub async fn lister_canons(
        &self,
        type_enr: &str,
        selection: &Selection<'_>,
        limite: u32,
        decalage: u32,
    ) -> Result<Vec<LigneCanon>, ErreurDepot> {
        let lignes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT source_id, seq, type_enr, num_doc, date_metier::text AS date_metier, \
             to_char(horodatage AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS horodatage, hash, canon \
             FROM fiscal.enregistrement \
             WHERE type_enr = $1 AND ($2::text IS NULL OR source_id = $2) \
             AND ($3::date IS NULL OR date_metier >= $3::date) \
             AND ($4::date IS NULL OR date_metier <= $4::date) \
             ORDER BY recu_le DESC, source_id, seq DESC LIMIT $5 OFFSET $6"
        )))
        .bind(type_enr)
        .bind(selection.source)
        .bind(selection.du.map(|d| d.en_texte()))
        .bind(selection.au.map(|d| d.en_texte()))
        .bind(i64::from(limite.min(LIMITE_BALAYAGE)))
        .bind(i64::from(decalage))
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                Ok(LigneCanon {
                    resume: resume(l)?,
                    canon: l.try_get("canon")?,
                })
            })
            .collect()
    }

    /// Nombre d'enregistrements d'un type selon `selection`.
    pub async fn compter_selection(
        &self,
        type_enr: &str,
        selection: &Selection<'_>,
    ) -> Result<u64, ErreurDepot> {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM fiscal.enregistrement \
             WHERE type_enr = $1 AND ($2::text IS NULL OR source_id = $2) \
             AND ($3::date IS NULL OR date_metier >= $3::date) \
             AND ($4::date IS NULL OR date_metier <= $4::date)",
        )
        .bind(type_enr)
        .bind(selection.source)
        .bind(selection.du.map(|d| d.en_texte()))
        .bind(selection.au.map(|d| d.en_texte()))
        .fetch_one(&self.pool)
        .await?;
        u64::try_from(n).map_err(|_| donnee("compte négatif"))
    }

    /// Événements du JET de l'un des `codes`, du plus récent au plus ancien, selon `selection`
    /// (F-BO-07, F-FIS-08). La base présélectionne par l'index `fiscal.code_jet` ; chaque canon est
    /// redécodé ici et son code comparé (TECH-JET-01). `limite` est bornée à [`LIMITE_BALAYAGE`] :
    /// comparer à [`DepotPg::compter_jets_par_code`] pour signaler une troncature.
    pub async fn lister_jets_par_code(
        &self,
        codes: &[CodeJet],
        selection: &Selection<'_>,
        limite: u32,
        decalage: u32,
    ) -> Result<Vec<LigneCanon>, ErreurDepot> {
        let lignes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT source_id, seq, type_enr, num_doc, date_metier::text AS date_metier, \
             to_char(horodatage AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS horodatage, hash, canon \
             FROM fiscal.enregistrement WHERE {FILTRE_CODES} \
             ORDER BY recu_le DESC, source_id, seq DESC LIMIT $5 OFFSET $6"
        )))
        .bind(noms(codes))
        .bind(selection.source)
        .bind(selection.du.map(DateMetier::en_texte))
        .bind(selection.au.map(DateMetier::en_texte))
        .bind(i64::from(limite.min(LIMITE_BALAYAGE)))
        .bind(i64::from(decalage))
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                let ligne = LigneCanon {
                    resume: resume(l)?,
                    canon: l.try_get("canon")?,
                };
                let code = EvenementJet::depuis_canon(&ligne.canon)
                    .map_err(donnee)?
                    .code;
                if codes.contains(&code) {
                    Ok(ligne)
                } else {
                    Err(donnee(format!(
                        "{} seq {} : code JET {} hors sélection (index à contrôler)",
                        ligne.resume.source_id,
                        ligne.resume.seq,
                        code.nom()
                    )))
                }
            })
            .collect()
    }

    /// Nombre d'événements du JET de l'un des `codes` selon `selection`.
    pub async fn compter_jets_par_code(
        &self,
        codes: &[CodeJet],
        selection: &Selection<'_>,
    ) -> Result<u64, ErreurDepot> {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM fiscal.enregistrement WHERE {FILTRE_CODES}"
        )))
        .bind(noms(codes))
        .bind(selection.source)
        .bind(selection.du.map(DateMetier::en_texte))
        .bind(selection.au.map(DateMetier::en_texte))
        .fetch_one(&self.pool)
        .await?;
        vers_u64(n)
    }

    /// Dernière clôture de chaque source (ou de `source` seule), triée par source : son grand total
    /// perpétuel est le courant, quel que soit son âge (LEG-CLOT-04). Une source sans clôture est
    /// absente.
    pub async fn dernieres_clotures(
        &self,
        source: Option<&str>,
    ) -> Result<Vec<LigneCanon>, ErreurDepot> {
        let lignes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT e.source_id, e.seq, e.type_enr, e.num_doc, e.date_metier::text AS date_metier, \
             to_char(e.horodatage AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS horodatage, e.hash, \
             e.canon FROM fiscal.tete_compteur t \
             JOIN fiscal.chaine_index c ON c.source_id = t.source_id AND c.type_enr = t.type_enr \
              AND c.num_doc = t.dernier_num_doc \
             JOIN fiscal.enregistrement e ON e.source_id = c.source_id AND e.seq = c.seq \
             WHERE t.type_enr = 'CLOTURE' AND ($1::text IS NULL OR t.source_id = $1) \
             ORDER BY e.source_id"
        )))
        .bind(source)
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                Ok(LigneCanon {
                    resume: resume(l)?,
                    canon: l.try_get("canon")?,
                })
            })
            .collect()
    }

    /// Tickets réels agrégés par journée commerciale, de `du` à `au` inclus
    /// ([`JOURS_AGREGES_MAX`] au plus), lus par pages : la mémoire ne dépend pas du nombre de
    /// tickets. Un ticket illisible est une erreur, jamais une omission.
    pub async fn agreger_tickets(
        &self,
        du: DateMetier,
        au: DateMetier,
    ) -> Result<AgregatsPeriode, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        let jours: i32 = sqlx::query_scalar("SELECT $2::date - $1::date + 1")
            .bind(du.en_texte())
            .bind(au.en_texte())
            .fetch_one(&mut *tx)
            .await?;
        if !(1..=JOURS_AGREGES_MAX).contains(&jours) {
            return Err(ErreurDepot::PeriodeRefusee(jours));
        }
        let mut periode = AgregatsPeriode::default();
        let mut jour = du;
        loop {
            let mut apres = (String::new(), 0_i64);
            loop {
                let page: Vec<(String, i64, Vec<u8>)> = sqlx::query_as(
                    "SELECT source_id, seq, canon FROM fiscal.enregistrement \
                     WHERE type_enr = 'TICKET' AND date_metier = $1::date \
                       AND (source_id, seq) > ($2, $3) ORDER BY source_id, seq LIMIT $4",
                )
                .bind(jour.en_texte())
                .bind(&apres.0)
                .bind(apres.1)
                .bind(PAGE_TICKETS)
                .fetch_all(&mut *tx)
                .await?;
                for (source, seq, canon) in &page {
                    let t = TicketCanonV1::depuis_canon(canon).map_err(|e| {
                        donnee(format!("{source} seq {seq} : ticket illisible : {e}"))
                    })?;
                    if t.mode == Mode::Formation {
                        periode.nb_formation = periode.nb_formation.saturating_add(1);
                        continue;
                    }
                    periode
                        .jours
                        .entry(t.date_metier)
                        .or_default()
                        .ajouter_ticket(&t)
                        .map_err(donnee)?;
                }
                let complete = i64::try_from(page.len()).map_err(donnee)? == PAGE_TICKETS;
                match page.into_iter().next_back() {
                    Some((source, seq, _)) if complete => apres = (source, seq),
                    _ => break,
                }
            }
            if jour >= au {
                break;
            }
            jour = jour.lendemain().map_err(donnee)?;
        }
        tx.commit().await?;
        Ok(periode)
    }

    /// Remises réussies (original et duplicatas, INA § 8) du ticket `seq` de `source`, comptées
    /// sans verrou de tête : une remise concurrente peut manquer. L'écriture d'une remise recompte
    /// sous verrou.
    pub async fn nombre_remises_ticket(&self, source: &str, seq: u64) -> Result<u32, ErreurDepot> {
        // Une remise suit toujours son ticket dans la chaîne.
        let canons: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT e.canon FROM fiscal.chaine_index c \
             JOIN fiscal.enregistrement e ON e.source_id = c.source_id AND e.seq = c.seq \
             WHERE c.source_id = $1 AND c.type_enr = 'IMPRESSION' AND c.seq > $2 \
               AND position(convert_to('\"seq\":' || $2, 'UTF8') IN e.canon) > 0 \
             ORDER BY c.seq",
        )
        .bind(source)
        .bind(vers_i64(seq)?)
        .fetch_all(&self.pool)
        .await?;
        let mut remises = 0_u32;
        for canon in &canons {
            let i = ImpressionCanonV1::depuis_canon(canon).map_err(donnee)?;
            if i.nature.est_remise()
                && i.type_document == TypeEnr::TICKET.as_str()
                && i.document.seq.get() == seq
            {
                remises = remises.saturating_add(1);
            }
        }
        Ok(remises)
    }

    /// État de synchronisation de toutes les sources enrôlées, triées par identifiant.
    pub async fn etats_sources(&self) -> Result<Vec<EtatSource>, ErreurDepot> {
        let lignes = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT s.source_id, s.nature, s.libelle, \
             to_char(s.enrole_le AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS enrole_le, \
             t.dernier_seq, t.bloquee, \
             (SELECT b.motif FROM fiscal.blocage_source b WHERE b.source_id = s.source_id \
              ORDER BY b.id DESC LIMIT 1) AS motif_blocage, \
             to_char(r.recu AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS recu, \
             (extract(epoch FROM r.recu) * 1000)::bigint AS recu_ms, \
             to_char(r.emis AT TIME ZONE 'UTC', '{FORMAT_INSTANT}') AS emis, \
             (SELECT count(*) FROM fiscal.quarantaine q WHERE q.source_id = s.source_id) AS quarantaines \
             FROM fiscal.source s JOIN fiscal.tete_chaine t ON t.source_id = s.source_id \
             LEFT JOIN (SELECT source_id, max(recu_le) AS recu, max(horodatage) AS emis \
                        FROM fiscal.enregistrement GROUP BY source_id) r ON r.source_id = s.source_id \
             ORDER BY s.source_id"
        )))
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                let dernier_seq: i64 = l.try_get("dernier_seq")?;
                let quarantaines: i64 = l.try_get("quarantaines")?;
                Ok(EtatSource {
                    source_id: l.try_get("source_id")?,
                    nature: l.try_get("nature")?,
                    libelle: l.try_get("libelle")?,
                    enrole_le: l.try_get("enrole_le")?,
                    dernier_seq: u64::try_from(dernier_seq).map_err(|_| donnee("seq négatif"))?,
                    bloquee: l.try_get("bloquee")?,
                    motif_blocage: l.try_get("motif_blocage")?,
                    dernier_recu_le: l.try_get("recu")?,
                    dernier_recu_ms: l.try_get("recu_ms")?,
                    dernier_horodatage: l.try_get("emis")?,
                    quarantaines: u64::try_from(quarantaines)
                        .map_err(|_| donnee("compte négatif"))?,
                })
            })
            .collect()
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
