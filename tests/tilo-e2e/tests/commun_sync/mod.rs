// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai : PKI de test (rcgen, ECDSA P-384), postes, serveur simulé ou réel en mTLS.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P256_SHA256, PKCS_ECDSA_P384_SHA384, SignatureAlgorithm,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tilo_api_types::{AccuseDto, EnregistrementDto, LotDto, RefusDto};
use tilo_fiscal::accuse::AccuseReception;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Seq, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_serveur::IdentiteClient;
use tilo_sync::{ClientSync, ConfigSync, FileMemoire};

pub const SERVEUR: &str = "SRV-E01";

/// Autorité de certification de test (ECDSA P-384 / SHA-384).
pub struct Autorite {
    pub params: CertificateParams,
    pub cle: KeyPair,
    pub der: CertificateDer<'static>,
}

fn params(sans: Vec<String>, cn: &str) -> CertificateParams {
    let mut p = CertificateParams::new(sans).unwrap();
    p.distinguished_name.push(DnType::CommonName, cn);
    p.key_identifier_method = KeyIdMethod::Sha512;
    p
}

impl Autorite {
    pub fn nouvelle(nom: &str) -> Self {
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let mut p = params(Vec::new(), nom);
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let der = p.self_signed(&cle).unwrap().der().clone();
        Autorite {
            params: p,
            cle,
            der,
        }
    }

    pub fn racines(&self) -> RootCertStore {
        let mut r = RootCertStore::empty();
        r.add(self.der.clone()).unwrap();
        r
    }

    /// Certificat feuille (CN, SAN) et sa clé PKCS#8.
    pub fn emettre_alg(
        &self,
        cn: &str,
        sans: Vec<String>,
        alg: &'static SignatureAlgorithm,
    ) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        let cle = KeyPair::generate_for(alg).unwrap();
        let issuer = Issuer::from_params(&self.params, &self.cle);
        let cert = params(sans, cn).signed_by(&cle, &issuer).unwrap();
        (
            vec![cert.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cle.serialize_der())),
        )
    }

    pub fn emettre(
        &self,
        cn: &str,
        sans: Vec<String>,
    ) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        self.emettre_alg(cn, sans, &PKCS_ECDSA_P384_SHA384)
    }

    pub fn emettre_p256(&self, cn: &str) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        self.emettre_alg(cn, Vec::new(), &PKCS_ECDSA_P256_SHA256)
    }
}

/// PKI complète : autorité du serveur, autorité des postes.
pub struct Pki {
    pub ca_serveur: Autorite,
    pub ca_postes: Autorite,
}

impl Pki {
    pub fn nouvelle() -> Self {
        Pki {
            ca_serveur: Autorite::nouvelle("Tilo CA serveur (test)"),
            ca_postes: Autorite::nouvelle("Tilo CA postes (test)"),
        }
    }

    pub fn config_serveur(&self) -> Arc<rustls::ServerConfig> {
        let (chaine, cle) = self
            .ca_serveur
            .emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
        Arc::new(tilo_tls::config_serveur(chaine, cle, self.ca_postes.racines()).unwrap())
    }

    pub fn config_poste(&self, source: &str) -> rustls::ClientConfig {
        let (chaine, cle) = self.ca_postes.emettre(source, Vec::new());
        tilo_tls::config_client(self.ca_serveur.racines(), chaine, cle).unwrap()
    }
}

/// Clés de signature fiscale du serveur (accusés).
pub struct ClesServeur {
    pub id: SourceId,
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
}

impl ClesServeur {
    pub fn nouvelles() -> Self {
        ClesServeur {
            id: SourceId::nouveau(SERVEUR).unwrap(),
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
        }
    }

    pub fn trousseau(&self) -> Trousseau {
        let mut t = Trousseau::new();
        t.ajouter(CleVerification::depuis_signataire(
            &self.pq,
            Some(self.id.clone()),
        ))
        .unwrap();
        t.ajouter(CleVerification::depuis_signataire(
            &self.cl,
            Some(self.id.clone()),
        ))
        .unwrap();
        t
    }
}

pub fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

/// Poste : clés fiscales et chaîne locale.
pub struct Poste {
    pub source: SourceId,
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
    pub etat: EtatChaine,
    pub politique: PolitiqueVerification,
}

impl Poste {
    pub fn nouveau(source: &str, genese: Empreinte512) -> Self {
        let source = SourceId::nouveau(source).unwrap();
        Poste {
            etat: EtatChaine::depuis_genese(source.clone(), genese),
            source,
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
            politique: PolitiqueVerification::pol_fr_2027_1(),
        }
    }

    /// Scelle n tickets et les ajoute à la file.
    pub fn vendre(&mut self, file: &FileMemoire, n: usize) {
        let mut etat = self.etat.clone();
        self.vendre_sur(&mut etat, file, n, 0);
        self.etat = etat;
    }

    /// Scelle n tickets sur une chaîne donnée (`marque` distingue une chaîne divergente : fork).
    pub fn vendre_sur(&self, etat: &mut EtatChaine, file: &FileMemoire, n: usize, marque: i64) {
        for _ in 0..n {
            let numero = i64::try_from(etat.prochain_seq().unwrap().get()).unwrap();
            let canon = canon::encoder(&ValeurCanonique::objet([
                ("t", ValeurCanonique::chaine("TICKET")),
                ("v", ValeurCanonique::Entier(1)),
                ("numero", ValeurCanonique::Entier(numero)),
                ("marque", ValeurCanonique::Entier(marque)),
            ]))
            .unwrap();
            let signataires: [&dyn Signataire; 2] = [&self.pq, &self.cl];
            let enr = etat
                .sceller(TypeEnr::TICKET, canon, &self.politique, &signataires)
                .unwrap();
            etat.avancer(&enr, &self.politique).unwrap();
            file.ajouter(enr).unwrap();
        }
    }
}

/// Configuration de client rapide pour les tests.
pub fn config_sync(addr: SocketAddr, trousseau: Trousseau) -> ConfigSync {
    let mut c = ConfigSync::nouvelle(
        &format!("https://{addr}"),
        SourceId::nouveau(SERVEUR).unwrap(),
        trousseau,
    );
    c.taille_lot = 3;
    c.delai_initial = Duration::from_millis(50);
    c.delai_max = Duration::from_millis(400);
    c.tentatives_max = 30;
    c.delai_requete = Duration::from_secs(10);
    c
}

pub fn client(pki: &Pki, source: &str, addr: SocketAddr, trousseau: Trousseau) -> ClientSync {
    ClientSync::nouveau(config_sync(addr, trousseau), pki.config_poste(source)).unwrap()
}

/// Démarre un serveur mTLS sur `ecouteur` ; l'abandon de la tâche coupe toutes les connexions.
pub fn demarrer(
    ecouteur: tokio::net::TcpListener,
    config: Arc<rustls::ServerConfig>,
    routeur: Router,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, config, routeur, std::future::pending())
            .await
            .unwrap();
    })
}

pub async fn ecouteur() -> (tokio::net::TcpListener, SocketAddr) {
    let e = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = e.local_addr().unwrap();
    (e, a)
}

// ---------- Serveur simulé (sans PostgreSQL) ----------

/// Comportement du serveur simulé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// Accusés signés par des clés que le poste ne connaît pas.
    Imposteur,
    /// Accusé dont le hash de tête est altéré (re-signé : cohérence refusée par le poste).
    TeteAlteree,
    /// Répond ce statut à tout lot.
    Statut(u16),
}

pub struct Simule {
    pub tete: u64,
    pub hashes: Vec<Empreinte512>,
    pub chaine: EtatChaine,
    pub cles: ClesServeur,
    pub imposteur: ClesServeur,
    pub mode: Mode,
    /// Nombre de réponses 503 à renvoyer avant de traiter (panne passagère).
    pub pannes: u32,
    pub requetes: u32,
}

pub type EtatSimule = Arc<Mutex<Simule>>;

pub fn simule(cles: ClesServeur) -> EtatSimule {
    let id = cles.id.clone();
    Arc::new(Mutex::new(Simule {
        tete: 0,
        hashes: Vec::new(),
        chaine: EtatChaine::depuis_genese(id, Empreinte512::depuis_octets([5; 64])),
        cles,
        imposteur: ClesServeur::nouvelles(),
        mode: Mode::Normal,
        pannes: 0,
        requetes: 0,
    }))
}

pub fn routeur_simule(etat: EtatSimule) -> Router {
    Router::new()
        .route("/v1/sources/{source_id}/lots", post(lots_simule))
        .with_state(etat)
}

fn refus(statut: StatusCode, code: &str, attendu: Option<u64>) -> Response {
    (
        statut,
        Json(RefusDto {
            code: code.to_owned(),
            motif: code.to_owned(),
            attendu_seq: attendu,
            seq: None,
            invariant: None,
        }),
    )
        .into_response()
}

async fn lots_simule(
    State(etat): State<EtatSimule>,
    identite: Option<Extension<IdentiteClient>>,
    Path(source_id): Path<String>,
    corps: Bytes,
) -> Response {
    let mut s = etat.lock().unwrap();
    s.requetes += 1;
    if s.pannes > 0 {
        s.pannes -= 1;
        return refus(StatusCode::SERVICE_UNAVAILABLE, "PANNE", None);
    }
    match identite {
        Some(Extension(IdentiteClient(id))) if id.as_str() == source_id => {}
        _ => return refus(StatusCode::FORBIDDEN, "IDENTITE", None),
    }
    if let Mode::Statut(code) = s.mode {
        let statut = StatusCode::from_u16(code).unwrap();
        return refus(statut, "SIMULE", None);
    }
    let lot: LotDto = serde_json::from_slice(&corps).unwrap();
    let enrs = lot.decoder(&source_id).unwrap();
    let de = enrs[0].en_tete.seq.get();
    if de > s.tete + 1 {
        let attendu = s.tete + 1;
        return refus(StatusCode::CONFLICT, "TROU", Some(attendu));
    }
    let mut idempotent = true;
    for e in &enrs {
        if e.en_tete.seq.get() > s.tete {
            s.tete = e.en_tete.seq.get();
            s.hashes.push(e.hash);
            idempotent = false;
        }
    }
    let dernier: &EnregistrementScelle = enrs.last().unwrap();
    let mut accuse = AccuseReception {
        source_id: SourceId::nouveau(&source_id).unwrap(),
        de_seq: Seq::depuis_lecture(de).unwrap(),
        a_seq: dernier.en_tete.seq,
        tete_hash: dernier.hash,
        horodatage: Horodatage::depuis_ms_unix(1_800_000_000_000).unwrap(),
        serveur_id: s.cles.id.clone(),
        idempotent,
        version_logicielle: version(),
    };
    if s.mode == Mode::TeteAlteree {
        accuse.tete_hash = Empreinte512::depuis_octets([0xEE; 64]);
    }
    let politique = PolitiqueVerification::pol_fr_2027_1();
    let enr = {
        let cles = if s.mode == Mode::Imposteur {
            &s.imposteur
        } else {
            &s.cles
        };
        let signataires: [&dyn Signataire; 2] = [&cles.pq, &cles.cl];
        accuse.sceller(&s.chaine, &politique, &signataires).unwrap()
    };
    s.chaine.avancer(&enr, &politique).unwrap();
    Json(AccuseDto {
        accuse: EnregistrementDto::from(&enr),
        source_id,
        de_seq: de,
        a_seq: dernier.en_tete.seq.get(),
        tete_hash: dernier.hash.en_hex(),
        idempotent,
    })
    .into_response()
}
