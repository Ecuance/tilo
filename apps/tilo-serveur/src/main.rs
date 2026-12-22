// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire du serveur de stockage fiscal Tilo.
//!
//! `tilo-serveur migrer` applique les migrations puis s'arrête, sous le rôle de migration de
//! `TILO_MIGRATION_DATABASE_URL`, seule variable lue : le service, lui, tourne sous `caisse_app`
//! (I-INA-02). Sans sous-commande, le serveur démarre.
//!
//! Variables d'environnement :
//! - `TILO_DATABASE_URL` (obligatoire) : URL PostgreSQL du rôle applicatif ;
//! - `TILO_ECOUTE` (défaut `127.0.0.1:8443`) : adresse d'écoute ;
//! - `TILO_MIGRER=1` : applique les migrations au démarrage, **développement uniquement** ;
//! - chaîne du serveur (accusés, JET serveur) : `TILO_SERVEUR_SOURCE` (ex. `SRV-E01`),
//!   `TILO_SIREN`, `TILO_SERVEUR_LIBELLE` (défaut « Serveur Tilo »), clés de signature PKCS#8 DER
//!   `TILO_CLE_MLDSA87` et `TILO_CLE_ECDSA_P384` (PROVISOIRE : fichiers, HSM à venir, MS § 5.2) ;
//! - mTLS (MS § 7.1) : `TILO_TLS_CERT` (chaîne PEM du serveur, ECDSA P-384), `TILO_TLS_CLE`
//!   (clé PEM PKCS#8), `TILO_TLS_CA_POSTES` (autorité PEM des certificats de poste) ;
//! - `TILO_TLS_LCR_POSTES` (facultatif) : listes de révocation PEM des certificats de poste, une
//!   par autorité, relues au redémarrage ;
//! - `TILO_CONNEXIONS_MAX` (défaut 1024) et `TILO_CONNEXIONS_PAR_IP` (défaut 64) ;
//! - `TILO_SITES` (facultatif) : fichier JSON des sites de vente en ligne servis par ce serveur
//!   ([`tilo_serveur::web::config`]) ;
//! - `TILO_ENVIRONNEMENT` : `production` (défaut) ou `developpement` ; en production, le prestataire
//!   de paiement simulé (D-FON-09), `TILO_MIGRER` et `TILO_SANS_TLS` sont refusés, et une base non
//!   conforme arrête le démarrage ou ouvre le service en lecture seule
//!   ([`tilo_serveur::demarrage`]) ;
//! - `TILO_SANS_TLS=1` : HTTP clair, **développement uniquement**, refusé hors boucle locale.
//!
//! Toute la configuration est contrôlée avant la première écriture. SIGINT et SIGTERM arrêtent
//! l'écoute et laissent quelques secondes aux requêtes en cours.
//!
//! Les fichiers de clés privées doivent être en `0600` (ou `0640` à root) : sinon le démarrage est
//! refusé.
//!
//! La version logicielle inscrite dans les accusés et le JET (CLAUDE.md règle 10) est la version de
//! livraison `<semver>+<empreinte SHA-512 du périmètre fiscal>`, commune aux binaires serveur
//! (D-STO-18).

use std::process::ExitCode;
use std::sync::Arc;

use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, PrivateKeyDer};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_serveur::EtatServeur;
use tilo_serveur::demarrage::{self, Ouverture};
use tilo_serveur::tls::Limites;
use tilo_serveur::web::config::{ConfigSites, Contexte};
use tilo_serveur::web::{self, EtatWeb};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let arguments = clap::Command::new("tilo-serveur")
        .about("Serveur de stockage fiscal Tilo (sans sous-commande : démarre le service)")
        .subcommand(clap::Command::new("migrer").about(
            "Applique les migrations sous le rôle de TILO_MIGRATION_DATABASE_URL, puis s'arrête",
        ))
        .get_matches();
    let issue = match arguments.subcommand_name() {
        Some(_) => migrer().await,
        None => demarrer().await,
    };
    match issue {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(erreur = %e, "arrêt du serveur");
            ExitCode::FAILURE
        }
    }
}

fn variable(nom: &str) -> Result<String, String> {
    std::env::var(nom).map_err(|_| format!("{nom} manquante"))
}

/// Clé privée : refusée si d'autres comptes peuvent la lire.
fn lire(chemin: &str) -> Result<Vec<u8>, String> {
    tilo_tls::fichiers::lire_secret(chemin.as_ref())
        .map_err(|e| format!("lecture de {chemin} : {e}"))
}

/// Version de livraison des chaînes serveur (CLAUDE.md règle 10, D-STO-18).
fn version_logicielle() -> Result<VersionLogicielle, String> {
    tilo_version::version_livraison().map_err(|e| e.to_string())
}

fn chaine_serveur() -> Result<ChaineServeur, String> {
    let source = SourceId::nouveau(&variable("TILO_SERVEUR_SOURCE")?).map_err(|e| e.to_string())?;
    let siren = siren()?;
    let libelle =
        std::env::var("TILO_SERVEUR_LIBELLE").unwrap_or_else(|_| "Serveur Tilo".to_owned());
    let pq = SignataireMlDsa87::depuis_pkcs8(&lire(&variable("TILO_CLE_MLDSA87")?)?)
        .map_err(|e| e.to_string())?;
    let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&variable("TILO_CLE_ECDSA_P384")?)?)
        .map_err(|e| e.to_string())?;
    ChaineServeur::nouvelle(source, &libelle, siren, pq, cl, version_logicielle()?)
        .map_err(|e| e.to_string())
}

fn config_tls() -> Result<rustls::ServerConfig, String> {
    let cert = variable("TILO_TLS_CERT")?;
    let chaine = CertificateDer::pem_file_iter(&cert)
        .and_then(|i| i.collect::<Result<Vec<_>, _>>())
        .map_err(|e| format!("{cert} : {e}"))?;
    let cle_chemin = variable("TILO_TLS_CLE")?;
    let cle = PrivateKeyDer::from_pem_slice(&lire(&cle_chemin)?)
        .map_err(|e| format!("{cle_chemin} : {e}"))?;
    let ca = variable("TILO_TLS_CA_POSTES")?;
    let mut racines = RootCertStore::empty();
    for certificat in CertificateDer::pem_file_iter(&ca).map_err(|e| format!("{ca} : {e}"))? {
        racines
            .add(certificat.map_err(|e| format!("{ca} : {e}"))?)
            .map_err(|e| format!("{ca} : {e}"))?;
    }
    let mut lcr = Vec::new();
    if let Ok(chemin) = std::env::var("TILO_TLS_LCR_POSTES") {
        lcr = CertificateRevocationListDer::pem_file_iter(&chemin)
            .and_then(|i| i.collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("{chemin} : {e}"))?;
        if lcr.is_empty() {
            return Err(format!("{chemin} : aucune liste de révocation (X509 CRL)"));
        }
    }
    tilo_tls::config_serveur_avec_lcr(chaine, cle, racines, lcr).map_err(|e| e.to_string())
}

/// Plafonds de connexions (défauts de [`Limites`]).
fn limites() -> Result<Limites, String> {
    let plafond = |nom: &str, defaut: usize| match std::env::var(nom) {
        Err(_) => Ok(defaut),
        Ok(v) => match v.parse() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!("{nom} : entier positif attendu, « {v} » reçu")),
        },
    };
    let defaut = Limites::default();
    Ok(Limites {
        connexions: plafond("TILO_CONNEXIONS_MAX", defaut.connexions)?,
        connexions_par_ip: plafond("TILO_CONNEXIONS_PAR_IP", defaut.connexions_par_ip)?,
        ..defaut
    })
}

/// Seule la valeur `developpement` ouvre les composants simulés : dans le doute, production.
fn en_production() -> Result<bool, String> {
    match std::env::var("TILO_ENVIRONNEMENT").as_deref() {
        Err(_) | Ok("production") => Ok(true),
        Ok("developpement") => Ok(false),
        Ok(autre) => Err(format!(
            "TILO_ENVIRONNEMENT : production ou developpement attendu, « {autre} » reçu"
        )),
    }
}

fn siren() -> Result<Siren, String> {
    Siren::nouveau(&variable("TILO_SIREN")?).map_err(|e| e.to_string())
}

/// Sites de vente en ligne de `TILO_SITES`, contrôlés sans rien écrire ; `None` : aucun.
fn config_sites(production: bool) -> Result<Option<ConfigSites>, String> {
    let Ok(chemin) = std::env::var("TILO_SITES") else {
        return Ok(None);
    };
    let sites = ConfigSites::lire(chemin.as_ref())?;
    sites.verifier(&siren()?, &version_logicielle()?, production)?;
    Ok(Some(sites))
}

/// Ouvre les postes virtuels des sites.
async fn sites(
    config: Option<ConfigSites>,
    etat: &EtatServeur,
    production: bool,
) -> Result<Option<EtatWeb>, String> {
    let Some(config) = config else {
        return Ok(None);
    };
    let sites = config
        .ouvrir(&Contexte {
            depot: &etat.depot,
            serveur: &etat.serveur,
            siren: siren()?,
            version: version_logicielle()?,
            production,
            maintenant: tilo_serveur::maintenant()?,
        })
        .await?;
    tracing::info!(sites = sites.len(), "vente en ligne servie");
    Ok(Some(EtatWeb {
        depot: Arc::clone(&etat.depot),
        sites: Arc::new(sites),
        exiger_mtls: etat.exiger_mtls,
        horloge: Arc::new(tilo_serveur::maintenant),
    }))
}

async fn migrer() -> Result<(), String> {
    let depot = DepotPg::connecter(&variable("TILO_MIGRATION_DATABASE_URL")?)
        .await
        .map_err(|e| e.to_string())?;
    depot.migrer().await.map_err(|e| e.to_string())?;
    tracing::info!("migrations appliquées");
    Ok(())
}

/// Variable à `1`, admise en développement seulement.
fn option_de_developpement(nom: &str, production: bool) -> Result<bool, String> {
    let active = std::env::var(nom).is_ok_and(|v| v == "1");
    if active && production {
        return Err(format!(
            "{nom}=1 refusé en production (TILO_ENVIRONNEMENT=developpement attendu)"
        ));
    }
    Ok(active)
}

/// Fin demandée par le terminal (SIGINT) ou par le gestionnaire de services (SIGTERM).
async fn arret_demande() {
    let interruption = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminaison = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminaison = std::future::pending::<()>();
    tokio::select! {
        () = interruption => {}
        () = terminaison => {}
    }
    tracing::info!("arrêt demandé : fin des requêtes en cours");
}

async fn demarrer() -> Result<(), String> {
    // Configuration entière d'abord : une erreur ne doit laisser aucune écriture derrière elle.
    let production = en_production()?;
    let sans_tls = option_de_developpement("TILO_SANS_TLS", production)?;
    let migrer = option_de_developpement("TILO_MIGRER", production)?;
    let url = variable("TILO_DATABASE_URL")?;
    let serveur = chaine_serveur()?;
    let config_sites = config_sites(production)?;
    let config = if sans_tls {
        None
    } else {
        Some(Arc::new(config_tls()?))
    };
    let limites = limites()?;
    let ecoute = std::env::var("TILO_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8443".to_owned());
    let ecouteur = tokio::net::TcpListener::bind(&ecoute)
        .await
        .map_err(|e| format!("écoute sur {ecoute} : {e}"))?;
    if sans_tls {
        let local = ecouteur.local_addr().map_err(|e| e.to_string())?;
        if !local.ip().is_loopback() {
            return Err("TILO_SANS_TLS=1 refusé hors boucle locale".to_owned());
        }
    }

    let depot = DepotPg::connecter(&url).await.map_err(|e| e.to_string())?;
    if migrer {
        depot.migrer().await.map_err(|e| e.to_string())?;
    }
    let ouverture =
        demarrage::controler(&depot, &serveur, production, tilo_serveur::maintenant()?).await?;
    let etat = EtatServeur {
        depot: Arc::new(depot),
        serveur: Arc::new(serveur),
        exiger_mtls: !sans_tls,
    };
    let app = match ouverture {
        Ouverture::LectureSeule => tilo_serveur::lecture_seule(tilo_serveur::routeur(etat)),
        Ouverture::Complete => {
            etat.depot
                .enroler_serveur(&etat.serveur)
                .await
                .map_err(|e| e.to_string())?;
            let web = sites(config_sites, &etat, production).await?;
            let mut app = tilo_serveur::routeur(etat);
            if let Some(w) = web {
                app = app.merge(web::routeur(w.clone()));
                tokio::spawn(web::taches::lancer(w));
            }
            app
        }
    };
    let Some(config) = config else {
        tracing::warn!(%ecoute, "HTTP clair sans mTLS : développement uniquement");
        return axum::serve(ecouteur, app)
            .with_graceful_shutdown(arret_demande())
            .await
            .map_err(|e| e.to_string());
    };
    tracing::info!(%ecoute, version = env!("CARGO_PKG_VERSION"), "serveur Tilo démarré (mTLS)");
    tilo_serveur::tls::servir_avec(ecouteur, config, app, arret_demande(), limites)
        .await
        .map_err(|e| e.to_string())
}
