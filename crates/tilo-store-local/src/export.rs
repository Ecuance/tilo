// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Export de contrôle du poste (archivage.md § 5, § 14 ; MS § 10.6) : écrit le format d'entrée de
//! `tilo-verify` à partir de la base locale, **sans rien modifier** (lecture seule).
//!
//! Contenu : toutes les chaînes du fichier (`donnees/enregistrements.jsonl`, `signatures.jsonl`),
//! les sources avec les paramètres de leur genèse et, comme tête attendue, le **dernier accusé du
//! serveur** (tête indépendante de la chaîne, INV-INALT-10), le trousseau des clés d'enrôlement,
//! et les compléments fournis par l'appelant : clés du serveur, pièces isolées (publications
//! `REFERENTIEL_PUBLIE` citées par les `REFERENTIEL_APPLIQUE`), jeux de référentiel appliqués.
//!
//! Les accusés eux-mêmes ne sont pas exportés : leurs signatures sont conservées dans le format de
//! l'agent de synchronisation (`AccuseReception::signatures`) ; ils sont vérifiables sur la chaîne
//! du serveur (`tilo-store-pg`). Le fichier d'ancre (empreintes des clés) n'est **jamais** écrit
//! dans l'export : il est remis au contrôleur par un autre canal (archivage.md § 14.1).

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use rusqlite::OptionalExtension as _;
use tilo_fiscal::chaine::{EnregistrementScelle, ParametresGenese};
use tilo_fiscal::export::{
    self, JeuExporte, SourceExportee, chemins, document_sources, document_trousseau, ligne_jeu,
};
use tilo_fiscal::numerotation::{Seq, Siren, SourceId};
use tilo_fiscal::signature::{AlgId, KeyId};
use tilo_fiscal::trousseau::CleVerification;

use crate::depot::{StoreLocal, empreinte, lire_enregistrements, vers_u64};
use crate::erreurs::{ErreurStoreLocal, donnee};

/// (siren, genèse, key_id ML-DSA, key_id ECDSA, tête de la source précédente).
type LigneSourceExport = (String, Vec<u8>, Vec<u8>, Vec<u8>, Option<Vec<u8>>);

/// Compléments d'un export, fournis par l'appelant (le stockage local ne les détient pas).
#[derive(Clone, Debug, Default)]
pub struct ComplementsExport {
    /// Clés publiques supplémentaires (serveur signataire des publications et des accusés).
    pub cles: Vec<CleVerification>,
    /// Pièces isolées d'autres chaînes citées par l'export (publications du serveur…).
    pub pieces: Vec<EnregistrementScelle>,
    /// Jeux de référentiel (manifeste et canons) appliqués par le poste.
    pub jeux: Vec<JeuExporte>,
}

/// Résumé d'un export écrit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResumeExport {
    /// Sources exportées.
    pub sources: usize,
    /// Enregistrements exportés (toutes sources).
    pub enregistrements: usize,
    /// Pièces isolées.
    pub pieces: usize,
    /// Jeux de référentiel.
    pub jeux: usize,
    /// Clés publiques du trousseau.
    pub cles: usize,
}

fn erreur_io(chemin: &Path, e: &std::io::Error) -> ErreurStoreLocal {
    ErreurStoreLocal::Export(format!("{} : {e}", chemin.display()))
}

/// Écrit un fichier neuf : un export existant n'est jamais écrasé.
fn ecrire_neuf(racine: &Path, relatif: &str, contenu: &str) -> Result<(), ErreurStoreLocal> {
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

fn export_err(e: &export::ErreurExport) -> ErreurStoreLocal {
    ErreurStoreLocal::Export(e.to_string())
}

impl StoreLocal {
    /// Écrit l'export de contrôle de toute la base dans `repertoire` (créé au besoin ; les
    /// fichiers ne doivent pas exister). Lecture seule de la base, dans une transaction de lecture
    /// pour un instantané cohérent.
    pub fn exporter_controle(
        &self,
        repertoire: &Path,
        complements: &ComplementsExport,
    ) -> Result<ResumeExport, ErreurStoreLocal> {
        let tx = self.conn.unchecked_transaction()?;
        let mut resume = ResumeExport::default();
        let mut sources = Vec::new();
        let mut enregistrements = String::new();
        let mut signatures = String::new();
        for source in self.sources()? {
            let (siren, genese, kpq, kcl, tete_prec): LigneSourceExport = tx.query_row(
                "SELECT siren, genese_hash, key_id_pq, key_id_cl, tete_precedente FROM source \
                 WHERE source_id = ?1",
                [source.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            let kid = |o: &[u8]| empreinte(o).map(|h| KeyId::depuis_octets(*h.octets()));
            let accuse: Option<(i64, Vec<u8>)> = tx
                .query_row(
                    "SELECT seq_fin, hash_fin FROM accuse WHERE source_id = ?1 \
                     ORDER BY seq_fin DESC LIMIT 1",
                    [source.as_str()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let tete_attendue = accuse
                .map(|(s, h)| -> Result<(Seq, _), ErreurStoreLocal> {
                    Ok((
                        Seq::depuis_lecture(vers_u64(s)?).map_err(donnee)?,
                        empreinte(&h)?,
                    ))
                })
                .transpose()?;
            sources.push(SourceExportee {
                source_id: source.clone(),
                genese: empreinte(&genese)?,
                parametres: Some(ParametresGenese {
                    siren: Siren::nouveau(&siren).map_err(donnee)?,
                    source_id: source.clone(),
                    key_id_pq: kid(&kpq)?,
                    key_id_cl: kid(&kcl)?,
                    tete_source_precedente: tete_prec.as_deref().map(empreinte).transpose()?,
                }),
                tete_attendue,
            });
            let chaine = lire_enregistrements(&tx, &source, 1, usize::MAX)?;
            let (e, s) = export::jsonl(&chaine).map_err(|e| export_err(&e))?;
            enregistrements.push_str(&e);
            signatures.push_str(&s);
            resume.sources = resume.sources.saturating_add(1);
            resume.enregistrements = resume.enregistrements.saturating_add(chaine.len());
        }
        let mut cles = complements.cles.clone();
        {
            let mut stmt =
                tx.prepare("SELECT alg_id, spki_der, source_id FROM cle_publique ORDER BY key_id")?;
            let lignes = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            for (alg, spki, source) in lignes {
                let alg = u16::try_from(alg)
                    .map(AlgId::depuis_code)
                    .map_err(|_| donnee("alg_id hors plage"))?;
                let source = SourceId::nouveau(&source).map_err(donnee)?;
                cles.push(CleVerification::nouvelle(alg, spki, Some(source)));
            }
        }
        tx.finish()?;
        resume.cles = cles.len();

        ecrire_neuf(repertoire, chemins::ENREGISTREMENTS, &enregistrements)?;
        ecrire_neuf(repertoire, chemins::SIGNATURES, &signatures)?;
        if !complements.pieces.is_empty() {
            let (e, s) = export::jsonl(&complements.pieces).map_err(|e| export_err(&e))?;
            ecrire_neuf(repertoire, chemins::PIECES, &e)?;
            ecrire_neuf(repertoire, chemins::PIECES_SIGNATURES, &s)?;
            resume.pieces = complements.pieces.len();
        }
        if !complements.jeux.is_empty() {
            let mut texte = String::new();
            for j in &complements.jeux {
                texte.push_str(&ligne_jeu(j));
                texte.push('\n');
            }
            ecrire_neuf(repertoire, chemins::JEUX, &texte)?;
            resume.jeux = complements.jeux.len();
        }
        ecrire_neuf(repertoire, chemins::SOURCES, &document_sources(&sources))?;
        ecrire_neuf(repertoire, chemins::TROUSSEAU, &document_trousseau(&cles))?;
        Ok(resume)
    }
}
