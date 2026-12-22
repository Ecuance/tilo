// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Journée complète d'un site de vente (F-WEB-01 à F-WEB-04), en mTLS : le site, avec le certificat
//! `WEB-SHOP1` émis par tilo-enrolement, vend en ligne, essuie un paiement refusé, et une vente est
//! annulée puis remboursée à la demande du back-office ; le poste encaisse une commande au retrait.
//! Les deux chaînes sont closes et l'export du serveur est accepté par tilo-verify ; la moindre
//! retouche de la chaîne du site est détectée (LEG-INALT-02, LEG-SECU-01).
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::{Method, StatusCode};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::{Value, json};
use tilo_carte::Fuseau;
use tilo_domain::catalogue::TerritoireTva;
use tilo_enrolement::{AutoriteEnrolement, DossierPoste, DossierSite, charger_certificat};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::cloture::{Exercice, Niveau, ParametresCloture};
use tilo_fiscal::export::document_ancre_sources;
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::paiement::TerminalRef;
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::Etablissement;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::JeuSignataires as _;
use tilo_poste_noyau::{CatalogueReferentiel, ConfigPoste, PosteNoyau, Services};
use tilo_poste_virtuel::{ClesPosteVirtuel, PosteVirtuel, ReglagesPosteVirtuel};
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_scellement::moteur::ParametresMoteur;
use tilo_serveur::web::paiement::PrestataireSimule;
use tilo_serveur::web::{DELAI_ISSUE_MS, EtatWeb, SiteServi, VenteEnLigne, taches};
use tilo_store_pg::administration_web::{DemandeAnnulation, IssueDemande};
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::vente_en_ligne::{DefinitionSite, EtatCommandeWeb, RegleCreneau};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};
use tilo_verify::lecture::Fichiers;
use tilo_verify::rapport::Rapport;
use tilo_verify::verification::{Options, verifier_export};

use crate::commun::*;
use crate::noyau_borne_table_pg::{Autorite, SERVEUR, auteur_test, base_neuve, parametres};

const SITE: &str = "WEB-SHOP1";

fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

/// Journée d'essai : passée, pour que les accusés du serveur, datés de l'heure réelle, la suivent.
fn exercice() -> Exercice {
    Exercice {
        id: "2026".to_owned(),
        debut: d(2026, 1, 1),
        fin: d(2026, 12, 31),
    }
}

/// Le site vu du réseau : HTTPS, certificat client `WEB-SHOP1`.
struct Site {
    http: reqwest::Client,
    url: String,
    jeu_hash: String,
}

/// Commande passée : identifiant, secret de suivi, transaction.
struct Passee {
    id: String,
    secret: String,
    transaction: Option<String>,
}

impl Site {
    async fn appel(
        &self,
        methode: Method,
        uri: &str,
        secret: &str,
        corps: Option<&Value>,
    ) -> (StatusCode, Value) {
        let mut r = self
            .http
            .request(methode, format!("{}{uri}", self.url))
            .header("content-type", "application/json")
            .header(tilo_api_types::web::ENTETE_SUIVI, secret);
        if let Some(c) = corps {
            r = r.body(c.to_string());
        }
        let r = r.send().await.unwrap();
        let statut = r.status();
        let octets = r.bytes().await.unwrap();
        (
            statut,
            serde_json::from_slice(&octets).unwrap_or(Value::Null),
        )
    }

    async fn commander(&self, n: u32, mode: &str, cafes: i64) -> Passee {
        let demande = json!({
            "cle": format!("00000000-0000-4000-8000-{n:012}"),
            "lignes": [{"code_article": "CAFE", "quantite_milli": cafes * 1000}],
            "jeu_hash": self.jeu_hash,
            "creneau_debut": "2026-12-07T11:00:00.000Z",
            "mode": mode,
            "nom": "Camille Durand",
            "telephone": format!("06{n:08}"),
        });
        let (s, v) = self
            .appel(Method::POST, "/v1/web/SHOP1/commandes", "", Some(&demande))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        Passee {
            id: v["commande"]["commande_id"].as_str().unwrap().to_owned(),
            secret: v["secret"].as_str().unwrap().to_owned(),
            transaction: v["paiement"]["transaction_id"].as_str().map(str::to_owned),
        }
    }

    async fn payer(&self, c: &Passee, issue: &str) {
        let corps = json!({"transaction_id": c.transaction, "issue": issue});
        let (s, v) = self
            .appel(
                Method::POST,
                "/v1/web/SHOP1/paiements/simulation",
                "",
                Some(&corps),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    }

    async fn etat(&self, c: &Passee) -> String {
        let uri = format!("/v1/web/SHOP1/commandes/{}", c.id);
        let (s, v) = self.appel(Method::GET, &uri, &c.secret, None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["etat"].as_str().unwrap().to_owned()
    }
}

/// Catalogue, site ouvert et ses textes, inscrits au registre.
async fn regler_site(depot: &DepotPg, srv: &ChaineServeur, quand: Horodatage) {
    let versions = FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
        .unwrap()
        .versions_scellees()
        .unwrap();
    let auteur = auteur_test();
    let responsables = ["RESP-1".to_owned(), "RESP-2".to_owned()];
    depot
        .importer_catalogue(srv, &versions, &auteur, &responsables, quand)
        .await
        .unwrap();
    for cible in ["POSTE", "SITE"] {
        depot
            .publier_catalogue(srv, cible, quand, None, &auteur)
            .await
            .unwrap();
    }
    let definition = DefinitionSite {
        site: "SHOP1".to_owned(),
        etablissement: "E01".to_owned(),
        libelle: "Commande en ligne".to_owned(),
        actif: true,
        creneaux: vec![RegleCreneau {
            jour_semaine: 1,
            debut_min: 0,
            fin_min: 1440,
            duree_min: 60,
            capacite: 10,
            delai_min: 0,
        }],
    };
    depot
        .definir_site(srv, &definition, &auteur, quand)
        .await
        .unwrap();
    let textes = TextesSite {
        mentions_legales: "Texte d'essai".to_owned(),
        conditions_vente: "Texte d'essai".to_owned(),
        information_allergenes: "Texte d'essai".to_owned(),
    };
    depot
        .definir_textes_site(srv, "SHOP1", &textes, &auteur, quand)
        .await
        .unwrap();
}

async fn poste_virtuel(
    depot: &Arc<DepotPg>,
    srv: &ChaineServeur,
    quand: Horodatage,
) -> PosteVirtuel {
    PosteVirtuel::ouvrir(
        Arc::clone(depot),
        srv,
        ClesPosteVirtuel {
            source: SourceId::nouveau(SITE).unwrap(),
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
            exercice: exercice(),
            mise_en_service: d(2026, 12, 7),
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
            version: version("0.1.0"),
            justification_version: None,
        },
        quand,
    )
    .await
    .unwrap()
}

/// Verdict de tilo-verify sur `dir`, clés et têtes ancrées d'après l'export intact `reference`.
pub(crate) fn verifier(racine: &Path, dir: &Path, reference: &Path) -> Rapport {
    let origine = Fichiers::depuis_repertoire(reference)
        .unwrap()
        .lire()
        .unwrap();
    let ancre = racine.join("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&origine.cles())).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(dir).unwrap();
    fichiers.ancre = Some(ancre);
    verifier_export(
        &fichiers.lire().unwrap(),
        &Options {
            tetes: origine.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap()
}

type CoupleTls = (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>);

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn journee_d_un_site_verifiee_par_tilo_verify() {
    let Some(depot) = base_neuve("_2").await else {
        return;
    };
    let depot = Arc::new(depot);
    let b = Banc::nouveau();
    let siren = Siren::nouveau("123456789").unwrap();
    let id_srv = SourceId::nouveau(SERVEUR).unwrap();
    let (pq, cl) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let mut trousseau = Trousseau::new();
    for cle in [
        CleVerification::depuis_signataire(&pq, Some(id_srv.clone())),
        CleVerification::depuis_signataire(&cl, Some(id_srv.clone())),
    ] {
        trousseau.ajouter(cle).unwrap();
    }
    let srv = Arc::new(
        ChaineServeur::nouvelle(
            id_srv.clone(),
            "Serveur de test",
            siren.clone(),
            pq,
            cl,
            version("0.1.0"),
        )
        .unwrap(),
    );
    depot.enroler_serveur(&srv).await.unwrap();
    let debut = h("2026-12-07T07:00:00.000Z");
    regler_site(&depot, &srv, debut).await;
    depot
        .enroler(&Enrolement {
            siren,
            source_id: SourceId::nouveau(POSTE).unwrap(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: b.signataires.pq().spki_der().to_vec(),
            spki_cl: b.signataires.cl().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();

    // Serveur réel en mTLS, sites compris ; certificats émis par tilo-enrolement.
    let prestataire = Arc::new(PrestataireSimule::nouveau(&[7; 32], false).unwrap());
    let vente = VenteEnLigne {
        source: SourceId::nouveau(SITE).unwrap(),
        poste: poste_virtuel(&depot, &srv, debut).await,
        prestataire: prestataire.clone(),
        simule: Some(prestataire.clone()),
    };
    let heure = Arc::new(Mutex::new(h("2026-12-07T08:00:00.000Z")));
    let horloge = Arc::clone(&heure);
    let web = EtatWeb {
        depot: Arc::clone(&depot),
        sites: Arc::new(BTreeMap::from([(
            "SHOP1".to_owned(),
            SiteServi::nouveau(
                "SHOP1",
                "E01",
                TerritoireTva::Metropole,
                Some(vente),
                DELAI_ISSUE_MS,
            ),
        )])),
        exiger_mtls: true,
        horloge: Arc::new(move || Ok(*horloge.lock().unwrap())),
    };
    let passer = async |instant: &str| {
        *heure.lock().unwrap() = h(instant);
        taches::passer(&web, h(instant)).await;
    };
    let pki = tempfile::tempdir().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(pki.path()).unwrap();
    let dossier_site = DossierSite::nouveau(pki.path(), "SHOP1").unwrap();
    dossier_site.emettre(&autorite).unwrap();
    let dossier_poste = DossierPoste::nouveau(pki.path(), POSTE);
    dossier_poste.ecrire_certificat(&autorite, POSTE).unwrap();
    let ca_serveur = Autorite::nouvelle("Tilo CA serveur (test)");
    let (chaine, cle) = ca_serveur.emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
    let config =
        Arc::new(tilo_tls::config_serveur(chaine, cle, autorite.racines().unwrap()).unwrap());
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", ecouteur.local_addr().unwrap());
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: depot.clone(),
        serveur: srv.clone(),
        exiger_mtls: true,
    })
    .merge(tilo_serveur::web::routeur(web.clone()));
    let _srv = tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, config, routeur, std::future::pending())
            .await
            .unwrap();
    });
    let tls = |(chaine, cle): CoupleTls| {
        tilo_tls::config_client(ca_serveur.racines(), chaine, cle).unwrap()
    };
    let client_http = |couple: CoupleTls| {
        reqwest::Client::builder()
            .tls_backend_preconfigured(tls(couple))
            .https_only(true)
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap()
    };
    let couple_site =
        || charger_certificat(&dossier_site.certificat(), &dossier_site.cle_certificat()).unwrap();
    let couple_poste = || {
        charger_certificat(&dossier_poste.certificat(), &dossier_poste.cle_certificat()).unwrap()
    };
    let jeu = depot
        .publication_courante("E01", "SITE")
        .await
        .unwrap()
        .unwrap();
    let site = Site {
        http: client_http(couple_site()),
        url: url.clone(),
        jeu_hash: jeu.0.en_hex(),
    };
    let intrus = Site {
        http: client_http(couple_poste()),
        url: url.clone(),
        jeu_hash: String::new(),
    };
    // Chaque certificat reste à sa place, sur le vrai transport.
    let (s, _) = site
        .appel(Method::GET, &format!("/v1/sources/{POSTE}/tete"), "", None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = intrus
        .appel(Method::GET, "/v1/web/SHOP1/carte", "", None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Matin : une vente en ligne, un paiement refusé, une vente annulée puis remboursée.
    let vendue = site.commander(1, "EN_LIGNE", 2).await;
    site.payer(&vendue, "ACCEPTER").await;
    assert_eq!(site.etat(&vendue).await, "PAYEE");
    let echec = site.commander(2, "EN_LIGNE", 1).await;
    site.payer(&echec, "REFUSER").await;
    assert_eq!(site.etat(&echec).await, "EN_PAIEMENT");
    let annulee = site.commander(3, "EN_LIGNE", 3).await;
    site.payer(&annulee, "ACCEPTER").await;
    let gerante =
        AuteurAction::nouveau("gerante", "GESTIONNAIRE", OrigineAction::Backoffice, true).unwrap();
    let issue = depot
        .demander_annulation_web(
            "SHOP1",
            &annulee.id,
            &DemandeAnnulation {
                motif_code: "ANNULATION_CLIENT".to_owned(),
                motif: "Appel du client".to_owned(),
            },
            &gerante,
            h("2026-12-07T08:05:00.000Z"),
        )
        .await
        .unwrap();
    assert_eq!(issue, Some(IssueDemande::EnCours));
    passer("2026-12-07T08:06:00.000Z").await;
    assert_eq!(site.etat(&annulee).await, "ANNULEE");
    assert_eq!(
        prestataire.remboursements(),
        [(
            format!("{}-R1", annulee.transaction.as_deref().unwrap()),
            540
        )]
    );
    passer("2026-12-07T08:20:00.000Z").await;
    assert_eq!(site.etat(&echec).await, "EXPIREE");

    // Midi : une commande payée au retrait, encaissée par le poste.
    let au_retrait = site.commander(4, "AU_RETRAIT", 1).await;
    let mut config = ConfigSync::nouvelle(&url, id_srv, trousseau);
    config.tentatives_max = 1;
    let client = ClientSync::nouveau(config, tls(couple_poste())).unwrap();
    let catalogue = Arc::new(CatalogueReferentiel::nouveau(parametres()));
    let services = Services {
        catalogue: catalogue.clone(),
        ..b.services()
    };
    b.regler(d(2026, 12, 7), 9, 0);
    let config = ConfigPoste {
        exercice: exercice(),
        exercices_suivants: Vec::new(),
        mise_en_service: d(2026, 12, 7),
        ..b.config()
    };
    let p = PosteNoyau::demarrer(config, services).unwrap();
    p.synchroniser_referentiel(&client, &catalogue)
        .await
        .unwrap();
    b.regler(d(2026, 12, 7), 12, 0);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    p.reserver_retrait(&au_retrait.id).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    let panier = p.encaisser_retrait(&au_retrait.id).unwrap();
    let ticket = p.valider(&[cb(panier.totaux.ttc)]).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    let c = depot
        .commande_web("SHOP1", &au_retrait.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c.etat, EtatCommandeWeb::Retiree);
    assert_eq!(c.ticket.unwrap().numero, ticket.numero);

    // Soir : Z du poste, puis Z du site à minuit.
    b.regler(d(2026, 12, 7), 20, 0);
    p.cloture_z(None).unwrap();
    client.synchroniser(&p.file_envoi()).await.unwrap();
    passer("2026-12-07T23:16:00.000Z").await;
    for (source, ttc) in [(SITE, 360), (POSTE, panier.totaux.ttc)] {
        let id = SourceId::nouveau(source).unwrap();
        let dernier = depot.tete(&id).await.unwrap().unwrap().dernier_seq;
        let mut chaine = Vec::new();
        for seq in 1..=dernier {
            let e = depot.lire_enregistrement(source, seq).await.unwrap();
            chaine.push(e.unwrap());
        }
        let zs: Vec<_> = verifier_clotures(&chaine)
            .into_iter()
            .filter(|z| z.cloture.niveau == Niveau::J)
            .map(|z| z.cloture.agregats.ca.ttc)
            .collect();
        assert_eq!(zs, [ttc], "{source}");
        let tickets = chaine
            .iter()
            .filter(|x| x.en_tete.type_enr == TypeEnr::TICKET)
            .count();
        assert_eq!(tickets, if source == SITE { 3 } else { 1 }, "{source}");
    }

    // Contrôle : export accepté, puis chaque retouche de la chaîne du site détectée.
    let racine = tempfile::tempdir().unwrap();
    let (dir, reference) = (racine.path().join("export"), racine.path().join("intact"));
    let resume = depot.exporter_controle(&dir).await.unwrap();
    assert_eq!(resume.sources, 3);
    depot.exporter_controle(&reference).await.unwrap();
    let rapport = verifier(racine.path(), &dir, &reference);
    assert_eq!(rapport.code_sortie(), 0, "{}", rapport.en_texte());
    let fichier = dir.join("donnees/enregistrements.jsonl");
    let origine = std::fs::read_to_string(&fichier).unwrap();
    let lignes: Vec<&str> = origine.lines().collect();
    let du_site = |type_enr: &str| {
        lignes
            .iter()
            .position(|l| l.contains(SITE) && l.contains(&format!(r#""type_enr":"{type_enr}""#)))
            .unwrap()
    };
    let ticket = du_site("TICKET");
    let baisse = lignes[ticket].replacen("180", "170", 1);
    assert_ne!(baisse, lignes[ticket], "prix du café dans le canon");
    let remplacer = |ligne: Option<&str>, rang: usize| {
        let mut l: Vec<&str> = lignes.clone();
        match ligne {
            Some(texte) => l[rang] = texte,
            None => {
                l.remove(rang);
            }
        }
        l.join("\n") + "\n"
    };
    for (nom, contenu) in [
        ("prix baissé", remplacer(Some(&baisse), ticket)),
        ("ticket retiré", remplacer(None, ticket)),
        (
            "tentative de paiement retirée",
            remplacer(None, du_site("PAIEMENT_TENTATIVE")),
        ),
    ] {
        std::fs::write(&fichier, contenu).unwrap();
        let r = verifier(racine.path(), &dir, &reference);
        assert_ne!(r.code_sortie(), 0, "{nom} : {}", r.en_texte());
    }
    // Contre-épreuve : le fichier d'origine rétabli est accepté.
    std::fs::write(&fichier, &origine).unwrap();
    assert_eq!(verifier(racine.path(), &dir, &reference).code_sortie(), 0);
}
