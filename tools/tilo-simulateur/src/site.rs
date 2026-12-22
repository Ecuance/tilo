// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Serveur de démonstration d'un site de vente en ligne (F-WEB-01 à F-WEB-04) : `tilo-serveur` en
//! mTLS, catalogue de test publié, créneaux ouverts, poste virtuel et prestataire de paiement
//! simulé. Sert l'essai local du site (exemple `site`) et le test de bout en bout.
//!
//! Le fichier des sites, les clés et les certificats sont écrits puis relus comme en exploitation,
//! par la PKI de démonstration. Aucune valeur probante.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use tilo_enrolement::dev::siret_fictif;
use tilo_enrolement::{AutoriteEnrolement, cles_chaine_serveur};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_referentiel::exemple::catalogue_test;
use tilo_serveur::web::config::{ConfigSites, Contexte};
use tilo_serveur::web::{self, EtatWeb};
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::vente_en_ligne::{DefinitionSite, RegleCreneau};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tokio::task::JoinHandle;

use crate::{ErreurSimulation, ServeurSimule};

/// Code du site de démonstration.
pub const SITE: &str = "SHOP1";
const SIREN: &str = "123456789";
const ETABLISSEMENT: &str = "E01";

/// Serveur d'un site, et fichiers dont le site a besoin pour s'y connecter.
pub struct SiteSimule {
    /// Serveur en écoute.
    pub serveur: ServeurSimule,
    /// Certificat client `WEB-<site>` (PEM).
    pub certificat: PathBuf,
    /// Clé du certificat client (PEM, `0600`).
    pub cle: PathBuf,
    /// Autorité du serveur (PEM).
    pub autorite: PathBuf,
    travaux: JoinHandle<()>,
}

fn srv(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Serveur(e.to_string())
}

fn ecrire_secret(chemin: &Path, octets: &[u8]) -> Result<(), ErreurSimulation> {
    tilo_tls::fichiers::creer_secret(chemin, octets)
        .map_err(|e| srv(format!("{} : {e}", chemin.display())))
}

/// Créneaux d'une demi-heure, tous les jours de 8 h à 22 h.
fn creneaux() -> Vec<RegleCreneau> {
    (1..=7)
        .map(|jour_semaine| RegleCreneau {
            jour_semaine,
            debut_min: 8 * 60,
            fin_min: 22 * 60,
            duree_min: 30,
            capacite: 20,
            delai_min: 30,
        })
        .collect()
}

fn textes() -> TextesSite {
    TextesSite {
        mentions_legales: "Épicerie du Port (établissement fictif)\n2 quai du Port, 13002 \
                           Marseille\nSite de démonstration : aucune commande n'est honorée."
            .to_owned(),
        conditions_vente: "Les commandes sont à retirer au créneau choisi, au 2 quai du Port.\n\
                           Le paiement se fait en ligne ou à la caisse, au retrait."
            .to_owned(),
        information_allergenes: "Café : aucun allergène à déclaration obligatoire.\nCroissant : \
                                 gluten (blé), lait, œufs."
            .to_owned(),
    }
}

impl SiteSimule {
    /// Remplit un registre neuf et déjà migré, écrit les clés dans `racine`, puis écoute sur
    /// `127.0.0.1:<port libre>`.
    pub async fn demarrer(depot: DepotPg, racine: &Path) -> Result<Self, ErreurSimulation> {
        let maintenant = tilo_serveur::maintenant().map_err(srv)?;
        let siren = Siren::nouveau(SIREN).map_err(srv)?;
        let version = tilo_version::version_livraison().map_err(srv)?;
        let (pq, cl) = cles_chaine_serveur(racine, "SRV-E01").map_err(srv)?;
        let source = SourceId::nouveau("SRV-E01").map_err(srv)?;
        let serveur = Arc::new(
            ChaineServeur::nouvelle(
                source,
                "Serveur de démonstration",
                siren.clone(),
                pq,
                cl,
                version.clone(),
            )
            .map_err(srv)?,
        );
        let depot = Arc::new(depot);
        depot.enroler_serveur(&serveur).await?;
        let auteur =
            AuteurAction::nouveau("DEMO", "RESPONSABLE", OrigineAction::Cli, false).map_err(srv)?;
        let versions = catalogue_test()
            .and_then(|c| c.versions_scellees())
            .map_err(srv)?;
        depot
            .importer_catalogue(
                &serveur,
                &versions,
                &auteur,
                &["DEMO-1".to_owned(), "DEMO-2".to_owned()],
                maintenant,
            )
            .await?;
        let definition = DefinitionSite {
            site: SITE.to_owned(),
            etablissement: ETABLISSEMENT.to_owned(),
            libelle: "Commande en ligne".to_owned(),
            actif: true,
            creneaux: creneaux(),
        };
        depot
            .definir_site(&serveur, &definition, &auteur, maintenant)
            .await?;
        depot
            .definir_textes_site(&serveur, SITE, &textes(), &auteur, maintenant)
            .await?;
        depot
            .publier_catalogue(&serveur, "SITE", maintenant, None, &auteur)
            .await?;

        let config = Self::ecrire_config(racine, &maintenant.en_rfc3339())?;
        let sites = ConfigSites::lire(&config)
            .map_err(srv)?
            .ouvrir(&Contexte {
                depot: &depot,
                serveur: &serveur,
                siren,
                version,
                production: false,
                maintenant,
            })
            .await
            .map_err(srv)?;
        let etat = EtatWeb {
            depot: Arc::clone(&depot),
            sites: Arc::new(sites),
            exiger_mtls: true,
            horloge: Arc::new(tilo_serveur::maintenant),
        };
        let boucle = SocketAddr::from(([127, 0, 0, 1], 0));
        let routes = web::routeur(etat.clone());
        let serveur = ServeurSimule::servir_routes(depot, serveur, racine, boucle, routes).await?;

        let autorite = AutoriteEnrolement::charger(racine).map_err(srv)?;
        let (certificat_pem, cle_pem) =
            autorite.emettre_pem(&format!("WEB-{SITE}")).map_err(srv)?;
        let (certificat, cle) = (racine.join("site.pem"), racine.join("site.cle.pem"));
        std::fs::write(&certificat, certificat_pem).map_err(srv)?;
        ecrire_secret(&cle, cle_pem.as_bytes())?;
        Ok(SiteSimule {
            serveur,
            certificat,
            cle,
            autorite: autorite.chemin_certificat(),
            travaux: tokio::spawn(web::taches::lancer(etat)),
        })
    }

    /// Fichier `TILO_SITES` et clés du poste virtuel, comme en exploitation.
    fn ecrire_config(racine: &Path, maintenant: &str) -> Result<PathBuf, ErreurSimulation> {
        let chemin = |nom: &str| racine.join(nom);
        let (pq, cl) = (chemin("site-mldsa87.pk8"), chemin("site-ecdsa-p384.pk8"));
        let secret = chemin("site-notifications.secret");
        let cle_pq = SignataireMlDsa87::generer()
            .and_then(|k| k.vers_pkcs8())
            .map_err(srv)?;
        ecrire_secret(&pq, cle_pq.octets())?;
        let cle_cl = SignataireEcdsaP384::generer()
            .and_then(|k| k.vers_pkcs8())
            .map_err(srv)?;
        ecrire_secret(&cl, cle_cl.octets())?;
        // Le prestataire simulé décide dans le serveur : ce secret ne quitte pas `racine`.
        let alea = SignataireMlDsa87::generer()
            .and_then(|k| k.vers_pkcs8())
            .map_err(srv)?;
        ecrire_secret(&secret, alea.octets())?;
        let jour = maintenant.get(..10).unwrap_or_default();
        let annee: u16 = jour
            .get(..4)
            .and_then(|a| a.parse().ok())
            .ok_or_else(|| srv(format!("date illisible : {maintenant}")))?;
        let exercice = |a: u16| json!({ "id": a.to_string(), "debut": format!("{a}-01-01"), "fin": format!("{a}-12-31") });
        let config = json!({
            "sites": [{
                "site": SITE,
                "etablissement": ETABLISSEMENT,
                "vente": {
                    "siret": siret_fictif(SIREN),
                    "nom": "Épicerie du Port",
                    "adresse": "2 quai du Port, 13002 Marseille",
                    "libelle": "Commande en ligne",
                    "cle_mldsa87": pq,
                    "cle_ecdsa_p384": cl,
                    "mise_en_service": jour,
                    "exercices": [exercice(annee), exercice(annee + 1)],
                    "prestataire": { "type": "SIMULE", "secret": secret },
                },
            }],
        });
        let fichier = chemin("sites.json");
        std::fs::write(&fichier, config.to_string()).map_err(srv)?;
        Ok(fichier)
    }

    /// Variables d'environnement du site.
    #[must_use]
    pub fn environnement(&self) -> Vec<(String, String)> {
        let chemin = |c: &Path| c.display().to_string();
        [
            ("TILO_SITE", SITE.to_owned()),
            ("TILO_SERVEUR_URL", self.serveur.url()),
            ("TILO_SITE_TLS_CERT", chemin(&self.certificat)),
            ("TILO_SITE_TLS_CLE", chemin(&self.cle)),
            ("TILO_SITE_TLS_CA", chemin(&self.autorite)),
            ("TILO_SITE_PAIEMENT_SIMULE", "true".to_owned()),
        ]
        .into_iter()
        .map(|(n, v)| (n.to_owned(), v))
        .collect()
    }

    /// Arrête les travaux périodiques et le serveur.
    pub async fn arreter(self) {
        self.travaux.abort();
        self.serveur.arreter().await;
    }
}
