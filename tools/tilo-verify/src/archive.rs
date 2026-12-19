//! Vérification complète d'une archive `FR-TILO-ARCHIVE/1` (archivage.md § 14.2, commande
//! `tilo-verify archive`) :
//!
//! 1. conteneur `FR-TILO-ZIP/1` lu strictement ([`crate::zip`]) ;
//! 2. manifeste JCS relu sans perte (schéma fermé de `tilo-fiscal`), contrôles internes
//!    (`ManifesteArchiveV1::valider` : nommage, couverture, racine de Merkle, rétention ≥ 10 ans) ;
//! 3. chaque entrée du ZIP listée au manifeste avec sa taille, son SHA-512 et son nombre de lignes,
//!    et réciproquement (AR § 8.1) ;
//! 4. signature détachée du manifeste (`manifeste.sig.json`, ML-DSA-87 **et** ECDSA P-384 de la
//!    chaîne `SRV-A`) et jeton RFC 3161 `manifeste.tsr` sur le SHA-512 du manifeste ;
//! 5. chaînes fiscales du ZIP vérifiées comme un export (chaînage, signatures, JET, contrôles
//!    métier), tête attendue = `hash_sortie` de la couverture (troncature détectée) ;
//! 6. couverture recalculée depuis les enregistrements (intervalles, comptes, plages de
//!    `num_doc`, racines de Merkle par source et de l'archive, AR § 8.2) ;
//! 7. sceau externe, s'il est fourni : `.zip.sha512`, `.zip.sig` (`FR-TILO-SCEAU/1`) et
//!    `.zip.tsr` sur le SHA-512 du ZIP complet (AR § 9.3).
//!
//! Codes de sortie (AR § 14.4) : 1 falsification ou corruption, 2 entrée manquante, 3 conforme avec
//! avertissements (ancre externe, certificat de TSA reconnu ou sceau externe non fournis,
//! signature de TSA non vérifiable),
//! 4 format non pris en charge.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tilo_fiscal::archive::{CouvertureArchive, ManifesteArchiveV1};
use tilo_fiscal::canon;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::sceau::{ContexteSceau, ErreurSceau, Sceau, SignatureManifeste};
use tilo_fiscal::signature::{Verificateur, verificateurs_croises};

use crate::horodatage::{SignatureTsa, verifier_jeton};
use crate::lecture::{ErreurLecture, Export, Fichiers, Memoire};
use crate::rapport::{
    AnomalieRapport, GRAVITE_INCOMPLET, GRAVITE_INTEGRITE, Rapport, ResumeArchive,
};
use crate::verification::{Options, verifier_export};
use crate::zip::{FICHIERS_FINAUX, lire_zip};

/// Chemins normalisés dans l'archive (AR § 6.2 ; formats d'entrée de l'outil, README).
pub mod chemins {
    /// Enregistrements scellés (fait foi).
    pub const ENREGISTREMENTS: &str = "donnees/enregistrements.jsonl";
    /// Signatures des enregistrements.
    pub const SIGNATURES: &str = "donnees/signatures.jsonl";
    /// Déclaration des sources (`TILO-VERIFY-SOURCES/1`) : genèse ou reprise, tête attendue.
    pub const SOURCES: &str = "preuves/sources.json";
    /// Racines de Merkle (lisible, informatif).
    pub const MERKLE: &str = "preuves/merkle.json";
    /// Trousseau des clés publiques (`TILO-VERIFY-TROUSSEAU/1`, en attendant la PKI).
    pub const TROUSSEAU: &str = "pki/trousseau.json";
    /// Jeux de référentiel cités.
    pub const JEUX: &str = "referentiel/jeux.jsonl";
    /// Manifeste JCS.
    pub const MANIFESTE: &str = "manifeste.json";
    /// Signature détachée du manifeste.
    pub const SIGNATURE_MANIFESTE: &str = "manifeste.sig.json";
    /// Jeton RFC 3161 du manifeste.
    pub const JETON_MANIFESTE: &str = "manifeste.tsr";
}

/// Source dont les clés scellent le manifeste et le ZIP (AR § 9.2).
pub const SOURCE_SCEAU: &str = "SRV-A";

/// Nombre de lignes déclaré au manifeste pour un fichier texte ligne à ligne (JSONL, CSV) :
/// nombre de fins de ligne `\n`. `None` pour les autres fichiers.
#[must_use]
pub fn nombre_lignes(chemin: &str, contenu: &[u8]) -> Option<u64> {
    (chemin.ends_with(".jsonl") || chemin.ends_with(".csv"))
        .then(|| u64::try_from(contenu.iter().filter(|b| **b == b'\n').count()).unwrap_or(u64::MAX))
}

/// Fichiers compagnons d'une archive (sceau externe, AR § 9.3).
#[derive(Debug, Clone, Default)]
pub struct Compagnons {
    /// `<nom>.zip.sha512`.
    pub sha512: Option<Vec<u8>>,
    /// `<nom>.zip.sig`.
    pub sceau: Option<Vec<u8>>,
    /// `<nom>.zip.tsr`.
    pub jeton: Option<Vec<u8>>,
}

impl Compagnons {
    /// Lit les compagnons présents à côté du fichier ZIP (absents : `None`).
    pub fn a_cote_de(zip: &Path) -> Result<Self, ErreurLecture> {
        let lire = |suffixe: &str| -> Result<Option<Vec<u8>>, ErreurLecture> {
            let mut nom = zip.as_os_str().to_owned();
            nom.push(suffixe);
            let chemin = PathBuf::from(nom);
            if chemin.is_file() {
                std::fs::read(&chemin)
                    .map(Some)
                    .map_err(|erreur| ErreurLecture::Io {
                        chemin: chemin.to_string_lossy().into_owned(),
                        erreur,
                    })
            } else {
                Ok(None)
            }
        };
        Ok(Compagnons {
            sha512: lire(".sha512")?,
            sceau: lire(".sig")?,
            jeton: lire(".tsr")?,
        })
    }
}

struct Constat {
    anomalies: Vec<AnomalieRapport>,
    avertissements: Vec<String>,
    controles: Vec<String>,
}

impl Constat {
    fn anomalie(
        &mut self,
        code: &'static str,
        invariant: &'static str,
        gravite: &'static str,
        message: String,
    ) {
        self.anomalies.push(AnomalieRapport {
            code,
            invariant,
            message,
            index: None,
            seq: None,
            position: None,
            type_enr: None,
            gravite,
        });
    }

    fn integrite(
        &mut self,
        code: &'static str,
        invariant: &'static str,
        message: impl Into<String>,
    ) {
        self.anomalie(code, invariant, GRAVITE_INTEGRITE, message.into());
    }

    fn incomplet(
        &mut self,
        code: &'static str,
        invariant: &'static str,
        message: impl Into<String>,
    ) {
        self.anomalie(code, invariant, GRAVITE_INCOMPLET, message.into());
    }
}

fn lire_manifeste(octets: &[u8]) -> Result<ManifesteArchiveV1, ErreurLecture> {
    // Format et version d'abord : une archive plus récente que l'outil donne le code 4.
    let valeur = canon::decoder(octets)
        .map_err(|e| ErreurLecture::Integrite(format!("manifeste.json non canonique : {e}")))?;
    let champ = |k: &str| valeur.en_objet().and_then(|o| o.get(k)).cloned();
    let format = champ("format").and_then(|v| v.en_chaine().map(str::to_owned));
    let version = champ("format_version").and_then(|v| v.en_entier());
    if format.as_deref() != Some(tilo_fiscal::archive::FORMAT)
        || version != Some(tilo_fiscal::archive::FORMAT_VERSION)
    {
        return Err(ErreurLecture::FormatNonPrisEnCharge {
            chemin: chemins::MANIFESTE.to_owned(),
            detail: format!("format {format:?} version {version:?} (attendu FR-TILO-ARCHIVE 1)"),
        });
    }
    let m = ManifesteArchiveV1::depuis_canon(octets)
        .map_err(|e| ErreurLecture::Integrite(format!("manifeste.json invalide : {e}")))?;
    // Relu sans perte : le manifeste doit être exactement son encodage canonique.
    if canon::encoder(&m.en_valeur()).ok().as_deref() != Some(octets) {
        return Err(ErreurLecture::Integrite(
            "manifeste.json : octets différents de l'encodage canonique (JCS)".to_owned(),
        ));
    }
    Ok(m)
}

fn controler_fichiers(
    m: &ManifesteArchiveV1,
    contenus: &BTreeMap<String, Vec<u8>>,
    constat: &mut Constat,
) {
    let declares: BTreeMap<&str, _> = m.fichiers.iter().map(|f| (f.chemin.as_str(), f)).collect();
    for (chemin, contenu) in contenus {
        if FICHIERS_FINAUX.contains(&chemin.as_str()) {
            continue;
        }
        let Some(f) = declares.get(chemin.as_str()) else {
            constat.integrite(
                "ENTREE_NON_LISTEE",
                "AR-8.1",
                format!("{chemin} : entrée du ZIP absente du manifeste (ajout)"),
            );
            continue;
        };
        if u64::try_from(contenu.len()).ok() != Some(f.taille) || sha512(contenu) != f.empreinte {
            constat.integrite(
                "EMPREINTE_FICHIER",
                "AR-8.1",
                format!("{chemin} : taille ou SHA-512 différent du manifeste (fichier modifié)"),
            );
        } else if f.lignes != nombre_lignes(chemin, contenu) {
            constat.integrite(
                "LIGNES_FICHIER",
                "AR-8.1",
                format!("{chemin} : nombre de lignes différent du manifeste"),
            );
        }
    }
    for f in &m.fichiers {
        if !contenus.contains_key(&f.chemin) {
            constat.incomplet(
                "FICHIER_MANQUANT",
                "AR-14.4",
                format!("{} : fichier listé au manifeste absent du ZIP", f.chemin),
            );
        }
    }
    constat.controles.push(format!(
        "{} fichiers recoupés avec le manifeste (taille, SHA-512, lignes)",
        m.fichiers.len()
    ));
}

fn controler_couverture(m: &ManifesteArchiveV1, export: &Export, constat: &mut Constat) {
    let couvertes: BTreeSet<&SourceId> = m.couverture.iter().map(|c| &c.source_id).collect();
    for s in export.chaines.keys().filter(|s| !couvertes.contains(s)) {
        constat.integrite(
            "HORS_COUVERTURE",
            "AR-4.2",
            format!("{s} : enregistrements présents mais source absente de la couverture"),
        );
    }
    for c in &m.couverture {
        let Some(chaine) = export.chaines.get(&c.source_id) else {
            constat.incomplet(
                "COUVERTURE_ABSENTE",
                "AR-4.2",
                format!(
                    "{} : source couverte sans enregistrement dans l'archive",
                    c.source_id
                ),
            );
            continue;
        };
        match CouvertureArchive::depuis_enregistrements(&chaine.enregistrements) {
            Ok(recalculee) if recalculee == *c => {}
            Ok(_) => constat.integrite(
                "COUVERTURE_INCOHERENTE",
                "AR-8.2",
                format!(
                    "{} : couverture recalculée (intervalle, hashes d'entrée et de sortie, comptes, racine de Merkle) différente du manifeste",
                    c.source_id
                ),
            ),
            Err(e) => constat.integrite(
                "COUVERTURE_INCOHERENTE",
                "AR-4.2",
                format!("{} : {e}", c.source_id),
            ),
        }
    }
    constat.controles.push(format!(
        "couverture et racines de Merkle recalculées pour {} source(s)",
        m.couverture.len()
    ));
}

/// Options de vérification d'une archive.
#[derive(Debug, Clone, Default)]
pub struct OptionsArchive {
    /// Ancre de confiance externe des clés (`TILO-VERIFY-ANCRE/1`), fournie hors archive.
    pub ancre: Option<PathBuf>,
    /// SHA-512 des certificats de TSA reconnus, obtenus hors archive (option `--tsa-certificat`) :
    /// sans eux, l'origine des jetons n'est pas établie (avertissement).
    pub tsa_certificats: BTreeSet<Empreinte512>,
    /// Ignorer les fichiers compagnons.
    pub sans_compagnons: bool,
}

fn controler_jeton(
    nom: &str,
    jeton: Option<&[u8]>,
    empreinte: &Empreinte512,
    obligatoire: bool,
    tsa_reconnues: &BTreeSet<Empreinte512>,
    constat: &mut Constat,
) {
    let Some(jeton) = jeton else {
        if obligatoire {
            constat.incomplet("HORODATAGE_ABSENT", "AR-9.4", format!("{nom} absent"));
        } else {
            constat.avertissements.push(format!(
                "{nom} non fourni : date certaine de l'archive complète non vérifiée"
            ));
        }
        return;
    };
    match verifier_jeton(jeton, empreinte, None) {
        Ok(j) => {
            constat.controles.push(format!(
                "{nom} : horodatage RFC 3161 du {} (série {}, politique {})",
                j.date, j.serie, j.politique
            ));
            match j.signature {
                SignatureTsa::Verifiee(alg) => constat
                    .controles
                    .push(format!("{nom} : signature de la TSA vérifiée ({alg})")),
                SignatureTsa::NonVerifiee(motif) => constat.avertissements.push(format!(
                    "{nom} : signature de la TSA non vérifiée : {motif}"
                )),
            }
            match j.certificat_tsa_sha512 {
                Some(c) if tsa_reconnues.contains(&c) => constat.controles.push(format!(
                    "{nom} : certificat de la TSA reconnu (empreinte fournie hors archive)"
                )),
                Some(c) if !tsa_reconnues.is_empty() => constat.integrite(
                    "HORODATAGE_TSA_INCONNUE",
                    "AR-9.4",
                    format!(
                        "{nom} : certificat de TSA {} absent des certificats reconnus (--tsa-certificat)",
                        c.en_hex().get(..16).unwrap_or_default()
                    ),
                ),
                _ => constat.avertissements.push(format!(
                    "{nom} : origine du jeton non établie (aucun certificat de TSA reconnu fourni par --tsa-certificat ; liste de confiance, LCR et OCSP non validées par cette version)"
                )),
            }
        }
        Err(e) => constat.integrite("HORODATAGE_INVALIDE", "AR-9.4", format!("{nom} : {e}")),
    }
}

fn controler_signature(
    quoi: &str,
    r: Result<(), ErreurSceau>,
    code: &'static str,
    constat: &mut Constat,
) -> Result<(), ErreurLecture> {
    match r {
        Ok(()) => {
            constat.controles.push(format!(
                "{quoi} : ML-DSA-87 et ECDSA P-384 vérifiées (aws-lc-rs ET RustCrypto)"
            ));
            Ok(())
        }
        Err(ErreurSceau::Format(f)) => Err(ErreurLecture::FormatNonPrisEnCharge {
            chemin: quoi.to_owned(),
            detail: f,
        }),
        Err(e) => {
            constat.integrite(code, "AR-9.2 (ADR 0001)", format!("{quoi} : {e}"));
            Ok(())
        }
    }
}

/// Vérifie une archive en mémoire. `nom` est le nom de fichier attendu (comparé au manifeste et
/// au sceau) ; `ancre` : ancre de confiance externe (`TILO-VERIFY-ANCRE/1`).
#[allow(clippy::too_many_lines)]
pub fn verifier_archive(
    zip: &[u8],
    nom: &str,
    compagnons: &Compagnons,
    options: &OptionsArchive,
) -> Result<Rapport, ErreurLecture> {
    let entrees = lire_zip(zip).map_err(|e| ErreurLecture::Integrite(e.to_string()))?;
    let nb_entrees = entrees.len();
    let contenus: BTreeMap<String, Vec<u8>> =
        entrees.into_iter().map(|e| (e.chemin, e.contenu)).collect();
    let obtenir = |c: &str| {
        contenus
            .get(c)
            .ok_or_else(|| ErreurLecture::Incomplet(format!("{c} absent de l'archive")))
    };
    let manifeste_octets = obtenir(chemins::MANIFESTE)?;
    let manifeste = lire_manifeste(manifeste_octets)?;
    let manifeste_sha512 = sha512(manifeste_octets);
    let zip_sha512 = sha512(zip);
    let mut constat = Constat {
        anomalies: Vec::new(),
        avertissements: Vec::new(),
        controles: vec!["conteneur conforme au profil FR-TILO-ZIP/1 (lecture stricte)".to_owned()],
    };
    match manifeste.valider() {
        Ok(()) => constat.controles.push(
            "manifeste : règles internes (nommage, couverture, Merkle, rétention ≥ 10 ans)"
                .to_owned(),
        ),
        Err(e) => constat.integrite("MANIFESTE_INCOHERENT", "AR-8.1", e.to_string()),
    }
    if manifeste.nom != nom {
        constat.integrite(
            "NOM_ARCHIVE",
            "AR-6.1",
            format!("fichier nommé {nom} mais manifeste de {}", manifeste.nom),
        );
    }
    controler_fichiers(&manifeste, &contenus, &mut constat);

    // Chaînes fiscales du ZIP, vérifiées comme un export (mêmes contrôles, mêmes codes).
    let prefixe = format!("{nom}!");
    let chemin = |c: &str| PathBuf::from(format!("{prefixe}{c}"));
    let mut memoire = Memoire::new();
    for (c, contenu) in &contenus {
        memoire.insert(chemin(c), contenu.clone());
    }
    let present = |c: &str| contenus.contains_key(c).then(|| chemin(c));
    let fichiers = Fichiers {
        enregistrements: present(chemins::ENREGISTREMENTS).into_iter().collect(),
        signatures: present(chemins::SIGNATURES).into_iter().collect(),
        trousseau: present(chemins::TROUSSEAU),
        sources: present(chemins::SOURCES),
        politiques: Vec::new(),
        politiques_integrees: true,
        pieces: Vec::new(),
        pieces_signatures: Vec::new(),
        jeux: present(chemins::JEUX).into_iter().collect(),
        ancre: options.ancre.clone(),
        memoire,
    };
    let export = fichiers.lire()?;
    let mut rapport = verifier_export(
        &export,
        &Options {
            tetes: BTreeMap::new(),
            exiger_tete: true,
        },
    )?;
    controler_couverture(&manifeste, &export, &mut constat);

    // Signature détachée du manifeste et sceau externe : clés de SRV-A du trousseau.
    let source =
        SourceId::nouveau(SOURCE_SCEAU).map_err(|e| ErreurLecture::Usage(e.to_string()))?;
    let croises = verificateurs_croises();
    let verificateurs: Vec<&dyn Verificateur> =
        croises.iter().map(|v| v as &dyn Verificateur).collect();
    let cx = ContexteSceau {
        trousseau: &export.trousseau,
        source: &source,
        politiques: &export.politiques,
        verificateurs: &verificateurs,
    };
    let sig = obtenir(chemins::SIGNATURE_MANIFESTE)?;
    let r = SignatureManifeste::depuis_canon(sig).and_then(|s| {
        if s.mode != manifeste.mode() {
            return Err(ErreurSceau::Invalide(
                "mode de la signature ≠ mode du manifeste".to_owned(),
            ));
        }
        s.verifier(manifeste_octets, &cx)
    });
    controler_signature(
        chemins::SIGNATURE_MANIFESTE,
        r,
        "MANIFESTE_SIGNATURE_INVALIDE",
        &mut constat,
    )?;
    controler_jeton(
        chemins::JETON_MANIFESTE,
        contenus.get(chemins::JETON_MANIFESTE).map(Vec::as_slice),
        &manifeste_sha512,
        true,
        &options.tsa_certificats,
        &mut constat,
    );

    // Sceau externe (fichiers compagnons, AR § 9.3).
    match &compagnons.sha512 {
        None => constat
            .avertissements
            .push(format!("{nom}.sha512 non fourni")),
        Some(ligne) => {
            let attendu = tilo_fiscal::sceau::ligne_sha512sum(nom, &zip_sha512);
            if ligne.as_slice() == attendu.as_bytes() {
                constat
                    .controles
                    .push(format!("{nom}.sha512 : empreinte du ZIP conforme"));
            } else {
                constat.integrite(
                    "SCEAU_EXTERNE_INVALIDE",
                    "AR-9.3",
                    format!(
                        "{nom}.sha512 : empreinte ou nom différent du ZIP (archive modifiée ?)"
                    ),
                );
            }
        }
    }
    match &compagnons.sceau {
        None => constat.avertissements.push(format!(
            "{nom}.sig non fourni : signature du ZIP complet non vérifiée (archive autoportante vérifiée seulement)"
        )),
        Some(octets) => {
            let r = Sceau::depuis_canon(octets).and_then(|s| {
                if s.fichier != nom || s.manifeste_sha512 != manifeste_sha512 || s.mode != manifeste.mode() {
                    return Err(ErreurSceau::Invalide(
                        "sceau d'une autre archive (nom, manifeste ou mode différent)".to_owned(),
                    ));
                }
                s.verifier(zip, &cx)
            });
            controler_signature(&format!("{nom}.sig"), r, "SCEAU_EXTERNE_INVALIDE", &mut constat)?;
        }
    }
    controler_jeton(
        &format!("{nom}.tsr"),
        compagnons.jeton.as_deref(),
        &zip_sha512,
        false,
        &options.tsa_certificats,
        &mut constat,
    );

    rapport.anomalies_generales.extend(constat.anomalies);
    rapport.avertissements.extend(constat.avertissements);
    rapport.archive = Some(ResumeArchive {
        nom: nom.to_owned(),
        zip_sha512: zip_sha512.en_hex(),
        manifeste_sha512: manifeste_sha512.en_hex(),
        nature: manifeste.nature.clone(),
        exercice: (
            manifeste.exercice.0.en_texte(),
            manifeste.exercice.1.en_texte(),
        ),
        nb_entrees,
        merkle_racine: manifeste.merkle_racine_archive.en_hex(),
        retain_until: manifeste.retain_until.en_texte(),
        controles: constat.controles,
    });
    rapport.recalculer();
    Ok(rapport)
}

/// Vérifie le fichier ZIP `chemin` et ses compagnons s'ils sont à côté (sauf
/// `options.sans_compagnons`).
pub fn verifier_fichier_archive(
    chemin: &Path,
    options: &OptionsArchive,
) -> Result<Rapport, ErreurLecture> {
    let zip = std::fs::read(chemin).map_err(|erreur| ErreurLecture::Io {
        chemin: chemin.to_string_lossy().into_owned(),
        erreur,
    })?;
    let nom = chemin
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| ErreurLecture::Usage("chemin d'archive sans nom de fichier".to_owned()))?;
    let compagnons = if options.sans_compagnons {
        Compagnons::default()
    } else {
        Compagnons::a_cote_de(chemin)?
    };
    verifier_archive(&zip, &nom, &compagnons, options)
}
