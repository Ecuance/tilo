// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Export de contrôle du serveur (archivage.md § 5, § 14 ; MS § 10.6, `tilo-verify base
//! --pg-export`) : écrit le format d'entrée de `tilo-verify` à partir du registre PostgreSQL,
//! **en lecture seule**, dans une transaction `REPEATABLE READ` (instantané cohérent).
//!
//! Contenu : toutes les chaînes du registre (postes, sites et chaînes serveur `SRV-*` avec leurs
//! accusés `ACCUSE_RECEPTION` et publications `REFERENTIEL_PUBLIE`), les sources avec leur genèse
//! et, comme tête attendue, le registre monotone `fiscal.tete_chaine` (ADR 0002), le trousseau et
//! les jeux de référentiel publiés (`referentiel.jeu` + canons). Le trousseau ne contient que
//! les clés liées par la genèse de chaque source, dont les paramètres sont exportés
//! (`genese_parametres`) : `tilo-verify` la recalcule (TECH-STO-03). Une clé étrangère à la genèse
//! est comptée dans [`ResumeExportPg::cles_ecartees`] ; ce qu'elle aurait signé ressort alors comme
//! signé d'une clé inconnue.
//!
//! L'export est écrit **en flux**, page par page : la mémoire ne dépend pas du nombre
//! d'enregistrements (archivage.md § 11.2, § 14). S'il échoue, les fichiers déjà écrits sont
//! supprimés.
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
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};

use aws_lc_rs::digest;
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
use tilo_fiscal::temps::{DateMetier, Horodatage};

use super::{
    ChaineServeur, DepotPg, ErreurDepot, charger_page, donnee, empreinte, operateur, scellement,
    trousseau, vers_i64, vers_u64,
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
    /// Clés du registre étrangères à la genèse de leur source : non exportées (TECH-STO-03).
    pub cles_ecartees: usize,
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

/// Fichiers d'un export en cours d'écriture : ce qu'il a créé est supprimé s'il n'aboutit pas.
struct Ecriture<'r> {
    racine: &'r Path,
    fichiers: Vec<PathBuf>,
    dossiers: Vec<PathBuf>,
    aboutie: bool,
}

impl<'r> Ecriture<'r> {
    const fn nouvelle(racine: &'r Path) -> Self {
        Ecriture {
            racine,
            fichiers: Vec::new(),
            dossiers: Vec::new(),
            aboutie: false,
        }
    }

    /// Ouvre un fichier neuf : un export existant n'est jamais écrasé.
    fn ouvrir(&mut self, relatif: &'static str) -> Result<FichierNeuf, ErreurDepot> {
        let chemin = self.racine.join(relatif);
        for dossier in [Some(self.racine), chemin.parent()].into_iter().flatten() {
            if !dossier.exists() {
                fs::create_dir_all(dossier).map_err(|e| erreur_io(dossier, &e))?;
                self.dossiers.push(dossier.to_owned());
            }
        }
        let fichier = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&chemin)
            .map_err(|e| erreur_io(&chemin, &e))?;
        self.fichiers.push(chemin.clone());
        Ok(FichierNeuf {
            relatif,
            chemin,
            sortie: BufWriter::new(fichier),
            hachage: digest::Context::new(&digest::SHA512),
            taille: 0,
        })
    }

    fn ecrire(
        &mut self,
        relatif: &'static str,
        contenu: &[u8],
    ) -> Result<FichierManifeste, ErreurDepot> {
        let mut f = self.ouvrir(relatif)?;
        f.ajouter(contenu)?;
        f.finir()
    }
}

impl Drop for Ecriture<'_> {
    fn drop(&mut self) {
        if self.aboutie {
            return;
        }
        for f in &self.fichiers {
            if let Err(e) = fs::remove_file(f) {
                tracing::error!(fichier = %f.display(), erreur = %e,
                    "export interrompu : suppression impossible");
            }
        }
        // Dossiers créés par cet export, vides désormais.
        for d in self.dossiers.iter().rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

/// Fichier écrit au fil de l'eau, empreinte et taille calculées au passage.
struct FichierNeuf {
    relatif: &'static str,
    chemin: PathBuf,
    sortie: BufWriter<File>,
    hachage: digest::Context,
    taille: u64,
}

impl FichierNeuf {
    fn ajouter(&mut self, octets: &[u8]) -> Result<(), ErreurDepot> {
        self.sortie
            .write_all(octets)
            .map_err(|e| erreur_io(&self.chemin, &e))?;
        self.hachage.update(octets);
        self.taille = u64::try_from(octets.len())
            .ok()
            .and_then(|n| self.taille.checked_add(n))
            .ok_or_else(|| export("fichier trop grand"))?;
        Ok(())
    }

    /// Écrit sur disque et rend l'entrée du manifeste.
    fn finir(mut self) -> Result<FichierManifeste, ErreurDepot> {
        self.sortie
            .flush()
            .and_then(|()| self.sortie.get_ref().sync_all())
            .map_err(|e| erreur_io(&self.chemin, &e))?;
        Ok(FichierManifeste {
            chemin: self.relatif.to_owned(),
            sha512: empreinte(self.hachage.finish().as_ref())?,
            taille: self.taille,
        })
    }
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
            cles_ecartees: 0,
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
        let mut ecriture = Ecriture::nouvelle(repertoire);
        let mut enregistrements = ecriture.ouvrir(chemins::ENREGISTREMENTS)?;
        let mut signatures = ecriture.ouvrir(chemins::SIGNATURES)?;
        let mut sources = Vec::with_capacity(lignes.len());
        let mut cles = Vec::new();
        for l in lignes {
            let id: String = l.try_get("source_id")?;
            let source = SourceId::nouveau(&id).map_err(donnee)?;
            let genese: Vec<u8> = l.try_get("genese_hash")?;
            let genese = empreinte(&genese)?;
            let dernier_seq: Option<i64> = l.try_get("dernier_seq")?;
            let dernier_hash: Option<Vec<u8>> = l.try_get("dernier_hash")?;
            let tete_attendue = match (dernier_seq, dernier_hash) {
                (Some(s), Some(h)) if s > 0 => Some((
                    Seq::depuis_lecture(vers_u64(s)?).map_err(donnee)?,
                    empreinte(&h)?,
                )),
                _ => None,
            };
            let mut tete = (0_u64, genese);
            loop {
                let page = charger_page(&mut tx, &id, vers_i64(tete.0)?, i64::MAX).await?;
                let (Some(premier), Some(dernier)) = (page.first(), page.last()) else {
                    break;
                };
                if tete.0 == 0 && premier.en_tete.seq.get() != 1 {
                    return Err(export(format!(
                        "chaîne {id} partiellement purgée : export en segment de reprise non pris en charge"
                    )));
                }
                tete = (dernier.en_tete.seq.get(), dernier.hash);
                let (e, s) = export::jsonl(&page).map_err(|e| export(e.to_string()))?;
                enregistrements.ajouter(e.as_bytes())?;
                signatures.ajouter(s.as_bytes())?;
                resume.enregistrements = resume.enregistrements.saturating_add(page.len());
            }
            resume.perimetre.push(PerimetreSource {
                source_id: source.clone(),
                seq_fin: tete.0,
                hash_fin: tete.1,
            });
            let connues = trousseau::cles_source(&mut tx, &source).await?;
            resume.cles_ecartees = resume.cles_ecartees.saturating_add(connues.ecartees);
            let parametres = connues.liees.map(|(parametres, liees)| {
                cles.extend(liees);
                parametres
            });
            sources.push(SourceExportee {
                source_id: source,
                genese,
                parametres,
                tete_attendue,
            });
        }
        resume.sources = sources.len();
        resume.cles = cles.len();
        let mut fichiers = vec![enregistrements.finir()?, signatures.finir()?];

        // Aucun jeu publié : pas de fichier.
        let mut jeux: Option<FichierNeuf> = None;
        let empreintes: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT DISTINCT jeu_hash FROM referentiel.jeu ORDER BY jeu_hash")
                .fetch_all(&mut *tx)
                .await?;
        for h in empreintes {
            let manifeste: Vec<u8> = sqlx::query_scalar(
                "SELECT manifeste FROM referentiel.jeu WHERE jeu_hash = $1 ORDER BY jet_seq LIMIT 1",
            )
            .bind(&h)
            .fetch_one(&mut *tx)
            .await?;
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
            let mut ligne = ligne_jeu(&JeuExporte {
                jeu_hash: empreinte(&h)?,
                manifeste,
                versions,
            });
            ligne.push('\n');
            let sortie = match &mut jeux {
                Some(f) => f,
                None => jeux.insert(ecriture.ouvrir(chemins::JEUX)?),
            };
            sortie.ajouter(ligne.as_bytes())?;
            resume.jeux = resume.jeux.saturating_add(1);
        }
        tx.commit().await?;
        if let Some(f) = jeux {
            fichiers.push(f.finir()?);
        }

        fichiers.push(ecriture.ecrire(chemins::SOURCES, document_sources(&sources).as_bytes())?);
        fichiers.push(ecriture.ecrire(chemins::TROUSSEAU, document_trousseau(&cles).as_bytes())?);
        let manifeste = document_manifeste(&fichiers).map_err(|e| export(e.to_string()))?;
        ecriture.ecrire(chemins::MANIFESTE, &manifeste)?;
        ecriture.aboutie = true;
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
