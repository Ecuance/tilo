// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-sync — synchronisation poste → serveur (MS § 7)
//!
//! - [`FileEnvoi`] : file d'envoi du poste (enregistrements scellés non acquittés, accusés
//!   reçus). Le poste la tient dans sa base locale (outbox SQLite, MS § 3.7, branchement à venir
//!   avec `tilo-store-local`) ; [`FileMemoire`] sert aux tests.
//! - [`ClientSync`] : client HTTPS mTLS (TLS 1.3, ML-KEM-1024, certificat ECDSA P-384 du poste,
//!   configuration `tilo-tls`) qui envoie les lots **dans l'ordre**, vérifie
//!   l'accusé `ACCUSE_RECEPTION` signé du serveur **avant** de l'enregistrer
//!   ([`tilo_fiscal::accuse::verifier_accuse`]), renvoie à partir du numéro attendu sur 409
//!   (trou côté serveur, par exemple après restauration), s'arrête avec une erreur typée sur
//!   422 / 423 / 403 / 404, et reprend après coupure réseau avec un délai exponentiel borné.
//!   Les renvois sont idempotents : le serveur acquitte à l'identique un lot déjà reçu (MS § 7.3).
//!
//! Le client ne modifie jamais un enregistrement : il lit la file et y **ajoute** des accusés
//! (LEG-INALT-01). Exigences : MS § 7.1-7.3, INV-INALT-02, INV-INALT-10, ADR 0001.

pub mod commandes_table;
mod file;
pub mod referentiel;

pub use file::{ErreurFileMemoire, FileEnvoi, FileMemoire};

use std::time::Duration;

use reqwest::StatusCode;
use tilo_api_types::{AccuseDto, LotDto, RefusDto, TAILLE_MAX_LOT};
use tilo_fiscal::accuse::{AccuseAttendu, AccuseReception, ErreurAccuse, verifier_accuse};
use tilo_fiscal::chaine::{ContexteVerification, EnregistrementScelle};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::politique::RegistrePolitiques;
use tilo_fiscal::signature::{Verificateur, VerificateurCroise, verificateurs_croises};
use tilo_fiscal::trousseau::Trousseau;

/// Paramètres du client de synchronisation.
#[derive(Clone, Debug)]
pub struct ConfigSync {
    /// URL de base du serveur, ex. `https://tilo.exemple.fr:8443`.
    pub url_serveur: String,
    /// Source serveur de confiance, signataire des accusés (ex. `SRV-E01`).
    pub serveur_id: SourceId,
    /// Clés publiques du serveur (ML-DSA-87 + ECDSA P-384), restreintes à `serveur_id`.
    pub trousseau_serveur: Trousseau,
    /// Enregistrements par lot (au plus [`TAILLE_MAX_LOT`]).
    pub taille_lot: usize,
    /// Premier délai avant une nouvelle tentative.
    pub delai_initial: Duration,
    /// Délai maximal entre deux tentatives.
    pub delai_max: Duration,
    /// Tentatives par lot avant d'abandonner (erreur [`ErreurSync::Reseau`]).
    pub tentatives_max: u32,
    /// Délai maximal d'une requête.
    pub delai_requete: Duration,
}

impl ConfigSync {
    /// Paramètres par défaut : lots de 500, délais de 1 s à 5 min, 8 tentatives, requête 60 s.
    #[must_use]
    pub fn nouvelle(url_serveur: &str, serveur_id: SourceId, trousseau_serveur: Trousseau) -> Self {
        ConfigSync {
            url_serveur: url_serveur.trim_end_matches('/').to_owned(),
            serveur_id,
            trousseau_serveur,
            taille_lot: TAILLE_MAX_LOT,
            delai_initial: Duration::from_secs(1),
            delai_max: Duration::from_secs(300),
            tentatives_max: 8,
            delai_requete: Duration::from_secs(60),
        }
    }
}

/// Erreurs de synchronisation.
#[derive(Debug, thiserror::Error)]
pub enum ErreurSync {
    /// Client HTTP impossible à construire.
    #[error("configuration du client : {0}")]
    Configuration(String),
    /// Serveur injoignable (ou poignée de main TLS refusée) après toutes les tentatives.
    #[error("serveur injoignable après {tentatives} tentatives : {derniere}")]
    Reseau {
        /// Tentatives effectuées.
        tentatives: u32,
        /// Dernière erreur.
        derniere: String,
    },
    /// Lot refusé par le serveur (422 : enregistrement invalide ou fork, lot en quarantaine).
    #[error("lot refusé ({code}) : {motif}")]
    LotRefuse {
        /// Code stable (`INVALIDE`, `FORK`, `NON_PRIS_EN_CHARGE` : serveur à mettre à jour).
        code: String,
        /// `seq` en cause.
        seq: Option<u64>,
        /// Motif.
        motif: String,
        /// Invariant concerné.
        invariant: Option<String>,
    },
    /// Source bloquée par le serveur (423) : intervention humaine requise.
    #[error("source bloquée par le serveur : intervention humaine requise")]
    SourceBloquee,
    /// Source non enrôlée sur le serveur (404).
    #[error("source non enrôlée sur le serveur")]
    SourceInconnue,
    /// Identité mTLS refusée (403) : certificat d'une autre source.
    #[error("identité refusée par le serveur : {0}")]
    IdentiteRefusee(String),
    /// Réponse inattendue ou mal formée.
    #[error("protocole : {0}")]
    Protocole(String),
    /// Accusé invalide (signature, hash, cohérence) : **non enregistré**.
    #[error("accusé de réception invalide : {0}")]
    AccuseInvalide(#[from] ErreurAccuse),
    /// Erreur de la file d'envoi.
    #[error("file d'envoi : {0}")]
    File(Box<dyn std::error::Error + Send + Sync>),
    /// Référentiel publié invalide (signature, racine, manifeste) : **non appliqué**.
    #[error("référentiel invalide : {0}")]
    ReferentielInvalide(#[from] tilo_fiscal::referentiel::ErreurReferentiel),
}

fn erreur_file<E: std::error::Error + Send + Sync + 'static>(e: E) -> ErreurSync {
    ErreurSync::File(Box::new(e))
}

/// Bilan d'une synchronisation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BilanSync {
    /// Lots acquittés.
    pub lots: u32,
    /// Premier `seq` acquitté pendant cette synchronisation.
    pub seq_de: Option<u64>,
    /// Dernier `seq` acquitté.
    pub seq_a: Option<u64>,
    /// Renvois à partir du numéro attendu par le serveur (409).
    pub renvois: u32,
    /// Nouvelles tentatives après erreur réseau ou serveur.
    pub tentatives_reprises: u32,
}

enum Reponse {
    Accuse(Box<AccuseDto>),
    Trou(u64),
}

/// Client de synchronisation d'une source.
pub struct ClientSync {
    http: reqwest::Client,
    config: ConfigSync,
    politiques: RegistrePolitiques,
    verificateurs: Vec<VerificateurCroise>,
}

impl core::fmt::Debug for ClientSync {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ClientSync")
            .field("url_serveur", &self.config.url_serveur)
            .field("serveur_id", &self.config.serveur_id)
            .finish_non_exhaustive()
    }
}

impl ClientSync {
    /// Construit le client avec une configuration TLS déjà prête (voir
    /// `tilo_tls::config_client` : autorité du serveur et certificat du poste).
    pub fn nouveau(config: ConfigSync, tls: rustls::ClientConfig) -> Result<Self, ErreurSync> {
        if config.taille_lot == 0 || config.taille_lot > TAILLE_MAX_LOT {
            return Err(ErreurSync::Configuration(format!(
                "taille de lot hors de 1..={TAILLE_MAX_LOT}"
            )));
        }
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            .timeout(config.delai_requete)
            .build()
            .map_err(|e| ErreurSync::Configuration(e.to_string()))?;
        Ok(ClientSync {
            http,
            config,
            politiques: RegistrePolitiques::par_defaut(),
            verificateurs: verificateurs_croises(),
        })
    }

    /// Envoie, dans l'ordre, tous les enregistrements non acquittés de la file ; chaque accusé
    /// est vérifié puis enregistré dans la file. S'arrête quand la file est vide (succès) ou sur
    /// une erreur typée.
    // F-SYN-02 : Synchronisation append-only idempotente.
    pub async fn synchroniser<F: FileEnvoi>(&self, file: &F) -> Result<BilanSync, ErreurSync> {
        let source = file.source().clone();
        let mut bilan = BilanSync::default();
        let mut curseur = file
            .dernier_acquitte()
            .map_err(erreur_file)?
            .saturating_add(1);
        let mut dernier_trou: Option<u64> = None;
        loop {
            let lot = file
                .enregistrements_depuis(curseur, self.config.taille_lot)
                .map_err(erreur_file)?;
            let (Some(premier), Some(dernier)) = (lot.first(), lot.last()) else {
                return Ok(bilan);
            };
            if premier.en_tete.seq.get() != curseur {
                return Err(ErreurSync::Protocole(format!(
                    "la file ne détient pas le seq {curseur} (premier disponible : {})",
                    premier.en_tete.seq
                )));
            }
            match self.envoyer(file, &source, &lot, &mut bilan).await? {
                Reponse::Accuse(dto) => {
                    let accuse = self.verifier(&source, dernier, &dto)?;
                    let enregistrement = EnregistrementScelle::try_from(&dto.accuse)
                        .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
                    file.enregistrer_accuse(&enregistrement, &accuse)
                        .map_err(erreur_file)?;
                    tracing::info!(source = %source, de = premier.en_tete.seq.get(),
                        a = dernier.en_tete.seq.get(), "lot acquitté");
                    bilan.lots = bilan.lots.saturating_add(1);
                    bilan.seq_de.get_or_insert(premier.en_tete.seq.get());
                    bilan.seq_a = Some(accuse.a_seq.get());
                    curseur = accuse.a_seq.get().saturating_add(1);
                    dernier_trou = None;
                }
                Reponse::Trou(attendu) => {
                    // Le serveur ne comble jamais un trou : on renvoie depuis son attendu.
                    if attendu >= curseur || attendu == 0 || dernier_trou == Some(attendu) {
                        return Err(ErreurSync::Protocole(format!(
                            "409 incohérent : attendu {attendu}, envoi depuis {curseur}"
                        )));
                    }
                    tracing::warn!(source = %source, attendu, curseur, "trou côté serveur : renvoi");
                    dernier_trou = Some(attendu);
                    curseur = attendu;
                    bilan.renvois = bilan.renvois.saturating_add(1);
                }
            }
        }
    }

    fn verifier(
        &self,
        source: &SourceId,
        dernier: &EnregistrementScelle,
        dto: &AccuseDto,
    ) -> Result<AccuseReception, ErreurSync> {
        let enregistrement = EnregistrementScelle::try_from(&dto.accuse)
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let verificateurs: Vec<&dyn Verificateur> = self
            .verificateurs
            .iter()
            .map(|v| v as &dyn Verificateur)
            .collect();
        Ok(verifier_accuse(
            &enregistrement,
            &AccuseAttendu {
                source_id: source,
                a_seq: dernier.en_tete.seq,
                tete_hash: &dernier.hash,
                serveur_id: &self.config.serveur_id,
            },
            &ContexteVerification {
                politiques: &self.politiques,
                trousseau: &self.config.trousseau_serveur,
                verificateurs: &verificateurs,
            },
        )?)
    }

    /// Délai avant la tentative `n` (n ≥ 1) : `initial × 2^(n−1)`, borné (entiers, sans flottant).
    fn delai(&self, n: u32) -> Duration {
        let facteur = 1u32.checked_shl(n.saturating_sub(1)).unwrap_or(u32::MAX);
        self.config
            .delai_initial
            .checked_mul(facteur)
            .map_or(self.config.delai_max, |d| d.min(self.config.delai_max))
    }

    async fn envoyer<F: FileEnvoi>(
        &self,
        file: &F,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        bilan: &mut BilanSync,
    ) -> Result<Reponse, ErreurSync> {
        let url = format!("{}/v1/sources/{}/lots", self.config.url_serveur, source);
        let corps = serde_json::to_vec(&LotDto::depuis_enregistrements(lot))
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let mut tentative: u32 = 0;
        loop {
            tentative = tentative.saturating_add(1);
            let derniere = match self
                .http
                .post(&url)
                .header("content-type", "application/json")
                .body(corps.clone())
                .send()
                .await
            {
                Ok(reponse) => match Self::interpreter(reponse).await {
                    Ok(Some(r)) => return Ok(r),
                    Ok(None) => "erreur temporaire du serveur".to_owned(),
                    Err(e) => return Err(e),
                },
                Err(e) => erreur_complete(&e),
            };
            if tentative == 1 {
                file.tentative_echouee(&derniere);
            }
            if tentative >= self.config.tentatives_max {
                return Err(ErreurSync::Reseau {
                    tentatives: tentative,
                    derniere,
                });
            }
            let delai = self.delai(tentative);
            tracing::warn!(source = %source, tentative, ?delai, erreur = %derniere, "nouvelle tentative");
            bilan.tentatives_reprises = bilan.tentatives_reprises.saturating_add(1);
            tokio::time::sleep(delai).await;
        }
    }

    /// `Ok(None)` : erreur temporaire, à retenter (5xx, 408, 429).
    async fn interpreter(reponse: reqwest::Response) -> Result<Option<Reponse>, ErreurSync> {
        let statut = reponse.status();
        if statut.is_server_error()
            || statut == StatusCode::REQUEST_TIMEOUT
            || statut == StatusCode::TOO_MANY_REQUESTS
        {
            return Ok(None);
        }
        let corps = reponse
            .bytes()
            .await
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        if statut == StatusCode::OK {
            let dto: AccuseDto = serde_json::from_slice(&corps)
                .map_err(|e| ErreurSync::Protocole(format!("accusé illisible : {e}")))?;
            return Ok(Some(Reponse::Accuse(Box::new(dto))));
        }
        let refus: Option<RefusDto> = serde_json::from_slice(&corps).ok();
        let motif = refus.as_ref().map_or_else(
            || String::from_utf8_lossy(&corps).into_owned(),
            |r| r.motif.clone(),
        );
        match statut {
            StatusCode::CONFLICT => refus
                .and_then(|r| r.attendu_seq)
                .map(|a| Some(Reponse::Trou(a)))
                .ok_or_else(|| ErreurSync::Protocole("409 sans attendu_seq".to_owned())),
            StatusCode::UNPROCESSABLE_ENTITY => Err(match refus {
                Some(r) => ErreurSync::LotRefuse {
                    code: r.code,
                    seq: r.seq,
                    motif: r.motif,
                    invariant: r.invariant,
                },
                None => ErreurSync::LotRefuse {
                    code: "INVALIDE".to_owned(),
                    seq: None,
                    motif,
                    invariant: None,
                },
            }),
            StatusCode::LOCKED => Err(ErreurSync::SourceBloquee),
            StatusCode::NOT_FOUND => Err(ErreurSync::SourceInconnue),
            StatusCode::FORBIDDEN => Err(ErreurSync::IdentiteRefusee(motif)),
            autre => Err(ErreurSync::Protocole(format!("statut {autre} : {motif}"))),
        }
    }
}

/// Message d'erreur avec ses causes (reqwest masque la cause TLS ou TCP).
fn erreur_complete(e: &dyn std::error::Error) -> String {
    let mut texte = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        texte.push_str(" : ");
        texte.push_str(&c.to_string());
        cause = c.source();
    }
    texte
}
