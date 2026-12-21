// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Export de contrôle du serveur (archivage.md § 5, § 14 ; MS § 10.6, `tilo-verify base
//! --pg-export`) : écrit le format d'entrée de `tilo-verify` à partir du registre PostgreSQL,
//! **en lecture seule**, dans une transaction `REPEATABLE READ` (instantané cohérent).
//!
//! Contenu : toutes les chaînes du registre (postes, sites et chaînes serveur `SRV-*` avec leurs
//! accusés `ACCUSE_RECEPTION` et publications `REFERENTIEL_PUBLIE`), les sources avec leur genèse
//! et, comme tête attendue, le registre monotone `fiscal.tete_chaine` (ADR 0002), le trousseau
//! (`fiscal.cle_source`) et les jeux de référentiel publiés (`referentiel.jeu` + canons).
//!
//! L'export se termine par `manifeste.json` (SHA-512 et taille de chaque fichier écrit).
//!
//! **Trace fiscale** ([`DepotPg::exporter_et_attester`], F-FIS-13, INA § 6.4.11) : chaque export
//! remis (back-office, serveur MCP) est attesté par un enregistrement `EXPORT` chaîné et
//! doublement signé dans la chaîne serveur, avec son miroir JET `EXPORT`, dans **une seule
//! transaction**, tête verrouillée (ADR 0002). L'enregistrement porte le périmètre (tête de chaque
//! source dans l'instantané), le format, le SHA-512 du manifeste, l'auteur et la version
//! logicielle. Il est inscrit **après** l'instantané et n'y figure donc pas : l'export N est
//! attesté par l'enregistrement visible dans les exports suivants et dans l'archive
//! ([`tilo_fiscal::attestation_export`]). Si l'inscription échoue, le répertoire d'export est
//! supprimé : l'export n'a pas lieu (TECH-JET-02). [`DepotPg::exporter_controle`] seul (lecture
//! seule, sans trace) ne sert qu'aux vérifications internes (diagnostic d'intégrité, tests).
//!
//! Limite (MVP) : une chaîne partiellement purgée (classe `TRANSACTION`) n'est pas exportée en
//! segment de reprise : l'export est refusé si une chaîne ne commence pas à `seq = 1`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use sqlx::Row;
use tilo_fiscal::attestation_export::{ExportCanonV1, PerimetreSource};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::export::{
    self, FORMAT_EXPORT, FichierManifeste, JeuExporte, SourceExportee, chemins, document_manifeste,
    document_sources, document_trousseau, ligne_jeu,
};
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::{CodeJet, RoleRef};
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::referentiel::decoder_manifeste;
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::CleVerification;

use super::{
    ChaineServeur, DepotPg, ErreurDepot, charger_enregistrement, donnee, empreinte, operateur,
    scellement, vers_u64,
};

/// Résumé d'un export écrit par le serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeExportPg {
    /// Sources exportées.
    pub sources: usize,
    /// Enregistrements exportés.
    pub enregistrements: usize,
    /// Jeux de référentiel exportés.
    pub jeux: usize,
    /// Clés publiques du trousseau.
    pub cles: usize,
    /// Périmètre : tête de chaque source dans l'instantané (genèse pour une chaîne vide).
    pub perimetre: Vec<PerimetreSource>,
    /// Fichiers listés par le manifeste.
    pub fichiers: usize,
    /// SHA-512 de `manifeste.json`.
    pub manifeste_sha512: Empreinte512,
}

/// Demande d'export attesté.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeExport {
    /// Nom du répertoire d'export (inscrit dans l'enregistrement `EXPORT`).
    pub nom: String,
    /// Finalité (`CONTROLE`, `RESTITUTION`…).
    pub finalite: String,
    /// Auteur de la demande (compte, rôle, origine, second facteur).
    pub auteur: AuteurAction,
}

/// Export écrit et attesté : résumé, enregistrement `EXPORT` et son miroir JET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportAtteste {
    /// Résumé de l'export.
    pub resume: ResumeExportPg,
    /// Enregistrement `EXPORT` scellé dans la chaîne serveur.
    pub enregistrement: EnregistrementScelle,
    /// Miroir JET `EXPORT` (`MIROIR_DE`).
    pub miroir: EnregistrementScelle,
}

fn export(detail: impl Into<String>) -> ErreurDepot {
    ErreurDepot::Export(detail.into())
}

fn erreur_io(chemin: &Path, e: &std::io::Error) -> ErreurDepot {
    ErreurDepot::Export(format!("{} : {e}", chemin.display()))
}

/// Écrit un fichier neuf : un export existant n'est jamais écrasé. Rend l'entrée du manifeste.
fn ecrire_neuf(
    racine: &Path,
    relatif: &str,
    contenu: &[u8],
) -> Result<FichierManifeste, ErreurDepot> {
    let chemin = racine.join(relatif);
    if let Some(parent) = chemin.parent() {
        fs::create_dir_all(parent).map_err(|e| erreur_io(parent, &e))?;
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&chemin)
        .map_err(|e| erreur_io(&chemin, &e))?;
    f.write_all(contenu)
        .and_then(|()| f.sync_all())
        .map_err(|e| erreur_io(&chemin, &e))?;
    Ok(FichierManifeste {
        chemin: relatif.to_owned(),
        sha512: sha512(contenu),
        taille: u64::try_from(contenu.len()).map_err(|_| export("fichier trop grand"))?,
    })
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
        let mut resume = ResumeExportPg {
            sources: 0,
            enregistrements: 0,
            jeux: 0,
            cles: 0,
            perimetre: Vec::new(),
            fichiers: 0,
            manifeste_sha512: sha512(b""),
        };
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
            let genese = empreinte(&genese)?;
            resume.perimetre.push(match chaine.last() {
                Some(d) => PerimetreSource {
                    source_id: source.clone(),
                    seq_fin: d.en_tete.seq.get(),
                    hash_fin: d.hash,
                },
                None => PerimetreSource {
                    source_id: source.clone(),
                    seq_fin: 0,
                    hash_fin: genese,
                },
            });
            sources.push(SourceExportee {
                source_id: source,
                genese,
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

        let mut fichiers = vec![
            ecrire_neuf(
                repertoire,
                chemins::ENREGISTREMENTS,
                enregistrements.as_bytes(),
            )?,
            ecrire_neuf(repertoire, chemins::SIGNATURES, signatures.as_bytes())?,
        ];
        if !jeux.is_empty() {
            fichiers.push(ecrire_neuf(repertoire, chemins::JEUX, jeux.as_bytes())?);
        }
        fichiers.push(ecrire_neuf(
            repertoire,
            chemins::SOURCES,
            document_sources(&sources).as_bytes(),
        )?);
        fichiers.push(ecrire_neuf(
            repertoire,
            chemins::TROUSSEAU,
            document_trousseau(&cles).as_bytes(),
        )?);
        let manifeste = document_manifeste(&fichiers).map_err(|e| export(e.to_string()))?;
        ecrire_neuf(repertoire, chemins::MANIFESTE, &manifeste)?;
        resume.fichiers = fichiers.len();
        resume.manifeste_sha512 = sha512(&manifeste);
        Ok(resume)
    }

    /// Écrit l'export de contrôle dans `repertoire` puis l'atteste par un enregistrement `EXPORT`
    /// et son miroir JET dans la chaîne `serveur` (une transaction, tête verrouillée). `horloge`
    /// donne l'instant présent : prise de l'instantané, puis inscription. Si l'inscription échoue,
    /// le répertoire est supprimé et l'erreur rendue : l'export n'a pas lieu (TECH-JET-02).
    pub async fn exporter_et_attester<F>(
        &self,
        serveur: &ChaineServeur,
        repertoire: &Path,
        demande: &DemandeExport,
        horloge: F,
    ) -> Result<ExportAtteste, ErreurDepot>
    where
        F: Fn() -> Result<Horodatage, String> + Sync,
    {
        demande
            .auteur
            .valider()
            .map_err(|e| export(format!("auteur : {e}")))?;
        let instantane = horloge().map_err(export)?;
        let resume = self.exporter_controle(repertoire).await?;
        let attestation = async {
            let horodatage = horloge().map_err(export)?;
            let periode_au = instantane
                .en_rfc3339()
                .get(..10)
                .and_then(|d| DateMetier::depuis_texte(d).ok())
                .ok_or_else(|| donnee("horodatage serveur illisible"))?;
            let canon = ExportCanonV1 {
                mode: serveur.source_id.mode(),
                nom: demande.nom.clone(),
                finalite: demande.finalite.clone(),
                format: FORMAT_EXPORT.to_owned(),
                periode_du: None,
                periode_au,
                sources: resume.perimetre.clone(),
                nb_enregistrements: u64::try_from(resume.enregistrements)
                    .map_err(|_| export("compteur hors plage"))?,
                nb_fichiers: u64::try_from(resume.fichiers)
                    .map_err(|_| export("compteur hors plage"))?,
                manifeste_sha512: resume.manifeste_sha512,
                auteur: demande.auteur.clone(),
                instantane,
                horodatage,
                version_logicielle: serveur.version.clone(),
            };
            self.inscrire_export(serveur, &canon).await
        }
        .await;
        match attestation {
            Ok((enregistrement, miroir)) => {
                tracing::info!(
                    nom = %demande.nom,
                    seq = enregistrement.en_tete.seq.get(),
                    "export de contrôle attesté (EXPORT)"
                );
                Ok(ExportAtteste {
                    resume,
                    enregistrement,
                    miroir,
                })
            }
            Err(e) => {
                // TECH-JET-02 : sans trace fiscale, l'export n'est pas remis.
                if let Err(io) = fs::remove_dir_all(repertoire) {
                    tracing::error!(
                        repertoire = %repertoire.display(),
                        erreur = %io,
                        "export non attesté : suppression du répertoire impossible"
                    );
                }
                Err(e)
            }
        }
    }

    /// Inscrit l'enregistrement `EXPORT` et son miroir JET `EXPORT` (`MIROIR_DE`, détails
    /// recopiés, opérateur = auteur) dans une seule transaction de la chaîne `serveur`, tête
    /// verrouillée (ADR 0002, INA § 6.3).
    pub async fn inscrire_export(
        &self,
        serveur: &ChaineServeur,
        canon: &ExportCanonV1,
    ) -> Result<(EnregistrementScelle, EnregistrementScelle), ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = canon
            .sceller(&etat, &serveur.politique, &serveur.signataires())
            .map_err(scellement)?;
        self.ajouter_serveur(&mut tx, serveur, &mut etat, &enr)
            .await?;
        let mut miroir = serveur
            .evenement(CodeJet::Export, canon.horodatage, canon.details_miroir())?
            .avec_ref(enr.reference(), RoleRef::MiroirDe);
        miroir.operateur = Some(operateur(&canon.auteur));
        let jet = self
            .jet_serveur(&mut tx, serveur, &mut etat, &miroir)
            .await?;
        tx.commit().await?;
        Ok((enr, jet))
    }
}
