// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Relais TCP local entre un poste simulé et le serveur : il permet de **couper le réseau** d'un
//! seul poste (connexions refusées et tunnels ouverts fermés), puis de le rétablir. Le TLS 1.3 +
//! mTLS reste de bout en bout entre le poste et le serveur : le relais ne voit que des octets
//! chiffrés.

use std::net::SocketAddr;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// Relais d'un poste.
#[derive(Debug)]
pub struct Relais {
    adresse: SocketAddr,
    coupe: watch::Sender<bool>,
    tache: JoinHandle<()>,
}

impl Relais {
    /// Écoute sur `127.0.0.1:<port libre>` et relaie vers `cible`.
    pub async fn demarrer(cible: SocketAddr) -> std::io::Result<Self> {
        let ecouteur = TcpListener::bind("127.0.0.1:0").await?;
        let adresse = ecouteur.local_addr()?;
        let (coupe, rx) = watch::channel(false);
        let tache = tokio::spawn(async move {
            loop {
                let Ok((mut entrant, _)) = ecouteur.accept().await else {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    continue;
                };
                if *rx.borrow() {
                    // Réseau coupé : connexion refermée aussitôt.
                    drop(entrant);
                    continue;
                }
                let mut fin = rx.clone();
                tokio::spawn(async move {
                    let Ok(mut sortant) = TcpStream::connect(cible).await else {
                        return;
                    };
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut entrant, &mut sortant) => {}
                        _ = fin.wait_for(|c| *c) => {}
                    }
                });
            }
        });
        Ok(Relais {
            adresse,
            coupe,
            tache,
        })
    }

    /// Adresse locale à donner au client du poste.
    #[must_use]
    pub const fn adresse(&self) -> SocketAddr {
        self.adresse
    }

    /// Coupe le réseau du poste (tunnels en cours fermés).
    pub fn couper(&self) {
        self.coupe.send_replace(true);
    }

    /// Rétablit le réseau du poste.
    pub fn retablir(&self) {
        self.coupe.send_replace(false);
    }

    /// Vrai si le réseau est coupé.
    #[must_use]
    pub fn est_coupe(&self) -> bool {
        *self.coupe.borrow()
    }
}

impl Drop for Relais {
    fn drop(&mut self) {
        self.tache.abort();
    }
}
