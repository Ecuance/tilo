// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Cache local du référentiel (catalogue) reçu du serveur (schema-catalogue-prix § 6.4) :
//! fichier SQLite **distinct** de la base fiscale (`referentiel-<source>.db`), en ajout seul.
//!
//! - `ref_version` : canons des versions reçues, avec leur SHA-512 (revérifié à chaque lecture) ;
//! - `ref_jeu` : jeux reçus (racine, manifeste canonique, publication `REFERENTIEL_PUBLIE`
//!   signée du serveur, sérialisée par l'appelant) ;
//! - `ref_application` : jeux appliqués, avec le `seq` du JET `REFERENTIEL_APPLIQUE` de la
//!   chaîne fiscale qui en fait foi. La ligne est inscrite **avant** le JET (même verrou) : au
//!   démarrage, une ligne dont le JET n'existe pas (arrêt entre les deux) est ignorée.
//!
//! Le cache n'a pas de valeur probante : la preuve est la publication signée et le JET du poste ;
//! le poste revérifie tout (signatures, racine du jeu, empreintes) avant usage. Des triggers
//! refusent `UPDATE` et `DELETE` (LEG-INALT-01).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::referentiel::decoder_manifeste;

/// Clé d'une version : (domaine, objet, version).
pub type CleVersionCache = (String, String, u32);

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS ref_version (
    domaine TEXT NOT NULL,
    objet_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    canon BLOB NOT NULL,
    hash BLOB NOT NULL CHECK (length(hash) = 64),
    PRIMARY KEY (domaine, objet_id, version)
) STRICT;
CREATE TABLE IF NOT EXISTS ref_jeu (
    jeu_hash BLOB PRIMARY KEY CHECK (length(jeu_hash) = 64),
    manifeste BLOB NOT NULL,
    publication BLOB NOT NULL,
    recu_le_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS ref_application (
    id INTEGER PRIMARY KEY,
    jeu_hash BLOB NOT NULL REFERENCES ref_jeu (jeu_hash),
    jet_seq INTEGER NOT NULL CHECK (jet_seq >= 1),
    applique_le_ms INTEGER NOT NULL
) STRICT;
CREATE TRIGGER IF NOT EXISTS ref_version_sans_update BEFORE UPDATE ON ref_version
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_version en ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS ref_version_sans_delete BEFORE DELETE ON ref_version
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_version en ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS ref_jeu_sans_update BEFORE UPDATE ON ref_jeu
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_jeu en ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS ref_jeu_sans_delete BEFORE DELETE ON ref_jeu
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_jeu en ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS ref_application_sans_update BEFORE UPDATE ON ref_application
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_application en ajout seul'); END;
CREATE TRIGGER IF NOT EXISTS ref_application_sans_delete BEFORE DELETE ON ref_application
    BEGIN SELECT RAISE(ABORT, 'LEG-INALT-01 : ref_application en ajout seul'); END;
";

/// Erreurs du cache du référentiel.
#[derive(Debug, thiserror::Error)]
pub enum ErreurCacheReferentiel {
    /// Erreur SQLite.
    #[error("SQLite : {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Contenu altéré ou incohérent (empreinte, manifeste, réécriture d'une version).
    #[error("cache du référentiel altéré : {0}")]
    Altere(String),
}

fn altere(e: impl core::fmt::Display) -> ErreurCacheReferentiel {
    ErreurCacheReferentiel::Altere(e.to_string())
}

/// Jeu relu du cache (à revérifier par l'appelant).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JeuCache {
    /// Racine du jeu.
    pub jeu_hash: Vec<u8>,
    /// Manifeste canonique.
    pub manifeste: Vec<u8>,
    /// Publication sérialisée par l'appelant.
    pub publication: Vec<u8>,
    /// Canons des versions membres du manifeste.
    pub canons: BTreeMap<CleVersionCache, Vec<u8>>,
}

/// Application d'un jeu inscrite au cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationCache {
    /// Racine du jeu appliqué.
    pub jeu_hash: Vec<u8>,
    /// `seq` attendu du JET `REFERENTIEL_APPLIQUE`.
    pub jet_seq: u64,
}

/// Cache local du référentiel.
pub struct CacheReferentiel {
    conn: Connection,
}

impl core::fmt::Debug for CacheReferentiel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CacheReferentiel").finish_non_exhaustive()
    }
}

impl CacheReferentiel {
    /// Nom du fichier du cache d'une source.
    #[must_use]
    pub fn nom_fichier(source: &SourceId) -> PathBuf {
        PathBuf::from(format!("referentiel-{}.db", source.as_str()))
    }

    /// Ouvre (ou crée) le cache, en WAL avec `synchronous = FULL`.
    pub fn ouvrir(chemin: &Path) -> Result<Self, ErreurCacheReferentiel> {
        let conn = Connection::open(chemin)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.execute_batch(SCHEMA)?;
        Ok(CacheReferentiel { conn })
    }

    /// Clés des versions déjà reçues (le poste ne télécharge que les autres).
    pub fn versions_connues(&self) -> Result<BTreeSet<CleVersionCache>, ErreurCacheReferentiel> {
        let mut requete = self
            .conn
            .prepare("SELECT domaine, objet_id, version FROM ref_version")?;
        let lignes = requete.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, u32>(2)?,
            ))
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Enregistre un jeu reçu et ses nouvelles versions, en une transaction. Une version déjà
    /// présente doit avoir le même canon (jamais de réécriture) ; un jeu déjà présent est ignoré.
    pub fn enregistrer_jeu(
        &mut self,
        jeu_hash: &[u8],
        manifeste: &[u8],
        publication: &[u8],
        versions: &BTreeMap<CleVersionCache, Vec<u8>>,
        recu_le_ms: i64,
    ) -> Result<(), ErreurCacheReferentiel> {
        let tx = self.conn.transaction()?;
        for ((domaine, objet_id, version), canon) in versions {
            let existant: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT canon FROM ref_version WHERE domaine = ?1 AND objet_id = ?2 \
                     AND version = ?3",
                    params![domaine, objet_id, version],
                    |r| r.get(0),
                )
                .optional()?;
            match existant {
                Some(c) if c == *canon => {}
                Some(_) => {
                    return Err(altere(format!(
                        "{domaine} {objet_id} v{version} : canon différent de celui déjà reçu"
                    )));
                }
                None => {
                    tx.execute(
                        "INSERT INTO ref_version (domaine, objet_id, version, canon, hash) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            domaine,
                            objet_id,
                            version,
                            canon,
                            sha512(canon).octets().as_slice()
                        ],
                    )?;
                }
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO ref_jeu (jeu_hash, manifeste, publication, recu_le_ms) \
             VALUES (?1, ?2, ?3, ?4)",
            params![jeu_hash, manifeste, publication, recu_le_ms],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Inscrit l'application d'un jeu (avant le JET `REFERENTIEL_APPLIQUE` de `seq` attendu).
    pub fn noter_application(
        &mut self,
        jeu_hash: &[u8],
        jet_seq: u64,
        applique_le_ms: i64,
    ) -> Result<(), ErreurCacheReferentiel> {
        let seq = i64::try_from(jet_seq).map_err(altere)?;
        self.conn.execute(
            "INSERT INTO ref_application (jeu_hash, jet_seq, applique_le_ms) VALUES (?1, ?2, ?3)",
            params![jeu_hash, seq, applique_le_ms],
        )?;
        Ok(())
    }

    /// Applications inscrites, de la plus récente à la plus ancienne.
    pub fn applications(&self) -> Result<Vec<ApplicationCache>, ErreurCacheReferentiel> {
        let mut requete = self
            .conn
            .prepare("SELECT jeu_hash, jet_seq FROM ref_application ORDER BY id DESC")?;
        let lignes =
            requete.query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)))?;
        lignes
            .map(|l| {
                let (jeu_hash, seq) = l?;
                Ok(ApplicationCache {
                    jeu_hash,
                    jet_seq: u64::try_from(seq).map_err(altere)?,
                })
            })
            .collect()
    }

    /// Canon d'une version déjà reçue (empreinte revérifiée).
    pub fn canon(&self, cle: &CleVersionCache) -> Result<Option<Vec<u8>>, ErreurCacheReferentiel> {
        let (domaine, objet_id, version) = cle;
        let ligne: Option<(Vec<u8>, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT canon, hash FROM ref_version WHERE domaine = ?1 AND objet_id = ?2 \
                 AND version = ?3",
                params![domaine, objet_id, version],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match ligne {
            Some((canon, hash)) if sha512(&canon).octets().as_slice() == hash.as_slice() => {
                Ok(Some(canon))
            }
            Some(_) => Err(altere(format!(
                "{domaine} {objet_id} v{version} : empreinte du canon différente"
            ))),
            None => Ok(None),
        }
    }

    /// Relit un jeu et les canons de ses membres (empreintes revérifiées). `None` si le jeu est
    /// inconnu ; erreur si une version annoncée manque ou est altérée.
    pub fn charger(&self, jeu_hash: &[u8]) -> Result<Option<JeuCache>, ErreurCacheReferentiel> {
        let ligne: Option<(Vec<u8>, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT manifeste, publication FROM ref_jeu WHERE jeu_hash = ?1",
                params![jeu_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((manifeste, publication)) = ligne else {
            return Ok(None);
        };
        let membres = decoder_manifeste(&manifeste).map_err(altere)?;
        let mut canons = BTreeMap::new();
        for m in membres {
            let (canon, hash): (Vec<u8>, Vec<u8>) = self
                .conn
                .query_row(
                    "SELECT canon, hash FROM ref_version WHERE domaine = ?1 AND objet_id = ?2 \
                     AND version = ?3",
                    params![m.domaine, m.objet_id, m.version],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| {
                    altere(format!(
                        "{} {} v{} absente",
                        m.domaine, m.objet_id, m.version
                    ))
                })?;
            if sha512(&canon).octets().as_slice() != hash.as_slice() {
                return Err(altere(format!(
                    "{} {} v{} : empreinte du canon différente",
                    m.domaine, m.objet_id, m.version
                )));
            }
            canons.insert((m.domaine, m.objet_id, m.version), canon);
        }
        Ok(Some(JeuCache {
            jeu_hash: jeu_hash.to_vec(),
            manifeste,
            publication,
            canons,
        }))
    }
}
