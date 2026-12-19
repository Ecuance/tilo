//! Accès au registre fiscal du serveur (mêmes variables que `tilo-serveur` et
//! `tilo-catalogue`). Sans clés de chaîne serveur, le back-office reste en lecture seule.

use laravel::config::Section;

/// Registre fiscal et chaîne serveur.
#[derive(Clone, Section)]
pub struct TiloConfig {
    /// URL PostgreSQL du registre fiscal (`tilo-store-pg`).
    #[env("TILO_DATABASE_URL")]
    pub database_url: Option<String>,
    /// Source de la chaîne serveur (ex. `SRV-E01`).
    #[env("TILO_SERVEUR_SOURCE")]
    pub serveur_source: Option<String>,
    /// SIREN de l'assujetti.
    #[env("TILO_SIREN")]
    pub siren: Option<String>,
    /// Libellé de la chaîne serveur.
    #[env("TILO_SERVEUR_LIBELLE", default = "Serveur Tilo")]
    pub serveur_libelle: String,
    /// Fichier PKCS#8 de la clé ML-DSA-87 du serveur.
    #[env("TILO_CLE_MLDSA87")]
    pub cle_mldsa87: Option<String>,
    /// Fichier PKCS#8 de la clé ECDSA P-384 du serveur.
    #[env("TILO_CLE_ECDSA_P384")]
    pub cle_ecdsa_p384: Option<String>,
}
