// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Schéma SQLite du poste et migrations versionnées (MS § 3.7 ; INA § 3.10).
//!
//! Chaque migration est appliquée une seule fois, dans une transaction `BEGIN IMMEDIATE`, et
//! tracée dans la table `migration` (ajout seul) ; `PRAGMA user_version` porte la version
//! courante. Le schéma obtenu sert d'**empreinte de référence** : au démarrage, le schéma du
//! fichier doit être identique, triggers compris (un trigger supprimé ou modifié = base altérée).

use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::{Connection, TransactionBehavior};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::sha512;

use crate::erreurs::ErreurStoreLocal;

/// Dernière version de schéma connue du logiciel.
pub const VERSION_SCHEMA: i64 = 2;

/// `PRAGMA application_id` d'une base réelle (« TILO »).
pub const APPLICATION_ID_REEL: i32 = 0x5449_4C4F;

/// `PRAGMA application_id` d'une base de formation (« TILF ») : un fichier de formation ne peut
/// pas être ouvert comme base réelle, et réciproquement (INV-10).
pub const APPLICATION_ID_FORMATION: i32 = 0x5449_4C46;

/// `application_id` attendu pour un mode.
#[must_use]
pub const fn application_id(mode: Mode) -> i32 {
    match mode {
        Mode::Reel => APPLICATION_ID_REEL,
        Mode::Formation => APPLICATION_ID_FORMATION,
    }
}

/// Tables fiscales du fichier : chacune reçoit les triggers `<t>_no_upd` / `<t>_no_del`
/// (LEG-INALT-01 ; SQLite n'a pas de `TRUNCATE`, `DELETE FROM t` est soumis au trigger).
pub const TABLES_AJOUT_SEUL: [&str; 7] = [
    "base_mode",
    "migration",
    "source",
    "cle_publique",
    "enregistrement",
    "signature",
    "accuse",
];

/// Garde de la connexion du poste, posée après les migrations (défense en profondeur, INA
/// § 3.10) : SQLite refuse dès la préparation tout `UPDATE` ou `DELETE` d'une table fiscale, toute
/// modification du schéma, `ATTACH`, et tout `PRAGMA` qui affaiblirait les triggers. Les tables
/// non fiscales du fichier restent libres.
pub(crate) fn garde(ctx: AuthContext<'_>) -> Authorization {
    // `encaissement` (migration 2) n'est pas fiscale, mais elle est aussi en ajout seul. Elle n'est
    // pas dans `TABLES_AJOUT_SEUL`, dont dépend le texte figé de la migration 1.
    let ajout_seul = |t: &str| {
        TABLES_AJOUT_SEUL
            .iter()
            .chain(&["encaissement"])
            .any(|f| f.eq_ignore_ascii_case(t))
    };
    let refuse = match ctx.action {
        AuthAction::Update { table_name, .. } | AuthAction::Delete { table_name } => {
            ajout_seul(table_name)
        }
        AuthAction::CreateTable { .. }
        | AuthAction::CreateIndex { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::CreateVtable { .. }
        | AuthAction::DropTable { .. }
        | AuthAction::DropIndex { .. }
        | AuthAction::DropTrigger { .. }
        | AuthAction::DropView { .. }
        | AuthAction::DropVtable { .. }
        | AuthAction::AlterTable { .. }
        | AuthAction::Attach { .. }
        | AuthAction::Detach { .. } => true,
        AuthAction::Pragma {
            pragma_name,
            pragma_value: Some(_),
        } => [
            "recursive_triggers",
            "foreign_keys",
            "ignore_check_constraints",
            "writable_schema",
            "trusted_schema",
            "synchronous",
        ]
        .iter()
        .any(|p| p.eq_ignore_ascii_case(pragma_name)),
        _ => false,
    };
    if refuse {
        Authorization::Deny
    } else {
        Authorization::Allow
    }
}

/// Migration 1 : tables, contrôles de contiguïté, de mode et de cohérence des accusés.
const MIGRATION_1: &str = r"
-- Mode de la base (une seule ligne, insérée à la création) : INV-10.
CREATE TABLE base_mode (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  mode TEXT NOT NULL CHECK (mode IN ('REEL', 'FORMATION')),
  cree_le_ms INTEGER NOT NULL
) STRICT;

-- Trace des migrations appliquées.
CREATE TABLE migration (
  version INTEGER PRIMARY KEY,
  hash_sql BLOB NOT NULL CHECK (length(hash_sql) = 64),
  appliquee_le_ms INTEGER NOT NULL
) STRICT;

-- Sources (chaînes) tenues par ce fichier ; la genèse engage les deux clés d'enrôlement et,
-- pour une source successeur, la tête de la source remplacée (ADR 0002, D-INA-10).
CREATE TABLE source (
  source_id TEXT PRIMARY KEY,
  nature TEXT NOT NULL,
  siren TEXT NOT NULL,
  etab_id TEXT NOT NULL,
  libelle TEXT NOT NULL,
  genese_hash BLOB NOT NULL CHECK (length(genese_hash) = 64),
  key_id_pq BLOB NOT NULL CHECK (length(key_id_pq) = 64),
  key_id_cl BLOB NOT NULL CHECK (length(key_id_cl) = 64),
  enrole_le_ms INTEGER NOT NULL,
  source_precedente TEXT,
  tete_precedente BLOB CHECK (tete_precedente IS NULL OR length(tete_precedente) = 64),
  CHECK ((source_precedente IS NULL) = (tete_precedente IS NULL))
) STRICT;

-- Clés publiques (SPKI DER) ; key_id = SHA-512(SPKI).
CREATE TABLE cle_publique (
  key_id BLOB PRIMARY KEY CHECK (length(key_id) = 64),
  alg_id INTEGER NOT NULL,
  spki_der BLOB NOT NULL,
  source_id TEXT NOT NULL REFERENCES source (source_id)
) STRICT;

-- Registre unique : une chaîne par source, tous types confondus (MS § 3.3).
CREATE TABLE enregistrement (
  source_id TEXT NOT NULL REFERENCES source (source_id),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  type_enr TEXT NOT NULL,
  num_doc INTEGER NOT NULL CHECK (num_doc >= 1),
  hash_alg INTEGER NOT NULL CHECK (hash_alg = 1),
  canon_v INTEGER NOT NULL,
  politique_id TEXT NOT NULL,
  prev_hash BLOB NOT NULL CHECK (length(prev_hash) = 64),
  prev_type_hash BLOB CHECK (prev_type_hash IS NULL OR length(prev_type_hash) = 64),
  hash BLOB NOT NULL UNIQUE CHECK (length(hash) = 64),
  canon BLOB NOT NULL,
  date_metier TEXT NOT NULL,
  horodatage_ms INTEGER NOT NULL,
  tz_min INTEGER NOT NULL CHECK (tz_min BETWEEN -1440 AND 1440),
  version_logicielle TEXT NOT NULL,
  PRIMARY KEY (source_id, seq),
  UNIQUE (source_id, type_enr, num_doc)
) STRICT, WITHOUT ROWID;

-- Signatures, table séparée : N signatures par enregistrement (crypto-agilité, ADR 0001).
CREATE TABLE signature (
  source_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  idx INTEGER NOT NULL CHECK (idx >= 0),
  role TEXT NOT NULL CHECK (role IN ('EMETTEUR', 'SURSIGNATURE', 'TEMOIN')),
  alg_id INTEGER NOT NULL,
  key_id BLOB NOT NULL REFERENCES cle_publique (key_id),
  valeur BLOB NOT NULL,
  PRIMARY KEY (source_id, seq, idx),
  FOREIGN KEY (source_id, seq) REFERENCES enregistrement (source_id, seq)
) STRICT, WITHOUT ROWID;

-- Accusés de réception du serveur (preuve de dépôt), en ajout seul : jamais de statut mis à jour.
CREATE TABLE accuse (
  source_id TEXT NOT NULL,
  seq_fin INTEGER NOT NULL,
  hash_fin BLOB NOT NULL CHECK (length(hash_fin) = 64),
  lot_ref TEXT NOT NULL,
  recu_le_ms INTEGER NOT NULL,
  accuse_canon BLOB NOT NULL,
  signatures BLOB NOT NULL,
  PRIMARY KEY (source_id, seq_fin),
  FOREIGN KEY (source_id, seq_fin) REFERENCES enregistrement (source_id, seq)
) STRICT, WITHOUT ROWID;

-- INV-10 : une base réelle n'accueille aucune source F-*, une base de formation que des F-*.
CREATE TRIGGER source_mode BEFORE INSERT ON source
BEGIN
  SELECT RAISE(ABORT, 'INV-10 : source incompatible avec le mode de la base')
   WHERE (SELECT count(*) FROM base_mode) <> 1
      OR ((substr(NEW.source_id, 1, 2) = 'F-') <> ((SELECT mode FROM base_mode) = 'FORMATION'));
END;

-- INV-01 / INV-02 (ADR 0002) : revérification de la contiguïté sous BEGIN IMMEDIATE.
CREATE TRIGGER enregistrement_contiguite BEFORE INSERT ON enregistrement
BEGIN
  SELECT RAISE(ABORT, 'INV-01 : seq ou prev_hash inattendu')
   WHERE NEW.seq <> coalesce((SELECT max(seq) FROM enregistrement WHERE source_id = NEW.source_id), 0) + 1
      OR NEW.prev_hash IS NOT coalesce(
           (SELECT hash FROM enregistrement WHERE source_id = NEW.source_id ORDER BY seq DESC LIMIT 1),
           (SELECT genese_hash FROM source WHERE source_id = NEW.source_id));
  SELECT RAISE(ABORT, 'INV-02 : num_doc ou prev_type_hash inattendu')
   WHERE NEW.num_doc <> coalesce((SELECT max(num_doc) FROM enregistrement
                                   WHERE source_id = NEW.source_id AND type_enr = NEW.type_enr), 0) + 1
      OR NEW.prev_type_hash IS NOT (SELECT hash FROM enregistrement
                                     WHERE source_id = NEW.source_id AND type_enr = NEW.type_enr
                                     ORDER BY num_doc DESC LIMIT 1);
END;

-- Accusés : hash identique à l'enregistrement local et seq_fin strictement croissant.
CREATE TRIGGER accuse_coherence BEFORE INSERT ON accuse
BEGIN
  SELECT RAISE(ABORT, 'accusé : hash_fin différent de l''enregistrement local')
   WHERE NEW.hash_fin IS NOT (SELECT hash FROM enregistrement
                               WHERE source_id = NEW.source_id AND seq = NEW.seq_fin);
  SELECT RAISE(ABORT, 'accusé : seq_fin non croissant')
   WHERE NEW.seq_fin <= coalesce((SELECT max(seq_fin) FROM accuse WHERE source_id = NEW.source_id), 0);
END;

-- Tête de chaîne par source, déduite de la chaîne elle-même (aucune ligne mutable).
CREATE VIEW tete_chaine AS
  SELECT s.source_id, e.seq, e.hash
    FROM source s
    LEFT JOIN enregistrement e
      ON e.source_id = s.source_id
     AND e.seq = (SELECT max(seq) FROM enregistrement WHERE source_id = s.source_id);

-- File d'envoi : enregistrements non couverts par un accusé (état déduit par jointure).
CREATE VIEW a_envoyer AS
  SELECT e.source_id, e.seq
    FROM enregistrement e
   WHERE e.seq > coalesce((SELECT max(seq_fin) FROM accuse a WHERE a.source_id = e.source_id), 0);
";

/// Triggers d'ajout seul de toutes les tables fiscales (LEG-INALT-01).
fn triggers_ajout_seul() -> String {
    let mut sql = String::new();
    for table in TABLES_AJOUT_SEUL {
        sql.push_str(&format!(
            "CREATE TRIGGER {table}_no_upd BEFORE UPDATE ON {table}\n\
             BEGIN SELECT RAISE(ABORT, 'ajout seul : UPDATE interdit sur {table} (LEG-INALT-01)'); END;\n\
             CREATE TRIGGER {table}_no_del BEFORE DELETE ON {table}\n\
             BEGIN SELECT RAISE(ABORT, 'ajout seul : DELETE interdit sur {table} (LEG-INALT-01)'); END;\n"
        ));
    }
    sql
}

/// Texte SQL de chaque migration, par version croissante (indice 0 = version 1).
#[must_use]
pub fn migrations() -> Vec<String> {
    vec![
        format!("{MIGRATION_1}\n{}", triggers_ajout_seul()),
        crate::encaissements::MIGRATION_ENCAISSEMENT.to_owned(),
    ]
}

pub(crate) fn maintenant_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Crée une base vide (mode, `application_id`) ou applique les migrations manquantes.
/// Tout se fait sous `BEGIN IMMEDIATE` : deux ouvertures concurrentes ne migrent pas deux fois.
pub(crate) fn initialiser_ou_migrer(
    conn: &mut Connection,
    mode: Mode,
) -> Result<(), ErreurStoreLocal> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let app_id: i32 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let nb_objets: i64 = tx.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
        [],
        |r| r.get(0),
    )?;
    let neuve = app_id == 0 && version == 0 && nb_objets == 0;
    if neuve {
        tx.pragma_update(None, "application_id", application_id(mode))?;
    } else {
        controler_application_id(app_id, mode)?;
        if version > VERSION_SCHEMA {
            return Err(ErreurStoreLocal::SchemaFutur {
                trouvee: version,
                prise_en_charge: VERSION_SCHEMA,
            });
        }
    }
    let maintenant = maintenant_ms();
    for (indice, sql) in migrations().iter().enumerate() {
        let v = i64::try_from(indice)
            .ok()
            .and_then(|i| i.checked_add(1))
            .ok_or_else(|| crate::erreurs::donnee("numéro de migration"))?;
        if v <= version {
            continue;
        }
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO migration (version, hash_sql, appliquee_le_ms) VALUES (?1, ?2, ?3)",
            rusqlite::params![v, sha512(sql.as_bytes()).octets().as_slice(), maintenant],
        )?;
        tx.pragma_update(None, "user_version", v)?;
    }
    if neuve {
        tx.execute(
            "INSERT INTO base_mode (singleton, mode, cree_le_ms) VALUES (1, ?1, ?2)",
            rusqlite::params![mode.code(), maintenant],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn controler_application_id(app_id: i32, mode: Mode) -> Result<(), ErreurStoreLocal> {
    let autre = match mode {
        Mode::Reel => Mode::Formation,
        Mode::Formation => Mode::Reel,
    };
    if app_id == application_id(mode) {
        Ok(())
    } else if app_id == application_id(autre) {
        Err(ErreurStoreLocal::ModeIncompatible {
            base: autre.code(),
            demande: mode.code(),
        })
    } else {
        Err(ErreurStoreLocal::FichierEtranger {
            trouve: app_id,
            attendu: application_id(mode),
        })
    }
}

/// Objet du schéma : (type, nom, table, SQL).
pub(crate) type ObjetSchema = (String, String, String, Option<String>);

/// Objets du schéma (type, nom, table, SQL), triés : base de l'empreinte du schéma.
pub(crate) fn objets_schema(conn: &Connection) -> Result<Vec<ObjetSchema>, ErreurStoreLocal> {
    let mut stmt = conn.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema \
         WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
    )?;
    let lignes = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(lignes)
}

/// Schéma de référence : migrations appliquées à une base en mémoire.
pub(crate) fn objets_schema_reference(mode: Mode) -> Result<Vec<ObjetSchema>, ErreurStoreLocal> {
    let mut conn = Connection::open_in_memory()?;
    initialiser_ou_migrer(&mut conn, mode)?;
    objets_schema(&conn)
}
