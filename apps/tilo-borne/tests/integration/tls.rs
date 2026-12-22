// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bornes des connexions HTTPS de la borne, joignable depuis le réseau des clients (F-RES-12,
//! ADR 0001) : une connexion muette est fermée et rend sa place.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P384_SHA384};
use rustls::pki_types::{PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tilo_borne::tls::{Limites, config_serveur, limites, servir_avec};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

type Ouverture = tokio::task::JoinHandle<std::io::Result<TlsStream<TcpStream>>>;

/// Borne à une seule place ; rend son adresse et le connecteur d'un client.
async fn borne(limites: Limites) -> (std::net::SocketAddr, TlsConnector) {
    let (adresse, client, _) = borne_arretable(limites, std::future::pending()).await;
    (adresse, client)
}

type Service = tokio::task::JoinHandle<std::io::Result<()>>;

/// Comme [`borne`], arrêtée à la fin de `arret`.
async fn borne_arretable(
    limites: Limites,
    arret: impl Future<Output = ()> + Send + 'static,
) -> (std::net::SocketAddr, TlsConnector, Service) {
    let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
    let certificat = CertificateParams::new(vec!["localhost".to_owned()])
        .unwrap()
        .self_signed(&cle)
        .unwrap();
    let mut racines = RootCertStore::empty();
    racines.add(certificat.der().clone()).unwrap();
    let client = ClientConfig::builder_with_provider(tilo_tls::fournisseur())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(racines)
        .with_no_client_auth();
    let config = config_serveur(
        vec![certificat.der().clone()],
        PrivateKeyDer::Pkcs8(cle.serialize_der().into()),
    )
    .unwrap();
    let ecouteur = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = ecouteur.local_addr().unwrap();
    let routeur = Router::new().route("/", get(|| async { "ok" })).route(
        "/lente",
        get(|| async {
            tokio::time::sleep(COURT).await;
            "ok"
        }),
    );
    let service = tokio::spawn(servir_avec(
        ecouteur,
        Arc::new(config),
        routeur,
        arret,
        limites,
    ));
    (adresse, TlsConnector::from(Arc::new(client)), service)
}

fn ouvrir(adresse: std::net::SocketAddr, connecteur: &TlsConnector) -> Ouverture {
    let connecteur = connecteur.clone();
    tokio::spawn(async move {
        let flux = TcpStream::connect(adresse).await?;
        let nom = ServerName::try_from("localhost").map_err(std::io::Error::other)?;
        connecteur.connect(nom, flux).await
    })
}

/// Attente de fermeture : `true` si le serveur a fermé avant `delai`.
async fn ferme_avant(flux: &mut (impl tokio::io::AsyncRead + Unpin), delai: Duration) -> bool {
    let mut tampon = [0_u8; 64];
    tokio::time::timeout(delai, async {
        while flux.read(&mut tampon).await.is_ok_and(|n| n > 0) {}
    })
    .await
    .is_ok()
}

const COURT: Duration = Duration::from_millis(300);
const LONG: Duration = Duration::from_secs(5);

#[tokio::test]
async fn connexion_sans_poignee_de_main_fermee_et_place_rendue() {
    let (adresse, connecteur) = borne(Limites {
        connexions: 1,
        poignee_de_main: COURT,
        ..limites()
    })
    .await;
    let mut muette = TcpStream::connect(adresse).await.unwrap();
    // La seule place est prise : refus immédiat, puis service une fois la connexion muette fermée.
    let refuse = tokio::time::timeout(LONG, ouvrir(adresse, &connecteur));
    assert!(refuse.await.unwrap().unwrap().is_err(), "plafond ignoré");
    assert!(
        ferme_avant(&mut muette, LONG).await,
        "connexion muette gardée"
    );
    // La place est rendue juste après la fermeture : quelques essais au plus.
    let mut client = None;
    for _ in 0..50 {
        if let Ok(c) = ouvrir(adresse, &connecteur).await.unwrap() {
            client = Some(c);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut client = client.unwrap();
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut reponse = String::new();
    client.read_to_string(&mut reponse).await.unwrap();
    assert!(reponse.starts_with("HTTP/1.1 200"), "{reponse}");
}

/// Client authentifié en TLS puis muet : fermé sans attendre un premier octet.
#[tokio::test]
async fn client_muet_apres_la_poignee_de_main_ferme() {
    let (adresse, connecteur) = borne(Limites {
        en_tetes: COURT,
        ..limites()
    })
    .await;
    let mut client = ouvrir(adresse, &connecteur).await.unwrap().unwrap();
    assert!(ferme_avant(&mut client, LONG).await, "client muet gardé");
}

#[tokio::test]
async fn entetes_au_compte_gouttes_fermes() {
    let (adresse, connecteur) = borne(Limites {
        en_tetes: COURT,
        ..limites()
    })
    .await;
    let mut client = ouvrir(adresse, &connecteur).await.unwrap().unwrap();
    client.write_all(b"GET / HTTP/1.1\r\nHost:").await.unwrap();
    assert!(
        ferme_avant(&mut client, LONG).await,
        "requête inachevée gardée"
    );
}

#[tokio::test]
async fn duree_de_vie_d_une_connexion_bornee() {
    let (adresse, connecteur) = borne(Limites {
        connexion: Some(COURT),
        ..limites()
    })
    .await;
    let mut client = ouvrir(adresse, &connecteur).await.unwrap().unwrap();
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    assert!(
        ferme_avant(&mut client, LONG).await,
        "connexion inactive gardée"
    );
}

/// Arrêt (SIGTERM) : la commande en cours d'envoi reçoit sa réponse, puis le service s'arrête.
#[tokio::test]
async fn arret_laisse_finir_la_requete_en_cours() {
    let (arreter, arret) = tokio::sync::oneshot::channel::<()>();
    let (adresse, connecteur, service) = borne_arretable(limites(), async {
        let _ = arret.await;
    })
    .await;
    let mut client = ouvrir(adresse, &connecteur).await.unwrap().unwrap();
    client
        .write_all(b"GET /lente HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    tokio::time::sleep(COURT / 3).await;
    arreter.send(()).unwrap();
    let mut reponse = String::new();
    client.read_to_string(&mut reponse).await.unwrap();
    assert!(reponse.starts_with("HTTP/1.1 200"), "{reponse}");
    let fin = tokio::time::timeout(LONG, service).await;
    assert!(matches!(fin, Ok(Ok(Ok(())))), "arrêt retenu : {fin:?}");
}
