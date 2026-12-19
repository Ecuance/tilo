//! # tilo-store-pg — registre fiscal du serveur (PostgreSQL)
//!
//! Stockage **en ajout seul** du serveur Tilo (MS § 3.6, § 7.2 ; ADR 0002) :
//! - migrations embarquées (`migrations/`) : schéma `fiscal`, triggers d'ajout seul
//!   (LEG-INALT-01), registres monotones de tête et contrôle de contiguïté (INV-INALT-02/03) ;
//! - enrôlement d'une source (genèse calculée par `tilo-fiscal`, clés publiques) ;
//! - ingestion d'un lot : verrou de ligne de la tête (`SELECT … FOR UPDATE`), idempotence,
//!   refus des trous, détection des forks, **vérification complète par `tilo-fiscal`** (hash,
//!   chaînage, compteurs, politique, double signature vérifiée par deux implémentations), puis
//!   insertion. La base revérifie la contiguïté et la présence des deux signatures (défense en
//!   profondeur) : la preuve reste cryptographique (CLAUDE.md règle 2).
//!
//! Aucune fonction de modification ni de suppression n'existe, par construction.

use std::collections::BTreeMap;

use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Postgres, Row, Transaction};
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::{
    ContexteVerification, EnregistrementScelle, EtatChaine, ParametresGenese, genese,
    hash_enregistrement, verifier_chaine,
};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{NumDoc, PolitiqueId, Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::RegistrePolitiques;
use tilo_fiscal::signature::{
    AlgId, KeyId, Verificateur, VerificateurCroise, verificateurs_croises,
};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::{CleVerification, Trousseau};

/// Migrations embarquées (DDL du registre).
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Types d'enregistrement de classe `TRACE` (jamais purgés, MS § 3.6).
const TYPES_TRACE: [&str; 9] = [
    "JET",
    "CLOTURE",
    "LOT_INGESTION",
    "ANCRAGE",
    "ARCHIVE",
    "EXPORT",
    "POLITIQUE",
    "EREPORTING_LOT",
    "EINV_TRANSMISSION",
];

/// Erreurs techniques du dépôt (les refus fiscaux sont des [`ResultatLot`]).
#[derive(Debug, thiserror::Error)]
pub enum ErreurDepot {
    /// Erreur PostgreSQL ou de connexion.
    #[error("base de données : {0}")]
    Sql(#[from] sqlx::Error),
    /// Échec de migration.
    #[error("migration : {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// Donnée stockée illisible (intégrité à vérifier : JET `ANOMALIE_INTEGRITE`).
    #[error("donnée stockée incohérente : {0}")]
    Donnee(String),
    /// Demande d'enrôlement invalide.
    #[error("enrôlement refusé : {0}")]
    Enrolement(String),
}

fn donnee(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Donnee(detail.to_string())
}

fn vers_i64(valeur: u64) -> Result<i64, ErreurDepot> {
    i64::try_from(valeur).map_err(|_| donnee("compteur hors de la plage BIGINT"))
}

fn vers_u64(valeur: i64) -> Result<u64, ErreurDepot> {
    u64::try_from(valeur).map_err(|_| donnee("compteur négatif en base"))
}

fn empreinte(octets: &[u8]) -> Result<Empreinte512, ErreurDepot> {
    Empreinte512::depuis_tranche(octets).map_err(donnee)
}

/// Tête d'une chaîne telle que connue du serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tete {
    /// Source.
    pub source_id: SourceId,
    /// Dernière position acceptée (0 : chaîne vide).
    pub dernier_seq: u64,
    /// Hash de cette position (genèse si vide).
    pub dernier_hash: Empreinte512,
    /// Source bloquée.
    pub bloquee: bool,
}

/// Demande d'enrôlement d'une source. PROVISOIRE : sans PKI X.509 (D-STO-02, lot 2), les clés
/// publiques sont fournies directement par l'opérateur d'enrôlement.
#[derive(Clone, Debug)]
pub struct Enrolement {
    /// SIREN de l'assujetti.
    pub siren: Siren,
    /// Source à créer.
    pub source_id: SourceId,
    /// Libellé (ex. « Caisse 3 »).
    pub libelle: String,
    /// Clé ML-DSA-87 d'enrôlement (SPKI DER).
    pub spki_pq: Vec<u8>,
    /// Clé ECDSA P-384 d'enrôlement (SPKI DER).
    pub spki_cl: Vec<u8>,
    /// Source remplacée et sa dernière tête, pour une source successeur (MS § 5.5, § 7.5).
    pub source_precedente: Option<(SourceId, Empreinte512)>,
}

/// Issue fiscale de l'ingestion d'un lot (MS § 7.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultatLot {
    /// Lot ajouté (ou déjà présent à l'identique si `idempotent`).
    Accepte {
        /// Premier `seq` acquitté.
        de_seq: u64,
        /// Dernier `seq` acquitté.
        a_seq: u64,
        /// Hash de `a_seq`.
        tete_hash: Empreinte512,
        /// Aucun ajout : tout était déjà présent.
        idempotent: bool,
    },
    /// Trou : le serveur ne comble jamais un trou ; le poste renvoie à partir de `attendu`.
    Trou {
        /// Prochain `seq` attendu.
        attendu: u64,
    },
    /// Deux contenus pour un même `seq` : lot mis en quarantaine (MS § 7.3).
    Fork {
        /// Premier `seq` divergent.
        seq: u64,
    },
    /// Enregistrement invalide (hash, chaînage, signature, invariant) : lot mis en quarantaine.
    Invalide {
        /// `seq` en cause, s'il est connu.
        seq: Option<u64>,
        /// Description.
        motif: String,
        /// Invariant ou exigence (ex. `INV-INALT-01`).
        invariant: &'static str,
    },
    /// Source bloquée : intervention humaine.
    SourceBloquee,
    /// Source non enrôlée.
    SourceInconnue,
}

/// Dépôt PostgreSQL du registre fiscal.
pub struct DepotPg {
    pool: PgPool,
    politiques: RegistrePolitiques,
    verificateurs: Vec<VerificateurCroise>,
}

impl DepotPg {
    /// Ouvre un pool de connexions. Les politiques de vérification sont celles livrées avec la
    /// version (`RegistrePolitiques::par_defaut`) ; la table `fiscal.politique` viendra ensuite.
    pub async fn connecter(url: &str) -> Result<Self, ErreurDepot> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .connect(url)
            .await?;
        Ok(Self::depuis_pool(pool, RegistrePolitiques::par_defaut()))
    }

    /// Construit le dépôt sur un pool existant.
    #[must_use]
    pub fn depuis_pool(pool: PgPool, politiques: RegistrePolitiques) -> Self {
        DepotPg {
            pool,
            politiques,
            verificateurs: verificateurs_croises(),
        }
    }

    /// Pool sous-jacent (lecture, santé).
    #[must_use]
    pub const fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Vérifie que la base répond.
    pub async fn verifier_connexion(&self) -> Result<(), ErreurDepot> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Applique les migrations embarquées (rôle de migration uniquement).
    pub async fn migrer(&self) -> Result<(), ErreurDepot> {
        MIGRATIONS.run(&self.pool).await?;
        Ok(())
    }

    /// Enrôle une source : calcule la genèse, inscrit la source, ses clés et sa tête (trigger).
    /// Renvoie le hash de genèse.
    pub async fn enroler(&self, demande: &Enrolement) -> Result<Empreinte512, ErreurDepot> {
        let pq = CleVerification::nouvelle(
            AlgId::ML_DSA_87,
            demande.spki_pq.clone(),
            Some(demande.source_id.clone()),
        );
        let cl = CleVerification::nouvelle(
            AlgId::ECDSA_P384_SHA384,
            demande.spki_cl.clone(),
            Some(demande.source_id.clone()),
        );
        let genese = genese(&ParametresGenese {
            siren: demande.siren.clone(),
            source_id: demande.source_id.clone(),
            key_id_pq: *pq.key_id(),
            key_id_cl: *cl.key_id(),
            tete_source_precedente: demande.source_precedente.as_ref().map(|(_, h)| *h),
        })
        .map_err(|e| ErreurDepot::Enrolement(e.to_string()))?;

        let mut tx = self.pool.begin().await?;
        if let Some((precedente, tete)) = &demande.source_precedente {
            let connue = lire_tete(&mut tx, precedente.as_str(), false).await?;
            match connue {
                Some((_, hash, _)) if hash == *tete => {}
                Some(_) => {
                    return Err(ErreurDepot::Enrolement(format!(
                        "la tête fournie pour {precedente} n'est pas sa tête connue"
                    )));
                }
                None => {
                    return Err(ErreurDepot::Enrolement(format!(
                        "source précédente {precedente} inconnue"
                    )));
                }
            }
        }
        sqlx::query(
            "INSERT INTO fiscal.source (source_id, nature, siren, libelle, genese_hash, \
             source_precedente) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(demande.source_id.as_str())
        .bind(demande.source_id.nature().code())
        .bind(demande.siren.as_str())
        .bind(&demande.libelle)
        .bind(genese.octets().as_slice())
        .bind(demande.source_precedente.as_ref().map(|(s, _)| s.as_str()))
        .execute(&mut *tx)
        .await?;
        for cle in [&pq, &cl] {
            sqlx::query(
                "INSERT INTO fiscal.cle_source (key_id, source_id, alg_id, spki_der) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(cle.key_id().octets().as_slice())
            .bind(demande.source_id.as_str())
            .bind(i32::from(cle.alg_id().code()))
            .bind(cle.spki_der())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        tracing::info!(source = %demande.source_id, "source enrôlée");
        Ok(genese)
    }

    /// Tête connue d'une source.
    pub async fn tete(&self, source: &SourceId) -> Result<Option<Tete>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let tete = lire_tete(&mut tx, source.as_str(), false).await?;
        tx.commit().await?;
        Ok(tete.map(|(dernier_seq, dernier_hash, bloquee)| Tete {
            source_id: source.clone(),
            dernier_seq,
            dernier_hash,
            bloquee,
        }))
    }

    /// Ingère un lot d'enregistrements **contigus d'une même source** (forme déjà contrôlée par
    /// `tilo-api-types`). `brut` est le lot tel que reçu, conservé en quarantaine en cas de refus.
    pub async fn ingerer_lot(
        &self,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        brut: &[u8],
    ) -> Result<ResultatLot, ErreurDepot> {
        let Some(premier) = lot.first() else {
            return Ok(ResultatLot::Invalide {
                seq: None,
                motif: "lot vide".to_owned(),
                invariant: "MS § 7.2",
            });
        };
        if lot.iter().any(|e| e.en_tete.source_id != *source) {
            return Ok(ResultatLot::Invalide {
                seq: None,
                motif: "enregistrement d'une autre source".to_owned(),
                invariant: "INV-INALT-03",
            });
        }

        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL lock_timeout = '5s'")
            .execute(&mut *tx)
            .await?;
        // 1. Verrou de la tête (ADR 0002, I-INA-01).
        let Some((dernier_seq, dernier_hash, bloquee)) =
            lire_tete(&mut tx, source.as_str(), true).await?
        else {
            return Ok(ResultatLot::SourceInconnue);
        };
        if bloquee {
            return Ok(ResultatLot::SourceBloquee);
        }

        // 2. Trou, recouvrement (idempotence) ou fork (MS § 7.3).
        let de_seq = premier.en_tete.seq.get();
        let attendu = dernier_seq.saturating_add(1);
        if de_seq > attendu {
            return Ok(ResultatLot::Trou { attendu });
        }
        let mut nouveaux = Vec::with_capacity(lot.len());
        for enr in lot {
            let seq = enr.en_tete.seq.get();
            if seq > dernier_seq {
                nouveaux.push(enr.clone());
                continue;
            }
            let stocke: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT hash FROM fiscal.chaine_index WHERE source_id = $1 AND seq = $2",
            )
            .bind(source.as_str())
            .bind(vers_i64(seq)?)
            .fetch_optional(&mut *tx)
            .await?;
            let recalcule = hash_enregistrement(&enr.en_tete, &enr.canon).ok();
            let identique = stocke
                .as_deref()
                .is_some_and(|h| recalcule.is_some_and(|r| r.octets().as_slice() == h));
            if !identique {
                drop(tx);
                self.quarantaine(
                    source,
                    Some(seq),
                    "FORK",
                    "contenu différent pour un seq déjà accepté",
                    brut,
                )
                .await?;
                tracing::warn!(source = %source, seq, "fork détecté : lot en quarantaine");
                return Ok(ResultatLot::Fork { seq });
            }
        }
        if nouveaux.is_empty() {
            let a_seq = lot.last().map_or(de_seq, |e| e.en_tete.seq.get());
            let tete_hash = lot.last().map_or(dernier_hash, |e| e.hash);
            tx.commit().await?;
            return Ok(ResultatLot::Accepte {
                de_seq,
                a_seq,
                tete_hash,
                idempotent: true,
            });
        }

        // 3. Vérification complète par tilo-fiscal (MS § 4.3, § 12.5 : deux implémentations).
        let depart = self
            .etat_chaine(&mut tx, source, dernier_seq, dernier_hash)
            .await?;
        let trousseau = charger_trousseau(&mut tx, source).await?;
        let verificateurs: Vec<&dyn Verificateur> = self
            .verificateurs
            .iter()
            .map(|v| v as &dyn Verificateur)
            .collect();
        let contexte = ContexteVerification {
            politiques: &self.politiques,
            trousseau: &trousseau,
            verificateurs: &verificateurs,
        };
        let rapport = verifier_chaine(&depart, &nouveaux, &contexte, None);
        if let Some(anomalie) = rapport.anomalies.first() {
            let motif = anomalie.nature.to_string();
            let invariant = anomalie.nature.invariant();
            drop(tx);
            self.quarantaine(source, anomalie.seq, "INVALIDE", &motif, brut)
                .await?;
            tracing::warn!(source = %source, seq = ?anomalie.seq, %motif, "lot invalide : quarantaine");
            return Ok(ResultatLot::Invalide {
                seq: anomalie.seq,
                motif,
                invariant,
            });
        }

        // 4. Insertion (les triggers revérifient contiguïté et double signature).
        for enr in &nouveaux {
            inserer(&mut tx, enr).await?;
        }
        tx.commit().await?;
        let a_seq = nouveaux.last().map_or(de_seq, |e| e.en_tete.seq.get());
        let tete_hash = nouveaux.last().map_or(dernier_hash, |e| e.hash);
        tracing::info!(source = %source, de_seq, a_seq, "lot accepté");
        Ok(ResultatLot::Accepte {
            de_seq,
            a_seq,
            tete_hash,
            idempotent: false,
        })
    }

    async fn quarantaine(
        &self,
        source: &SourceId,
        seq: Option<u64>,
        code: &str,
        motif: &str,
        brut: &[u8],
    ) -> Result<(), ErreurDepot> {
        sqlx::query(
            "INSERT INTO fiscal.quarantaine (source_id, seq, motif_code, motif, contenu) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(source.as_str())
        .bind(seq.map(vers_i64).transpose()?)
        .bind(code)
        .bind(motif)
        .bind(brut)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// État de chaîne à partir des registres (genèse, tête, compteurs, dernière politique).
    async fn etat_chaine(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        source: &SourceId,
        dernier_seq: u64,
        dernier_hash: Empreinte512,
    ) -> Result<EtatChaine, ErreurDepot> {
        let genese_octets: Vec<u8> =
            sqlx::query_scalar("SELECT genese_hash FROM fiscal.source WHERE source_id = $1")
                .bind(source.as_str())
                .fetch_one(&mut **tx)
                .await?;
        let genese = empreinte(&genese_octets)?;
        if dernier_seq == 0 {
            return Ok(EtatChaine::depuis_genese(source.clone(), genese));
        }
        let mut par_type = BTreeMap::new();
        let lignes = sqlx::query(
            "SELECT type_enr, dernier_num_doc, dernier_hash FROM fiscal.tete_compteur \
             WHERE source_id = $1",
        )
        .bind(source.as_str())
        .fetch_all(&mut **tx)
        .await?;
        for ligne in lignes {
            let type_enr: String = ligne.try_get("type_enr")?;
            let num: i64 = ligne.try_get("dernier_num_doc")?;
            let hash: Option<Vec<u8>> = ligne.try_get("dernier_hash")?;
            let hash = hash.ok_or_else(|| donnee("compteur sans hash"))?;
            par_type.insert(
                TypeEnr::nouveau(&type_enr).map_err(donnee)?,
                (
                    NumDoc::depuis_lecture(vers_u64(num)?).map_err(donnee)?,
                    empreinte(&hash)?,
                ),
            );
        }
        let politique: String = sqlx::query_scalar(
            "SELECT politique_id FROM fiscal.enregistrement WHERE source_id = $1 AND seq = $2",
        )
        .bind(source.as_str())
        .bind(vers_i64(dernier_seq)?)
        .fetch_one(&mut **tx)
        .await?;
        let rang = self
            .politiques
            .obtenir(&PolitiqueId::nouveau(&politique).map_err(donnee)?)
            .map(tilo_fiscal::politique::PolitiqueVerification::rang)
            .ok_or_else(|| donnee(format!("politique {politique} inconnue de cette version")))?;
        Ok(EtatChaine::reprise(
            source.clone(),
            genese,
            (
                Seq::depuis_lecture(dernier_seq).map_err(donnee)?,
                dernier_hash,
            ),
            par_type,
            Some(rang),
        ))
    }
}

/// Lit (et verrouille si demandé) la tête d'une source.
async fn lire_tete(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    verrouiller: bool,
) -> Result<Option<(u64, Empreinte512, bool)>, ErreurDepot> {
    let requete = if verrouiller {
        "SELECT dernier_seq, dernier_hash, bloquee FROM fiscal.verrouiller_tete($1)"
    } else {
        "SELECT dernier_seq, dernier_hash, bloquee FROM fiscal.tete_chaine WHERE source_id = $1"
    };
    let ligne = sqlx::query(requete)
        .bind(source)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(ligne) = ligne else {
        return Ok(None);
    };
    let seq: i64 = ligne.try_get("dernier_seq")?;
    let hash: Vec<u8> = ligne.try_get("dernier_hash")?;
    let bloquee: bool = ligne.try_get("bloquee")?;
    Ok(Some((vers_u64(seq)?, empreinte(&hash)?, bloquee)))
}

async fn charger_trousseau(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<Trousseau, ErreurDepot> {
    let lignes =
        sqlx::query("SELECT key_id, alg_id, spki_der FROM fiscal.cle_source WHERE source_id = $1")
            .bind(source.as_str())
            .fetch_all(&mut **tx)
            .await?;
    let mut trousseau = Trousseau::new();
    for ligne in lignes {
        let key_id: Vec<u8> = ligne.try_get("key_id")?;
        let alg: i32 = ligne.try_get("alg_id")?;
        let spki: Vec<u8> = ligne.try_get("spki_der")?;
        let alg = u16::try_from(alg).map_err(|_| donnee("alg_id hors plage"))?;
        let cle = CleVerification::nouvelle(AlgId::depuis_code(alg), spki, Some(source.clone()));
        if *cle.key_id() != KeyId::depuis_octets(*empreinte(&key_id)?.octets()) {
            return Err(donnee("key_id différent du SHA-512 du SPKI"));
        }
        trousseau.ajouter(cle).map_err(donnee)?;
    }
    Ok(trousseau)
}

/// Date métier et horodatage portés par le canon, s'il en a (projection, hors preuve).
fn champs_temps(canon: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(valeur) = canon::decoder(canon) else {
        return (None, None);
    };
    let objet = valeur.en_objet();
    let texte = |cle: &str| {
        objet
            .and_then(|m| m.get(cle))
            .and_then(ValeurCanonique::en_chaine)
            .map(str::to_owned)
    };
    let date = texte("date_metier").filter(|d| DateMetier::depuis_texte(d).is_ok());
    let horodatage = texte("horodatage").filter(|h| Horodatage::depuis_rfc3339(h).is_ok());
    (date, horodatage)
}

async fn inserer(
    tx: &mut Transaction<'_, Postgres>,
    enr: &EnregistrementScelle,
) -> Result<(), ErreurDepot> {
    let h = &enr.en_tete;
    let source = h.source_id.as_str();
    let seq = vers_i64(h.seq.get())?;
    let classe = if TYPES_TRACE.contains(&h.type_enr.as_str()) {
        "TRACE"
    } else {
        "TRANSACTION"
    };
    let prev_type = h.prev_type_hash.map(|p| p.octets().to_vec());
    sqlx::query(
        "INSERT INTO fiscal.chaine_index (source_id, seq, type_enr, num_doc, prev_hash, \
         prev_type_hash, hash) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(source)
    .bind(seq)
    .bind(h.type_enr.as_str())
    .bind(vers_i64(h.num_doc.get())?)
    .bind(h.prev_hash.octets().as_slice())
    .bind(prev_type.as_deref())
    .bind(enr.hash.octets().as_slice())
    .execute(&mut **tx)
    .await?;
    let (date_metier, horodatage) = champs_temps(&enr.canon);
    sqlx::query(
        "INSERT INTO fiscal.enregistrement (source_id, seq, classe, mois, type_enr, num_doc, \
         hash_alg, canon_v, politique_id, prev_hash, prev_type_hash, hash, canon, date_metier, \
         horodatage) VALUES ($1, $2, $3, \
         date_trunc('month', coalesce($13::date, current_date))::date, $4, $5, $6, $7, $8, $9, \
         $10, $11, $12, $13::date, $14::timestamptz)",
    )
    .bind(source)
    .bind(seq)
    .bind(classe)
    .bind(h.type_enr.as_str())
    .bind(vers_i64(h.num_doc.get())?)
    .bind(i16::try_from(h.hash_alg.code()).map_err(|_| donnee("hash_alg hors plage"))?)
    .bind(i16::try_from(h.canon_v).map_err(|_| donnee("canon_v hors plage"))?)
    .bind(h.politique_id.as_str())
    .bind(h.prev_hash.octets().as_slice())
    .bind(prev_type.as_deref())
    .bind(enr.hash.octets().as_slice())
    .bind(enr.canon.as_slice())
    .bind(date_metier)
    .bind(horodatage)
    .execute(&mut **tx)
    .await?;
    for (idx, s) in (0i16..).zip(&enr.signatures) {
        sqlx::query(
            "INSERT INTO fiscal.signature (source_id, seq, idx, role, alg_id, key_id, valeur) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(source)
        .bind(seq)
        .bind(idx)
        .bind(s.role.code())
        .bind(i32::from(s.alg_id.code()))
        .bind(s.key_id.octets().as_slice())
        .bind(s.valeur.as_slice())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
