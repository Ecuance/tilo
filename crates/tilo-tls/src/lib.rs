// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-tls — configuration TLS commune au poste, au serveur et à la borne (MS § 7.1, ADR 0001)
//!
//! Extrait de `tilo-api-types` (qui ne porte plus que les types d'échange) : seule crate qui
//! fixe le fournisseur `rustls` restreint à l'ADR 0001.
//!
//! - **TLS 1.3 uniquement**, suite `TLS13_AES_256_GCM_SHA384` seule ;
//! - échange de clés **uniquement** `SECP384R1MLKEM1024` (hybride P-384 + ML-KEM-1024) puis
//!   `MLKEM1024` (pur) : ni groupe classique seul, ni `X25519MLKEM768` (interdit par l'ADR 0001) ;
//! - authentification **mutuelle** par certificats X.509 **ECDSA P-384 / SHA-384** (PKI-CL) :
//!   c'est le seul algorithme de signature accepté, pour la chaîne comme pour la poignée de main.
//!
//! Limite documentée : `rustls` 0.23 / `webpki` 0.103 ne vérifient pas encore de certificat
//! ML-DSA en TLS (au 2026-12-19). L'authentification post-quantique est donc assurée **au niveau
//! applicatif** : chaque enregistrement du poste et chaque accusé du serveur sont signés
//! ML-DSA-87 + ECDSA P-384 (`tilo-fiscal`). La confidentialité, elle, est post-quantique
//! (ML-KEM-1024). Certificats TLS ML-DSA : à reprendre quand la pile les prendra en charge
//! (MS § 7.1 [à vérifier]).

pub mod connexions;
pub mod fichiers;

use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, aws_lc_rs};
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{ClientConfig, RootCertStore, ServerConfig, SignatureScheme};

/// Protocoles applicatifs annoncés (ALPN) : HTTP/2 de préférence (MS § 7.1), HTTP/1.1 en repli.
pub const ALPN: [&[u8]; 2] = [b"h2", b"http/1.1"];

/// Erreur de configuration TLS.
#[derive(Debug, thiserror::Error)]
pub enum ErreurTls {
    /// Erreur `rustls` (clé, certificat, protocole).
    #[error("TLS : {0}")]
    Rustls(#[from] rustls::Error),
    /// Vérificateur de certificats impossible à construire (magasin de racines vide…).
    #[error("vérificateur de certificats : {0}")]
    Verificateur(String),
}

/// Seul algorithme de signature admis en TLS : ECDSA P-384 / SHA-384 (ADR 0001 ; P-256, RSA,
/// Ed25519 refusés).
static ALGORITHMES_SIGNATURE: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: &[webpki::aws_lc_rs::ECDSA_P384_SHA384],
    mapping: &[(
        SignatureScheme::ECDSA_NISTP384_SHA384,
        &[webpki::aws_lc_rs::ECDSA_P384_SHA384],
    )],
};

/// Fournisseur cryptographique `aws-lc-rs` restreint à l'ADR 0001.
#[must_use]
pub fn fournisseur() -> Arc<CryptoProvider> {
    let mut fournisseur = aws_lc_rs::default_provider();
    fournisseur.cipher_suites = vec![aws_lc_rs::cipher_suite::TLS13_AES_256_GCM_SHA384];
    fournisseur.kx_groups = vec![
        aws_lc_rs::kx_group::SECP384R1MLKEM1024,
        aws_lc_rs::kx_group::MLKEM1024,
    ];
    fournisseur.signature_verification_algorithms = ALGORITHMES_SIGNATURE;
    Arc::new(fournisseur)
}

/// Configuration du serveur : certificat serveur P-384, **certificat client exigé**, signé par
/// l'autorité des postes (`racines_postes`).
// F-SEC-08 : Transport sécurisé.
pub fn config_serveur(
    chaine: Vec<CertificateDer<'static>>,
    cle: PrivateKeyDer<'static>,
    racines_postes: RootCertStore,
) -> Result<ServerConfig, ErreurTls> {
    config_serveur_avec_lcr(chaine, cle, racines_postes, Vec::new())
}

/// Comme [`config_serveur`], avec les listes de révocation (LCR) des postes : une par autorité de
/// `racines_postes`. Un certificat révoqué est refusé dès la poignée de main, comme celui d'une
/// autorité sans LCR quand au moins une LCR est fournie. Une LCR dont la date `nextUpdate` est
/// dépassée reste appliquée : son retard ne doit pas couper la synchronisation des postes.
pub fn config_serveur_avec_lcr(
    chaine: Vec<CertificateDer<'static>>,
    cle: PrivateKeyDer<'static>,
    racines_postes: RootCertStore,
    lcr: Vec<CertificateRevocationListDer<'static>>,
) -> Result<ServerConfig, ErreurTls> {
    let fournisseur = fournisseur();
    let mut verificateur =
        WebPkiClientVerifier::builder_with_provider(Arc::new(racines_postes), fournisseur.clone());
    if !lcr.is_empty() {
        verificateur = verificateur
            .with_crls(lcr)
            .only_check_end_entity_revocation();
    }
    let verificateur = verificateur
        .build()
        .map_err(|e| ErreurTls::Verificateur(e.to_string()))?;
    let mut config = ServerConfig::builder_with_provider(fournisseur)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verificateur)
        .with_single_cert(chaine, cle)?;
    config.alpn_protocols = ALPN.iter().map(|p| p.to_vec()).collect();
    Ok(config)
}

/// Configuration du poste : autorité du serveur (`racines_serveur`) et certificat client P-384
/// du poste (identité = source, MS § 7.2 étape 1).
pub fn config_client(
    racines_serveur: RootCertStore,
    chaine: Vec<CertificateDer<'static>>,
    cle: PrivateKeyDer<'static>,
) -> Result<ClientConfig, ErreurTls> {
    let fournisseur = fournisseur();
    let verificateur =
        WebPkiServerVerifier::builder_with_provider(Arc::new(racines_serveur), fournisseur.clone())
            .build()
            .map_err(|e| ErreurTls::Verificateur(e.to_string()))?;
    let mut config = ClientConfig::builder_with_provider(fournisseur)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_webpki_verifier(verificateur)
        .with_client_auth_cert(chaine, cle)?;
    config.alpn_protocols = ALPN.iter().map(|p| p.to_vec()).collect();
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fournisseur_conforme_adr_0001() {
        let f = fournisseur();
        let groupes: Vec<_> = f.kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(
            groupes,
            [
                rustls::NamedGroup::secp384r1MLKEM1024,
                rustls::NamedGroup::MLKEM1024
            ]
        );
        assert!(!groupes.contains(&rustls::NamedGroup::X25519MLKEM768));
        assert_eq!(f.cipher_suites.len(), 1);
        assert_eq!(
            f.cipher_suites.first().map(|s| s.suite()),
            Some(rustls::CipherSuite::TLS13_AES_256_GCM_SHA384)
        );
        assert_eq!(
            f.signature_verification_algorithms.supported_schemes(),
            [SignatureScheme::ECDSA_NISTP384_SHA384]
        );
    }
}
