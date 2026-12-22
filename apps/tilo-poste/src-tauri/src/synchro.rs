// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Construction du client de synchronisation (`tilo-sync`) à partir de la configuration :
//! TLS 1.3 + mTLS, groupes ML-KEM-1024 (`tilo_tls`, ADR 0001), accusés vérifiés
//! avec le trousseau du serveur (ML-DSA-87 + ECDSA P-384, MS § 7.1-7.3).

use std::path::Path;

use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_sync::{ClientSync, ConfigSync};

use crate::config::{ConfigSyncFichier, resoudre};

fn lire(repertoire: &Path, chemin: &str, role: &str) -> Result<Vec<u8>, String> {
    if chemin.trim().is_empty() {
        return Err(format!("{role} : chemin non configuré"));
    }
    let p = resoudre(repertoire, chemin);
    std::fs::read(&p).map_err(|e| format!("{role} ({}) : {e}", p.display()))
}

/// Client de synchronisation prêt à l'emploi, ou message d'erreur de configuration (en
/// français). Une erreur ici n'empêche pas le poste de vendre hors ligne (TECH-NUM-01).
pub fn construire_client(repertoire: &Path, cfg: &ConfigSyncFichier) -> Result<ClientSync, String> {
    client(repertoire, cfg, None)
}

/// Client d'un envoi demandé et attendu par l'opérateur : une seule tentative, qu'il relance.
pub fn construire_client_direct(
    repertoire: &Path,
    cfg: &ConfigSyncFichier,
) -> Result<ClientSync, String> {
    client(repertoire, cfg, Some(1))
}

fn client(
    repertoire: &Path,
    cfg: &ConfigSyncFichier,
    tentatives: Option<u32>,
) -> Result<ClientSync, String> {
    if !cfg.url_serveur.starts_with("https://") {
        return Err("url_serveur : https:// exigé (TLS 1.3 + mTLS)".to_owned());
    }
    let serveur_id = SourceId::nouveau(&cfg.serveur_id).map_err(|e| format!("serveur_id : {e}"))?;

    let mut racines = RootCertStore::empty();
    let ca = lire(repertoire, &cfg.ca_serveur, "ca_serveur")?;
    for c in CertificateDer::pem_slice_iter(&ca) {
        racines
            .add(c.map_err(|e| format!("ca_serveur : {e}"))?)
            .map_err(|e| format!("ca_serveur : {e}"))?;
    }
    let chaine = CertificateDer::pem_slice_iter(&lire(
        repertoire,
        &cfg.certificat_poste,
        "certificat_poste",
    )?)
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| format!("certificat_poste : {e}"))?;
    let cle = PrivateKeyDer::from_pem_slice(&lire(repertoire, &cfg.cle_poste, "cle_poste")?)
        .map_err(|e| format!("cle_poste : {e}"))?;
    let tls = tilo_tls::config_client(racines, chaine, cle).map_err(|e| e.to_string())?;

    let mut trousseau = Trousseau::new();
    for (alg, chemin, role) in [
        (
            AlgId::ML_DSA_87,
            &cfg.cle_serveur_ml_dsa_87,
            "cle_serveur_ml_dsa_87",
        ),
        (
            AlgId::ECDSA_P384_SHA384,
            &cfg.cle_serveur_ecdsa_p384,
            "cle_serveur_ecdsa_p384",
        ),
    ] {
        trousseau
            .ajouter(CleVerification::nouvelle(
                alg,
                lire(repertoire, chemin, role)?,
                Some(serveur_id.clone()),
            ))
            .map_err(|e| format!("{role} : {e}"))?;
    }
    let mut config = ConfigSync::nouvelle(&cfg.url_serveur, serveur_id, trousseau);
    if let Some(n) = tentatives {
        config.tentatives_max = n;
    }
    ClientSync::nouveau(config, tls).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn configuration_incomplete_signalee_en_francais() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = ConfigSyncFichier {
            active: true,
            url_serveur: "http://serveur".to_owned(),
            ..ConfigSyncFichier::default()
        };
        assert!(
            construire_client(dir.path(), &cfg)
                .unwrap_err()
                .contains("https://")
        );
        cfg.url_serveur = "https://serveur:8443".to_owned();
        cfg.serveur_id = "SRV-E01".to_owned();
        let e = construire_client(dir.path(), &cfg).unwrap_err();
        assert!(e.contains("ca_serveur"), "{e}");
    }
}
