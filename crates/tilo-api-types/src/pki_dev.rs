//! PKI et dossiers de poste **de démonstration** (fonctionnalité `pki-dev`) : aucune valeur
//! probante, jamais en exploitation réelle, jamais dans le dépôt.
//!
//! - [`AutoriteDev`] : autorité de certification ECDSA P-384 / SHA-384 (seul algorithme TLS admis,
//!   ADR 0001), conservée dans `<racine>/autorite/` ; elle signe les certificats clients mTLS des
//!   postes (CN = `source_id`, MS § 7.2 étape 1) **et** le certificat du serveur de développement.
//!   Une seule autorité pour les deux rôles : simplification de démonstration (en production, PKI
//!   des postes et PKI du serveur distinctes, MS § 7.1).
//! - [`DossierPoste`] : répertoire de données d'un poste enrôlé (`<racine>/<source>/`), au format
//!   du poste Tauri (`tilo-poste.json`, `cles-developpement/`) : clés de signature ML-DSA-87
//!   (graine) et ECDSA P-384 (PKCS#8) de la chaîne réelle et de la chaîne de formation (clés
//!   distinctes, CLAUDE.md règle 4), certificat client, clés publiques du serveur.
//!
//! Une clé qui a signé n'est jamais régénérée : les fichiers sont créés en `create_new`.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use aws_lc_rs::signature::{ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P384_SHA384,
};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};

/// Nom commun de l'autorité de démonstration.
pub const NOM_AUTORITE: &str = "Tilo autorite de demonstration (aucune valeur probante)";

/// Sous-répertoire des clés de signature (format du poste Tauri).
pub const DOSSIER_CLES: &str = "cles-developpement";

/// Fichier de configuration du poste (format du poste Tauri).
pub const FICHIER_CONFIG: &str = "tilo-poste.json";

const LISEZMOI: &str = "CLES DE DEMONSTRATION TILO - AUCUNE VALEUR PROBANTE\n\
Generees par l'outil d'enrolement de demonstration (serveur MCP Tilo). Ne pas utiliser en\n\
exploitation reelle. Ne jamais les copier dans le depot.\n";

/// Erreur de la PKI ou d'un dossier de démonstration.
#[derive(Debug, thiserror::Error)]
pub enum ErreurPki {
    /// Fichier illisible ou impossible à écrire.
    #[error("{chemin} : {detail}")]
    Fichier {
        /// Chemin.
        chemin: String,
        /// Détail.
        detail: String,
    },
    /// Génération ou lecture de clé, émission de certificat.
    #[error("{0}")]
    Crypto(String),
    /// Dossier incohérent (jeu de clés incomplet, configuration illisible).
    #[error("{0}")]
    Dossier(String),
}

fn fichier(chemin: &Path, e: impl ToString) -> ErreurPki {
    ErreurPki::Fichier {
        chemin: chemin.display().to_string(),
        detail: e.to_string(),
    }
}

fn crypto(e: impl ToString) -> ErreurPki {
    ErreurPki::Crypto(e.to_string())
}

/// Écrit un fichier qui ne doit pas exister (jamais d'écrasement d'une clé).
pub fn ecrire_nouveau(chemin: &Path, octets: &[u8]) -> Result<(), ErreurPki> {
    if let Some(parent) = chemin.parent() {
        std::fs::create_dir_all(parent).map_err(|e| fichier(parent, e))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)
        .map_err(|e| fichier(chemin, e))?;
    f.write_all(octets)
        .and_then(|()| f.sync_all())
        .map_err(|e| fichier(chemin, e))
}

fn lire(chemin: &Path) -> Result<Vec<u8>, ErreurPki> {
    std::fs::read(chemin).map_err(|e| fichier(chemin, e))
}

fn lire_texte(chemin: &Path) -> Result<String, ErreurPki> {
    std::fs::read_to_string(chemin).map_err(|e| fichier(chemin, e))
}

fn parametres(cn: &str, sans: &[String]) -> Result<CertificateParams, ErreurPki> {
    let mut p = CertificateParams::new(sans.to_vec()).map_err(crypto)?;
    p.distinguished_name.push(DnType::CommonName, cn);
    p.key_identifier_method = KeyIdMethod::Sha512;
    Ok(p)
}

fn parametres_autorite() -> Result<CertificateParams, ErreurPki> {
    let mut p = parametres(NOM_AUTORITE, &[])?;
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    Ok(p)
}

/// Autorité de certification de démonstration (ECDSA P-384 / SHA-384).
pub struct AutoriteDev {
    repertoire: PathBuf,
    cle: KeyPair,
    certificat_pem: String,
}

impl core::fmt::Debug for AutoriteDev {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("AutoriteDev")
            .field("repertoire", &self.repertoire)
            .finish_non_exhaustive()
    }
}

impl AutoriteDev {
    /// Sous-répertoire de l'autorité dans la racine des dossiers de poste.
    pub const DOSSIER: &'static str = "autorite";

    /// Charge l'autorité de `<racine>/autorite/` (`ca.pem`, `ca.cle.pem`), ou la crée. Un jeu
    /// incomplet (un seul des deux fichiers) est refusé.
    pub fn charger_ou_creer(racine: &Path) -> Result<Self, ErreurPki> {
        let repertoire = racine.join(Self::DOSSIER);
        let cert = repertoire.join("ca.pem");
        let cle = repertoire.join("ca.cle.pem");
        match (cert.exists(), cle.exists()) {
            (true, true) => {}
            (false, false) => {
                let paire = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(crypto)?;
                let certificat = parametres_autorite()?.self_signed(&paire).map_err(crypto)?;
                ecrire_nouveau(&cle, paire.serialize_pem().as_bytes())?;
                ecrire_nouveau(&cert, certificat.pem().as_bytes())?;
                ecrire_nouveau(&repertoire.join("LISEZMOI.txt"), LISEZMOI.as_bytes())?;
            }
            _ => {
                return Err(ErreurPki::Dossier(format!(
                    "autorité incomplète dans {} : refus de la régénérer",
                    repertoire.display()
                )));
            }
        }
        let cle = KeyPair::from_pem(&lire_texte(&cle)?).map_err(crypto)?;
        Ok(AutoriteDev {
            repertoire,
            cle,
            certificat_pem: lire_texte(&cert)?,
        })
    }

    /// Chemin du certificat de l'autorité (PEM).
    #[must_use]
    pub fn chemin_certificat(&self) -> PathBuf {
        self.repertoire.join("ca.pem")
    }

    /// Magasin de racines contenant l'autorité.
    pub fn racines(&self) -> Result<RootCertStore, ErreurPki> {
        let mut racines = RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(self.certificat_pem.as_bytes()) {
            racines.add(c.map_err(crypto)?).map_err(crypto)?;
        }
        Ok(racines)
    }

    /// Émet un certificat feuille ECDSA P-384 (CN, noms alternatifs) : PEM du certificat et de
    /// sa clé PKCS#8.
    pub fn emettre_pem(&self, cn: &str, sans: &[String]) -> Result<(String, String), ErreurPki> {
        let paire = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(crypto)?;
        let emetteur = Issuer::new(parametres_autorite()?, &self.cle);
        let certificat = parametres(cn, sans)?
            .signed_by(&paire, &emetteur)
            .map_err(crypto)?;
        Ok((certificat.pem(), paire.serialize_pem()))
    }

    /// Certificat du serveur de développement (CN `SRV-…`, noms `127.0.0.1` et `localhost`),
    /// créé au premier appel dans `<racine>/autorite/serveur-<cn>.pem` puis relu.
    pub fn certificat_serveur(
        &self,
        cn: &str,
    ) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), ErreurPki> {
        let cert = self.repertoire.join(format!("serveur-{cn}.pem"));
        let cle = self.repertoire.join(format!("serveur-{cn}.cle.pem"));
        if !cert.exists() || !cle.exists() {
            let (c, k) = self.emettre_pem(cn, &["127.0.0.1".to_owned(), "localhost".to_owned()])?;
            ecrire_nouveau(&cle, k.as_bytes())?;
            ecrire_nouveau(&cert, c.as_bytes())?;
        }
        charger_certificat(&cert, &cle)
    }
}

/// Lit un certificat (chaîne PEM) et sa clé PKCS#8 PEM.
pub fn charger_certificat(
    cert: &Path,
    cle: &Path,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), ErreurPki> {
    let chaine = CertificateDer::pem_slice_iter(&lire(cert)?)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| fichier(cert, e))?;
    let cle_privee = PrivateKeyDer::from_pem_slice(&lire(cle)?).map_err(|e| fichier(cle, e))?;
    Ok((chaine, cle_privee))
}

/// Établissement recopié dans les tickets (format du poste Tauri).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtablissementFichier {
    /// SIREN.
    pub siren: String,
    /// SIRET.
    pub siret: String,
    /// Nom imprimé.
    pub nom: String,
    /// Adresse imprimée.
    pub adresse: String,
}

/// Exercice (format du poste Tauri).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExerciceFichier {
    /// Identifiant.
    pub id: String,
    /// Premier jour.
    pub debut: String,
    /// Dernier jour.
    pub fin: String,
}

/// Synchronisation (format du poste Tauri) ; chemins absolus ou relatifs au dossier.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncFichier {
    /// Synchronisation active.
    pub active: bool,
    /// URL du serveur.
    pub url_serveur: String,
    /// Source du serveur.
    pub serveur_id: String,
    /// Période (s).
    pub periode_secondes: u64,
    /// Autorité du serveur (PEM).
    pub ca_serveur: String,
    /// Certificat client (PEM).
    pub certificat_poste: String,
    /// Clé du certificat client (PEM).
    pub cle_poste: String,
    /// Clé publique ML-DSA-87 du serveur (SPKI DER).
    pub cle_serveur_ml_dsa_87: String,
    /// Clé publique ECDSA P-384 du serveur (SPKI DER).
    pub cle_serveur_ecdsa_p384: String,
}

/// Paramètres de vente (format du poste Tauri).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VenteFichier {
    /// Territoire de TVA.
    pub territoire: String,
    /// Régime par défaut du poste.
    pub regime_defaut: String,
    /// Régimes proposés par ticket.
    pub regimes_proposes: Vec<String>,
}

/// `tilo-poste.json` d'un poste enrôlé : champs du format du poste Tauri (`ConfigFichier`),
/// sans les champs facultatifs (périphériques simulés par défaut). Les champs inconnus du poste
/// Tauri (périphériques…) sont ignorés à la relecture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigPosteFichier {
    /// Configuration de développement (établissement fictif).
    pub developpement: bool,
    /// Code de l'établissement.
    pub etab_id: String,
    /// Code du poste.
    pub poste: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Établissement.
    pub etablissement: EtablissementFichier,
    /// Mise en service (genèse).
    pub mise_en_service: String,
    /// Exercice de la mise en service.
    pub exercice: ExerciceFichier,
    /// Exercices suivants.
    pub exercices_suivants: Vec<ExerciceFichier>,
    /// Fuseau.
    pub fuseau: String,
    /// Décalage fixe (minutes).
    pub decalage_minutes: i16,
    /// Heure de coupure (`HH:MM`).
    pub heure_coupure: String,
    /// Z automatique.
    #[serde(default)]
    pub z_automatique: bool,
    /// Seuil d'écart de caisse (centimes).
    pub seuil_ecart: i64,
    /// Justification de la version.
    pub justification_version: Option<String>,
    /// Synchronisation.
    pub synchronisation: SyncFichier,
    /// Catalogue statique de développement (faux : référentiel publié par le serveur).
    #[serde(default)]
    pub catalogue_developpement: Option<bool>,
    /// Paramètres de vente.
    pub vente: VenteFichier,
}

/// Dossier d'un poste de démonstration (`<racine>/<source>/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DossierPoste {
    /// Répertoire du poste.
    pub repertoire: PathBuf,
}

impl DossierPoste {
    /// Dossier de la source `source` sous `racine`.
    #[must_use]
    pub fn nouveau(racine: &Path, source: &str) -> Self {
        DossierPoste {
            repertoire: racine.join(source),
        }
    }

    fn graine(&self, jeu: &str) -> PathBuf {
        self.repertoire
            .join(DOSSIER_CLES)
            .join(format!("{jeu}-ml-dsa-87.graine"))
    }

    fn pkcs8(&self, jeu: &str) -> PathBuf {
        self.repertoire
            .join(DOSSIER_CLES)
            .join(format!("{jeu}-ecdsa-p384.pk8"))
    }

    /// Chemin du certificat client.
    #[must_use]
    pub fn certificat(&self) -> PathBuf {
        self.repertoire.join("tls").join("poste.pem")
    }

    /// Chemin de la clé du certificat client.
    #[must_use]
    pub fn cle_certificat(&self) -> PathBuf {
        self.repertoire.join("tls").join("poste.cle.pem")
    }

    /// Chemins des clés publiques du serveur (ML-DSA-87, ECDSA P-384), SPKI DER.
    #[must_use]
    pub fn cles_serveur(&self) -> (PathBuf, PathBuf) {
        let d = self.repertoire.join("serveur");
        (d.join("ml-dsa-87.spki.der"), d.join("ecdsa-p384.spki.der"))
    }

    /// Chemin de `tilo-poste.json`.
    #[must_use]
    pub fn config(&self) -> PathBuf {
        self.repertoire.join(FICHIER_CONFIG)
    }

    /// Vrai si le jeu de clés `jeu` (`reel`, `formation`) existe déjà.
    #[must_use]
    pub fn cles_presentes(&self, jeu: &str) -> bool {
        self.graine(jeu).exists() || self.pkcs8(jeu).exists()
    }

    /// Génère le jeu de clés `jeu` (graine ML-DSA-87 de 32 octets, PKCS#8 ECDSA P-384) ;
    /// refuse d'écraser un fichier existant.
    pub fn generer_cles(
        &self,
        jeu: &str,
    ) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
        let lisezmoi = self.repertoire.join(DOSSIER_CLES).join("LISEZMOI.txt");
        if !lisezmoi.exists() {
            ecrire_nouveau(&lisezmoi, LISEZMOI.as_bytes())?;
        }
        let mut g = [0u8; 32];
        aws_lc_rs::rand::fill(&mut g).map_err(|_| crypto("aléa indisponible"))?;
        let ec = EcdsaKeyPair::generate(&ECDSA_P384_SHA384_FIXED_SIGNING)
            .and_then(|k| k.to_pkcs8v1())
            .map_err(|_| crypto("génération ECDSA P-384 impossible"))?;
        ecrire_nouveau(&self.graine(jeu), &g)?;
        ecrire_nouveau(&self.pkcs8(jeu), ec.as_ref())?;
        self.charger_cles(jeu)
    }

    /// Relit le jeu de clés `jeu`.
    pub fn charger_cles(
        &self,
        jeu: &str,
    ) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
        let graine = self.graine(jeu);
        let octets = lire(&graine)?;
        let g: [u8; 32] = octets
            .as_slice()
            .try_into()
            .map_err(|_| fichier(&graine, "32 octets attendus"))?;
        let pq = SignataireMlDsa87::depuis_graine(&g).map_err(crypto)?;
        let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&self.pkcs8(jeu))?).map_err(crypto)?;
        Ok((pq, cl))
    }

    /// Écrit le certificat client signé par `autorite` (CN = `source`) s'il est absent.
    pub fn ecrire_certificat(&self, autorite: &AutoriteDev, source: &str) -> Result<(), ErreurPki> {
        if self.certificat().exists() && self.cle_certificat().exists() {
            return Ok(());
        }
        let (cert, cle) = autorite.emettre_pem(source, &[])?;
        ecrire_nouveau(&self.cle_certificat(), cle.as_bytes())?;
        ecrire_nouveau(&self.certificat(), cert.as_bytes())
    }

    /// Écrit les clés publiques du serveur (SPKI DER) si elles sont absentes.
    pub fn ecrire_cles_serveur(&self, spki_pq: &[u8], spki_cl: &[u8]) -> Result<(), ErreurPki> {
        let (pq, cl) = self.cles_serveur();
        if !pq.exists() {
            ecrire_nouveau(&pq, spki_pq)?;
        }
        if !cl.exists() {
            ecrire_nouveau(&cl, spki_cl)?;
        }
        Ok(())
    }

    /// Écrit `tilo-poste.json` (refuse d'écraser une configuration existante).
    pub fn ecrire_config(&self, config: &ConfigPosteFichier) -> Result<(), ErreurPki> {
        let json = serde_json::to_vec_pretty(config).map_err(crypto)?;
        ecrire_nouveau(&self.config(), &json)
    }

    /// Relit `tilo-poste.json`.
    pub fn lire_config(&self) -> Result<ConfigPosteFichier, ErreurPki> {
        let chemin = self.config();
        serde_json::from_slice(&lire(&chemin)?).map_err(|e| fichier(&chemin, e))
    }
}

/// Données d'un poste à préparer ([`DossierPoste::preparer`]).
#[derive(Clone, Debug)]
pub struct PreparationPoste {
    /// Code de l'établissement (`PIZZ`).
    pub etab_id: String,
    /// Code du poste (`P01`).
    pub poste: String,
    /// Libellé du poste.
    pub libelle: String,
    /// Établissement imprimé sur les tickets (SIREN de la chaîne serveur).
    pub etablissement: EtablissementFichier,
    /// Fuseau de l'établissement.
    pub fuseau: String,
    /// Territoire de TVA.
    pub territoire: String,
    /// Régime de consommation par défaut du poste.
    pub regime_defaut: String,
    /// Mise en service (`AAAA-MM-JJ`, genèse) : exercices civils à partir de son année.
    pub mise_en_service: String,
    /// URL du serveur (`https://…`).
    pub url_serveur: String,
    /// Source du serveur (`SRV-…`).
    pub serveur_id: String,
    /// Clé publique ML-DSA-87 du serveur (SPKI DER).
    pub spki_serveur_pq: Vec<u8>,
    /// Clé publique ECDSA P-384 du serveur (SPKI DER).
    pub spki_serveur_cl: Vec<u8>,
}

/// Nombre d'exercices civils suivants écrits dans la configuration d'un poste.
const EXERCICES_SUIVANTS: u16 = 9;

fn exercice_civil(annee: u16) -> ExerciceFichier {
    ExerciceFichier {
        id: annee.to_string(),
        debut: format!("{annee:04}-01-01"),
        fin: format!("{annee:04}-12-31"),
    }
}

impl DossierPoste {
    /// Prépare le dossier complet d'un poste neuf : clés de la chaîne réelle et de la chaîne de
    /// formation, certificat client signé par `autorite` (CN = source), clés publiques du
    /// serveur et `tilo-poste.json` (synchronisation active, référentiel du serveur). Refuse un
    /// dossier qui contient déjà des clés ou une configuration (aucune clé n'est écrasée).
    /// Renvoie les signataires de la chaîne réelle (clés publiques à enrôler).
    pub fn preparer(
        &self,
        autorite: &AutoriteDev,
        p: &PreparationPoste,
    ) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
        if self.cles_presentes("reel") || self.config().exists() {
            return Err(ErreurPki::Dossier(format!(
                "le dossier {} existe déjà : le déplacer avant de réenrôler (aucune clé n'est \
                 écrasée)",
                self.repertoire.display()
            )));
        }
        let annee: u16 = p
            .mise_en_service
            .get(..4)
            .and_then(|a| a.parse().ok())
            .ok_or_else(|| {
                ErreurPki::Dossier(format!("mise en service illisible : {}", p.mise_en_service))
            })?;
        let source = format!("P-{}-{}", p.etab_id, p.poste);
        let cles = self.generer_cles("reel")?;
        self.generer_cles("formation")?;
        self.ecrire_certificat(autorite, &source)?;
        self.ecrire_cles_serveur(&p.spki_serveur_pq, &p.spki_serveur_cl)?;
        let (cle_pq, cle_cl) = self.cles_serveur();
        let config = ConfigPosteFichier {
            developpement: true,
            etab_id: p.etab_id.clone(),
            poste: p.poste.clone(),
            libelle_poste: p.libelle.clone(),
            etablissement: p.etablissement.clone(),
            mise_en_service: p.mise_en_service.clone(),
            exercice: exercice_civil(annee),
            exercices_suivants: (1..=EXERCICES_SUIVANTS)
                .filter_map(|i| annee.checked_add(i).map(exercice_civil))
                .collect(),
            fuseau: p.fuseau.clone(),
            decalage_minutes: 60,
            heure_coupure: "04:00".to_owned(),
            z_automatique: true,
            seuil_ecart: 1_000,
            justification_version: None,
            synchronisation: SyncFichier {
                active: true,
                url_serveur: p.url_serveur.clone(),
                serveur_id: p.serveur_id.clone(),
                periode_secondes: 30,
                ca_serveur: autorite.chemin_certificat().display().to_string(),
                certificat_poste: self.certificat().display().to_string(),
                cle_poste: self.cle_certificat().display().to_string(),
                cle_serveur_ml_dsa_87: cle_pq.display().to_string(),
                cle_serveur_ecdsa_p384: cle_cl.display().to_string(),
            },
            catalogue_developpement: Some(false),
            vente: VenteFichier {
                territoire: p.territoire.clone(),
                regime_defaut: p.regime_defaut.clone(),
                regimes_proposes: vec!["SUR_PLACE".to_owned(), "A_EMPORTER".to_owned()],
            },
        };
        self.ecrire_config(&config)?;
        Ok(cles)
    }
}

/// Sous-répertoire des clés de démonstration des chaînes serveur d'établissement.
pub const DOSSIER_SERVEURS: &str = "serveurs";

/// Clés de démonstration de la chaîne serveur `source` (`SRV-<etablissement>`, une chaîne par
/// établissement : la publication du référentiel d'un établissement est signée par sa chaîne,
/// schema-catalogue-prix § 6.4) dans `<racine>/serveurs/<source>/` : graine ML-DSA-87 et PKCS#8
/// ECDSA P-384, créées au premier appel puis relues ; un jeu incomplet est refusé.
pub fn cles_chaine_serveur(
    racine: &Path,
    source: &str,
) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
    let dossier = DossierPoste {
        repertoire: racine.join(DOSSIER_SERVEURS).join(source),
    };
    match (
        dossier.graine("serveur").exists(),
        dossier.pkcs8("serveur").exists(),
    ) {
        (true, true) => dossier.charger_cles("serveur"),
        (false, false) => dossier.generer_cles("serveur"),
        _ => Err(ErreurPki::Dossier(format!(
            "clés de {source} incomplètes dans {} : refus de les régénérer",
            dossier.repertoire.display()
        ))),
    }
}

/// Vrai si les clés de démonstration de la chaîne serveur `source` existent sous `racine`.
#[must_use]
pub fn cles_chaine_serveur_presentes(racine: &Path, source: &str) -> bool {
    DossierPoste {
        repertoire: racine.join(DOSSIER_SERVEURS).join(source),
    }
    .cles_presentes("serveur")
}

impl DossierPoste {
    /// Rattache un poste **jamais acquitté** (`base_locale` faux : aucun accusé d'une chaîne serveur) à la chaîne serveur
    /// `serveur_id` : clés publiques du serveur et `serveur_id` de `tilo-poste.json` remplacés
    /// (fichiers de configuration, aucune donnée fiscale). Refusé dès qu'un enregistrement du poste a
    /// été acquitté : ses accusés dépendent alors de la chaîne d'origine. Rend vrai
    /// si le dossier a été modifié.
    pub fn rattacher_serveur(
        &self,
        serveur_id: &str,
        spki_pq: &[u8],
        spki_cl: &[u8],
        base_locale: bool,
    ) -> Result<bool, ErreurPki> {
        let mut config = self.lire_config()?;
        if config.synchronisation.serveur_id == serveur_id {
            return Ok(false);
        }
        if base_locale {
            return Err(ErreurPki::Dossier(format!(
                "{} : poste déjà démarré avec la chaîne {}, rattachement à {serveur_id} refusé",
                self.repertoire.display(),
                config.synchronisation.serveur_id
            )));
        }
        let (pq, cl) = self.cles_serveur();
        for (chemin, octets) in [(&pq, spki_pq), (&cl, spki_cl)] {
            std::fs::write(chemin, octets).map_err(|e| fichier(chemin, e))?;
        }
        config.synchronisation.serveur_id = serveur_id.to_owned();
        let json = serde_json::to_vec_pretty(&config).map_err(crypto)?;
        let chemin = self.config();
        std::fs::write(&chemin, json).map_err(|e| fichier(&chemin, e))?;
        Ok(true)
    }
}

/// SIRET fictif de démonstration : SIREN suivi du plus petit NIC qui satisfait la clé de Luhn.
#[must_use]
pub fn siret_fictif(siren: &str) -> String {
    for nic in 0..100_000u32 {
        let candidat = format!("{siren}{nic:05}");
        let somme: u32 = candidat
            .bytes()
            .rev()
            .enumerate()
            .map(|(i, c)| {
                let d = u32::from(c.saturating_sub(b'0'));
                if i % 2 == 1 {
                    let x = d * 2;
                    if x > 9 { x - 9 } else { x }
                } else {
                    d
                }
            })
            .sum();
        if somme.is_multiple_of(10) {
            return candidat;
        }
    }
    format!("{siren}00000")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tilo_fiscal::signature::Signataire as _;

    #[test]
    fn autorite_dossier_et_certificats() {
        let dir = tempfile::tempdir().unwrap();
        let a = AutoriteDev::charger_ou_creer(dir.path()).unwrap();
        let b = AutoriteDev::charger_ou_creer(dir.path()).unwrap();
        assert_eq!(
            a.certificat_pem, b.certificat_pem,
            "autorité relue, jamais régénérée"
        );
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        let (pq, cl) = d.generer_cles("reel").unwrap();
        assert!(d.generer_cles("reel").is_err(), "jamais d'écrasement");
        let (pq2, cl2) = d.charger_cles("reel").unwrap();
        assert_eq!(pq.key_id(), pq2.key_id());
        assert_eq!(cl.key_id(), cl2.key_id());
        d.ecrire_certificat(&b, "P-PIZZ-P01").unwrap();
        let (chaine, cle) = charger_certificat(&d.certificat(), &d.cle_certificat()).unwrap();
        // Le certificat émis par l'autorité relue est accepté par une configuration TLS.
        let (srv, cle_srv) = a.certificat_serveur("SRV-DEV").unwrap();
        assert!(crate::tls::config_client(a.racines().unwrap(), chaine, cle).is_ok());
        assert!(crate::tls::config_serveur(srv, cle_srv, b.racines().unwrap()).is_ok());
    }

    #[test]
    fn siret_fictif_luhn() {
        assert_eq!(siret_fictif("000000000"), "00000000000000");
        assert_eq!(siret_fictif("123456789").len(), 14);
    }
}
