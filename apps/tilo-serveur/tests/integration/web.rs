// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sites de vente en ligne par l'API, sur PostgreSQL réel (F-WEB-01 à F-WEB-04, F-RES-07).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tilo_api_types::web::{CommandeCreeeDto, CommandeSuivieDto, ENTETE_SUIVI, EtatCommandeDto};
use tilo_api_types::web::{CreneauxDto, IssueSimuleeDto, TicketEnLigneDto};
use tilo_carte::Fuseau;
use tilo_domain::catalogue::TerritoireTva;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::cloture::{Exercice, ParametresCloture};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::paiement::TerminalRef;
use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;
use tilo_poste_virtuel::{ClesPosteVirtuel, PosteVirtuel, ReglagesPosteVirtuel};
use tilo_preparation::{CapacitePoste, ParametresPreparation, TempsPreparation};
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_scellement::moteur::ParametresMoteur;
use tilo_serveur::web::config::{ConfigSites, Contexte};
use tilo_serveur::web::paiement::{ENTETE_SIGNATURE, ErreurPrestataire, PrestataireSimule};
use tilo_serveur::web::{DELAI_ISSUE_MS, EtatWeb, SiteServi, VenteEnLigne, taches};
use tilo_serveur::{EtatServeur, IdentiteClient};
use tilo_store_pg::suivi_web::{NatureAlerte, TextesSite};
use tilo_store_pg::vente_en_ligne::{CommandeWeb, DefinitionSite, RegleCreneau};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tower::ServiceExt as _;

static COMPTEUR: AtomicU32 = AtomicU32::new(0);

/// Lundi 2027-01-04, 11:00 à Paris.
pub const MATIN: &str = "2027-01-04T10:00:00.000Z";
pub const SHOP1: &str = "WEB-SHOP1";

pub fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

pub fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

pub fn auteur() -> AuteurAction {
    AuteurAction::nouveau("RESP-1", "RESPONSABLE", OrigineAction::Cli, false).unwrap()
}

/// Serveur complet : routes des postes et des sites, horloge commandée, prestataire simulé.
pub struct Banc {
    pub depot: Arc<DepotPg>,
    pub srv: Arc<ChaineServeur>,
    pub prestataire: Arc<PrestataireSimule>,
    pub web: EtatWeb,
    pub app: axum::Router,
    heure: Arc<Mutex<Horodatage>>,
    numero: AtomicU32,
}

fn textes() -> TextesSite {
    TextesSite {
        mentions_legales: "Épicerie du Port, 2 quai du Port, 13002 Marseille".to_owned(),
        conditions_vente: "Retrait en magasin au créneau choisi".to_owned(),
        information_allergenes: "Gluten, lait : voir chaque plat".to_owned(),
    }
}

impl Banc {
    pub async fn nouveau() -> Option<Self> {
        Self::avec(DELAI_ISSUE_MS).await
    }

    pub async fn avec(delai_issue_ms: i64) -> Option<Self> {
        let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
            eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
            return None;
        };
        let nom = format!(
            "tilo_srv_{}_{}",
            std::process::id(),
            COMPTEUR.fetch_add(1, Ordering::SeqCst)
        );
        let depot = {
            let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
            cluster.creer_base_neuve(&nom).await.unwrap();
            let (base, _) = url.rsplit_once('/').unwrap();
            let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
            depot.migrer().await.unwrap();
            Arc::new(depot)
        };
        let srv = Arc::new(
            ChaineServeur::nouvelle(
                SourceId::nouveau("SRV-E01").unwrap(),
                "Serveur",
                Siren::nouveau("123456789").unwrap(),
                SignataireMlDsa87::generer().unwrap(),
                SignataireEcdsaP384::generer().unwrap(),
                version(),
            )
            .unwrap(),
        );
        depot.enroler_serveur(&srv).await.unwrap();
        let versions = FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
            .unwrap()
            .versions_scellees()
            .unwrap();
        let debut = h("2027-01-04T06:00:00.000Z");
        depot
            .importer_catalogue(
                &srv,
                &versions,
                &auteur(),
                &["RESP-1".to_owned(), "RESP-2".to_owned()],
                debut,
            )
            .await
            .unwrap();
        for site in ["SHOP1", "SHOP2"] {
            let creneaux = (1..=7)
                .map(|jour_semaine| RegleCreneau {
                    jour_semaine,
                    debut_min: 0,
                    fin_min: 1440,
                    duree_min: 60,
                    capacite: 100,
                    delai_min: 0,
                })
                .collect();
            let definition = DefinitionSite {
                site: site.to_owned(),
                etablissement: "E01".to_owned(),
                libelle: "Commande en ligne".to_owned(),
                actif: true,
                creneaux,
            };
            depot
                .definir_site(&srv, &definition, &auteur(), debut)
                .await
                .unwrap();
        }
        depot
            .definir_textes_site(&srv, "SHOP1", &textes(), &auteur(), debut)
            .await
            .unwrap();
        depot
            .publier_catalogue(&srv, "SITE", debut, None, &auteur())
            .await
            .unwrap();
        let prestataire = Arc::new(PrestataireSimule::nouveau(&[7; 32], false).unwrap());
        let source = SourceId::nouveau(SHOP1).unwrap();
        let vente = VenteEnLigne {
            source: source.clone(),
            poste: poste_virtuel(&depot, &srv, source, debut).await,
            prestataire: prestataire.clone(),
            simule: Some(prestataire.clone()),
        };
        let metropole = TerritoireTva::Metropole;
        let sites = BTreeMap::from([
            (
                "SHOP1".to_owned(),
                SiteServi::nouveau("SHOP1", "E01", metropole, Some(vente), delai_issue_ms),
            ),
            (
                "SHOP2".to_owned(),
                SiteServi::nouveau("SHOP2", "E01", metropole, None, delai_issue_ms),
            ),
        ]);
        let heure = Arc::new(Mutex::new(h(MATIN)));
        let horloge = Arc::clone(&heure);
        let web = EtatWeb {
            depot: Arc::clone(&depot),
            sites: Arc::new(sites),
            exiger_mtls: true,
            horloge: Arc::new(move || Ok(*horloge.lock().unwrap())),
        };
        let app = tilo_serveur::routeur(EtatServeur {
            depot: Arc::clone(&depot),
            serveur: Arc::clone(&srv),
            exiger_mtls: true,
        })
        .merge(tilo_serveur::web::routeur(web.clone()));
        Some(Banc {
            depot,
            srv,
            prestataire,
            web,
            app,
            heure,
            numero: AtomicU32::new(1),
        })
    }

    pub fn a(&self, instant: &str) {
        *self.heure.lock().unwrap() = h(instant);
    }

    pub fn maintenant(&self) -> Horodatage {
        *self.heure.lock().unwrap()
    }

    pub async fn passer(&self) {
        let maintenant = *self.heure.lock().unwrap();
        taches::passer(&self.web, maintenant).await;
    }

    pub async fn enroler_poste(&self, source: &str) {
        self.depot
            .enroler(&Enrolement {
                siren: Siren::nouveau("123456789").unwrap(),
                source_id: SourceId::nouveau(source).unwrap(),
                libelle: source.to_owned(),
                spki_pq: SignataireMlDsa87::generer().unwrap().spki_der().to_vec(),
                spki_cl: SignataireEcdsaP384::generer().unwrap().spki_der().to_vec(),
                source_precedente: None,
            })
            .await
            .unwrap();
    }

    /// Requête d'un client TLS identifié ; corps JSON.
    pub async fn appel(
        &self,
        identite: Option<&str>,
        methode: Method,
        uri: &str,
        entetes: &[(&str, &str)],
        corps: Vec<u8>,
    ) -> (StatusCode, Value) {
        let mut r = Request::builder()
            .method(methode)
            .uri(uri)
            .header("content-type", "application/json");
        for (n, v) in entetes {
            r = r.header(*n, *v);
        }
        let mut r = r.body(Body::from(corps)).unwrap();
        if let Some(id) = identite {
            r.extensions_mut()
                .insert(IdentiteClient(SourceId::nouveau(id).unwrap()));
        }
        let rep = self.app.clone().oneshot(r).await.unwrap();
        let statut = rep.status();
        let octets = rep.into_body().collect().await.unwrap().to_bytes();
        (
            statut,
            serde_json::from_slice(&octets).unwrap_or(Value::Null),
        )
    }

    pub async fn lire(&self, uri: &str) -> (StatusCode, Value) {
        self.appel(Some(SHOP1), Method::GET, uri, &[], Vec::new())
            .await
    }

    pub async fn envoyer(&self, uri: &str, corps: &Value) -> (StatusCode, Value) {
        let octets = serde_json::to_vec(corps).unwrap();
        self.appel(Some(SHOP1), Method::POST, uri, &[], octets)
            .await
    }

    async fn jeu_hash(&self) -> String {
        let hash = self
            .depot
            .publication_courante("E01", "SITE")
            .await
            .unwrap();
        hash.unwrap().0.en_hex()
    }

    /// Corps d'une commande de cafés, au premier créneau d'au moins une heure plus tard.
    pub async fn demande(&self, mode: &str) -> Value {
        let n = self.numero.fetch_add(1, Ordering::SeqCst);
        let heure = 3_600_000;
        let t = self.heure.lock().unwrap().ms_unix();
        let creneau = Horodatage::depuis_ms_unix((t / heure + 2) * heure).unwrap();
        json!({
            "cle": format!("00000000-0000-4000-8000-{n:012}"),
            "lignes": [{"code_article": "CAFE", "quantite_milli": 2000}],
            "jeu_hash": self.jeu_hash().await,
            "creneau_debut": creneau.en_rfc3339(),
            "mode": mode,
            "nom": "Camille Durand",
            "telephone": format!("06{n:08}"),
        })
    }

    pub async fn commander(&self, mode: &str) -> CommandeCreeeDto {
        let demande = self.demande(mode).await;
        let (s, v) = self.envoyer("/v1/web/SHOP1/commandes", &demande).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        serde_json::from_value(v).unwrap()
    }

    pub async fn suivre(&self, c: &CommandeCreeeDto) -> CommandeSuivieDto {
        let (s, v) = self.avec_secret(Method::GET, c, "").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        serde_json::from_value(v).unwrap()
    }

    pub async fn avec_secret(
        &self,
        methode: Method,
        c: &CommandeCreeeDto,
        suite: &str,
    ) -> (StatusCode, Value) {
        let uri = format!("/v1/web/SHOP1/commandes/{}{suite}", c.commande.commande_id);
        let secret = c.secret.as_deref().unwrap();
        self.appel(
            Some(SHOP1),
            methode,
            &uri,
            &[(ENTETE_SUIVI, secret)],
            Vec::new(),
        )
        .await
    }

    async fn notifier(&self, transaction: &str, signature: &str) -> StatusCode {
        self.appel(
            Some(SHOP1),
            Method::POST,
            "/v1/web/SHOP1/paiements/notification",
            &[(ENTETE_SIGNATURE, signature)],
            transaction.as_bytes().to_vec(),
        )
        .await
        .0
    }

    pub async fn en_base(&self, id: &str) -> CommandeWeb {
        self.depot.commande_web("SHOP1", id).await.unwrap().unwrap()
    }

    /// Nombre d'enregistrements d'un type dans la chaîne du site.
    pub async fn scelles(&self, type_enr: &str) -> usize {
        let source = SourceId::nouveau(SHOP1).unwrap();
        let mut e = self.depot.ecrire_source(&source).await.unwrap();
        let (mut vus, mut n) = (0_u64, 0);
        loop {
            let page = e.lire_apres(vus).await.unwrap();
            if page.is_empty() {
                return n;
            }
            vus += page.len() as u64;
            n += page
                .iter()
                .filter(|x| x.en_tete.type_enr.as_str() == type_enr)
                .count();
        }
    }

    async fn creneaux(&self) -> Vec<String> {
        let (s, v) = self.lire("/v1/web/SHOP1/creneaux?jour=2027-01-04").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let c: CreneauxDto = serde_json::from_value(v).unwrap();
        c.creneaux.into_iter().map(|c| c.debut).collect()
    }
}

pub fn transaction(c: &CommandeCreeeDto) -> &str {
    &c.paiement.as_ref().unwrap().transaction_id
}

async fn poste_virtuel(
    depot: &Arc<DepotPg>,
    srv: &ChaineServeur,
    source: SourceId,
    maintenant: Horodatage,
) -> PosteVirtuel {
    let jour = |t: &str| DateMetier::depuis_texte(t).unwrap();
    PosteVirtuel::ouvrir(
        Arc::clone(depot),
        srv,
        ClesPosteVirtuel {
            source,
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
        },
        ParametresMoteur {
            etablissement: Etablissement {
                siren: Siren::nouveau("123456789").unwrap(),
                siret: "12345678900017".to_owned(),
                nom: "Épicerie du Port".to_owned(),
                adresse: "2 quai du Port, 13002 Marseille".to_owned(),
            },
            exercice: Exercice {
                id: "2027".to_owned(),
                debut: jour("2027-01-01"),
                fin: jour("2027-12-31"),
            },
            mise_en_service: jour("2027-01-04"),
            parametres: ParametresCloture {
                fuseau: "Europe/Paris".to_owned(),
                heure_coupure: "00:00".to_owned(),
                version_param: 1,
            },
        },
        ReglagesPosteVirtuel {
            libelle: "Commande en ligne".to_owned(),
            fuseau: Fuseau::Paris,
            exercices_suivants: Vec::new(),
            prestataire: TerminalRef {
                code: "SIMULE".to_owned(),
                protocole: "SIMULE".to_owned(),
                mode_test: true,
            },
            version: version(),
            justification_version: None,
        },
        maintenant,
    )
    .await
    .unwrap()
}

/// Un certificat n'ouvre que les routes de son site ; aucune route de poste, et inversement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn site_ne_lit_pas_un_autre_site() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.enroler_poste("P-E01-P01").await;
    let c = b.commander("AU_RETRAIT").await;
    let id = &c.commande.commande_id;
    let secret = c.secret.as_deref().unwrap();
    let commande = format!("/v1/web/SHOP1/commandes/{id}");
    let routes = [
        (Method::GET, "/v1/web/SHOP1/carte".to_owned()),
        (Method::POST, "/v1/web/SHOP1/panier".to_owned()),
        (
            Method::GET,
            "/v1/web/SHOP1/creneaux?jour=2027-01-04".to_owned(),
        ),
        (Method::POST, "/v1/web/SHOP1/commandes".to_owned()),
        (Method::GET, commande.clone()),
        (Method::POST, format!("{commande}/paiement")),
        (Method::POST, format!("{commande}/ticket")),
        (
            Method::POST,
            "/v1/web/SHOP1/paiements/notification".to_owned(),
        ),
        (
            Method::POST,
            "/v1/web/SHOP1/paiements/simulation".to_owned(),
        ),
    ];
    let suivi = [(ENTETE_SUIVI, secret)];
    for (m, uri) in &routes {
        for intrus in [Some("WEB-SHOP2"), Some("P-E01-P01"), Some("SRV-E01"), None] {
            let (s, _) = b.appel(intrus, m.clone(), uri, &suivi, Vec::new()).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{intrus:?} {uri}");
        }
    }
    // La commande d'un site n'existe pas sur l'autre, même avec son secret.
    let ailleurs = format!("/v1/web/SHOP2/commandes/{id}");
    let (s, _) = b
        .appel(
            Some("WEB-SHOP2"),
            Method::GET,
            &ailleurs,
            &suivi,
            Vec::new(),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Le numéro ou un secret faux n'ouvrent rien.
    assert_eq!(b.suivre(&c).await.numero, c.commande.numero);
    let par_numero = format!("/v1/web/SHOP1/commandes/{}", c.commande.numero);
    for (uri, secret) in [(&par_numero, secret), (&commande, &"0".repeat(64))] {
        let (s, _) = b
            .appel(
                Some(SHOP1),
                Method::GET,
                uri,
                &[(ENTETE_SUIVI, secret)],
                Vec::new(),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        b.lire(&commande).await.0,
        StatusCode::NOT_FOUND,
        "sans secret"
    );
    // Routes de poste, chaîne du site comprise : fermées au certificat du site.
    for (m, uri) in [
        (Method::GET, "/v1/sources/WEB-SHOP1/tete".to_owned()),
        (Method::POST, "/v1/sources/WEB-SHOP1/lots".to_owned()),
        (Method::GET, "/v1/sources/P-E01-P01/tete".to_owned()),
        (
            Method::GET,
            "/v1/etablissements/E01/commandes-table".to_owned(),
        ),
        (
            Method::GET,
            "/v1/etablissements/E01/commandes-retrait".to_owned(),
        ),
        (
            Method::GET,
            "/v1/etablissements/E01/referentiel/tete".to_owned(),
        ),
    ] {
        let (s, v) = b.appel(Some(SHOP1), m, &uri, &[], Vec::new()).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{uri} : {v}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notification_non_authentifiee_refusee() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    let t = transaction(&c);
    let signature = b.prestataire.signer(t.as_bytes());
    // Authentique mais sans paiement : l'issue est lue chez le prestataire, rien n'est vendu.
    assert_eq!(b.notifier(t, &signature).await, StatusCode::NO_CONTENT);
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::EnPaiement);
    assert!(b.prestataire.decider(t, IssueSimuleeDto::Accepter, None));
    for fausse in ["", "zz", "00", &b.prestataire.signer(b"autre")] {
        assert_eq!(b.notifier(t, fausse).await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::EnPaiement);
    assert_eq!(b.scelles("TICKET").await, 0);
    for _ in 0..2 {
        assert_eq!(b.notifier(t, &signature).await, StatusCode::NO_CONTENT);
    }
    let s = b.suivre(&c).await;
    assert_eq!(
        (s.etat, s.ticket_disponible),
        (EtatCommandeDto::Payee, true)
    );
    assert_eq!(b.scelles("TICKET").await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paiement_apres_expiration_honore_avec_alerte() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    b.a("2027-01-04T10:14:00.000Z");
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::EnPaiement);
    b.a("2027-01-04T10:15:01.000Z");
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Expiree);
    let (s, _) = b.avec_secret(Method::POST, &c, "/paiement").await;
    assert_eq!(s, StatusCode::CONFLICT);
    b.prestataire
        .decider(transaction(&c), IssueSimuleeDto::Accepter, None);
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Payee);
    let alertes = b.depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    assert_eq!(alertes[0].nature, NatureAlerte::PaiementApresExpiration);
    assert!(b.prestataire.remboursements().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn issue_perdue_retrouvee_par_lecture() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let payee = b.commander("EN_LIGNE").await;
    let refusee = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&payee), IssueSimuleeDto::Accepter, None);
    b.prestataire
        .decider(transaction(&refusee), IssueSimuleeDto::Refuser, None);
    // Aucune notification reçue ; le prestataire est d'abord injoignable.
    b.prestataire.panne(true);
    b.passer().await;
    assert_eq!(b.suivre(&payee).await.etat, EtatCommandeDto::EnPaiement);
    b.prestataire.panne(false);
    b.passer().await;
    b.passer().await;
    assert_eq!(b.suivre(&payee).await.etat, EtatCommandeDto::Payee);
    assert_eq!(b.scelles("TICKET").await, 1);
    // Carte refusée : un nouveau paiement s'ouvre, avec une autre transaction.
    let (s, v) = b.avec_secret(Method::POST, &refusee, "/paiement").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let seconde = v["transaction_id"].as_str().unwrap().to_owned();
    assert_ne!(seconde, transaction(&refusee));
    // Rappel : même transaction, page rouverte.
    let (_, v) = b.avec_secret(Method::POST, &refusee, "/paiement").await;
    assert_eq!(v["transaction_id"], seconde.as_str());
    let corps = json!({"transaction_id": seconde, "issue": "ACCEPTER"});
    let (s, _) = b
        .envoyer("/v1/web/SHOP1/paiements/simulation", &corps)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(b.suivre(&refusee).await.etat, EtatCommandeDto::Payee);
}

#[test]
fn prestataire_simule_refuse_en_production() {
    assert!(matches!(
        PrestataireSimule::nouveau(&[7; 32], true),
        Err(ErreurPrestataire::SimuleEnProduction)
    ));
    assert!(PrestataireSimule::nouveau(&[7; 32], false).is_ok());
}

/// Configuration lue d'un fichier : le prestataire simulé y est refusé en production, et des clés
/// lisibles par d'autres comptes aussi.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn configuration_des_sites() {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let chemin = |nom: &str| dir.path().join(nom);
    let pq = SignataireMlDsa87::generer().unwrap().vers_pkcs8().unwrap();
    let cl = SignataireEcdsaP384::generer()
        .unwrap()
        .vers_pkcs8()
        .unwrap();
    for (nom, octets) in [("pq", pq.octets()), ("cl", cl.octets()), ("psp", &[9; 32])] {
        tilo_tls::fichiers::creer_secret(&chemin(nom), octets).unwrap();
    }
    let config = json!({"sites": [
        {"site": "SHOP3", "etablissement": "E01", "vente": {
            "siret": "12345678900017", "nom": "Épicerie du Port", "adresse": "2 quai du Port",
            "libelle": "Site 3", "cle_mldsa87": chemin("pq"), "cle_ecdsa_p384": chemin("cl"),
            "mise_en_service": "2027-01-04",
            "exercices": [{"id": "2027", "debut": "2027-01-01", "fin": "2027-12-31"}],
            "prestataire": {"type": "SIMULE", "secret": chemin("psp")}}},
        {"site": "SHOP4", "etablissement": "E01"},
    ]});
    std::fs::write(chemin("sites.json"), config.to_string()).unwrap();
    let ouvrir = async |production: bool| {
        ConfigSites::lire(&chemin("sites.json"))
            .unwrap()
            .ouvrir(&Contexte {
                depot: &b.depot,
                serveur: &b.srv,
                siren: Siren::nouveau("123456789").unwrap(),
                version: version(),
                production,
                maintenant: h(MATIN),
            })
            .await
            .map(|s| s.into_keys().collect::<Vec<_>>())
    };
    let e = ouvrir(true).await.unwrap_err();
    assert!(e.contains("D-FON-09"), "{e}");
    let source = SourceId::nouveau("WEB-SHOP3").unwrap();
    assert!(
        b.depot.tete(&source).await.unwrap().is_none(),
        "rien d'enrôlé"
    );
    assert_eq!(ouvrir(false).await.unwrap(), ["SHOP3", "SHOP4"]);
    let lisible = std::fs::Permissions::from_mode(0o644);
    std::fs::set_permissions(chemin("pq"), lisible).unwrap();
    assert!(ouvrir(false).await.is_err());
}

// LEG-WEB-02 : pas de vente tant que les textes obligatoires manquent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn site_sans_mentions_ferme() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let demande = b.demande("AU_RETRAIT").await;
    let corps = serde_json::to_vec(&demande).unwrap();
    for (attendu_1, attendu_2) in [
        (
            StatusCode::SERVICE_UNAVAILABLE,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (StatusCode::OK, StatusCode::CREATED),
    ] {
        for (m, uri, attendu) in [
            (Method::GET, "/v1/web/SHOP2/carte", attendu_1),
            (Method::POST, "/v1/web/SHOP2/panier", attendu_1),
            (
                Method::GET,
                "/v1/web/SHOP2/creneaux?jour=2027-01-04",
                attendu_1,
            ),
            (Method::POST, "/v1/web/SHOP2/commandes", attendu_2),
        ] {
            let (s, v) = b.appel(Some("WEB-SHOP2"), m, uri, &[], corps.clone()).await;
            assert_eq!(s, attendu, "{uri} : {v}");
            if s == StatusCode::SERVICE_UNAVAILABLE {
                assert_eq!(v["code"], "SITE_FERME");
            }
        }
        // Mêmes appels une fois les textes définis : le site ouvre.
        b.depot
            .definir_textes_site(&b.srv, "SHOP2", &textes(), &auteur(), h(MATIN))
            .await
            .unwrap();
    }
    let (_, v) = b
        .appel(
            Some("WEB-SHOP2"),
            Method::GET,
            "/v1/web/SHOP2/carte",
            &[],
            vec![],
        )
        .await;
    assert_eq!(
        v["textes"]["information_allergenes"],
        textes().information_allergenes
    );
    assert_eq!(
        v["modes_paiement"],
        json!(["AU_RETRAIT"]),
        "sans prestataire"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn montants_du_client_ignores() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let mut demande = b.demande("EN_LIGNE").await;
    let (s, panier) = b.envoyer("/v1/web/SHOP1/panier", &demande).await;
    assert_eq!(s, StatusCode::OK);
    let total = panier["total_ttc"].as_i64().unwrap();
    assert!(total > 1);
    demande["total_ttc"] = json!(1);
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["commande"]["total_ttc"], total);
    assert_eq!(
        b.en_base(v["commande"]["commande_id"].as_str().unwrap())
            .await
            .total_ttc,
        total
    );
    // Un prix dans une ligne est refusé ; une carte périmée aussi.
    let mut prix = b.demande("EN_LIGNE").await;
    prix["lignes"][0]["pu_ttc"] = json!(1);
    let (s, _) = b.envoyer("/v1/web/SHOP1/commandes", &prix).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let mut perimee = b.demande("EN_LIGNE").await;
    perimee["jeu_hash"] = json!("0".repeat(128));
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &perimee).await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::CONFLICT, &json!("CARTE_CHANGEE"))
    );
}

/// Le prestataire tombe avant minuit : passé le délai après la coupure, les autres clients
/// achètent de nouveau ; l'acceptation apprise ensuite est scellée et la vente honorée.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn panne_du_prestataire_a_minuit_ne_bloque_pas_les_autres_clients() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    // 23:55 à Paris.
    b.a("2027-01-04T22:55:00.000Z");
    let perdue = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&perdue), IssueSimuleeDto::Accepter, None);
    b.prestataire.panne(true);
    // 00:14 : le Z de la veille est retenu, aucun paiement ne s'ouvre.
    b.a("2027-01-04T23:14:00.000Z");
    b.passer().await;
    assert_eq!(b.scelles("CLOTURE").await, 0);
    let (_, v) = b
        .envoyer("/v1/web/SHOP1/commandes", &b.demande("EN_LIGNE").await)
        .await;
    assert_eq!(v["paiement"], Value::Null);
    // 00:15 : délai écoulé, panne toujours en cours.
    b.a("2027-01-04T23:15:00.000Z");
    b.passer().await;
    assert_eq!(b.scelles("CLOTURE").await, 1);
    // Le prestataire répond de nouveau pour les autres clients.
    b.prestataire.panne(false);
    let autre = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&autre), IssueSimuleeDto::Accepter, None);
    b.passer().await;
    assert_eq!(b.suivre(&autre).await.etat, EtatCommandeDto::Payee);
    assert_eq!(
        b.suivre(&perdue).await.etat,
        EtatCommandeDto::Payee,
        "honorée"
    );
    b.passer().await;
    assert_eq!(b.scelles("TICKET").await, 2);
    // Une issue INCONNUE scellée, puis l'acceptation : quatre phases et deux ouvertures.
    assert_eq!(b.scelles("PAIEMENT_TENTATIVE").await, 5);
}

/// Autre montant accepté : rien de scellé, une alerte, un seul remboursement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn montant_different_alerte_et_rembourse_une_fois() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    let t = transaction(&c);
    let faux = c.commande.total_ttc - 1;
    b.prestataire
        .decider(t, IssueSimuleeDto::Accepter, Some(faux));
    let signature = b.prestataire.signer(t.as_bytes());
    for _ in 0..2 {
        assert_eq!(b.notifier(t, &signature).await, StatusCode::NO_CONTENT);
        b.passer().await;
    }
    assert_eq!(
        b.scelles("PAIEMENT_TENTATIVE").await,
        1,
        "la seule ouverture"
    );
    assert_eq!(b.scelles("TICKET").await, 0);
    let alertes = b.depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    let a = &alertes[0];
    assert_eq!(
        (a.nature, a.montant_attendu, a.montant_recu),
        (NatureAlerte::MontantDifferent, c.commande.total_ttc, faux)
    );
    assert_eq!(a.reference, t);
    assert!(a.suites.iter().any(|s| s == "REMBOURSEE"), "{:?}", a.suites);
    assert_eq!(b.prestataire.remboursements(), [(format!("{t}-R1"), faux)]);
    let (s, _) = b.avec_secret(Method::POST, &c, "/paiement").await;
    assert_eq!(s, StatusCode::CONFLICT);
}

/// Deux paiements acceptés d'une même commande : une seule vente, le second est remboursé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn second_paiement_rembourse() {
    let Some(b) = Banc::avec(0).await else {
        return;
    };
    b.a("2027-01-04T22:59:00.000Z");
    let c = b.commander("EN_LIGNE").await;
    let premier = transaction(&c).to_owned();
    b.prestataire.panne(true);
    b.a("2027-01-04T23:01:00.000Z");
    b.passer().await;
    b.prestataire.panne(false);
    let (s, v) = b.avec_secret(Method::POST, &c, "/paiement").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let second = v["transaction_id"].as_str().unwrap().to_owned();
    assert_ne!(premier, second);
    for t in [&second, &premier] {
        b.prestataire.decider(t, IssueSimuleeDto::Accepter, None);
        b.passer().await;
    }
    b.passer().await;
    assert_eq!(b.scelles("TICKET").await, 1);
    let r = b.prestataire.remboursements();
    assert_eq!(r, [(format!("{premier}-R1"), c.commande.total_ttc)]);
    let alertes = b.depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes[0].nature, NatureAlerte::PaiementEnDouble);
    // Ouverture, INCONNUE, ouverture, deux acceptations, remboursement demandé puis accepté.
    assert_eq!(b.scelles("PAIEMENT_TENTATIVE").await, 7);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renvoi_rend_la_meme_commande_et_le_debit_est_limite() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let mut demande = b.demande("AU_RETRAIT").await;
    demande["origine"] = json!("visiteur-1");
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    assert_eq!(s, StatusCode::CREATED);
    let premier: CommandeCreeeDto = serde_json::from_value(v).unwrap();
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    assert_eq!(s, StatusCode::OK);
    let renvoi: CommandeCreeeDto = serde_json::from_value(v).unwrap();
    assert_eq!(renvoi.commande.commande_id, premier.commande.commande_id);
    assert_ne!(renvoi.secret, premier.secret);
    for c in [&premier, &renvoi] {
        assert_eq!(b.suivre(c).await.etat, EtatCommandeDto::PayeeARetirer);
    }
    // Un même visiteur, même avec d'autres téléphones : six commandes en dix minutes.
    let mut statuts = Vec::new();
    for _ in 0..6 {
        let mut d = b.demande("AU_RETRAIT").await;
        d["origine"] = json!("visiteur-1");
        statuts.push(b.envoyer("/v1/web/SHOP1/commandes", &d).await.0);
    }
    assert_eq!(statuts[..5], [StatusCode::CREATED; 5]);
    assert_eq!(statuts[5], StatusCode::TOO_MANY_REQUESTS);
    // Un autre client n'en souffre pas ; dix minutes plus tard, le premier non plus.
    b.commander("AU_RETRAIT").await;
    b.a("2027-01-04T10:10:01.000Z");
    let mut d = b.demande("AU_RETRAIT").await;
    d["origine"] = json!("visiteur-1");
    assert_eq!(
        b.envoyer("/v1/web/SHOP1/commandes", &d).await.0,
        StatusCode::CREATED
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ticket_en_ligne_apres_paiement_seulement() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    let (s, v) = b.avec_secret(Method::POST, &c, "/ticket").await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::CONFLICT, &json!("TICKET_ABSENT"))
    );
    // Chaque mode annonce où trouver son ticket.
    let retrait = b.commander("AU_RETRAIT").await.commande.mention;
    let en_ligne = b.suivre(&c).await.mention;
    for m in [&retrait, &en_ligne] {
        assert!(m.contains("NOTE NON VALANT TICKET"), "{m}");
    }
    assert!(retrait.contains("caisse") && !en_ligne.contains("caisse"));
    assert_eq!(en_ligne, c.commande.mention);
    let demande = json!({"lignes": [{"code_article": "CAFE", "quantite_milli": 1000}]});
    let (s, v) = b.envoyer("/v1/web/SHOP1/panier", &demande).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let m = v["mention"].as_str().unwrap();
    assert!(
        m.contains("payée en ligne") && m.contains("payée au retrait"),
        "{m}"
    );
    b.prestataire
        .decider(transaction(&c), IssueSimuleeDto::Accepter, None);
    b.passer().await;
    for attendu in [None, Some(1)] {
        assert!(b.suivre(&c).await.ticket_disponible);
        let (s, v) = b.avec_secret(Method::POST, &c, "/ticket").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let t: TicketEnLigneDto = serde_json::from_value(v).unwrap();
        assert_eq!(t.duplicata, attendu);
        assert!(t.texte.contains(&t.numero));
    }
    assert!(!b.suivre(&c).await.ticket_disponible);
    let (s, v) = b.avec_secret(Method::POST, &c, "/ticket").await;
    assert_eq!(
        (s, &v["code"]),
        (StatusCode::CONFLICT, &json!("DUPLICATA_RESPONSABLE"))
    );
}

/// Coordonnées effacées par la tâche périodique, sans intervention.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn coordonnees_effacees_par_la_tache() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("EN_LIGNE").await;
    b.a("2027-01-04T10:16:00.000Z");
    b.passer().await;
    b.a("2027-02-03T10:15:00.000Z");
    b.passer().await;
    let id = &c.commande.commande_id;
    assert!(b.en_base(id).await.client.is_some());
    b.a("2027-02-03T10:16:01.000Z");
    b.passer().await;
    assert!(b.en_base(id).await.client.is_none());
}

fn temps(par_unite_s: u32) -> ParametresPreparation {
    ParametresPreparation {
        articles: BTreeMap::from([(
            "CAFE".to_owned(),
            TempsPreparation {
                fixe_s: 0,
                par_unite_s,
            },
        )]),
        postes: BTreeMap::from([(
            "CUISINE".to_owned(),
            CapacitePoste {
                capacite: 1,
                ..CapacitePoste::PAR_DEFAUT
            },
        )]),
        ..ParametresPreparation::default()
    }
}

/// Règle de F-WEB-03 : 40 minutes par commande de deux cafés, une à la fois. Le créneau de 13 h
/// tient une commande type de plus tant que le travail promis tient avant sa fin.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creneau_plein_en_cuisine_non_propose() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let creneaux_du_jour = b.creneaux().await;
    assert_eq!(creneaux_du_jour[0], "2027-01-04T10:00:00.000Z");
    // 11:00 : deux commandes pour 13:00-14:00 (le créneau de la demande).
    b.commander("AU_RETRAIT").await;
    b.commander("AU_RETRAIT").await;
    // Sans temps configurés, le même travail ne ferme rien.
    assert_eq!(b.creneaux().await, creneaux_du_jour);
    b.depot
        .definir_temps_preparation(&b.srv, "E01", &temps(20 * 60), &auteur(), h(MATIN))
        .await
        .unwrap();
    // 80 minutes promises pour 14:00, 180 minutes disponibles : tout tient encore.
    assert_eq!(b.creneaux().await, creneaux_du_jour);
    b.commander("AU_RETRAIT").await;
    b.commander("AU_RETRAIT").await;
    // 160 minutes promises pour 14:00 : une commande de plus avant 14:00 n'y tient pas. Les
    // créneaux suivants restent ouverts.
    let proposes = b.creneaux().await;
    assert_eq!(proposes[0], "2027-01-04T13:00:00.000Z", "{proposes:?}");
    assert_eq!(proposes.len(), creneaux_du_jour.len() - 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_en_cours_non_refusee_si_le_planning_change() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    // Le client a vu le créneau, puis la cuisine se remplit pendant sa saisie.
    let demande = b.demande("AU_RETRAIT").await;
    let creneau = demande["creneau_debut"].as_str().unwrap().to_owned();
    assert!(b.creneaux().await.contains(&creneau));
    b.commander("AU_RETRAIT").await;
    b.depot
        .definir_temps_preparation(&b.srv, "E01", &temps(3 * 3600), &auteur(), h(MATIN))
        .await
        .unwrap();
    assert!(!b.creneaux().await.contains(&creneau));
    let (s, v) = b.envoyer("/v1/web/SHOP1/commandes", &demande).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}
