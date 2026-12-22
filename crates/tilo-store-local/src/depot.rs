// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Dépôt local : ouverture et vérification, enrôlement, scellement-et-ajout, lecture.

use rusqlite::hooks::{AuthContext, Authorization};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use tilo_fiscal::chaine::{
    ContexteVerification, EnTete, EnregistrementScelle, EtatChaine, ParametresGenese,
    RapportVerification, genese, verifier_chaine,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::{AlgoHachage, Empreinte512};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{NumDoc, PolitiqueId, Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::{
    AlgId, KeyId, RoleSignature, Signataire, SignatureEnregistrement, Verificateur,
    verificateurs_croises,
};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::{CleVerification, Trousseau};

use crate::erreurs::{Alteration, ErreurStoreLocal, donnee};
use crate::lot::LotEcriture;
use crate::schema;

/// Options d'ouverture.
#[derive(Clone, Debug)]
pub struct OptionsOuverture {
    /// `PRAGMA locking_mode = EXCLUSIVE` : aucun autre processus ni connexion ne peut ouvrir le
    /// fichier pendant que la caisse tourne (**défaut D-INA-03**, vrai par défaut). À désactiver
    /// seulement pour partager le fichier entre plusieurs connexions d'un même processus.
    pub verrou_exclusif: bool,
    /// Attente maximale d'un verrou SQLite (`busy_timeout`).
    pub attente_verrou: Duration,
    /// Politiques de vérification connues (défaut : `RegistrePolitiques::par_defaut`).
    pub politiques: RegistrePolitiques,
}

impl Default for OptionsOuverture {
    fn default() -> Self {
        OptionsOuverture {
            verrou_exclusif: true,
            attente_verrou: Duration::from_secs(5),
            politiques: RegistrePolitiques::par_defaut(),
        }
    }
}

/// Métadonnées d'exploitation d'un enregistrement (colonnes hors hash, MS § 3.7) : elles servent
/// aux index et aux rapports ; la preuve reste le canon haché et signé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadonnees {
    /// Date de la journée commerciale.
    pub date_metier: DateMetier,
    /// Instant d'enregistrement (UTC).
    pub horodatage: Horodatage,
    /// Décalage du fuseau local en minutes.
    pub tz_min: i16,
    /// Version logicielle (semver + hash de build, CLAUDE.md règle 10).
    pub version_logicielle: VersionLogicielle,
}

/// Source remplacée par une source successeur (ADR 0002, D-INA-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePrecedente {
    /// Source remplacée (figée en écriture).
    pub source_id: SourceId,
    /// Dernier hash connu de la source remplacée, engagé dans la genèse.
    pub tete: Empreinte512,
}

/// Demande d'enrôlement d'une source dans la base locale.
#[derive(Clone, Debug)]
pub struct Enrolement {
    /// Source (`P-…` en réel, `F-…` en formation).
    pub source_id: SourceId,
    /// SIREN de l'assujetti.
    pub siren: Siren,
    /// Établissement.
    pub etab_id: String,
    /// Libellé du poste.
    pub libelle: String,
    /// Clé publique ML-DSA-87 d'enrôlement.
    pub cle_pq: CleVerification,
    /// Clé publique ECDSA P-384 d'enrôlement.
    pub cle_cl: CleVerification,
    /// Source remplacée, pour une source successeur.
    pub precedente: Option<SourcePrecedente>,
    /// Instant d'enrôlement.
    pub enrole_le: Horodatage,
}

/// Nom de fichier conventionnel : `fiscal-<source>.db` en réel, `ecole-<source>.db` en
/// formation (MS § 3.7, § 9 : fichier distinct).
#[must_use]
pub fn nom_fichier(source_id: &SourceId) -> PathBuf {
    match source_id.mode() {
        Mode::Reel => PathBuf::from(format!("fiscal-{}.db", source_id.as_str())),
        Mode::Formation => PathBuf::from(format!("ecole-{}.db", source_id.as_str())),
    }
}

/// Base fiscale locale du poste (une connexion SQLite).
pub struct StoreLocal {
    pub(crate) conn: Connection,
    mode: Mode,
    politiques: RegistrePolitiques,
    /// Garde de la connexion levée (sauvegarde en cours seulement).
    pub(crate) garde_levee: Arc<AtomicBool>,
}

impl core::fmt::Debug for StoreLocal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StoreLocal")
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

pub(crate) fn vers_i64(valeur: u64) -> Result<i64, ErreurStoreLocal> {
    i64::try_from(valeur).map_err(|_| donnee("compteur hors de la plage INTEGER"))
}

pub(crate) fn vers_u64(valeur: i64) -> Result<u64, ErreurStoreLocal> {
    u64::try_from(valeur).map_err(|_| donnee("compteur négatif en base"))
}

pub(crate) fn empreinte(octets: &[u8]) -> Result<Empreinte512, ErreurStoreLocal> {
    Empreinte512::depuis_tranche(octets).map_err(donnee)
}

fn key_id(octets: &[u8]) -> Result<KeyId, ErreurStoreLocal> {
    Ok(KeyId::depuis_octets(*empreinte(octets)?.octets()))
}

fn role_depuis_code(code: &str) -> Result<RoleSignature, ErreurStoreLocal> {
    match code {
        "EMETTEUR" => Ok(RoleSignature::Emetteur),
        "SURSIGNATURE" => Ok(RoleSignature::Sursignature),
        "TEMOIN" => Ok(RoleSignature::Temoin),
        autre => Err(donnee(format!("rôle de signature inconnu : {autre}"))),
    }
}

fn alg_depuis_sql(code: i64) -> Result<AlgId, ErreurStoreLocal> {
    u16::try_from(code)
        .map(AlgId::depuis_code)
        .map_err(|_| donnee("alg_id hors plage"))
}

/// Ligne de la table `source` utile à la genèse.
struct LigneSource {
    siren: String,
    genese_hash: Vec<u8>,
    key_id_pq: Vec<u8>,
    key_id_cl: Vec<u8>,
    tete_precedente: Option<Vec<u8>>,
}

fn lire_source(conn: &Connection, source: &SourceId) -> Result<LigneSource, ErreurStoreLocal> {
    conn.query_row(
        "SELECT siren, genese_hash, key_id_pq, key_id_cl, tete_precedente FROM source \
         WHERE source_id = ?1",
        [source.as_str()],
        |r| {
            Ok(LigneSource {
                siren: r.get(0)?,
                genese_hash: r.get(1)?,
                key_id_pq: r.get(2)?,
                key_id_cl: r.get(3)?,
                tete_precedente: r.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| ErreurStoreLocal::SourceInconnue(source.as_str().to_owned()))
}

/// Reconstruit la tête d'une chaîne depuis la base (dernière position, compteurs par type,
/// dernier rang de politique). Appelée **sous le verrou** `BEGIN IMMEDIATE` pour une écriture :
/// la tête est lue dans la même transaction que l'insertion (ADR 0002).
pub(crate) fn lire_etat(
    conn: &Connection,
    source: &SourceId,
    politiques: &RegistrePolitiques,
) -> Result<EtatChaine, ErreurStoreLocal> {
    let ligne = lire_source(conn, source)?;
    let genese_hash = empreinte(&ligne.genese_hash)?;
    let dernier: Option<(i64, Vec<u8>)> = conn
        .query_row(
            "SELECT seq, hash FROM enregistrement WHERE source_id = ?1 ORDER BY seq DESC LIMIT 1",
            [source.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((seq, hash)) = dernier else {
        return Ok(EtatChaine::depuis_genese(source.clone(), genese_hash));
    };
    let dernier = (
        Seq::depuis_lecture(vers_u64(seq)?).map_err(donnee)?,
        empreinte(&hash)?,
    );
    let mut par_type = BTreeMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT e.type_enr, e.num_doc, e.hash FROM enregistrement e \
             WHERE e.source_id = ?1 AND e.num_doc = (SELECT max(x.num_doc) FROM enregistrement x \
               WHERE x.source_id = ?1 AND x.type_enr = e.type_enr)",
        )?;
        let mut lignes = stmt.query([source.as_str()])?;
        while let Some(r) = lignes.next()? {
            let type_enr: String = r.get(0)?;
            let num_doc: i64 = r.get(1)?;
            let hash: Vec<u8> = r.get(2)?;
            par_type.insert(
                TypeEnr::nouveau(&type_enr).map_err(donnee)?,
                (
                    NumDoc::depuis_lecture(vers_u64(num_doc)?).map_err(donnee)?,
                    empreinte(&hash)?,
                ),
            );
        }
    }
    let mut rang: Option<u32> = None;
    {
        let mut stmt =
            conn.prepare("SELECT DISTINCT politique_id FROM enregistrement WHERE source_id = ?1")?;
        let mut lignes = stmt.query([source.as_str()])?;
        while let Some(r) = lignes.next()? {
            let id: String = r.get(0)?;
            let politique = PolitiqueId::nouveau(&id)
                .ok()
                .and_then(|p| politiques.obtenir(&p))
                .ok_or_else(|| ErreurStoreLocal::PolitiqueInconnue(id.clone()))?;
            rang = Some(rang.map_or(politique.rang(), |r| r.max(politique.rang())));
        }
    }
    Ok(EtatChaine::reprise(
        source.clone(),
        genese_hash,
        dernier,
        par_type,
        rang,
    ))
}

/// Lit les enregistrements `seq` ∈ [de, de + limite) d'une source, signatures comprises.
pub(crate) fn lire_enregistrements(
    conn: &Connection,
    source: &SourceId,
    de: u64,
    limite: usize,
) -> Result<Vec<EnregistrementScelle>, ErreurStoreLocal> {
    let de_sql = vers_i64(de)?;
    let limite_sql = i64::try_from(limite).unwrap_or(i64::MAX);
    let mut enregistrements: Vec<EnregistrementScelle> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT seq, type_enr, num_doc, hash_alg, canon_v, politique_id, prev_hash, \
             prev_type_hash, hash, canon FROM enregistrement \
             WHERE source_id = ?1 AND seq >= ?2 ORDER BY seq LIMIT ?3",
        )?;
        let mut lignes = stmt.query(params![source.as_str(), de_sql, limite_sql])?;
        while let Some(r) = lignes.next()? {
            let seq: i64 = r.get(0)?;
            let type_enr: String = r.get(1)?;
            let num_doc: i64 = r.get(2)?;
            let hash_alg: i64 = r.get(3)?;
            let canon_v: i64 = r.get(4)?;
            let politique_id: String = r.get(5)?;
            let prev_hash: Vec<u8> = r.get(6)?;
            let prev_type_hash: Option<Vec<u8>> = r.get(7)?;
            let hash: Vec<u8> = r.get(8)?;
            let canon: Vec<u8> = r.get(9)?;
            enregistrements.push(EnregistrementScelle {
                en_tete: EnTete {
                    source_id: source.clone(),
                    seq: Seq::depuis_lecture(vers_u64(seq)?).map_err(donnee)?,
                    type_enr: TypeEnr::nouveau(&type_enr).map_err(donnee)?,
                    num_doc: NumDoc::depuis_lecture(vers_u64(num_doc)?).map_err(donnee)?,
                    hash_alg: AlgoHachage::depuis_code(
                        u16::try_from(hash_alg).map_err(|_| donnee("hash_alg hors plage"))?,
                    ),
                    canon_v: u16::try_from(canon_v).map_err(|_| donnee("canon_v hors plage"))?,
                    politique_id: PolitiqueId::nouveau(&politique_id).map_err(donnee)?,
                    prev_hash: empreinte(&prev_hash)?,
                    prev_type_hash: prev_type_hash.as_deref().map(empreinte).transpose()?,
                },
                canon,
                hash: empreinte(&hash)?,
                signatures: Vec::new(),
            });
        }
    }
    let (Some(premier), Some(dernier)) = (enregistrements.first(), enregistrements.last()) else {
        return Ok(enregistrements);
    };
    let (seq_min, seq_max) = (
        vers_i64(premier.en_tete.seq.get())?,
        vers_i64(dernier.en_tete.seq.get())?,
    );
    let mut stmt = conn.prepare(
        "SELECT seq, role, alg_id, key_id, valeur FROM signature \
         WHERE source_id = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq, idx",
    )?;
    let mut lignes = stmt.query(params![source.as_str(), seq_min, seq_max])?;
    while let Some(r) = lignes.next()? {
        let seq: i64 = r.get(0)?;
        let role: String = r.get(1)?;
        let alg: i64 = r.get(2)?;
        let kid: Vec<u8> = r.get(3)?;
        let valeur: Vec<u8> = r.get(4)?;
        let indice = usize::try_from(seq.saturating_sub(seq_min))
            .map_err(|_| donnee("signature hors plage"))?;
        let cible = enregistrements
            .get_mut(indice)
            .filter(|e| i64::try_from(e.en_tete.seq.get()).ok() == Some(seq))
            .ok_or_else(|| donnee("signature sans enregistrement"))?;
        cible.signatures.push(SignatureEnregistrement {
            alg_id: alg_depuis_sql(alg)?,
            key_id: key_id(&kid)?,
            role: role_depuis_code(&role)?,
            valeur,
        });
    }
    Ok(enregistrements)
}

pub(crate) fn inserer(
    tx: &Transaction<'_>,
    enr: &EnregistrementScelle,
    meta: &Metadonnees,
) -> Result<(), ErreurStoreLocal> {
    let h = &enr.en_tete;
    let seq = vers_i64(h.seq.get())?;
    tx.execute(
        "INSERT INTO enregistrement (source_id, seq, type_enr, num_doc, hash_alg, canon_v, \
         politique_id, prev_hash, prev_type_hash, hash, canon, date_metier, horodatage_ms, tz_min, \
         version_logicielle) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            h.source_id.as_str(),
            seq,
            h.type_enr.as_str(),
            vers_i64(h.num_doc.get())?,
            i64::from(h.hash_alg.code()),
            i64::from(h.canon_v),
            h.politique_id.as_str(),
            h.prev_hash.octets().as_slice(),
            h.prev_type_hash.as_ref().map(|p| p.octets().to_vec()),
            enr.hash.octets().as_slice(),
            enr.canon,
            meta.date_metier.en_texte(),
            meta.horodatage.ms_unix(),
            i64::from(meta.tz_min),
            meta.version_logicielle.as_str(),
        ],
    )?;
    for (idx, s) in enr.signatures.iter().enumerate() {
        tx.execute(
            "INSERT INTO signature (source_id, seq, idx, role, alg_id, key_id, valeur) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                h.source_id.as_str(),
                seq,
                i64::try_from(idx).map_err(|_| donnee("indice de signature"))?,
                s.role.code(),
                i64::from(s.alg_id.code()),
                s.key_id.octets().as_slice(),
                s.valeur,
            ],
        )?;
    }
    Ok(())
}

/// Enrôle une source dans la transaction `tx` (déjà ouverte en `BEGIN IMMEDIATE`) : genèse
/// calculée par `tilo-fiscal`, ligne `source` et deux clés publiques. Rend la genèse et `true`
/// si la source vient d'être créée (`false` : demande identique déjà enregistrée).
pub(crate) fn enroler_dans(
    tx: &Transaction<'_>,
    mode: Mode,
    demande: &Enrolement,
) -> Result<(Empreinte512, bool), ErreurStoreLocal> {
    let source = &demande.source_id;
    if source.mode() != mode {
        return Err(ErreurStoreLocal::SourceHorsMode {
            source_id: source.as_str().to_owned(),
            mode: mode.code(),
        });
    }
    if demande.cle_pq.alg_id() != AlgId::ML_DSA_87
        || demande.cle_cl.alg_id() != AlgId::ECDSA_P384_SHA384
    {
        // ADR 0001 : ML-DSA-87 et ECDSA P-384, clés distinctes.
        return Err(ErreurStoreLocal::Enrolement(
            "clés attendues : ML-DSA-87 puis ECDSA P-384".to_owned(),
        ));
    }
    let genese_hash = genese(&ParametresGenese {
        siren: demande.siren.clone(),
        source_id: source.clone(),
        key_id_pq: *demande.cle_pq.key_id(),
        key_id_cl: *demande.cle_cl.key_id(),
        tete_source_precedente: demande.precedente.as_ref().map(|p| p.tete),
    })
    .map_err(|e| ErreurStoreLocal::Enrolement(e.to_string()))?;
    let existante: Option<Vec<u8>> = tx
        .query_row(
            "SELECT genese_hash FROM source WHERE source_id = ?1",
            [source.as_str()],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(existante) = existante {
        return if empreinte(&existante)? == genese_hash {
            Ok((genese_hash, false))
        } else {
            Err(ErreurStoreLocal::Enrolement(format!(
                "source {} déjà enrôlée avec une autre genèse",
                source.as_str()
            )))
        };
    }
    tx.execute(
        "INSERT INTO source (source_id, nature, siren, etab_id, libelle, genese_hash, \
         key_id_pq, key_id_cl, enrole_le_ms, source_precedente, tete_precedente) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            source.as_str(),
            source.nature().code(),
            demande.siren.as_str(),
            demande.etab_id,
            demande.libelle,
            genese_hash.octets().as_slice(),
            demande.cle_pq.key_id().octets().as_slice(),
            demande.cle_cl.key_id().octets().as_slice(),
            demande.enrole_le.ms_unix(),
            demande.precedente.as_ref().map(|p| p.source_id.as_str()),
            demande
                .precedente
                .as_ref()
                .map(|p| p.tete.octets().to_vec()),
        ],
    )?;
    for cle in [&demande.cle_pq, &demande.cle_cl] {
        tx.execute(
            "INSERT INTO cle_publique (key_id, alg_id, spki_der, source_id) \
             VALUES (?1, ?2, ?3, ?4)",
            params![
                cle.key_id().octets().as_slice(),
                i64::from(cle.alg_id().code()),
                cle.spki_der(),
                source.as_str(),
            ],
        )?;
    }
    Ok((genese_hash, true))
}

impl StoreLocal {
    /// Ouvre (ou crée) la base fiscale du poste au chemin donné, dans le mode donné, puis
    /// vérifie son intégrité. **Refuse de démarrer** sur une base altérée
    /// ([`ErreurStoreLocal::BaseAlteree`]), sur un fichier d'un autre mode
    /// ([`ErreurStoreLocal::ModeIncompatible`]) ou sur un fichier étranger.
    pub fn ouvrir(
        chemin: &Path,
        mode: Mode,
        options: OptionsOuverture,
    ) -> Result<Self, ErreurStoreLocal> {
        let mut conn = Connection::open(chemin)?;
        conn.busy_timeout(options.attente_verrou)?;
        // Défense en profondeur (INA § 3.10) : schéma non modifiable par PRAGMA, schéma non fiable.
        conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        conn.pragma_update(None, "trusted_schema", "OFF")?;
        if options.verrou_exclusif {
            // D-INA-03 : à fixer avant le passage en WAL (pas de mémoire partagée).
            conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        }
        let journal: String =
            conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !journal.eq_ignore_ascii_case("wal") {
            return Err(donnee(format!("journal_mode {journal} au lieu de WAL")));
        }
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "cell_size_check", "ON")?;
        // Sans ce réglage, `INSERT OR REPLACE` supprime une ligne sans déclencher les triggers
        // `<t>_no_del` (LEG-INALT-01).
        conn.pragma_update(None, "recursive_triggers", "ON")?;

        schema::initialiser_ou_migrer(&mut conn, mode)?;
        let garde_levee = Arc::new(AtomicBool::new(false));
        let levee = Arc::clone(&garde_levee);
        conn.authorizer(Some(move |ctx: AuthContext<'_>| {
            if levee.load(Ordering::SeqCst) {
                Authorization::Allow
            } else {
                schema::garde(ctx)
            }
        }))?;
        let store = StoreLocal {
            conn,
            mode,
            politiques: options.politiques,
            garde_levee,
        };
        store.controler_base()?;
        store.verifier_integrite()?;
        Ok(store)
    }

    pub(crate) const fn politiques(&self) -> &RegistrePolitiques {
        &self.politiques
    }

    /// Mode de la base.
    #[must_use]
    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// Contrôles structurels : `application_id`, mode inscrit, `quick_check`, clés étrangères,
    /// empreinte du schéma (triggers compris).
    pub(crate) fn controler_base(&self) -> Result<(), ErreurStoreLocal> {
        let app_id: i32 = self
            .conn
            .pragma_query_value(None, "application_id", |r| r.get(0))?;
        schema::controler_application_id(app_id, self.mode)?;
        let quick: String = self
            .conn
            .pragma_query_value(None, "quick_check", |r| r.get(0))?;
        if quick != "ok" {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::ControleSqlite(
                format!("quick_check : {quick}"),
            )));
        }
        let nb_fk: i64 =
            self.conn
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })?;
        if nb_fk != 0 {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::ControleSqlite(
                format!("{nb_fk} violation(s) de clé étrangère"),
            )));
        }
        let attendu = schema::objets_schema_reference(self.mode)?;
        let trouve = schema::objets_schema(&self.conn)?;
        if attendu != trouve {
            let manquants: Vec<String> = attendu
                .iter()
                .filter(|o| !trouve.contains(o))
                .map(|o| format!("{} {}", o.0, o.1))
                .collect();
            let en_trop: Vec<String> = trouve
                .iter()
                .filter(|o| !attendu.contains(o))
                .map(|o| format!("{} {}", o.0, o.1))
                .collect();
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::Schema(format!(
                "absents ou modifiés : [{}] ; inattendus : [{}]",
                manquants.join(", "),
                en_trop.join(", ")
            ))));
        }
        let mode_base: String =
            self.conn
                .query_row("SELECT mode FROM base_mode WHERE singleton = 1", [], |r| {
                    r.get(0)
                })?;
        if mode_base != self.mode.code() {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::Schema(format!(
                "mode inscrit {mode_base} différent de l'application_id"
            ))));
        }
        Ok(())
    }

    /// Enrôle une source : calcule sa genèse (`tilo-fiscal`) et enregistre ses deux clés
    /// publiques. Idempotent pour une demande identique ; refuse une source d'un autre mode.
    /// Pour enrôler et écrire le premier enregistrement atomiquement (JET `CLE_ENROLEMENT`),
    /// voir [`LotEcriture::enroler_source`](crate::LotEcriture::enroler_source).
    pub fn enroler_source(
        &mut self,
        demande: &Enrolement,
    ) -> Result<Empreinte512, ErreurStoreLocal> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (genese_hash, _) = enroler_dans(&tx, self.mode, demande)?;
        tx.commit()?;
        Ok(genese_hash)
    }

    /// Source remplacée par `source`, si celle-ci est une source successeur (ADR 0002).
    pub fn source_precedente(
        &self,
        source: &SourceId,
    ) -> Result<Option<SourcePrecedente>, ErreurStoreLocal> {
        let (id, tete): (Option<String>, Option<Vec<u8>>) = self.conn.query_row(
            "SELECT source_precedente, tete_precedente FROM source WHERE source_id = ?1",
            [source.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        id.zip(tete)
            .map(|(id, tete)| {
                Ok(SourcePrecedente {
                    source_id: SourceId::nouveau(&id).map_err(donnee)?,
                    tete: empreinte(&tete)?,
                })
            })
            .transpose()
    }

    /// Sources tenues par la base.
    pub fn sources(&self) -> Result<Vec<SourceId>, ErreurStoreLocal> {
        let mut stmt = self
            .conn
            .prepare("SELECT source_id FROM source ORDER BY source_id")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.iter()
            .map(|s| SourceId::nouveau(s).map_err(donnee))
            .collect()
    }

    /// État courant de la chaîne d'une source (lecture ; pour écrire, voir
    /// [`StoreLocal::sceller_et_ajouter`], qui relit la tête sous verrou).
    pub fn etat_chaine(&self, source: &SourceId) -> Result<EtatChaine, ErreurStoreLocal> {
        lire_etat(&self.conn, source, &self.politiques)
    }

    /// Scelle et ajoute un enregistrement **dans une seule transaction `BEGIN IMMEDIATE`**
    /// (ADR 0002) : verrou d'écriture, lecture de la tête, appel de `sceller` (pur : par exemple
    /// `EtatChaine::sceller`, `tilo_fiscal::ticket::sceller_ticket`,
    /// `tilo_fiscal::jet::sceller_evenement`, avec les signataires de l'appelant), contrôle que
    /// l'enregistrement prolonge exactement la tête (`EtatChaine::avancer`), insertion de
    /// l'enregistrement et de ses signatures, validation. En cas d'échec, rien n'est écrit et
    /// aucun numéro n'est consommé (LEG-INALT-03, CLAUDE.md règle 8). Le numéro n'est visible
    /// qu'après le retour de cette fonction.
    pub fn sceller_et_ajouter<F, E>(
        &mut self,
        source: &SourceId,
        meta: &Metadonnees,
        sceller: F,
    ) -> Result<EnregistrementScelle, ErreurStoreLocal>
    where
        F: FnOnce(&EtatChaine) -> Result<EnregistrementScelle, E>,
        E: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let mut lot = self.lot()?;
        let enregistrement = lot.sceller_et_ajouter(source, meta, sceller)?;
        lot.valider()?;
        Ok(enregistrement)
    }

    /// Ouvre un **lot d'écriture atomique** : une transaction `BEGIN IMMEDIATE` dans laquelle
    /// l'appelant scelle et ajoute plusieurs enregistrements, sur une ou plusieurs chaînes de la
    /// base (par exemple une opération et son miroir JET, D-INA-02 ; une cascade de clôtures),
    /// éventuellement précédés de l'enrôlement de la source. **Tout ou rien** : seul
    /// [`LotEcriture::valider`] rend les écritures durables ; un lot abandonné (erreur,
    /// panique, arrêt du processus avant la validation) n'écrit rien et ne consomme aucun numéro
    /// (LEG-INALT-03, CLAUDE.md règle 8, CL § 6.3, INA § 6.3 règle 1).
    pub fn lot(&mut self) -> Result<LotEcriture<'_>, ErreurStoreLocal> {
        let StoreLocal {
            conn,
            mode,
            politiques,
            ..
        } = self;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Ok(LotEcriture::nouveau(tx, *mode, politiques))
    }

    /// Raccourci : scelle un canon quelconque avec `EtatChaine::sceller` puis l'ajoute.
    pub fn ajouter_canon(
        &mut self,
        source: &SourceId,
        type_enr: TypeEnr,
        canon: Vec<u8>,
        meta: &Metadonnees,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, ErreurStoreLocal> {
        self.sceller_et_ajouter(source, meta, |etat| {
            etat.sceller(type_enr, canon, politique, signataires)
        })
    }

    /// Relit au plus `limite` enregistrements d'une source à partir de `depuis`, par `seq`.
    pub fn lire_chaine(
        &self,
        source: &SourceId,
        depuis: Seq,
        limite: usize,
    ) -> Result<Vec<EnregistrementScelle>, ErreurStoreLocal> {
        lire_enregistrements(&self.conn, source, depuis.get(), limite)
    }

    /// Métadonnées d'exploitation d'un enregistrement.
    pub fn lire_metadonnees(
        &self,
        source: &SourceId,
        seq: Seq,
    ) -> Result<Option<Metadonnees>, ErreurStoreLocal> {
        let ligne: Option<(String, i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT date_metier, horodatage_ms, tz_min, version_logicielle FROM enregistrement \
                 WHERE source_id = ?1 AND seq = ?2",
                params![source.as_str(), vers_i64(seq.get())?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        ligne
            .map(|(d, h, tz, v)| {
                Ok(Metadonnees {
                    date_metier: DateMetier::depuis_texte(&d).map_err(donnee)?,
                    horodatage: Horodatage::depuis_ms_unix(h).map_err(donnee)?,
                    tz_min: i16::try_from(tz).map_err(|_| donnee("tz_min hors plage"))?,
                    version_logicielle: VersionLogicielle::nouvelle(&v).map_err(donnee)?,
                })
            })
            .transpose()
    }

    /// Trousseau d'une source : **seules les clés engagées par sa genèse** sont admises (une clé
    /// ajoutée après coup dans `cle_publique` ne permet pas de forger un enregistrement).
    fn trousseau_source(
        &self,
        source: &SourceId,
        ligne: &LigneSource,
    ) -> Result<Trousseau, ErreurStoreLocal> {
        let mut trousseau = Trousseau::new();
        for kid in [&ligne.key_id_pq, &ligne.key_id_cl] {
            let cle: Option<(i64, Vec<u8>)> = self
                .conn
                .query_row(
                    "SELECT alg_id, spki_der FROM cle_publique WHERE key_id = ?1 AND source_id = ?2",
                    params![kid, source.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((alg, spki)) = cle else {
                return Err(ErreurStoreLocal::BaseAlteree(Alteration::Cle(format!(
                    "clé d'enrôlement absente pour {}",
                    source.as_str()
                ))));
            };
            let cle = CleVerification::nouvelle(alg_depuis_sql(alg)?, spki, Some(source.clone()));
            if cle.key_id().octets().as_slice() != kid.as_slice() {
                return Err(ErreurStoreLocal::BaseAlteree(Alteration::Cle(format!(
                    "key_id différent de SHA-512(SPKI) pour {}",
                    source.as_str()
                ))));
            }
            trousseau
                .ajouter(cle)
                .map_err(|e| ErreurStoreLocal::BaseAlteree(Alteration::Cle(e.to_string())))?;
        }
        Ok(trousseau)
    }

    /// Départ de la vérification d'une source : genèse recalculée et comparée, trousseau des clés
    /// qu'elle engage.
    pub(crate) fn depart_verification(
        &self,
        source: &SourceId,
    ) -> Result<(EtatChaine, Trousseau), ErreurStoreLocal> {
        let ligne = lire_source(&self.conn, source)?;
        let attendue = genese(&ParametresGenese {
            siren: Siren::nouveau(&ligne.siren).map_err(donnee)?,
            source_id: source.clone(),
            key_id_pq: key_id(&ligne.key_id_pq)?,
            key_id_cl: key_id(&ligne.key_id_cl)?,
            tete_source_precedente: ligne
                .tete_precedente
                .as_deref()
                .map(empreinte)
                .transpose()?,
        })
        .map_err(donnee)?;
        if attendue.octets().as_slice() != ligne.genese_hash.as_slice() {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::Genese {
                source_id: source.as_str().to_owned(),
            }));
        }
        let trousseau = self.trousseau_source(source, &ligne)?;
        Ok((
            EtatChaine::depuis_genese(source.clone(), attendue),
            trousseau,
        ))
    }

    /// Vérifie une source sans lever d'erreur sur les anomalies de chaîne : genèse recalculée,
    /// chaîne complète (`tilo_fiscal::chaine::verifier_chaine`, double signature vérifiée par
    /// `aws-lc-rs` **et** RustCrypto), tête attendue = dernier accusé s'il couvre la tête.
    pub fn verifier_source(
        &self,
        source: &SourceId,
    ) -> Result<RapportVerification, ErreurStoreLocal> {
        let (depart, trousseau) = self.depart_verification(source)?;
        // MVP : chaîne complète (la conception demande au moins depuis le dernier Z).
        let enregistrements = lire_enregistrements(&self.conn, source, 1, usize::MAX)?;
        let croises = verificateurs_croises();
        let verificateurs: Vec<&dyn Verificateur> =
            croises.iter().map(|v| v as &dyn Verificateur).collect();
        let contexte = ContexteVerification {
            politiques: &self.politiques,
            trousseau: &trousseau,
            verificateurs: &verificateurs,
        };
        Ok(verifier_chaine(&depart, &enregistrements, &contexte, None))
    }

    /// Vérifie l'intégrité locale de toute la base (INA § 3.13) : contrôles structurels, puis
    /// chaque source et la cohérence des accusés. Toute anomalie → [`ErreurStoreLocal::BaseAlteree`].
    /// Appelée à l'ouverture ; peut être relancée périodiquement.
    pub fn verifier_integrite(&self) -> Result<Vec<RapportVerification>, ErreurStoreLocal> {
        self.controler_base()?;
        let mut rapports = Vec::new();
        for source in self.sources()? {
            let rapport = self.verifier_source(&source)?;
            if !rapport.est_valide() {
                return Err(ErreurStoreLocal::BaseAlteree(Alteration::Chaine {
                    source_id: source.as_str().to_owned(),
                    rapport: Box::new(rapport),
                }));
            }
            rapports.push(rapport);
        }
        self.controler_accuses()?;
        Ok(rapports)
    }

    /// Chaque accusé cite un enregistrement local identique (ni recul, ni divergence).
    pub(crate) fn controler_accuses(&self) -> Result<(), ErreurStoreLocal> {
        let incoherents: i64 = self.conn.query_row(
            "SELECT count(*) FROM accuse a LEFT JOIN enregistrement e \
             ON e.source_id = a.source_id AND e.seq = a.seq_fin \
             WHERE e.hash IS NULL OR e.hash <> a.hash_fin",
            [],
            |r| r.get(0),
        )?;
        if incoherents != 0 {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::Accuse(format!(
                "{incoherents} accusé(s) sans enregistrement local identique (recul ou divergence)"
            ))));
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// LEG-INALT-01 : aucune ligne fiscale remplacée, modifiée ou supprimée par la connexion du
    /// poste, dont les triggers ne peuvent être retirés ; une table non fiscale reste libre.
    #[test]
    fn connexion_du_poste_en_ajout_seul() {
        let dir = tempfile::tempdir().unwrap();
        let chemin = dir.path().join("poste.sqlite");
        let ouvrir = || StoreLocal::ouvrir(&chemin, Mode::Reel, OptionsOuverture::default());
        let store = ouvrir().unwrap();
        let conn = &store.conn;
        let etat = |c: &Connection| -> (i64, i64) {
            c.query_row(
                "SELECT (SELECT cree_le_ms FROM base_mode), \
                 (SELECT appliquee_le_ms FROM migration WHERE version = 1)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        let avant = etat(conn);
        let mut passes = Vec::new();
        for sql in [
            "INSERT OR REPLACE INTO base_mode VALUES (1, 'REEL', 1)",
            "INSERT OR REPLACE INTO migration VALUES (1, zeroblob(64), 1)",
            "REPLACE INTO base_mode VALUES (1, 'REEL', 1)",
            "UPDATE base_mode SET cree_le_ms = 1",
            "DELETE FROM migration",
            "UPDATE encaissement SET seq = 1",
            "DELETE FROM encaissement",
            "DROP TRIGGER base_mode_no_del",
            "DROP TABLE accuse",
            "ALTER TABLE signature RENAME TO s2",
            "ATTACH ':memory:' AS autre",
            "PRAGMA recursive_triggers = OFF",
        ] {
            if conn.execute_batch(sql).is_ok() {
                passes.push(sql);
            }
        }
        assert!(passes.is_empty(), "admis : {passes:?}");
        assert_eq!(etat(conn), avant);

        // Table non fiscale : ni la garde ni les triggers ne la concernent.
        conn.execute_batch(
            "CREATE TEMP TABLE brouillon (id INTEGER PRIMARY KEY, v TEXT);\
             INSERT INTO brouillon VALUES (1, 'a');\
             UPDATE brouillon SET v = 'b';\
             DELETE FROM brouillon;",
        )
        .unwrap();
        // La sauvegarde (`VACUUM INTO`) reste possible, et la garde est remise.
        store.sauvegarder(&dir.path().join("copie.sqlite")).unwrap();
        assert!(store.conn.execute_batch("DELETE FROM migration").is_err());
        assert!(
            store
                .conn
                .execute_batch("ATTACH ':memory:' AS autre")
                .is_err()
        );
    }
}
