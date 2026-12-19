//! Export de contrôle du serveur (archivage.md § 5, § 14 ; MS § 10.6, `tilo-verify base
//! --pg-export`) : écrit le format d'entrée de `tilo-verify` à partir du registre PostgreSQL,
//! **en lecture seule**, dans une transaction `REPEATABLE READ` (instantané cohérent).
//!
//! Contenu : toutes les chaînes du registre (postes, sites et chaînes serveur `SRV-*` avec leurs
//! accusés `ACCUSE_RECEPTION` et publications `REFERENTIEL_PUBLIE`), les sources avec leur genèse
//! et, comme tête attendue, le registre monotone `fiscal.tete_chaine` (ADR 0002), le trousseau
//! (`fiscal.cle_source`) et les jeux de référentiel publiés (`referentiel.jeu` + canons).
//!
//! Limite (MVP) : une chaîne partiellement purgée (classe `TRANSACTION`) n'est pas exportée en
//! segment de reprise : l'export est refusé si une chaîne ne commence pas à `seq = 1`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use sqlx::Row;
use tilo_fiscal::export::{
    self, JeuExporte, SourceExportee, chemins, document_sources, document_trousseau, ligne_jeu,
};
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::referentiel::decoder_manifeste;
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::trousseau::CleVerification;

use super::{DepotPg, ErreurDepot, charger_enregistrement, donnee, empreinte, vers_u64};

/// Résumé d'un export écrit par le serveur.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResumeExportPg {
    /// Sources exportées.
    pub sources: usize,
    /// Enregistrements exportés.
    pub enregistrements: usize,
    /// Jeux de référentiel exportés.
    pub jeux: usize,
    /// Clés publiques du trousseau.
    pub cles: usize,
}

fn erreur_io(chemin: &Path, e: &std::io::Error) -> ErreurDepot {
    ErreurDepot::Export(format!("{} : {e}", chemin.display()))
}

/// Écrit un fichier neuf : un export existant n'est jamais écrasé.
fn ecrire_neuf(racine: &Path, relatif: &str, contenu: &str) -> Result<(), ErreurDepot> {
    let chemin = racine.join(relatif);
    if let Some(parent) = chemin.parent() {
        fs::create_dir_all(parent).map_err(|e| erreur_io(parent, &e))?;
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&chemin)
        .map_err(|e| erreur_io(&chemin, &e))?;
    f.write_all(contenu.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(|e| erreur_io(&chemin, &e))
}

impl DepotPg {
    /// Écrit l'export de contrôle de tout le registre dans `repertoire` (créé au besoin ; les
    /// fichiers ne doivent pas exister).
    pub async fn exporter_controle(
        &self,
        repertoire: &Path,
    ) -> Result<ResumeExportPg, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        let mut resume = ResumeExportPg::default();
        let lignes = sqlx::query(
            "SELECT s.source_id, s.genese_hash, t.dernier_seq, t.dernier_hash \
             FROM fiscal.source s LEFT JOIN fiscal.tete_chaine t USING (source_id) \
             ORDER BY s.source_id",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut sources = Vec::with_capacity(lignes.len());
        let mut enregistrements = String::new();
        let mut signatures = String::new();
        for l in lignes {
            let id: String = l.try_get("source_id")?;
            let source = SourceId::nouveau(&id).map_err(donnee)?;
            let genese: Vec<u8> = l.try_get("genese_hash")?;
            let dernier_seq: Option<i64> = l.try_get("dernier_seq")?;
            let dernier_hash: Option<Vec<u8>> = l.try_get("dernier_hash")?;
            let tete_attendue = match (dernier_seq, dernier_hash) {
                (Some(s), Some(h)) if s > 0 => Some((
                    Seq::depuis_lecture(vers_u64(s)?).map_err(donnee)?,
                    empreinte(&h)?,
                )),
                _ => None,
            };
            let positions: Vec<i64> = sqlx::query_scalar(
                "SELECT seq FROM fiscal.enregistrement WHERE source_id = $1 ORDER BY seq",
            )
            .bind(&id)
            .fetch_all(&mut *tx)
            .await?;
            if positions.first().is_some_and(|s| *s != 1) {
                return Err(ErreurDepot::Export(format!(
                    "chaîne {id} partiellement purgée : export en segment de reprise non pris en charge"
                )));
            }
            let mut chaine = Vec::with_capacity(positions.len());
            for seq in positions {
                chaine.push(charger_enregistrement(&mut tx, &id, seq).await?);
            }
            let (e, s) = export::jsonl(&chaine).map_err(|e| ErreurDepot::Export(e.to_string()))?;
            enregistrements.push_str(&e);
            signatures.push_str(&s);
            resume.enregistrements = resume.enregistrements.saturating_add(chaine.len());
            sources.push(SourceExportee {
                source_id: source,
                genese: empreinte(&genese)?,
                parametres: None,
                tete_attendue,
            });
        }
        resume.sources = sources.len();

        let mut cles = Vec::new();
        for l in
            sqlx::query("SELECT alg_id, spki_der, source_id FROM fiscal.cle_source ORDER BY key_id")
                .fetch_all(&mut *tx)
                .await?
        {
            let alg: i32 = l.try_get("alg_id")?;
            let spki: Vec<u8> = l.try_get("spki_der")?;
            let source: String = l.try_get("source_id")?;
            cles.push(CleVerification::nouvelle(
                AlgId::depuis_code(u16::try_from(alg).map_err(|_| donnee("alg_id hors plage"))?),
                spki,
                Some(SourceId::nouveau(&source).map_err(donnee)?),
            ));
        }
        resume.cles = cles.len();

        let mut jeux = String::new();
        let lignes = sqlx::query(
            "SELECT DISTINCT ON (jeu_hash) jeu_hash, manifeste FROM referentiel.jeu ORDER BY jeu_hash, jet_seq",
        )
        .fetch_all(&mut *tx)
        .await?;
        for l in lignes {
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
                // Version absente : le jeu exporté sera incomplet, ce que tilo-verify rapporte.
                if let Some(c) = canon {
                    versions.insert((m.domaine, m.objet_id, m.version), c);
                }
            }
            jeux.push_str(&ligne_jeu(&JeuExporte {
                jeu_hash: empreinte(&h)?,
                manifeste,
                versions,
            }));
            jeux.push('\n');
            resume.jeux = resume.jeux.saturating_add(1);
        }
        tx.commit().await?;

        ecrire_neuf(repertoire, chemins::ENREGISTREMENTS, &enregistrements)?;
        ecrire_neuf(repertoire, chemins::SIGNATURES, &signatures)?;
        if !jeux.is_empty() {
            ecrire_neuf(repertoire, chemins::JEUX, &jeux)?;
        }
        ecrire_neuf(repertoire, chemins::SOURCES, &document_sources(&sources))?;
        ecrire_neuf(repertoire, chemins::TROUSSEAU, &document_trousseau(&cles))?;
        Ok(resume)
    }
}
