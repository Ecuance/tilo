// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Serveur `tilo-serveur` réel démarré par le simulateur : routeur axum sur PostgreSQL
//! (`tilo-store-pg`, ajout seul), TLS 1.3 + mTLS (ML-KEM-1024, ADR 0001) avec le certificat
//! serveur émis par l'autorité de démonstration des postes (`pki_dev`).

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use tilo_enrolement::AutoriteEnrolement;
use tilo_serveur::EtatServeur;
use tilo_store_pg::{ChaineServeur, DepotPg};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::ErreurSimulation;

fn srv(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Serveur(e.to_string())
}

/// Serveur en cours d'exécution.
pub struct ServeurSimule {
    /// Adresse d'écoute (boucle locale).
    pub adresse: SocketAddr,
    /// Registre fiscal.
    pub depot: Arc<DepotPg>,
    /// Chaîne du serveur.
    pub serveur: Arc<ChaineServeur>,
    arret: Option<oneshot::Sender<()>>,
    tache: JoinHandle<()>,
}

impl core::fmt::Debug for ServeurSimule {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ServeurSimule")
            .field("adresse", &self.adresse)
            .finish_non_exhaustive()
    }
}

impl ServeurSimule {
    /// Enrôle la chaîne serveur (idempotent) et écoute en mTLS sur `127.0.0.1:<port libre>`.
    pub async fn demarrer(
        depot: DepotPg,
        serveur: ChaineServeur,
        racine_postes: &Path,
    ) -> Result<Self, ErreurSimulation> {
        let boucle = SocketAddr::from(([127, 0, 0, 1], 0));
        Self::demarrer_sur(depot, serveur, racine_postes, boucle).await
    }

    /// Comme [`ServeurSimule::demarrer`], sur l'adresse `ecoute` (port 0 : port libre). Sert
    /// le mode `--servir` (`127.0.0.1:8443`, l'URL des dossiers de démonstration). Le certificat
    /// serveur émis par l'autorité de démonstration ne couvre que `127.0.0.1` et `localhost`.
    pub async fn demarrer_sur(
        depot: DepotPg,
        serveur: ChaineServeur,
        racine_postes: &Path,
        ecoute: SocketAddr,
    ) -> Result<Self, ErreurSimulation> {
        depot.enroler_serveur(&serveur).await?;
        let (depot, serveur) = (Arc::new(depot), Arc::new(serveur));
        Self::servir_routes(depot, serveur, racine_postes, ecoute, axum::Router::new()).await
    }

    /// Écoute en mTLS et sert les routes des postes et `autres`, pour une chaîne déjà enrôlée.
    pub(crate) async fn servir_routes(
        depot: Arc<DepotPg>,
        serveur: Arc<ChaineServeur>,
        racine_postes: &Path,
        ecoute: SocketAddr,
        autres: axum::Router,
    ) -> Result<Self, ErreurSimulation> {
        let autorite = AutoriteEnrolement::charger_ou_creer(racine_postes).map_err(srv)?;
        let (chaine, cle) = autorite
            .certificat_serveur(serveur.source_id().as_str())
            .map_err(srv)?;
        let config = Arc::new(
            tilo_tls::config_serveur(chaine, cle, autorite.racines().map_err(srv)?).map_err(srv)?,
        );
        let ecouteur = tokio::net::TcpListener::bind(ecoute)
            .await
            .map_err(|e| srv(format!("écoute sur {ecoute} impossible : {e}")))?;
        let adresse = ecouteur.local_addr().map_err(srv)?;
        let routeur = tilo_serveur::routeur(EtatServeur {
            depot: depot.clone(),
            serveur: serveur.clone(),
            exiger_mtls: true,
        })
        .merge(autres);
        let (arret, rx) = oneshot::channel::<()>();
        let tache = tokio::spawn(async move {
            let fin = async {
                let _ = rx.await;
            };
            if let Err(e) = tilo_serveur::tls::servir(ecouteur, config, routeur, fin).await {
                tracing::error!(erreur = %e, "serveur simulé arrêté sur erreur");
            }
        });
        tracing::info!(%adresse, "serveur Tilo démarré par le simulateur (mTLS)");
        Ok(ServeurSimule {
            adresse,
            depot,
            serveur,
            arret: Some(arret),
            tache,
        })
    }

    /// URL de base du serveur (`https://<adresse>`), à comparer à `url_serveur` des postes.
    #[must_use]
    pub fn url(&self) -> String {
        format!("https://{}", self.adresse)
    }

    /// Arrête le serveur (connexions en cours terminées).
    pub async fn arreter(mut self) {
        if let Some(a) = self.arret.take() {
            let _ = a.send(());
        }
        let _ = (&mut self.tache).await;
    }
}
