// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Service mTLS réel sur la boucle locale (sans base) : ressources bornées face à un client muet
//! ou trop nombreux (F-SEC-08), révocation et transition des certificats de poste (MS § 5.1).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use rcgen::{
    BasicConstraints, CertificateParams, CertificateRevocationListParams, CertifiedIssuer, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyIdMethod, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P384_SHA384,
    RevokedCertParams, SerialNumber,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, CertificateRevocationListDer, PrivateKeyDer, ServerName};
use tilo_serveur::tls::{Limites, servir_avec};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

type Couple = (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>);

struct Pki {
    ca: CertifiedIssuer<'static, KeyPair>,
}

impl Pki {
    fn nouvelle() -> Self {
        let mut p = CertificateParams::new(vec![]).unwrap();
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        p.key_identifier_method = KeyIdMethod::Sha512;
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        Pki {
            ca: CertifiedIssuer::self_signed(p, cle).unwrap(),
        }
    }

    fn racines(&self) -> RootCertStore {
        let mut r = RootCertStore::empty();
        r.add(self.ca.der().clone()).unwrap();
        r
    }

    fn feuille(&self, cn: &str, serie: u64, eku: Vec<ExtendedKeyUsagePurpose>) -> Couple {
        let mut p = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        p.distinguished_name.push(DnType::CommonName, cn);
        p.serial_number = Some(SerialNumber::from(serie));
        p.extended_key_usages = eku;
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let cert = p.signed_by(&cle, &self.ca).unwrap();
        (
            vec![cert.der().clone()],
            PrivateKeyDer::try_from(cle.serialize_der()).unwrap(),
        )
    }

    fn lcr(&self, series: &[u64]) -> CertificateRevocationListDer<'static> {
        let revoked_certs = series
            .iter()
            .map(|s| RevokedCertParams {
                serial_number: SerialNumber::from(*s),
                revocation_time: rcgen::date_time_ymd(2026, 1, 1),
                reason_code: None,
                invalidity_date: None,
            })
            .collect();
        CertificateRevocationListParams {
            this_update: rcgen::date_time_ymd(2026, 1, 1),
            next_update: rcgen::date_time_ymd(2026, 2, 1),
            crl_number: SerialNumber::from(1),
            issuing_distribution_point: None,
            revoked_certs,
            key_identifier_method: KeyIdMethod::Sha512,
        }
        .signed_by(&self.ca)
        .unwrap()
        .der()
        .clone()
    }
}

async fn demarrer(
    pki: &Pki,
    lcr: Vec<CertificateRevocationListDer<'static>>,
    limites: Limites,
) -> SocketAddr {
    let (chaine, cle) = pki.feuille("SRV-E01", 1, vec![]);
    let config = tilo_tls::config_serveur_avec_lcr(chaine, cle, pki.racines(), lcr).unwrap();
    let ecouteur = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = ecouteur.local_addr().unwrap();
    let routeur = Router::new().route("/", get(|| async { "bonjour" }));
    tokio::spawn(servir_avec(
        ecouteur,
        Arc::new(config),
        routeur,
        std::future::pending(),
        limites,
    ));
    adresse
}

/// Requête HTTP/1.1 d'un poste ; erreur si la connexion est refusée ou fermée.
async fn requete(adresse: SocketAddr, pki: &Pki, couple: Couple) -> std::io::Result<String> {
    let mut config = tilo_tls::config_client(pki.racines(), couple.0, couple.1).unwrap();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let flux = TcpStream::connect(adresse).await?;
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from("localhost").unwrap(), flux)
        .await?;
    tls.write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
        .await?;
    let mut reponse = String::new();
    tls.read_to_string(&mut reponse).await?;
    if reponse.is_empty() {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(reponse)
}

/// Vrai si le serveur ferme la connexion dans le délai.
async fn fermee(flux: &mut TcpStream, delai: Duration) -> bool {
    let mut o = [0u8; 16];
    matches!(
        tokio::time::timeout(delai, flux.read(&mut o)).await,
        Ok(Ok(0) | Err(_))
    )
}

#[tokio::test]
async fn connexions_muettes_fermees_et_poste_servi_ensuite() {
    let pki = Pki::nouvelle();
    let limites = Limites {
        poignee_de_main: Duration::from_millis(400),
        connexions_par_ip: 3,
        ..Limites::default()
    };
    let adresse = demarrer(&pki, vec![], limites).await;
    let mut muettes = Vec::new();
    for _ in 0..3 {
        muettes.push(TcpStream::connect(adresse).await.unwrap());
    }
    // Au-delà du plafond : fermée aussitôt, bien avant le délai de poignée de main.
    let mut de_trop = TcpStream::connect(adresse).await.unwrap();
    assert!(fermee(&mut de_trop, Duration::from_millis(200)).await);
    for m in &mut muettes {
        assert!(
            fermee(m, Duration::from_secs(5)).await,
            "connexion muette gardée ouverte"
        );
    }
    let poste = pki.feuille("P-E01-P03", 2, vec![ExtendedKeyUsagePurpose::ClientAuth]);
    let reponse = requete(adresse, &pki, poste).await.unwrap();
    assert!(reponse.ends_with("bonjour"), "{reponse}");
}

/// Poste authentifié qui n'envoie aucune requête : connexion fermée au délai des en-têtes.
#[tokio::test]
async fn poste_authentifie_muet_deconnecte() {
    let pki = Pki::nouvelle();
    let limites = Limites {
        en_tetes: Duration::from_millis(300),
        ..Limites::default()
    };
    let adresse = demarrer(&pki, vec![], limites).await;
    let (chaine, cle) = pki.feuille("P-E01-P03", 2, vec![]);
    let mut config = tilo_tls::config_client(pki.racines(), chaine, cle).unwrap();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(
            ServerName::try_from("localhost").unwrap(),
            TcpStream::connect(adresse).await.unwrap(),
        )
        .await
        .unwrap();
    let mut o = Vec::new();
    let fin = tokio::time::timeout(Duration::from_secs(5), tls.read_to_end(&mut o)).await;
    assert!(fin.is_ok(), "connexion gardée ouverte");
}

/// Transition : un certificat émis avant la borne de validité et sans EKU reste accepté ; révoqué
/// (LCR, même en retard de mise à jour), il est refusé ; un certificat de serveur ne sert pas à un
/// poste.
#[tokio::test]
async fn certificats_anciens_acceptes_et_revoques_refuses() {
    let pki = Pki::nouvelle();
    let adresse = demarrer(&pki, vec![pki.lcr(&[7])], Limites::default()).await;
    let client = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let serveur = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let ancien = pki.feuille("P-E01-P03", 2, vec![]);
    assert!(requete(adresse, &pki, ancien).await.is_ok());
    let actuel = pki.feuille("P-E01-P03", 3, client.clone());
    assert!(requete(adresse, &pki, actuel).await.is_ok());
    let revoque = pki.feuille("P-E01-P03", 7, client);
    assert!(requete(adresse, &pki, revoque).await.is_err());
    let mauvais_usage = pki.feuille("P-E01-P03", 4, serveur);
    assert!(requete(adresse, &pki, mauvais_usage).await.is_err());
}

/// Arrêt (SIGTERM) : la requête en cours aboutit, une connexion au repos est fermée aussitôt, et
/// une requête qui n'en finit pas ne retient pas l'arrêt au-delà du délai de vidange (F-SEC-08).
#[tokio::test]
async fn arret_laisse_finir_les_requetes_en_cours() {
    let pki = Pki::nouvelle();
    for (duree, aboutit) in [(300, true), (60_000, false)] {
        let (chaine, cle) = pki.feuille("SRV-E01", 1, vec![]);
        let config = tilo_tls::config_serveur(chaine, cle, pki.racines()).unwrap();
        let ecouteur = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = ecouteur.local_addr().unwrap();
        let routeur = Router::new().route(
            "/",
            get(move || async move {
                tokio::time::sleep(Duration::from_millis(duree)).await;
                "bonjour"
            }),
        );
        let (arreter, arret) = tokio::sync::oneshot::channel::<()>();
        let limites = Limites {
            vidange: Duration::from_secs(2),
            ..Limites::default()
        };
        let service = tokio::spawn(async move {
            let arret = async {
                let _ = arret.await;
            };
            servir_avec(ecouteur, Arc::new(config), routeur, arret, limites).await
        });
        // Au repos : poignée de main jamais commencée.
        let mut muette = TcpStream::connect(adresse).await.unwrap();
        let poste = pki.feuille("P-E01-P03", 2, vec![]);
        let (reponse, ()) = tokio::join!(requete(adresse, &pki, poste), async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            arreter.send(()).unwrap();
        });
        assert_eq!(reponse.is_ok_and(|r| r.ends_with("bonjour")), aboutit);
        assert!(fermee(&mut muette, Duration::from_millis(500)).await);
        let fin = tokio::time::timeout(Duration::from_secs(3), service).await;
        fin.expect("arrêt retenu").unwrap().unwrap();
        assert!(TcpStream::connect(adresse).await.is_err());
    }
}
