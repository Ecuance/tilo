// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Archivage fiscal côté registre (archivage.md § 4.2, § 11) : **lecture** des intervalles à
//! archiver et **inscription par ajout** des traces de l'archivage dans la chaîne `SRV-A`.
//!
//! - [`DepotPg::planifier_archive`] : couverture d'une archive d'exercice (`A`) par intervalles
//!   de séquences (AR § 4.2) : pour chaque source réelle, du `seq` suivant la couverture de
//!   l'archive d'exercice précédente (ou 1) au dernier enregistrement daté de l'exercice ; rang de
//!   la future archive (`num_doc` du type `ARCHIVE` de `SRV-A`, numérotation sans trou) ;
//! - [`DepotPg::lire_donnees_archive`] : enregistrements canoniques (jamais des projections),
//!   genèse ou état de reprise, trousseau et jeux de référentiel, dans un instantané
//!   `REPEATABLE READ` en lecture seule ;
//! - [`DepotPg::jet_archive`] : événements `ARCHIVE_DEMANDEE`, `ARCHIVE_DEPOSEE`,
//!   `ARCHIVE_VERIFIEE`, `ARCHIVE_ECHEC`… de la chaîne `SRV-A` (catalogue INA § 6.4.11) ;
//! - [`DepotPg::inscrire_archive`] : enregistrement `ARCHIVE` et son miroir JET `ARCHIVE`
//!   (`MIROIR_DE`) dans **une seule transaction** de `SRV-A`, tête verrouillée (INA § 5.5).
//!
//! Écarts provisoires (MVP) : pas de projection `fiscal.archive` ni de file
//! `technique.archive_tache` (AR § 11.1, § 12.4) — l'état se reconstruit depuis la chaîne
//! `SRV-A` ; la borne de fin d'une source est la date métier (ou d'horodatage) de ses
//! enregistrements, en attendant les clôtures d'exercice par source (CL D-CLO-08). Aucune
//! fonction de suppression ni de modification (CLAUDE.md règle 1).

use std::collections::BTreeMap;

use sqlx::Row;
use tilo_fiscal::archive::{ArchiveCanonV1, ArchivePrecedente};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, Niveau};
use tilo_fiscal::export::JeuExporte;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, RoleRef};
use tilo_fiscal::numerotation::{NatureSource, NumDoc, PolitiqueId, Seq, SourceId, TypeEnr};
use tilo_fiscal::referentiel::decoder_manifeste;
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::CleVerification;

use super::{
    ChaineServeur, DepotPg, ErreurDepot, charger_enregistrement, donnee, empreinte, scellement,
    vers_i64, vers_u64,
};

/// Codes JET que [`DepotPg::jet_archive`] accepte (chaîne `SRV-A`, AR § 11.3).
pub const CODES_ARCHIVAGE: [CodeJet; 6] = [
    CodeJet::ArchiveDemandee,
    CodeJet::ArchiveDeposee,
    CodeJet::ArchiveVerifiee,
    CodeJet::ArchiveEchec,
    CodeJet::ArchiveRetention,
    CodeJet::Rehorodatage,
];

fn archive(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Archive(detail.to_string())
}

/// Archive d'exercice précédente de la série, relue dans la chaîne `SRV-A`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveConnue {
    /// Référence citée par le manifeste suivant (AR § 8.3).
    pub reference: ArchivePrecedente,
    /// Dernière position couverte, par source.
    pub seq_fin: BTreeMap<SourceId, Seq>,
    /// Hash de sortie, par source.
    pub hash_sortie: BTreeMap<SourceId, Empreinte512>,
}

/// Source dont l'exercice n'est pas établi comme complet (AR § 4.2, contrôle de complétude).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceIncomplete {
    /// Source.
    pub source_id: SourceId,
    /// Motif, en français.
    pub motif: String,
}

/// Plan de couverture d'une archive d'exercice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanArchive {
    /// Intervalles `(source, seq_debut, seq_fin)`, triés par source.
    pub intervalles: Vec<(SourceId, Seq, Seq)>,
    /// Archive d'exercice précédente.
    pub precedente: Option<ArchiveConnue>,
    /// Rang de la future archive (`num_doc` du prochain enregistrement `ARCHIVE` de `SRV-A`).
    pub rang: NumDoc,
}

/// État de chaîne juste avant le premier enregistrement couvert (segment de reprise).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepriseArchive {
    /// Dernière position avant le segment.
    pub seq: Seq,
    /// Hash à cette position.
    pub hash: Empreinte512,
    /// Dernier `num_doc` et hash par type avant le segment.
    pub par_type: BTreeMap<TypeEnr, (NumDoc, Empreinte512)>,
    /// Rang de la politique du dernier enregistrement avant le segment.
    pub rang_politique: Option<u32>,
}

/// Source couverte et ses enregistrements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceArchivee {
    /// Source.
    pub source_id: SourceId,
    /// Libellé.
    pub libelle: String,
    /// Hash de genèse.
    pub genese: Empreinte512,
    /// Reprise si la couverture ne commence pas à `seq = 1`.
    pub reprise: Option<RepriseArchive>,
    /// Enregistrements `[seq_debut, seq_fin]` dans l'ordre des `seq`.
    pub enregistrements: Vec<EnregistrementScelle>,
    /// Pièces de contexte d'une couverture reprise (AR § 8.3 ; INV-CLO-02, INV-CLO-08,
    /// INV-CLO-11) : enregistrements **antérieurs** à `seq_debut`, déjà couverts par l'archive
    /// précédente, sans lesquels les clôtures du segment ne se recalculent pas : dernière clôture
    /// de chaque niveau, Z postérieurs à la dernière M, M postérieures à la dernière A, et
    /// enregistrements postérieurs au dernier Z. Hors couverture et hors Merkle ; chacune est
    /// vérifiée seule (hash, signatures) et n'est retenue que si une clôture signée du segment
    /// la cite par son hash. Vide si la couverture part de la genèse.
    pub contexte: Vec<EnregistrementScelle>,
}

/// Données lues pour une archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DonneesArchive {
    /// Sources couvertes, triées par identifiant.
    pub sources: Vec<SourceArchivee>,
    /// Clés publiques du registre (sources couvertes et `SRV-A`).
    pub cles: Vec<CleVerification>,
    /// Jeux de référentiel publiés.
    pub jeux: Vec<JeuExporte>,
}

impl DepotPg {
    /// Têtes de toutes les chaînes réelles (`fiscal.tete_chaine`), triées par source : matière
    /// de l'ancrage externe périodique (F-FIS-15). Le mode école n'est jamais ancré (règle 4).
    pub async fn tetes_chaines(&self) -> Result<Vec<(SourceId, Seq, Empreinte512)>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT source_id, dernier_seq, dernier_hash FROM fiscal.tete_chaine \
             WHERE dernier_seq > 0 ORDER BY source_id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut tetes = Vec::new();
        for l in lignes {
            let id: String = l.try_get("source_id")?;
            let source = SourceId::nouveau(&id).map_err(donnee)?;
            if source.mode() != tilo_fiscal::domaine::Mode::Reel {
                continue;
            }
            let seq: i64 = l.try_get("dernier_seq")?;
            let seq = Seq::depuis_lecture(vers_u64(seq)?).map_err(donnee)?;
            let hash: Vec<u8> = l.try_get("dernier_hash")?;
            tetes.push((source, seq, empreinte(&hash)?));
        }
        Ok(tetes)
    }

    /// Archive d'exercice (`A`) la plus récente de `SRV-A`, s'il en existe une.
    async fn archive_precedente(
        &self,
        srv_a: &SourceId,
    ) -> Result<Option<ArchiveConnue>, ErreurDepot> {
        let canons: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT canon FROM fiscal.enregistrement WHERE source_id = $1 AND type_enr = 'ARCHIVE' \
             ORDER BY seq",
        )
        .bind(srv_a.as_str())
        .fetch_all(&self.pool)
        .await?;
        let mut derniere = None;
        for c in canons {
            let a = ArchiveCanonV1::depuis_canon(&c).map_err(donnee)?;
            if a.nature == "A" {
                derniere = Some(ArchiveConnue {
                    reference: ArchivePrecedente {
                        nom: a.nom.clone(),
                        zip_sha512: a.zip_sha512,
                        manifeste_sha512: a.manifeste_sha512,
                    },
                    seq_fin: a
                        .couverture
                        .iter()
                        .map(|x| (x.source_id.clone(), x.seq_fin))
                        .collect(),
                    hash_sortie: a
                        .couverture
                        .iter()
                        .map(|x| (x.source_id.clone(), x.hash_sortie))
                        .collect(),
                });
            }
        }
        Ok(derniere)
    }

    /// Couverture de l'archive de l'exercice `[debut, fin]` (AR § 4.2). Refuse une source bloquée
    /// (fork non tranché, MS § 7.3) : l'archive attend, elle ne contourne jamais.
    pub async fn planifier_archive(
        &self,
        srv_a: &SourceId,
        (debut, fin): (DateMetier, DateMetier),
    ) -> Result<PlanArchive, ErreurDepot> {
        if srv_a.nature() != NatureSource::ServeurAssujetti || debut > fin {
            return Err(archive("plan : chaîne SRV-A et exercice valide exigés"));
        }
        let precedente = self.archive_precedente(srv_a).await?;
        let dernier: Option<i64> = sqlx::query_scalar(
            "SELECT dernier_num_doc FROM fiscal.tete_compteur WHERE source_id = $1 AND type_enr = 'ARCHIVE'",
        )
        .bind(srv_a.as_str())
        .fetch_optional(&self.pool)
        .await?;
        let rang = match dernier {
            None => NumDoc::PREMIER,
            Some(n) => NumDoc::depuis_lecture(vers_u64(n)?)
                .and_then(NumDoc::succ)
                .map_err(donnee)?,
        };
        let lignes = sqlx::query(
            "SELECT s.source_id, coalesce(t.bloquee, false) AS bloquee FROM fiscal.source s \
             LEFT JOIN fiscal.tete_chaine t USING (source_id) ORDER BY s.source_id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut intervalles = Vec::new();
        for l in lignes {
            let id: String = l.try_get("source_id")?;
            let source = SourceId::nouveau(&id).map_err(donnee)?;
            // Mode école : jamais dans une archive réelle (AR § 4.3, CLAUDE.md règle 4).
            if source.mode() != srv_a.mode() {
                continue;
            }
            let premier = match precedente.as_ref().and_then(|p| p.seq_fin.get(&source)) {
                Some(s) => s.succ().map_err(donnee)?,
                None => Seq::PREMIER,
            };
            let max: Option<i64> = sqlx::query_scalar(
                "SELECT max(seq) FROM fiscal.enregistrement WHERE source_id = $1 AND seq >= $2 \
                 AND coalesce(date_metier, (horodatage AT TIME ZONE 'UTC')::date) <= $3::date",
            )
            .bind(&id)
            .bind(vers_i64(premier.get())?)
            .bind(fin.en_texte())
            .fetch_one(&self.pool)
            .await?;
            let Some(max) = max else { continue };
            let bloquee: bool = l.try_get("bloquee")?;
            if bloquee {
                return Err(archive(format!(
                    "source {id} bloquée (fork ou anomalie non tranché) : archive refusée"
                )));
            }
            intervalles.push((
                source,
                premier,
                Seq::depuis_lecture(vers_u64(max)?).map_err(donnee)?,
            ));
        }
        if intervalles.is_empty() {
            return Err(archive("aucun enregistrement à archiver pour cet exercice"));
        }
        Ok(PlanArchive {
            intervalles,
            precedente,
            rang,
        })
    }

    /// Contrôle de complétude avant l'archive de l'exercice `[debut, fin]` (AR § 4.2, § 11.2
    /// étape 2) : postes et sites web enrôlés au plus tard à la fin de l'exercice, ou qui y ont
    /// écrit, dont le registre ne prouve pas que l'exercice est entièrement reçu et clos.
    ///
    /// Une chaîne est sans trou : tout enregistrement postérieur à `fin`, ou une clôture du
    /// dernier jour, prouve que ce qui précède a été reçu. Sinon le poste peut détenir des ventes
    /// non synchronisées. Une vente ou un mouvement d'espèces postérieur à la dernière clôture de
    /// l'intervalle n'est couvert par aucun Z. Une source remplacée (successeur enrôlé, JET
    /// `SOURCE_REMPLACEE`) ou dont la perte est constatée (`PERTE_DONNEES`) n'est plus attendue ;
    /// ses ventes non closes restent signalées.
    pub async fn sources_incompletes(
        &self,
        srv_a: &SourceId,
        (_, fin): (DateMetier, DateMetier),
    ) -> Result<Vec<SourceIncomplete>, ErreurDepot> {
        let precedente = self.archive_precedente(srv_a).await?;
        let sources: Vec<String> = sqlx::query_scalar(
            "SELECT source_id FROM fiscal.source WHERE nature IN ('POSTE', 'WEB') ORDER BY source_id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut incompletes = Vec::new();
        for id in sources {
            let source = SourceId::nouveau(&id).map_err(donnee)?;
            if source.mode() != srv_a.mode() {
                continue;
            }
            let premier = match precedente.as_ref().and_then(|p| p.seq_fin.get(&source)) {
                Some(s) => s.succ().map_err(donnee)?,
                None => Seq::PREMIER,
            };
            let l = sqlx::query(
                "WITH e AS (SELECT seq, type_enr, \
                   coalesce(date_metier, (horodatage AT TIME ZONE 'UTC')::date) AS jour \
                   FROM fiscal.enregistrement WHERE source_id = $1 AND seq >= $2) \
                 SELECT (SELECT (enrole_le AT TIME ZONE 'UTC')::date <= $3::date \
                           FROM fiscal.source WHERE source_id = $1) AS enrolee, \
                   EXISTS (SELECT 1 FROM e WHERE jour <= $3::date) AS active, \
                   EXISTS (SELECT 1 FROM e WHERE jour > $3::date \
                      OR (jour = $3::date AND type_enr = 'CLOTURE')) AS terminee, \
                   coalesce((SELECT max(seq) FROM e WHERE jour <= $3::date \
                      AND type_enr IN ('TICKET', 'MOUVEMENT_ESPECES')), 0) \
                   > coalesce((SELECT max(seq) FROM e WHERE jour <= $3::date \
                      AND type_enr = 'CLOTURE'), 0) AS ouverte",
            )
            .bind(&id)
            .bind(vers_i64(premier.get())?)
            .bind(fin.en_texte())
            .fetch_one(&self.pool)
            .await?;
            let drapeau = |n: &str| l.try_get::<bool, _>(n);
            let motif = if drapeau("ouverte")? {
                "ventes ou mouvements d'espèces sans clôture journalière (Z)"
            } else if (drapeau("enrolee")? || drapeau("active")?)
                && !drapeau("terminee")?
                && !self.source_retiree(&id).await?
            {
                "aucune donnée reçue au-delà de la fin de l'exercice : poste peut-être non synchronisé"
            } else {
                continue;
            };
            incompletes.push(SourceIncomplete {
                source_id: source,
                motif: motif.to_owned(),
            });
        }
        Ok(incompletes)
    }

    /// Source remplacée par un successeur, ou dont la perte est constatée au JET d'un serveur.
    async fn source_retiree(&self, id: &str) -> Result<bool, ErreurDepot> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM fiscal.source WHERE source_precedente = $1) \
             OR EXISTS (SELECT 1 FROM (SELECT convert_from(canon, 'UTF8')::jsonb AS c \
                  FROM fiscal.enregistrement WHERE type_enr = 'JET' AND source_id IN \
                  (SELECT source_id FROM fiscal.source \
                    WHERE nature IN ('SRV_ETAB', 'SRV_ASSUJETTI'))) j \
                WHERE (c ->> 'code' = 'PERTE_DONNEES' AND c #>> '{details,source}' = $1) \
                   OR (c ->> 'code' = 'SOURCE_REMPLACEE' AND c #>> '{details,ancienne}' = $1))",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Enregistrement `ARCHIVE` de `SRV-A` qui scelle le ZIP d'empreinte `zip_sha512`, s'il
    /// existe : seule une archive inscrite est publiée ou déposée (AR § 11.2 étape 6).
    pub async fn archive_inscrite(
        &self,
        srv_a: &SourceId,
        zip_sha512: Empreinte512,
    ) -> Result<Option<ArchiveCanonV1>, ErreurDepot> {
        let canons: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT canon FROM fiscal.enregistrement WHERE source_id = $1 AND type_enr = 'ARCHIVE' \
             ORDER BY seq",
        )
        .bind(srv_a.as_str())
        .fetch_all(&self.pool)
        .await?;
        for c in canons {
            let a = ArchiveCanonV1::depuis_canon(&c).map_err(donnee)?;
            if a.zip_sha512 == zip_sha512 {
                return Ok(Some(a));
            }
        }
        Ok(None)
    }

    /// Lit les enregistrements des intervalles (instantané cohérent, lecture seule).
    pub async fn lire_donnees_archive(
        &self,
        intervalles: &[(SourceId, Seq, Seq)],
    ) -> Result<DonneesArchive, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        let mut donnees = DonneesArchive::default();
        for (source, de, a) in intervalles {
            let id = source.as_str();
            let l =
                sqlx::query("SELECT libelle, genese_hash FROM fiscal.source WHERE source_id = $1")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            let libelle: String = l.try_get("libelle")?;
            let genese: Vec<u8> = l.try_get("genese_hash")?;
            let reprise = match de.get().checked_sub(1).filter(|p| *p > 0) {
                None => None,
                Some(p) => {
                    let avant = charger_enregistrement(&mut tx, id, vers_i64(p)?).await?;
                    let mut par_type = BTreeMap::new();
                    for x in sqlx::query(
                        "SELECT DISTINCT ON (type_enr) type_enr, num_doc, hash FROM fiscal.chaine_index \
                         WHERE source_id = $1 AND seq < $2 ORDER BY type_enr, seq DESC",
                    )
                    .bind(id)
                    .bind(vers_i64(de.get())?)
                    .fetch_all(&mut *tx)
                    .await?
                    {
                        let t: String = x.try_get("type_enr")?;
                        let n: i64 = x.try_get("num_doc")?;
                        let h: Vec<u8> = x.try_get("hash")?;
                        par_type.insert(
                            TypeEnr::nouveau(&t).map_err(donnee)?,
                            (NumDoc::depuis_lecture(vers_u64(n)?).map_err(donnee)?, empreinte(&h)?),
                        );
                    }
                    Some(RepriseArchive {
                        seq: avant.en_tete.seq,
                        hash: avant.hash,
                        par_type,
                        rang_politique: self
                            .politiques
                            .obtenir(&avant.en_tete.politique_id)
                            .map(tilo_fiscal::politique::PolitiqueVerification::rang),
                    })
                }
            };
            let mut enregistrements = Vec::new();
            let positions: Vec<i64> = sqlx::query_scalar(
                "SELECT seq FROM fiscal.enregistrement WHERE source_id = $1 AND seq BETWEEN $2 AND $3 \
                 ORDER BY seq",
            )
            .bind(id)
            .bind(vers_i64(de.get())?)
            .bind(vers_i64(a.get())?)
            .fetch_all(&mut *tx)
            .await?;
            let attendus = a.get().checked_sub(de.get()).and_then(|n| n.checked_add(1));
            if u64::try_from(positions.len()).ok() != attendus {
                return Err(archive(format!(
                    "{id} : intervalle [{de}, {a}] incomplet en base (purge ?) : archive refusée"
                )));
            }
            for seq in positions {
                enregistrements.push(charger_enregistrement(&mut tx, id, seq).await?);
            }
            let contexte = if reprise.is_some() {
                lire_contexte(&mut tx, id, de.get()).await?
            } else {
                Vec::new()
            };
            donnees.sources.push(SourceArchivee {
                source_id: source.clone(),
                libelle,
                genese: empreinte(&genese)?,
                reprise,
                enregistrements,
                contexte,
            });
        }
        for l in
            sqlx::query("SELECT alg_id, spki_der, source_id FROM fiscal.cle_source ORDER BY key_id")
                .fetch_all(&mut *tx)
                .await?
        {
            let alg: i32 = l.try_get("alg_id")?;
            let spki: Vec<u8> = l.try_get("spki_der")?;
            let source: String = l.try_get("source_id")?;
            let source = SourceId::nouveau(&source).map_err(donnee)?;
            let utile = source.nature() == NatureSource::ServeurAssujetti
                || intervalles.iter().any(|(s, _, _)| *s == source);
            if utile {
                donnees.cles.push(CleVerification::nouvelle(
                    AlgId::depuis_code(
                        u16::try_from(alg).map_err(|_| donnee("alg_id hors plage"))?,
                    ),
                    spki,
                    Some(source),
                ));
            }
        }
        for l in sqlx::query(
            "SELECT DISTINCT ON (jeu_hash) jeu_hash, manifeste FROM referentiel.jeu ORDER BY jeu_hash, jet_seq",
        )
        .fetch_all(&mut *tx)
        .await?
        {
            let h: Vec<u8> = l.try_get("jeu_hash")?;
            let manifeste: Vec<u8> = l.try_get("manifeste")?;
            let mut versions = BTreeMap::new();
            for m in decoder_manifeste(&manifeste).map_err(donnee)? {
                let canon: Option<Vec<u8>> = sqlx::query_scalar(
                    "SELECT canon FROM referentiel.version_canon \
                     WHERE domaine = $1 AND objet_id = $2 AND version = $3",
                )
                .bind(&m.domaine)
                .bind(&m.objet_id)
                .bind(i32::try_from(m.version).map_err(donnee)?)
                .fetch_optional(&mut *tx)
                .await?;
                let Some(c) = canon else {
                    return Err(archive(format!(
                        "référentiel incomplet : {}/{} v{} cité par le jeu {} mais absent du registre",
                        m.domaine,
                        m.objet_id,
                        m.version,
                        empreinte(&h)?.en_hex()
                    )));
                };
                versions.insert((m.domaine, m.objet_id, m.version), c);
            }
            donnees.jeux.push(JeuExporte {
                jeu_hash: empreinte(&h)?,
                manifeste,
                versions,
            });
        }
        tx.commit().await?;
        Ok(donnees)
    }

    /// Inscrit un événement de la procédure d'archivage dans la chaîne `SRV-A` (une transaction,
    /// tête verrouillée). Si le JET ne peut pas être scellé, l'étape n'a pas lieu (TECH-JET-02).
    pub async fn jet_archive(
        &self,
        serveur: &ChaineServeur,
        code: CodeJet,
        horodatage: Horodatage,
        details: Vec<(&str, ValeurCanonique)>,
    ) -> Result<EnregistrementScelle, ErreurDepot> {
        if !CODES_ARCHIVAGE.contains(&code) {
            return Err(archive(format!(
                "code JET {} hors procédure d'archivage",
                code.nom()
            )));
        }
        if serveur.source_id.nature() != NatureSource::ServeurAssujetti {
            return Err(archive("les événements d'archivage appartiennent à SRV-A"));
        }
        let evenement = serveur.evenement(code, horodatage, details)?;
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        tx.commit().await?;
        Ok(enr)
    }

    /// Inscrit l'enregistrement `ARCHIVE` et son miroir JET `ARCHIVE` (`MIROIR_DE`, INA § 6.3)
    /// dans une seule transaction de `SRV-A` (AR § 11.2 étape 6). Le rang de l'archive doit être
    /// le prochain `num_doc` du type `ARCHIVE` (numérotation sans trou, AR § 6.1).
    pub async fn inscrire_archive(
        &self,
        serveur: &ChaineServeur,
        archive_canon: &ArchiveCanonV1,
        rang: NumDoc,
    ) -> Result<(EnregistrementScelle, EnregistrementScelle), ErreurDepot> {
        if serveur.source_id.nature() != NatureSource::ServeurAssujetti {
            return Err(archive("l'enregistrement ARCHIVE appartient à SRV-A"));
        }
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let (prochain, _) = etat.prochain_num_doc(&TypeEnr::ARCHIVE).map_err(donnee)?;
        if prochain != rang {
            return Err(archive(format!(
                "rang d'archive {rang} différent du prochain num_doc ARCHIVE {prochain} : archive à régénérer sous un nouveau nom"
            )));
        }
        let enr = archive_canon
            .sceller(&etat, &serveur.politique, &serveur.signataires())
            .map_err(scellement)?;
        self.ajouter_serveur(&mut tx, serveur, &mut etat, &enr)
            .await?;
        let miroir = serveur
            .evenement(
                CodeJet::Archive,
                archive_canon.horodatage,
                vec![
                    ("nom", ValeurCanonique::chaine(&archive_canon.nom)),
                    ("nature", ValeurCanonique::chaine(&archive_canon.nature)),
                    (
                        "zip_sha512",
                        ValeurCanonique::chaine(&archive_canon.zip_sha512.en_hex()),
                    ),
                    (
                        "manifeste_sha512",
                        ValeurCanonique::chaine(&archive_canon.manifeste_sha512.en_hex()),
                    ),
                ],
            )?
            .avec_ref(enr.reference(), RoleRef::MiroirDe);
        let jet = self
            .jet_serveur(&mut tx, serveur, &mut etat, &miroir)
            .await?;
        tx.commit().await?;
        tracing::info!(nom = %archive_canon.nom, "archive inscrite dans SRV-A");
        Ok((enr, jet))
    }
}

/// Source de la chaîne serveur (`SRV-A` pour l'archivage).
#[must_use]
pub fn source_serveur(serveur: &ChaineServeur) -> &SourceId {
    &serveur.source_id
}

/// SIREN de l'assujetti de la chaîne serveur (nom et manifeste de l'archive).
#[must_use]
pub fn siren_serveur(serveur: &ChaineServeur) -> &tilo_fiscal::numerotation::Siren {
    &serveur.siren
}

/// Politique de scellement d'une chaîne serveur (pour le manifeste).
#[must_use]
pub fn politique_serveur(serveur: &ChaineServeur) -> PolitiqueId {
    serveur.politique.id().clone()
}

/// Signataires de la chaîne serveur (scellement du manifeste et du ZIP par les clés `SRV-A`).
#[must_use]
pub fn signataires_serveur(
    serveur: &ChaineServeur,
) -> [&dyn tilo_fiscal::signature::Signataire; 2] {
    serveur.signataires()
}

/// Pièces de contexte d'une couverture reprise à `de` (voir [`SourceArchivee::contexte`]) :
/// parcours des clôtures antérieures de la plus récente à la plus ancienne, arrêté dès qu'une
/// clôture de chaque niveau a été vue ; puis enregistrements postérieurs au dernier Z (période
/// ouverte au début du segment). Une source sans clôture (chaîne serveur) n'a pas de contexte.
async fn lire_contexte(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
    de: u64,
) -> Result<Vec<EnregistrementScelle>, ErreurDepot> {
    let de_i = vers_i64(de)?;
    let clotures: Vec<i64> = sqlx::query_scalar(
        "SELECT seq FROM fiscal.enregistrement WHERE source_id = $1 AND type_enr = 'CLOTURE' \
         AND seq < $2 ORDER BY seq DESC",
    )
    .bind(id)
    .bind(de_i)
    .fetch_all(&mut **tx)
    .await?;
    let mut retenus: BTreeMap<u64, EnregistrementScelle> = BTreeMap::new();
    let (mut vu_j, mut vu_m, mut vu_a) = (false, false, false);
    let mut dernier_z: Option<u64> = None;
    for seq in clotures {
        if vu_j && vu_m && vu_a {
            break;
        }
        let e = charger_enregistrement(tx, id, seq).await?;
        let c = ClotureScellee::depuis_enregistrement(&e).map_err(donnee)?;
        let garder = match c.cloture.niveau {
            Niveau::J => {
                let g = !vu_j || !vu_m;
                if dernier_z.is_none() {
                    dernier_z = Some(e.en_tete.seq.get());
                }
                vu_j = true;
                g
            }
            Niveau::M => {
                let g = !vu_m || !vu_a;
                vu_m = true;
                g
            }
            Niveau::A => {
                let g = !vu_a;
                vu_a = true;
                g
            }
        };
        if garder {
            retenus.insert(e.en_tete.seq.get(), e);
        }
    }
    // Période ouverte : depuis le dernier Z, ou depuis la genèse si la source clôt plus tard.
    let debut_ouvert = match dernier_z {
        Some(z) => Some(z),
        None => {
            let clot_plus_tard: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM fiscal.enregistrement WHERE source_id = $1 \
                 AND type_enr = 'CLOTURE' AND seq >= $2)",
            )
            .bind(id)
            .bind(de_i)
            .fetch_one(&mut **tx)
            .await?;
            clot_plus_tard.then_some(0)
        }
    };
    if let Some(apres) = debut_ouvert {
        let ouverts: Vec<i64> = sqlx::query_scalar(
            "SELECT seq FROM fiscal.enregistrement WHERE source_id = $1 AND seq > $2 AND seq < $3 \
             ORDER BY seq",
        )
        .bind(id)
        .bind(vers_i64(apres)?)
        .bind(de_i)
        .fetch_all(&mut **tx)
        .await?;
        for seq in ouverts {
            if let Some(s) = vers_u64(seq).ok().filter(|s| !retenus.contains_key(s)) {
                retenus.insert(s, charger_enregistrement(tx, id, seq).await?);
            }
        }
    }
    Ok(retenus.into_values().collect())
}
