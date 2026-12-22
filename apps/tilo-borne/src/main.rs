// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire du backend de la borne de commande à table.
//!
//! Variables d'environnement :
//! - `TILO_DATABASE_URL` (obligatoire) : registre du serveur (rôle applicatif) ;
//! - `TILO_BORNE_ECOUTE` (défaut `127.0.0.1:8444`) ;
//! - `TILO_BORNE_UI` : répertoire de la PWA construite (`apps/tilo-borne/ui/dist`) ;
//! - `TILO_BORNE_UI_CUISINE` : répertoire de l'écran du planning de préparation construit
//!   (`apps/tilo-borne/ui-cuisine/dist`), servi sous `/cuisine/planning` ;
//! - `TILO_BORNE_TERRITOIRE` (défaut `METROPOLE`), `TILO_BORNE_DECALAGE_MIN` (décalage
//!   fixe en minutes ; absente : heure de Paris, été compris) ;
//! - HTTPS (ADR 0001) : `TILO_BORNE_TLS_CERT` (chaîne PEM, ECDSA P-384), `TILO_BORNE_TLS_CLE`
//!   (clé PEM PKCS#8, en `0600`) ;
//! - `TILO_BORNE_SANS_TLS=1` : HTTP clair, **développement uniquement**, refusé hors boucle locale.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tilo_borne::statique::Statique;
use tilo_borne::{ConfigBorne, EtatBorne, Fuseau, HorlogeSysteme};
use tilo_domain::catalogue::TerritoireTva;
use tilo_store_pg::DepotPg;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    match demarrer().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(erreur = %e, "arrêt de la borne");
            ExitCode::FAILURE
        }
    }
}

fn variable(nom: &str) -> Result<String, String> {
    std::env::var(nom).map_err(|_| format!("{nom} manquante"))
}

fn territoire(code: &str) -> Result<TerritoireTva, String> {
    match code {
        "METROPOLE" => Ok(TerritoireTva::Metropole),
        "CORSE" => Ok(TerritoireTva::Corse),
        autre => Err(format!(
            "TILO_BORNE_TERRITOIRE={autre} non pris en charge (METROPOLE ou CORSE)"
        )),
    }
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
}

/// Clé TLS, refusée si d'autres comptes peuvent la lire (F-SEC-08).
fn lire_cle(chemin: &Path) -> Result<PrivateKeyDer<'static>, String> {
    let pem = tilo_tls::fichiers::lire_secret(chemin).map_err(|e| e.to_string())?;
    PrivateKeyDer::from_pem_slice(&pem).map_err(|e| e.to_string())
}

async fn demarrer() -> Result<(), String> {
    let url = variable("TILO_DATABASE_URL")?;
    let ecoute = std::env::var("TILO_BORNE_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8444".to_owned());
    let config = ConfigBorne {
        territoire: territoire(
            &std::env::var("TILO_BORNE_TERRITOIRE").unwrap_or_else(|_| "METROPOLE".to_owned()),
        )?,
        fuseau: std::env::var("TILO_BORNE_DECALAGE_MIN")
            .ok()
            .map(|v| {
                v.parse::<i16>()
                    .map(Fuseau::Fixe)
                    .map_err(|e| format!("TILO_BORNE_DECALAGE_MIN : {e}"))
            })
            .transpose()?
            .unwrap_or_default(),
    };
    let front = |nom| std::env::var(nom).ok().map(Statique::nouveau).transpose();
    let statique = front("TILO_BORNE_UI")?;
    let planning = front("TILO_BORNE_UI_CUISINE")?;
    let depot = DepotPg::connecter(&url).await.map_err(|e| e.to_string())?;
    let etat = EtatBorne::nouveau(Arc::new(depot), config, Arc::new(HorlogeSysteme));
    let routeur = tilo_borne::routeur_avec_planning(etat, statique, planning);
    let ecouteur = tokio::net::TcpListener::bind(&ecoute)
        .await
        .map_err(|e| format!("écoute sur {ecoute} : {e}"))?;
    let arret = arret_demande();
    if std::env::var("TILO_BORNE_SANS_TLS").is_ok_and(|v| v == "1") {
        let local = ecouteur.local_addr().map_err(|e| e.to_string())?;
        if !local.ip().is_loopback() {
            return Err("TILO_BORNE_SANS_TLS=1 refusé hors boucle locale".to_owned());
        }
        tracing::warn!(%ecoute, "borne en HTTP clair : développement uniquement");
        return axum::serve(ecouteur, routeur)
            .with_graceful_shutdown(arret)
            .await
            .map_err(|e| e.to_string());
    }
    let cert = variable("TILO_BORNE_TLS_CERT")?;
    let chaine = CertificateDer::pem_file_iter(&cert)
        .and_then(|i| i.collect::<Result<Vec<_>, _>>())
        .map_err(|e| format!("{cert} : {e}"))?;
    let cle_chemin = variable("TILO_BORNE_TLS_CLE")?;
    let cle = lire_cle(Path::new(&cle_chemin)).map_err(|e| format!("{cle_chemin} : {e}"))?;
    let config_tls =
        Arc::new(tilo_borne::tls::config_serveur(chaine, cle).map_err(|e| e.to_string())?);
    tracing::info!(%ecoute, version = env!("CARGO_PKG_VERSION"), "borne de table démarrée (HTTPS)");
    tilo_borne::tls::servir(ecouteur, config_tls, routeur, arret)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn cle_tls_lisible_par_d_autres_comptes_refusee() {
        let chemin =
            std::env::temp_dir().join(format!("tilo-borne-cle-{}.pem", std::process::id()));
        let cle = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384).unwrap();
        tilo_tls::fichiers::creer_secret(&chemin, cle.serialize_pem().as_bytes()).unwrap();
        let lue = lire_cle(&chemin);
        std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o644)).unwrap();
        let refus = lire_cle(&chemin);
        std::fs::remove_file(&chemin).unwrap();
        assert!(lue.is_ok(), "{lue:?}");
        assert!(refus.unwrap_err().contains("chmod 600"));
    }
}
