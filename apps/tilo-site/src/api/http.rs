// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Client HTTPS du serveur Tilo : TLS 1.3, ML-KEM-1024 et certificat client `WEB-<site>`
//! (ADR 0001, F-SEC-08).

use std::path::Path;
use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderValue};
use reqwest::{Method, RequestBuilder, Response};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tilo_api_types::RefusDto;
use tilo_api_types::web::{
    CarteSiteDto, CommandeCreeeDto, CommandeSuivieDto, CreneauxDto, DemandePanierDto, ENTETE_SUIVI,
    IssueSimuleeDto, NouvelleCommandeDto, PaiementAOuvrirDto, PanierCalculeDto,
    SimulationPaiementDto, TicketEnLigneDto,
};

use super::{
    ApiVente, ENTETE_SIGNATURE, ErreurApi, Notification, Reponse, codes, identifiant_valide,
};
use crate::config::site::SiteConfig;

/// Attente maximale d'une réponse : au-delà des 10 secondes que le serveur accorde au prestataire.
const DELAI: Duration = Duration::from_secs(15);
/// Attente maximale d'une connexion.
const DELAI_CONNEXION: Duration = Duration::from_secs(5);

/// Client d'un site.
pub struct ApiHttp {
    client: reqwest::Client,
    base: String,
}

impl ApiHttp {
    /// Client décrit par la configuration ; refuse de démarrer si elle est incomplète ou si la clé
    /// privée est lisible par d'autres comptes.
    pub fn depuis_config(config: &SiteConfig) -> Result<Self, String> {
        let requis = |v: &Option<String>, nom: &str| {
            v.clone()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("{nom} manquante"))
        };
        let certificats = |chemin: &str| {
            CertificateDer::pem_file_iter(chemin)
                .and_then(|i| i.collect::<Result<Vec<_>, _>>())
                .map_err(|e| format!("{chemin} : {e}"))
        };
        let site = requis(&config.site, "TILO_SITE")?;
        let url = requis(&config.serveur_url, "TILO_SERVEUR_URL")?;
        let chaine = certificats(&requis(&config.tls_cert, "TILO_SITE_TLS_CERT")?)?;
        let chemin_cle = requis(&config.tls_cle, "TILO_SITE_TLS_CLE")?;
        let octets = tilo_tls::fichiers::lire_secret(Path::new(&chemin_cle))
            .map_err(|e| format!("{chemin_cle} : {e}"))?;
        let cle =
            PrivateKeyDer::from_pem_slice(&octets).map_err(|e| format!("{chemin_cle} : {e}"))?;
        let ca = requis(&config.tls_ca, "TILO_SITE_TLS_CA")?;
        let mut racines = RootCertStore::empty();
        for c in certificats(&ca)? {
            racines.add(c).map_err(|e| format!("{ca} : {e}"))?;
        }
        let tls = tilo_tls::config_client(racines, chaine, cle).map_err(|e| e.to_string())?;
        Self::nouveau(&site, &url, tls)
    }

    /// Client du site `site` sur le serveur `url`.
    pub fn nouveau(site: &str, url: &str, tls: rustls::ClientConfig) -> Result<Self, String> {
        if site.is_empty()
            || !site
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(format!("TILO_SITE : code « {site} » invalide"));
        }
        if !url.starts_with("https://") {
            return Err("TILO_SERVEUR_URL : https:// attendu".to_owned());
        }
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(DELAI_CONNEXION)
            .timeout(DELAI)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(ApiHttp {
            client,
            base: format!("{}/v1/web/{site}", url.trim_end_matches('/')),
        })
    }

    fn requete(&self, methode: Method, chemin: &str) -> RequestBuilder {
        self.client
            .request(methode, format!("{}/{chemin}", self.base))
    }

    fn json(&self, chemin: &str, corps: &impl Serialize) -> Result<RequestBuilder, ErreurApi> {
        let octets = serde_json::to_vec(corps).map_err(injoignable)?;
        Ok(self
            .requete(Method::POST, chemin)
            .header(CONTENT_TYPE, "application/json")
            .body(octets))
    }

    /// Requête sur une commande : secret dans l'en-tête, jamais dans l'URL ni dans une trace.
    fn commande(
        &self,
        methode: Method,
        id: &str,
        secret: &str,
        suite: &str,
    ) -> Result<RequestBuilder, ErreurApi> {
        let mut valeur = HeaderValue::from_str(secret).map_err(|_| inconnue())?;
        valeur.set_sensitive(true);
        if !identifiant_valide(id) {
            return Err(inconnue());
        }
        Ok(self
            .requete(methode, &format!("commandes/{id}{suite}"))
            .header(ENTETE_SUIVI, valeur))
    }
}

fn inconnue() -> ErreurApi {
    ErreurApi::Refus {
        code: codes::COMMANDE_INCONNUE.to_owned(),
        motif: "commande inconnue".to_owned(),
    }
}

fn injoignable(e: impl std::error::Error) -> ErreurApi {
    // Cause profonde comprise : « certificat refusé » se perd sinon derrière « erreur d'envoi ».
    let mut texte = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        texte = format!("{texte} : {s}");
        source = s.source();
    }
    ErreurApi::Injoignable(texte)
}

/// Envoie et contrôle le statut.
async fn envoyer(requete: Result<RequestBuilder, ErreurApi>) -> Result<Response, ErreurApi> {
    let reponse = requete?.send().await.map_err(injoignable)?;
    let statut = reponse.status();
    if statut.is_success() {
        return Ok(reponse);
    }
    let corps = reponse.bytes().await.map_err(injoignable)?;
    let erreur = match serde_json::from_slice::<RefusDto>(&corps) {
        Ok(r) => ErreurApi::Refus {
            code: r.code,
            motif: r.motif,
        },
        Err(_) => ErreurApi::Injoignable(format!("statut {statut} inattendu")),
    };
    Err(erreur)
}

async fn lire<T: DeserializeOwned>(
    requete: Result<RequestBuilder, ErreurApi>,
) -> Result<T, ErreurApi> {
    let corps = envoyer(requete).await?.bytes().await.map_err(injoignable)?;
    serde_json::from_slice(&corps).map_err(injoignable)
}

async fn accuser(requete: Result<RequestBuilder, ErreurApi>) -> Result<(), ErreurApi> {
    envoyer(requete).await.map(|_| ())
}

impl ApiVente for ApiHttp {
    fn carte(&self) -> Reponse<'_, CarteSiteDto> {
        Box::pin(lire(Ok(self.requete(Method::GET, "carte"))))
    }

    fn panier(&self, demande: DemandePanierDto) -> Reponse<'_, PanierCalculeDto> {
        Box::pin(lire(self.json("panier", &demande)))
    }

    fn creneaux(&self, jour: String) -> Reponse<'_, CreneauxDto> {
        let valide = jour.len() == 10 && jour.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if !valide {
            return Box::pin(async {
                Err(ErreurApi::Refus {
                    code: codes::SAISIE.to_owned(),
                    motif: "jour invalide".to_owned(),
                })
            });
        }
        Box::pin(lire(Ok(
            self.requete(Method::GET, &format!("creneaux?jour={jour}"))
        )))
    }

    fn commander(&self, commande: NouvelleCommandeDto) -> Reponse<'_, CommandeCreeeDto> {
        Box::pin(lire(self.json("commandes", &commande)))
    }

    fn suivre<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, CommandeSuivieDto> {
        Box::pin(lire(self.commande(Method::GET, id, secret, "")))
    }

    fn payer<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, PaiementAOuvrirDto> {
        Box::pin(lire(self.commande(Method::POST, id, secret, "/paiement")))
    }

    fn ticket<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, TicketEnLigneDto> {
        Box::pin(lire(self.commande(Method::POST, id, secret, "/ticket")))
    }

    fn notifier(&self, n: Notification) -> Reponse<'_, ()> {
        let mut r = self.requete(Method::POST, "paiements/notification");
        for (nom, valeur) in [
            (CONTENT_TYPE.as_str(), n.type_contenu),
            (ENTETE_SIGNATURE, n.signature),
        ] {
            if let Some(v) = valeur {
                r = r.header(nom, v);
            }
        }
        Box::pin(accuser(Ok(r.body(n.corps))))
    }

    fn simuler(&self, transaction_id: String, issue: IssueSimuleeDto) -> Reponse<'_, ()> {
        Box::pin(accuser(self.json(
            "paiements/simulation",
            &SimulationPaiementDto {
                transaction_id,
                issue,
            },
        )))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn config(dossier: &Path, mode: u32) -> SiteConfig {
        use std::os::unix::fs::PermissionsExt as _;
        let cle = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384).unwrap();
        let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .unwrap()
            .self_signed(&cle)
            .unwrap();
        let ecrire = |nom: &str, texte: &str| {
            let chemin = dossier.join(nom);
            std::fs::write(&chemin, texte).unwrap();
            std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(mode)).unwrap();
            Some(chemin.display().to_string())
        };
        SiteConfig {
            site: Some("SHOP1".to_owned()),
            serveur_url: Some("https://127.0.0.1:1".to_owned()),
            tls_cert: ecrire("c.pem", &cert.pem()),
            tls_cle: ecrire("c.key", &cle.serialize_pem()),
            tls_ca: ecrire("ca.pem", &cert.pem()),
            paiement_simule: false,
            mandataires_confiance: None,
        }
    }

    #[test]
    fn configuration_incomplete_ou_cle_ouverte_refusee() {
        let d = tempfile::tempdir().unwrap();
        assert!(ApiHttp::depuis_config(&config(d.path(), 0o600)).is_ok());
        let e = ApiHttp::depuis_config(&config(d.path(), 0o644))
            .err()
            .unwrap();
        assert!(e.contains("chmod 600"), "{e}");
        let bonne = config(d.path(), 0o600);
        let sans_site = SiteConfig {
            site: None,
            ..bonne.clone()
        };
        assert!(
            ApiHttp::depuis_config(&sans_site)
                .err()
                .unwrap()
                .contains("TILO_SITE")
        );
        for (site, url) in [("../x", "https://a"), ("SHOP1", "http://a")] {
            let c = SiteConfig {
                site: Some(site.to_owned()),
                serveur_url: Some(url.to_owned()),
                ..bonne.clone()
            };
            assert!(ApiHttp::depuis_config(&c).is_err(), "{site} {url}");
        }
    }

    #[test]
    fn serveur_absent_injoignable_et_secret_jamais_dans_l_erreur() {
        let d = tempfile::tempdir().unwrap();
        let api = ApiHttp::depuis_config(&config(d.path(), 0o600)).unwrap();
        let rt = tokio_test();
        let id = "00000000-0000-4000-8000-000000000001";
        let e = rt.block_on(api.suivre(id, "SECRET-DE-SUIVI")).unwrap_err();
        assert!(matches!(e, ErreurApi::Injoignable(_)), "{e:?}");
        assert!(!format!("{e:?}").contains("SECRET-DE-SUIVI"));
        // Un identifiant forgé n'atteint aucune autre route.
        let e = rt.block_on(api.suivre("../carte", "x")).unwrap_err();
        assert_eq!(e.code(), Some(codes::COMMANDE_INCONNUE));
    }

    fn tokio_test() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
}
