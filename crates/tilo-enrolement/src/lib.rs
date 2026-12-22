// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-enrolement — enrôlement des postes de caisse (code de production)
//!
//! Extrait de l'ancienne fonctionnalité `pki-dev` de `tilo-api-types` : ce qui sert à enrôler un
//! poste **en exploitation** (serveur MCP d'administration, outil d'enrôlement) est ici, sans
//! fonctionnalité ; la PKI **de démonstration** (autorité auto-signée créée à la volée, certificat
//! du serveur de développement, SIRET fictif) reste derrière la fonctionnalité `pki-dev`
//! (module [`dev`]), activée seulement par le simulateur et les dev-dependencies, jamais par un
//! binaire livré (`cargo tree -e features`).
//!
//! - [`AutoriteEnrolement`] : autorité de certification ECDSA P-384 / SHA-384 des postes (seul
//!   algorithme TLS admis, ADR 0001), lue dans `<racine>/autorite/` (`ca.pem`, `ca.cle.pem`) ;
//!   elle signe les certificats clients mTLS des postes (CN = `source_id`, MS § 7.2 étape 1). En
//!   production, elle est **fournie** par l'exploitant (PKI des postes, MS § 7.1) : jamais créée.
//!   Si le certificat du serveur vient d'une autre PKI, déposer son autorité à côté, dans
//!   `ca-serveur.pem` : les postes préparés s'y fieront.
//! - [`DossierPoste`] : répertoire de données d'un poste enrôlé (`<racine>/<source>/`), au format
//!   du poste Tauri (`tilo-poste.json`, `cles-developpement/`) : clés logicielles de signature
//!   ML-DSA-87 (graine) et ECDSA P-384 (PKCS#8) de la chaîne réelle et de la chaîne de formation
//!   (clés distinctes, CLAUDE.md règle 4), certificat client, clés publiques du serveur.
//! - [`DossierSite`] : certificat client `WEB-<site>` d'un site de vente en ligne (binaire
//!   `tilo-certificat-site`).
//!
//! Une clé qui a signé n'est jamais régénérée : les fichiers sont créés en `create_new`. Les clés
//! privées sont créées en `0600` et refusées à la lecture si d'autres comptes peuvent les lire
//! ([`tilo_tls::fichiers`]).
//!
//! Les certificats émis valent [`VALIDITE_DEFAUT_JOURS`] jours (MS § 5.1) et se renouvellent par
//! [`DossierPoste::renouveler_certificat`] (binaire `tilo-renouveler-certificat`).

#[cfg(feature = "pki-dev")]
pub mod dev;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aws_lc_rs::signature::{ECDSA_P384_SHA384_FIXED_SIGNING, EcdsaKeyPair};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer,
    KeyIdMethod, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P384_SHA384, PublicKeyData as _,
};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use tilo_fiscal::numerotation::{NatureSource, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};

/// Sous-répertoire des clés de signature (format du poste Tauri).
pub const DOSSIER_CLES: &str = "cles-developpement";

/// Fichier de configuration du poste (format du poste Tauri).
pub const FICHIER_CONFIG: &str = "tilo-poste.json";

const LISEZMOI: &str = "CLES LOGICIELLES DE SIGNATURE TILO\n\
Generees par l'outil d'enrolement (tilo-enrolement). Ne jamais les copier dans le depot ni les\n\
regenerer : une cle qui a signe est conservee (verification des chaines dans le temps).\n";

/// Avertissement déposé à côté d'une autorité de démonstration (fonctionnalité `pki-dev`).
#[cfg(feature = "pki-dev")]
pub(crate) const LISEZMOI_AUTORITE: &str = "AUTORITE DE DEMONSTRATION TILO - AUCUNE VALEUR PROBANTE\n\
Generee par la PKI de demonstration (tilo-enrolement, fonctionnalite pki-dev). Ne pas utiliser en\n\
exploitation reelle. Ne jamais la copier dans le depot.\n";

/// Erreur de l'autorité d'enrôlement ou d'un dossier de poste.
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

pub(crate) fn fichier(chemin: &Path, e: impl ToString) -> ErreurPki {
    ErreurPki::Fichier {
        chemin: chemin.display().to_string(),
        detail: e.to_string(),
    }
}

pub(crate) fn crypto(e: impl ToString) -> ErreurPki {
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

/// Écrit une clé privée : droits `0600`, jamais d'écrasement.
pub(crate) fn ecrire_secret(chemin: &Path, octets: &[u8]) -> Result<(), ErreurPki> {
    if let Some(parent) = chemin.parent() {
        std::fs::create_dir_all(parent).map_err(|e| fichier(parent, e))?;
    }
    tilo_tls::fichiers::creer_secret(chemin, octets).map_err(|e| fichier(chemin, e))
}

fn lire_secret(chemin: &Path) -> Result<Vec<u8>, ErreurPki> {
    tilo_tls::fichiers::lire_secret(chemin).map_err(|e| fichier(chemin, e))
}

fn lire(chemin: &Path) -> Result<Vec<u8>, ErreurPki> {
    std::fs::read(chemin).map_err(|e| fichier(chemin, e))
}

pub(crate) fn lire_texte(chemin: &Path) -> Result<String, ErreurPki> {
    std::fs::read_to_string(chemin).map_err(|e| fichier(chemin, e))
}

pub(crate) fn parametres(cn: &str, sans: &[String]) -> Result<CertificateParams, ErreurPki> {
    let mut p = CertificateParams::new(sans.to_vec()).map_err(crypto)?;
    p.distinguished_name.push(DnType::CommonName, cn);
    p.key_identifier_method = KeyIdMethod::Sha512;
    Ok(p)
}

/// Usage d'un certificat feuille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Usage {
    /// Certificat client d'un poste ou d'un site.
    Client,
    /// Certificat du serveur (PKI de démonstration seulement).
    #[cfg_attr(not(feature = "pki-dev"), allow(dead_code))]
    Serveur,
}

/// Durée de validité par défaut d'un certificat émis : 13 mois (MS § 5.1).
pub const VALIDITE_DEFAUT_JOURS: u16 = 396;

/// Durée de validité maximale admise.
pub const VALIDITE_MAX_JOURS: u16 = 825;

/// Tolérance d'horloge avant l'émission (poste en retard sur l'autorité).
const TOLERANCE_HORLOGE: Duration = Duration::from_secs(3600);

/// Paramètres d'émetteur de l'autorité (nom commun `cn` lu dans son certificat).
#[cfg_attr(not(any(test, feature = "pki-dev")), allow(dead_code))]
pub(crate) fn parametres_autorite(cn: &str) -> Result<CertificateParams, ErreurPki> {
    let mut p = parametres(cn, &[])?;
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    Ok(p)
}

/// Refuse une autorité dont les certificats émis seraient tous rejetés par le serveur : clé d'une
/// autre autorité ou d'un autre algorithme, certificat qui n'est pas d'autorité, ou périmé.
fn controler_autorite(certificat: &CertificateDer<'_>, cle: &KeyPair) -> Result<(), String> {
    let (_, c) = x509_parser::parse_x509_certificate(certificat).map_err(|e| e.to_string())?;
    if !cle.is_compatible(&PKCS_ECDSA_P384_SHA384) {
        return Err("clé ECDSA P-384 attendue (ADR 0001)".to_owned());
    }
    if c.public_key().raw != cle.subject_public_key_info() {
        return Err("ca.cle.pem n'est pas la clé de ce certificat".to_owned());
    }
    if !c.is_ca() {
        return Err("ce n'est pas un certificat d'autorité (basicConstraints CA)".to_owned());
    }
    if !c.validity().is_valid() {
        return Err(format!(
            "certificat valable du {} au {}",
            c.validity().not_before,
            c.validity().not_after
        ));
    }
    Ok(())
}

/// Autorité de certification des postes (ECDSA P-384 / SHA-384).
pub struct AutoriteEnrolement {
    pub(crate) repertoire: PathBuf,
    pub(crate) cle: KeyPair,
    pub(crate) certificat_pem: String,
    pub(crate) certificat_der: CertificateDer<'static>,
    validite_jours: u16,
}

impl core::fmt::Debug for AutoriteEnrolement {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("AutoriteEnrolement")
            .field("repertoire", &self.repertoire)
            .finish_non_exhaustive()
    }
}

impl AutoriteEnrolement {
    /// Sous-répertoire de l'autorité dans la racine des dossiers de poste.
    pub const DOSSIER: &'static str = "autorite";

    /// Charge l'autorité **fournie** dans `<racine>/autorite/` (`ca.pem`, `ca.cle.pem`). Elle
    /// n'est jamais créée ici (PKI des postes de l'exploitant, MS § 7.1) : absente ou incomplète,
    /// l'enrôlement est refusé. Autorité de démonstration créée à la volée : [`dev`]
    /// (fonctionnalité `pki-dev`, jamais dans un binaire livré).
    pub fn charger(racine: &Path) -> Result<Self, ErreurPki> {
        let repertoire = racine.join(Self::DOSSIER);
        let cert = repertoire.join("ca.pem");
        let cle = repertoire.join("ca.cle.pem");
        if !cert.exists() || !cle.exists() {
            return Err(ErreurPki::Dossier(format!(
                "autorité d'enrôlement des postes absente ou incomplète dans {} (ca.pem et \
                 ca.cle.pem, ECDSA P-384) : la fournir (PKI des postes, MS § 7.1)",
                repertoire.display()
            )));
        }
        let pem = String::from_utf8(lire_secret(&cle)?).map_err(|e| fichier(&cle, e))?;
        let cle = KeyPair::from_pem(&pem).map_err(crypto)?;
        let certificat_pem = lire_texte(&cert)?;
        let certificat_der = CertificateDer::from_pem_slice(certificat_pem.as_bytes())
            .map_err(crypto)?
            .into_owned();
        // Émetteur lu dans le certificat fourni (nom distinctif, identifiant de clé) : contrôlé
        // dès le chargement.
        Issuer::from_ca_cert_der(&certificat_der, &cle).map_err(crypto)?;
        controler_autorite(&certificat_der, &cle).map_err(|motif| {
            ErreurPki::Dossier(format!("autorité {} refusée : {motif}", cert.display()))
        })?;
        Ok(AutoriteEnrolement {
            repertoire,
            cle,
            certificat_pem,
            certificat_der,
            validite_jours: VALIDITE_DEFAUT_JOURS,
        })
    }

    /// Fixe la durée de validité des certificats émis (1 à [`VALIDITE_MAX_JOURS`] jours).
    pub fn avec_validite(mut self, jours: u16) -> Result<Self, ErreurPki> {
        if !(1..=VALIDITE_MAX_JOURS).contains(&jours) {
            return Err(ErreurPki::Dossier(format!(
                "validité des certificats : {jours} jours, de 1 à {VALIDITE_MAX_JOURS} admis"
            )));
        }
        self.validite_jours = jours;
        Ok(self)
    }

    /// Chemin du certificat de l'autorité (PEM).
    #[must_use]
    pub fn chemin_certificat(&self) -> PathBuf {
        self.repertoire.join("ca.pem")
    }

    /// Autorité qui a signé le certificat **du serveur**, à laquelle les postes se fient : le
    /// fichier `ca-serveur.pem` du même dossier s'il existe (PKI distinctes, MS § 7.1), sinon
    /// l'autorité des postes elle-même.
    #[must_use]
    pub fn chemin_autorite_serveur(&self) -> PathBuf {
        let distincte = self.repertoire.join("ca-serveur.pem");
        if distincte.exists() {
            distincte
        } else {
            self.chemin_certificat()
        }
    }

    /// Magasin de racines contenant l'autorité.
    pub fn racines(&self) -> Result<RootCertStore, ErreurPki> {
        let mut racines = RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(self.certificat_pem.as_bytes()) {
            racines.add(c.map_err(crypto)?).map_err(crypto)?;
        }
        Ok(racines)
    }

    /// Émet le certificat client de `source` (ECDSA P-384, CN = source), réservé à
    /// l'authentification d'un client TLS : PEM du certificat et de sa clé PKCS#8.
    fn emettre_client(&self, source: &SourceId) -> Result<(String, String), ErreurPki> {
        self.emettre(source.as_str(), &[], Usage::Client)
    }

    pub(crate) fn emettre(
        &self,
        cn: &str,
        sans: &[String],
        usage: Usage,
    ) -> Result<(String, String), ErreurPki> {
        let paire = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(crypto)?;
        let emetteur = Issuer::from_ca_cert_der(&self.certificat_der, &self.cle).map_err(crypto)?;
        let mut p = parametres(cn, sans)?;
        let maintenant = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(crypto)?;
        let epoque = rcgen::date_time_ymd(1970, 1, 1);
        let duree = Duration::from_secs(u64::from(self.validite_jours).saturating_mul(86_400));
        p.not_before = epoque + maintenant.saturating_sub(TOLERANCE_HORLOGE);
        p.not_after = epoque + maintenant.saturating_add(duree);
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![match usage {
            Usage::Client => ExtendedKeyUsagePurpose::ClientAuth,
            Usage::Serveur => ExtendedKeyUsagePurpose::ServerAuth,
        }];
        let certificat = p.signed_by(&paire, &emetteur).map_err(crypto)?;
        Ok((certificat.pem(), paire.serialize_pem()))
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
    let cle_privee =
        PrivateKeyDer::from_pem_slice(&lire_secret(cle)?).map_err(|e| fichier(cle, e))?;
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

/// Dernier Z d'une source remplacée, tel que le serveur l'a reçu (CL § 4.6 ; centimes TTC).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DernierZFichier {
    /// Numéro du Z.
    pub numero: u64,
    /// Date métier (`AAAA-MM-JJ`).
    pub date: String,
    /// Hash du Z (hexadécimal).
    pub hash: String,
    /// Grand total perpétuel.
    pub perpetuel_ttc: i64,
    /// Grand total perpétuel en valeur absolue.
    pub perpetuel_abs_ttc: i64,
    /// Tickets depuis l'origine.
    pub nb_tickets: i64,
}

/// Source remplacée par celle du dossier (ADR 0002, MS § 5.5) : sa tête connue du serveur, que le
/// poste engage dans la genèse de sa chaîne, à l'identique du serveur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePrecedenteFichier {
    /// Source remplacée.
    pub source_id: String,
    /// Numéro de la tête (0 : aucun enregistrement reçu).
    pub seq: u64,
    /// Hash de la tête (hexadécimal ; genèse si `seq` vaut 0).
    pub hash: String,
    /// Motif du remplacement.
    pub motif: String,
    /// Responsable qui l'a déclaré.
    pub responsable: String,
    /// Dernier Z reçu par le serveur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dernier_z: Option<DernierZFichier>,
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
    /// Source remplacée, pour une source successeur seulement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_precedente: Option<SourcePrecedenteFichier>,
    /// Paramètres de vente.
    pub vente: VenteFichier,
}

/// Source de la nature attendue : un certificat de site n'est jamais émis pour un poste, ni
/// l'inverse. Le serveur ouvre ses routes d'après cette nature, lue dans le certificat.
fn source_de_nature(source: &str, nature: NatureSource) -> Result<SourceId, ErreurPki> {
    let s = SourceId::nouveau(source).map_err(|e| ErreurPki::Dossier(e.to_string()))?;
    if s.nature() == nature {
        Ok(s)
    } else {
        Err(ErreurPki::Dossier(format!(
            "{source} : source {} attendue pour ce certificat",
            match nature {
                NatureSource::Web => "WEB-<site>",
                _ => "P-<établissement>-<poste>",
            }
        )))
    }
}

/// Certificat client et sa clé, dans `tls/` : `<nom>.pem` et `<nom>.cle.pem`.
struct CoupleTls {
    repertoire: PathBuf,
    nom: &'static str,
}

impl CoupleTls {
    fn certificat(&self) -> PathBuf {
        self.repertoire.join(format!("{}.pem", self.nom))
    }

    fn cle(&self) -> PathBuf {
        self.repertoire.join(format!("{}.cle.pem", self.nom))
    }

    fn ecrire(&self, autorite: &AutoriteEnrolement, source: &SourceId) -> Result<(), ErreurPki> {
        match (self.certificat().exists(), self.cle().exists()) {
            (true, true) => return Ok(()),
            (true, false) => {
                return Err(ErreurPki::Dossier(format!(
                    "{} sans sa clé : le déplacer, puis émettre un nouveau certificat",
                    self.certificat().display()
                )));
            }
            // Émission interrompue après la clé : elle n'a jamais eu de certificat, donc jamais
            // servi. Écartée, non effacée.
            (false, true) => {
                let instant = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(crypto)?
                    .as_millis();
                let ecartee = self
                    .repertoire
                    .join(format!("{}.cle.sans-certificat-{instant}.pem", self.nom));
                std::fs::rename(self.cle(), &ecartee).map_err(|e| fichier(&ecartee, e))?;
            }
            (false, false) => {}
        }
        let (cert, cle) = autorite.emettre_client(source)?;
        ecrire_secret(&self.cle(), cle.as_bytes())?;
        ecrire_nouveau(&self.certificat(), cert.as_bytes())
    }

    fn renouveler(
        &self,
        autorite: &AutoriteEnrolement,
        source: &SourceId,
    ) -> Result<PathBuf, ErreurPki> {
        let (cert, cle) = (self.certificat(), self.cle());
        if !cert.exists() || !cle.exists() {
            return Err(ErreurPki::Dossier(format!(
                "aucun certificat à renouveler dans {}",
                self.repertoire.display()
            )));
        }
        let instant = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(crypto)?
            .as_millis();
        let archive = self.repertoire.join(format!("remplace-{instant}"));
        let ancien = |fin: &str| archive.join(format!("{}.{fin}", self.nom));
        // Copie de l'ancien couple, même si ses droits étaient trop larges, puis bascule.
        ecrire_secret(&ancien("cle.pem"), &lire(&cle)?)?;
        ecrire_nouveau(&ancien("pem"), &lire(&cert)?)?;
        let (cert_pem, cle_pem) = autorite.emettre_client(source)?;
        let (cert_neuf, cle_neuve) = (archive.join("nouveau.pem"), archive.join("nouveau.cle.pem"));
        ecrire_secret(&cle_neuve, cle_pem.as_bytes())?;
        ecrire_nouveau(&cert_neuf, cert_pem.as_bytes())?;
        std::fs::rename(&cle_neuve, &cle).map_err(|e| fichier(&cle, e))?;
        std::fs::rename(&cert_neuf, &cert).map_err(|e| fichier(&cert, e))?;
        Ok(archive)
    }
}

/// Certificat client d'un site de vente (`<racine>/WEB-<site>/tls/site.pem` et `site.cle.pem`) :
/// mêmes algorithmes, durée et droits de fichiers que ceux d'un poste, mêmes règles de
/// renouvellement. Il n'ouvre que les routes de ce site.
pub struct DossierSite {
    source: SourceId,
    couple: CoupleTls,
}

impl DossierSite {
    /// Dossier du site `site` (code, sans `WEB-`) sous `racine`.
    pub fn nouveau(racine: &Path, site: &str) -> Result<Self, ErreurPki> {
        let source = source_de_nature(&format!("WEB-{site}"), NatureSource::Web)?;
        let couple = CoupleTls {
            repertoire: racine.join(source.as_str()).join("tls"),
            nom: "site",
        };
        Ok(DossierSite { source, couple })
    }

    /// Source `WEB-<site>`, nom commun du certificat.
    #[must_use]
    pub fn source(&self) -> &str {
        self.source.as_str()
    }

    /// Chemin du certificat.
    #[must_use]
    pub fn certificat(&self) -> PathBuf {
        self.couple.certificat()
    }

    /// Chemin de la clé du certificat.
    #[must_use]
    pub fn cle_certificat(&self) -> PathBuf {
        self.couple.cle()
    }

    /// Émet le premier certificat ; refusé s'il existe déjà ([`DossierSite::renouveler`]). Une
    /// émission interrompue avant l'écriture du certificat est reprise avec une nouvelle clé.
    pub fn emettre(&self, autorite: &AutoriteEnrolement) -> Result<(), ErreurPki> {
        if self.certificat().exists() {
            return Err(ErreurPki::Dossier(format!(
                "certificat déjà émis dans {} : le renouveler",
                self.couple.repertoire.display()
            )));
        }
        self.couple.ecrire(autorite, &self.source)
    }

    /// Remplace le certificat (nouvelle clé TLS) ; l'ancien couple est conservé dans le dossier
    /// rendu.
    pub fn renouveler(&self, autorite: &AutoriteEnrolement) -> Result<PathBuf, ErreurPki> {
        self.couple.renouveler(autorite, &self.source)
    }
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
        self.couple().certificat()
    }

    /// Chemin de la clé du certificat client.
    #[must_use]
    pub fn cle_certificat(&self) -> PathBuf {
        self.couple().cle()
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
        ecrire_secret(&self.graine(jeu), &g)?;
        ecrire_secret(&self.pkcs8(jeu), ec.as_ref())?;
        self.charger_cles(jeu)
    }

    /// Relit le jeu de clés `jeu`.
    pub fn charger_cles(
        &self,
        jeu: &str,
    ) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
        let graine = self.graine(jeu);
        let octets = lire_secret(&graine)?;
        let g: [u8; 32] = octets
            .as_slice()
            .try_into()
            .map_err(|_| fichier(&graine, "32 octets attendus"))?;
        let pq = SignataireMlDsa87::depuis_graine(&g).map_err(crypto)?;
        let cl =
            SignataireEcdsaP384::depuis_pkcs8(&lire_secret(&self.pkcs8(jeu))?).map_err(crypto)?;
        Ok((pq, cl))
    }

    /// Écrit le certificat client signé par `autorite` (CN = `source`) s'il est absent. Refusé si
    /// `source` n'est pas celle d'un poste.
    pub fn ecrire_certificat(
        &self,
        autorite: &AutoriteEnrolement,
        source: &str,
    ) -> Result<(), ErreurPki> {
        let source = source_de_nature(source, NatureSource::Poste)?;
        self.couple().ecrire(autorite, &source)
    }

    /// Remplace le certificat client du poste (nouvelle clé TLS, CN = `source`). L'ancien couple
    /// est conservé dans `tls/remplace-<ms>/` (numéro de série utile à sa révocation) ; les
    /// clés de **signature** ne changent pas. Renvoie ce dossier. Interrompu, il se relance.
    pub fn renouveler_certificat(
        &self,
        autorite: &AutoriteEnrolement,
        source: &str,
    ) -> Result<PathBuf, ErreurPki> {
        let source = source_de_nature(source, NatureSource::Poste)?;
        self.couple().renouveler(autorite, &source)
    }

    fn couple(&self) -> CoupleTls {
        CoupleTls {
            repertoire: self.repertoire.join("tls"),
            nom: "poste",
        }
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
    /// Source remplacée, si le poste est le successeur d'un autre (ADR 0002).
    pub source_precedente: Option<SourcePrecedenteFichier>,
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
    ///
    /// Le dossier d'un successeur est à déposer dans le répertoire du poste remplacé : ses jeux de
    /// clés portent le code du poste (`reel-P01B`, une clé ne signe qu'une source) et ses chemins
    /// sont relatifs au dossier, autorité du serveur comprise.
    pub fn preparer(
        &self,
        autorite: &AutoriteEnrolement,
        p: &PreparationPoste,
    ) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurPki> {
        let jeu = |mode: &str| match p.source_precedente {
            Some(_) => format!("{mode}-{}", p.poste),
            None => mode.to_owned(),
        };
        if self.cles_presentes(&jeu("reel")) || self.config().exists() {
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
        let cles = self.generer_cles(&jeu("reel"))?;
        self.generer_cles(&jeu("formation"))?;
        self.ecrire_certificat(autorite, &source)?;
        self.ecrire_cles_serveur(&p.spki_serveur_pq, &p.spki_serveur_cl)?;
        let (cle_pq, cle_cl) = self.cles_serveur();
        let mut ca_serveur = autorite.chemin_autorite_serveur();
        if p.source_precedente.is_some() {
            let copie = self.repertoire.join("serveur").join("ca-serveur.pem");
            ecrire_nouveau(&copie, &lire(&ca_serveur)?)?;
            ca_serveur = copie;
        }
        let chemin = |c: &Path| {
            let relatif = p
                .source_precedente
                .as_ref()
                .and_then(|_| c.strip_prefix(&self.repertoire).ok());
            relatif.unwrap_or(c).display().to_string()
        };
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
                ca_serveur: chemin(&ca_serveur),
                certificat_poste: chemin(&self.certificat()),
                cle_poste: chemin(&self.cle_certificat()),
                cle_serveur_ml_dsa_87: chemin(&cle_pq),
                cle_serveur_ecdsa_p384: chemin(&cle_cl),
            },
            catalogue_developpement: Some(false),
            source_precedente: p.source_precedente.clone(),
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tilo_fiscal::signature::Signataire as _;

    #[test]
    fn autorite_absente_refusee_en_production() {
        let dir = tempfile::tempdir().unwrap();
        let e = AutoriteEnrolement::charger(dir.path()).unwrap_err();
        assert!(matches!(e, ErreurPki::Dossier(_)), "{e}");
        assert!(
            !dir.path().join(AutoriteEnrolement::DOSSIER).exists(),
            "jamais créée hors pki-dev"
        );
    }

    /// Autorité « fournie » : auto-signée pour l'essai, sans la fonctionnalité `pki-dev`.
    fn autorite_fournie(racine: &Path) -> AutoriteEnrolement {
        let paire = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let cert = parametres_autorite("Autorite d'essai")
            .unwrap()
            .self_signed(&paire)
            .unwrap();
        let d = racine.join(AutoriteEnrolement::DOSSIER);
        ecrire_secret(&d.join("ca.cle.pem"), paire.serialize_pem().as_bytes()).unwrap();
        ecrire_nouveau(&d.join("ca.pem"), cert.pem().as_bytes()).unwrap();
        AutoriteEnrolement::charger(racine).unwrap()
    }

    /// Autorité fournie inutilisable : refusée au chargement, pas à la première connexion.
    #[test]
    fn autorite_inutilisable_refusee_au_chargement() {
        let deposer = |p: CertificateParams, signe: &KeyPair, deposee: &KeyPair| {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path().join(AutoriteEnrolement::DOSSIER);
            let cert = p.self_signed(signe).unwrap();
            ecrire_secret(&d.join("ca.cle.pem"), deposee.serialize_pem().as_bytes()).unwrap();
            ecrire_nouveau(&d.join("ca.pem"), cert.pem().as_bytes()).unwrap();
            AutoriteEnrolement::charger(dir.path()).map_err(|e| e.to_string())
        };
        let cle = || KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let (a, b) = (cle(), cle());
        let bonne = || parametres_autorite("Essai").unwrap();
        assert!(deposer(bonne(), &a, &a).is_ok());
        let refus = |r: Result<AutoriteEnrolement, String>, motif: &str| {
            let e = r.unwrap_err();
            assert!(e.contains(motif), "{e}");
        };
        refus(deposer(bonne(), &a, &b), "n'est pas la clé");
        refus(
            deposer(parametres("Essai", &[]).unwrap(), &a, &a),
            "certificat d'autorité",
        );
        let mut perimee = bonne();
        perimee.not_before = rcgen::date_time_ymd(2020, 1, 1);
        perimee.not_after = rcgen::date_time_ymd(2021, 1, 1);
        refus(deposer(perimee, &a, &a), "valable du");
        let p256 = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        refus(deposer(bonne(), &p256, &p256), "P-384");
    }

    /// Émission coupée entre la clé et le certificat : relancée, elle aboutit.
    #[test]
    fn emission_interrompue_reprise() {
        let dir = tempfile::tempdir().unwrap();
        let a = autorite_fournie(dir.path());
        let s = DossierSite::nouveau(dir.path(), "SHOP1").unwrap();
        s.emettre(&a).unwrap();
        std::fs::remove_file(s.certificat()).unwrap();
        s.emettre(&a).unwrap();
        let (chaine, cle) = charger_certificat(&s.certificat(), &s.cle_certificat()).unwrap();
        assert!(tilo_tls::config_client(a.racines().unwrap(), chaine, cle).is_ok());
        // Clé perdue : le certificat en service n'est pas remplacé en silence.
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        d.ecrire_certificat(&a, "P-PIZZ-P01").unwrap();
        std::fs::remove_file(d.cle_certificat()).unwrap();
        assert!(d.ecrire_certificat(&a, "P-PIZZ-P01").is_err());
    }

    #[test]
    fn autorite_du_serveur_distincte_si_fournie() {
        let dir = tempfile::tempdir().unwrap();
        let a = autorite_fournie(dir.path());
        assert_eq!(a.chemin_autorite_serveur(), a.chemin_certificat());
        let distincte = dir.path().join("autorite").join("ca-serveur.pem");
        ecrire_nouveau(&distincte, b"").unwrap();
        assert_eq!(a.chemin_autorite_serveur(), distincte);
    }

    fn validite_et_usages(cert: &Path) -> (i64, bool, bool, Vec<u8>) {
        let der = CertificateDer::from_pem_slice(&lire(cert).unwrap()).unwrap();
        let (_, c) = x509_parser::parse_x509_certificate(&der).unwrap();
        assert!(c.validity().is_valid());
        let v = c.validity();
        let eku = c.extended_key_usage().unwrap().unwrap().value.clone();
        (
            (v.not_after.timestamp() - v.not_before.timestamp()) / 86_400,
            eku.client_auth,
            eku.server_auth,
            c.raw_serial().to_vec(),
        )
    }

    /// MS § 5.1 : certificat de poste à durée bornée, réservé à l'authentification client.
    #[test]
    fn certificat_de_poste_borne_et_renouvelable() {
        let dir = tempfile::tempdir().unwrap();
        let a = autorite_fournie(dir.path());
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        d.ecrire_certificat(&a, "P-PIZZ-P01").unwrap();
        let (jours, client, serveur, serie) = validite_et_usages(&d.certificat());
        assert_eq!(
            (jours, client, serveur),
            (i64::from(VALIDITE_DEFAUT_JOURS), true, false)
        );

        assert!(
            AutoriteEnrolement::charger(dir.path())
                .unwrap()
                .avec_validite(0)
                .is_err()
        );
        let a = AutoriteEnrolement::charger(dir.path())
            .unwrap()
            .avec_validite(90)
            .unwrap();
        let archive = d.renouveler_certificat(&a, "P-PIZZ-P01").unwrap();
        let (jours, _, _, nouvelle) = validite_et_usages(&d.certificat());
        assert_eq!(jours, 90);
        assert_ne!(serie, nouvelle);
        assert_eq!(validite_et_usages(&archive.join("poste.pem")).3, serie);
        let (chaine, cle) = charger_certificat(&d.certificat(), &d.cle_certificat()).unwrap();
        assert!(tilo_tls::config_client(a.racines().unwrap(), chaine, cle).is_ok());
    }

    /// Certificat de site : mêmes exigences qu'un poste, et jamais l'un pour l'autre.
    #[test]
    fn certificat_de_site_distinct_de_celui_d_un_poste() {
        let dir = tempfile::tempdir().unwrap();
        let a = autorite_fournie(dir.path());
        let s = DossierSite::nouveau(dir.path(), "SHOP1").unwrap();
        assert!(s.renouveler(&a).is_err(), "rien à renouveler");
        s.emettre(&a).unwrap();
        assert!(s.emettre(&a).is_err(), "jamais d'écrasement");
        let (jours, client, serveur, serie) = validite_et_usages(&s.certificat());
        assert_eq!(
            (jours, client, serveur),
            (i64::from(VALIDITE_DEFAUT_JOURS), true, false)
        );
        let der = CertificateDer::from_pem_slice(&lire(&s.certificat()).unwrap()).unwrap();
        let (_, c) = x509_parser::parse_x509_certificate(&der).unwrap();
        let cn = c.subject().iter_common_name().next().unwrap();
        assert_eq!(cn.as_str().unwrap(), "WEB-SHOP1");
        let archive = s.renouveler(&a).unwrap();
        assert_ne!(validite_et_usages(&s.certificat()).3, serie);
        assert_eq!(validite_et_usages(&archive.join("site.pem")).3, serie);
        let (chaine, cle) = charger_certificat(&s.certificat(), &s.cle_certificat()).unwrap();
        assert!(tilo_tls::config_client(a.racines().unwrap(), chaine, cle).is_ok());

        // Un dossier de poste ne reçoit pas de certificat de site, ni d'une autre source.
        for source in ["WEB-SHOP1", "SRV-E01", "F-E01-P01", "SHOP1"] {
            let d = DossierPoste::nouveau(dir.path(), source);
            assert!(d.ecrire_certificat(&a, source).is_err(), "{source}");
            assert!(d.renouveler_certificat(&a, source).is_err(), "{source}");
        }
        assert!(!dir.path().join("SRV-E01").exists());
        // Un code de site ne sort ni de sa forme ni de son dossier.
        for code in ["", "shop", "../P-E01-P01", "P/E"] {
            assert!(DossierSite::nouveau(dir.path(), code).is_err(), "{code}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn cles_privees_reservees_au_proprietaire() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let a = autorite_fournie(dir.path());
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        d.generer_cles("reel").unwrap();
        d.ecrire_certificat(&a, "P-PIZZ-P01").unwrap();
        let ca = dir.path().join("autorite").join("ca.cle.pem");
        for cle in [d.graine("reel"), d.pkcs8("reel"), d.cle_certificat(), ca] {
            let mode = cle.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", cle.display());
            std::fs::set_permissions(&cle, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let refus = [
            d.charger_cles("reel").err().unwrap(),
            charger_certificat(&d.certificat(), &d.cle_certificat())
                .err()
                .unwrap(),
            AutoriteEnrolement::charger(dir.path()).unwrap_err(),
        ];
        for e in refus {
            assert!(e.to_string().contains("chmod 600"), "{e}");
        }
    }

    #[test]
    fn cles_jamais_ecrasees() {
        let dir = tempfile::tempdir().unwrap();
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        let (pq, cl) = d.generer_cles("reel").unwrap();
        assert!(d.generer_cles("reel").is_err(), "jamais d'écrasement");
        let (pq2, cl2) = d.charger_cles("reel").unwrap();
        assert_eq!(pq.key_id(), pq2.key_id());
        assert_eq!(cl.key_id(), cl2.key_id());
    }
}
