// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bout en bout de la borne de commande à table (F-RES-12, ADR 0005) : le serveur publie le
//! catalogue de test et enregistre une borne (JET `PARAM_MODIFIE`) ; la commande calculée par
//! tilo-borne sur le jeu publié est déposée dans la file en ajout seul ; le poste la lit en
//! mTLS, la reprend dans son panier au même total (TECH-RES-03), l'encaisse par un ticket
//! chaîné et signé, puis le serveur relie la commande à ce ticket (TECH-RES-01, TECH-RES-02).
//! La borne révoquée n'est plus authentifiée. Portée d'établissements des articles (D-CAT-31) :
//! un article réservé à E02 n'est ni à la carte de la borne ni dans la grille du poste de E01,
//! et sa saisie est refusée ; un article réservé à E01 y est proposé.
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::Arc;
use std::time::Duration;

use commun::*;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P384_SHA384,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tilo_api_types::commandes_table::{
    ChangementEtatDto, EtatCommandeTable, LigneDemandeeDto, NatureDemandeTable, RefTicketDto,
};
use tilo_borne::calcul::InstantBorne;
use tilo_borne::catalogue::Catalogues;
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::JeuSignataires as _;
use tilo_poste_noyau::{CatalogueReferentiel, ErreurNoyau, PosteNoyau, Services};
use tilo_referentiel::ParametresVente;
use tilo_store_pg::borne::DemandeBorne;
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

pub(crate) const SERVEUR: &str = "SRV-E01";
const POSTE_2: &str = "P-E01-P02";

/// Redémarre le poste après une coupure, avec le jeu de catalogue déjà chargé.
pub(crate) fn redemarrer(b: &Banc, catalogue: &Arc<CatalogueReferentiel>) -> PosteNoyau {
    let services = Services {
        catalogue: catalogue.clone(),
        ..b.services()
    };
    let p = PosteNoyau::demarrer(b.config(), services).unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p
}

pub(crate) struct Autorite {
    params: CertificateParams,
    cle: KeyPair,
    der: CertificateDer<'static>,
}

fn params(sans: Vec<String>, cn: &str) -> CertificateParams {
    let mut p = CertificateParams::new(sans).unwrap();
    p.distinguished_name.push(DnType::CommonName, cn);
    p.key_identifier_method = KeyIdMethod::Sha512;
    p
}

impl Autorite {
    pub(crate) fn nouvelle(nom: &str) -> Self {
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let mut p = params(Vec::new(), nom);
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let der = p.self_signed(&cle).unwrap().der().clone();
        Autorite {
            params: p,
            cle,
            der,
        }
    }

    pub(crate) fn racines(&self) -> RootCertStore {
        let mut r = RootCertStore::empty();
        r.add(self.der.clone()).unwrap();
        r
    }

    pub(crate) fn emettre(
        &self,
        cn: &str,
        sans: Vec<String>,
    ) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        let cle = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).unwrap();
        let issuer = Issuer::from_params(&self.params, &self.cle);
        let cert = params(sans, cn).signed_by(&cle, &issuer).unwrap();
        (
            vec![cert.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cle.serialize_der())),
        )
    }
}

pub(crate) async fn base_neuve(objet: &str) -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_poste_borne_{}{objet}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

pub(crate) fn parametres() -> ParametresVente {
    ParametresVente {
        etablissement: "E01".to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal: Canal::Caisse,
    }
}

/// Auteur des écritures de test (LEG-INALT-02).
pub(crate) fn auteur_test() -> tilo_fiscal::auteur::AuteurAction {
    tilo_fiscal::auteur::AuteurAction::nouveau(
        "ADMIN-1",
        "ADMIN",
        tilo_fiscal::auteur::OrigineAction::Cli,
        false,
    )
    .unwrap()
}

/// Catalogue de test plus deux articles de la liste `BASE` : `PATES` réservé à E02, `THE`
/// réservé à E01 (portée d'établissements, D-CAT-31).
fn catalogue_portees() -> tilo_referentiel::import::FichierCatalogue {
    let id = |n: &str| format!("00000000-0000-4000-8000-000000000{n}");
    let version = |n: &str, contenu: serde_json::Value| {
        serde_json::json!({"id": id(n), "version": 1, "valide_depuis": "2026-12-01T00:00:00.000Z",
               "effet": "2026-12-01", "contenu": contenu})
    };
    let article = |code: &str, etab: &str| {
        serde_json::json!({"article": {"code": code, "libelle": code, "categorie": id("012"),
            "classe_fiscale": id("103"), "nature": "STANDARD", "nature_operation": "BIEN",
            "unite": "PIECE", "mode_quantite": "ENTIERE", "prix_libre": false, "actif": true,
            "etablissements": [etab]}})
    };
    let prix = |article: &str, montant: i64| {
        serde_json::json!({"prix": {"liste": id("501"), "article": id(article), "actif": true,
            "periodes": [{"palier_milli": 0, "debut": "2026-12-01T00:00:00.000Z",
                          "montant": montant}]}})
    };
    let mut v: serde_json::Value =
        serde_json::from_str(tilo_referentiel::exemple::CATALOGUE_TEST_JSON).unwrap();
    let versions = v["versions"].as_array_mut().unwrap();
    versions.push(version("405", article("PATES", "E02")));
    versions.push(version("406", article("THE", "E01")));
    versions.push(version("607", prix("405", 450)));
    versions.push(version("608", prix("406", 250)));
    tilo_referentiel::import::FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commande_a_table_reprise_et_encaissee_par_le_poste_pg() {
    let Some(depot) = base_neuve("").await else {
        return;
    };
    let b = Banc::nouveau();

    // Serveur : catalogue de test importé et publié.
    let (pq_srv, cl_srv) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let id_srv = SourceId::nouveau(SERVEUR).unwrap();
    let mut trousseau = Trousseau::new();
    for cle in [
        CleVerification::depuis_signataire(&pq_srv, Some(id_srv.clone())),
        CleVerification::depuis_signataire(&cl_srv, Some(id_srv.clone())),
    ] {
        trousseau.ajouter(cle).unwrap();
    }
    let serveur = Arc::new(
        ChaineServeur::nouvelle(
            id_srv.clone(),
            "Serveur de test",
            Siren::nouveau("123456789").unwrap(),
            pq_srv,
            cl_srv,
            version("0.1.0"),
        )
        .unwrap(),
    );
    depot.enroler_serveur(&serveur).await.unwrap();
    let publie_le = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
    let versions = catalogue_portees().versions_scellees().unwrap();
    depot
        .importer_catalogue(
            &serveur,
            &versions,
            &auteur_test(),
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            publie_le,
        )
        .await
        .unwrap();
    let publication = depot
        .publier_catalogue(&serveur, "POSTE", publie_le, None, &auteur_test())
        .await
        .unwrap();

    // Borne de la table T12 : jeton remis une fois, JET PARAM_MODIFIE inscrit.
    let enregistree = depot
        .enregistrer_borne(
            &serveur,
            &DemandeBorne {
                etablissement: "E01".to_owned(),
                table: "T12".to_owned(),
                libelle: "Terrasse".to_owned(),
            },
            &auteur_test(),
            publie_le,
        )
        .await
        .unwrap();
    assert!(enregistree.jet_seq > 0);
    let borne = depot
        .authentifier_borne(&enregistree.jeton)
        .await
        .unwrap()
        .expect("borne authentifiée");
    assert_eq!(borne.table, "T12");
    let mut falsifie = enregistree.jeton.clone();
    let dernier = if falsifie.ends_with('0') { '1' } else { '0' };
    falsifie.pop();
    falsifie.push(dernier);
    assert!(depot.authentifier_borne(&falsifie).await.unwrap().is_none());

    // Commande calculée par la borne sur le jeu publié, au même instant que le poste.
    let instant_poste = Horodatage::depuis_rfc3339("2027-01-04T08:00:00.000Z").unwrap();
    let catalogues = Catalogues::nouveau(TerritoireTva::Metropole);
    let carte_borne = catalogues.courant(&depot, "E01").await.unwrap();
    assert_eq!(*carte_borne.jeu_hash(), publication.jeu_hash);
    let calcule = carte_borne
        .calculer(
            &[
                LigneDemandeeDto {
                    code_article: "CAFE".to_owned(),
                    quantite_milli: 2000,
                },
                LigneDemandeeDto {
                    code_article: "BIERE".to_owned(),
                    quantite_milli: 1000,
                },
            ],
            InstantBorne {
                ms_unix: instant_poste.ms_unix(),
                tz_min: 60,
            },
        )
        .unwrap();
    assert_eq!(calcule.total_ttc, 2 * 180 + 500);
    // D-CAT-31 : carte et panier de la borne de E01 sans l'article réservé à E02.
    let carte = carte_borne
        .carte(InstantBorne {
            ms_unix: instant_poste.ms_unix(),
            tz_min: 60,
        })
        .unwrap();
    let codes: Vec<&str> = carte.articles.iter().map(|a| a.code.as_str()).collect();
    assert!(
        codes.contains(&"THE") && !codes.contains(&"PATES"),
        "{codes:?}"
    );
    assert!(
        carte_borne
            .calculer(
                &[LigneDemandeeDto {
                    code_article: "PATES".to_owned(),
                    quantite_milli: 1000,
                }],
                InstantBorne {
                    ms_unix: instant_poste.ms_unix(),
                    tz_min: 60,
                },
            )
            .is_err()
    );
    let commande = depot
        .enregistrer_commande_table(
            &borne,
            &calcule.lignes,
            calcule.total_ttc,
            &calcule.jeu_hash,
            instant_poste,
        )
        .await
        .unwrap();
    assert_eq!(commande.etat, EtatCommandeTable::Recue);
    let demande = depot
        .demander_table(&borne, NatureDemandeTable::Addition, instant_poste)
        .await
        .unwrap();

    // Seul un poste enrôlé lit le référentiel et les commandes de son établissement.
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: SourceId::nouveau(POSTE).unwrap(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: b.signataires.pq().spki_der().to_vec(),
            spki_cl: b.signataires.cl().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    // Serveur réel en mTLS.
    let depot = Arc::new(depot);
    let ca_serveur = Autorite::nouvelle("Tilo CA serveur (test)");
    let ca_postes = Autorite::nouvelle("Tilo CA postes (test)");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = ecouteur.local_addr().unwrap();
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: depot.clone(),
        serveur: serveur.clone(),
        exiger_mtls: true,
    });
    let (chaine_srv, cle_srv) = ca_serveur.emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
    let config_srv =
        Arc::new(tilo_tls::config_serveur(chaine_srv, cle_srv, ca_postes.racines()).unwrap());
    let _srv = tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, config_srv, routeur, std::future::pending())
            .await
            .unwrap();
    });
    let client = |cn: &str| {
        let (chaine, cle) = ca_postes.emettre(cn, Vec::new());
        let tls = tilo_tls::config_client(ca_serveur.racines(), chaine, cle).unwrap();
        let mut config = ConfigSync::nouvelle(
            &format!("https://{addr}"),
            id_srv.clone(),
            trousseau.clone(),
        );
        config.tentatives_max = 1;
        config.delai_requete = Duration::from_secs(10);
        ClientSync::nouveau(config, tls).unwrap()
    };
    let client_poste = client(POSTE);

    // Un poste d'un autre établissement ne lit pas la file de E01.
    assert!(matches!(
        client("P-E02-P01").file_commandes_table("E01").await,
        Err(tilo_sync::ErreurSync::IdentiteRefusee(_))
    ));

    // Poste : référentiel appliqué, session ouverte, file lue.
    let catalogue = Arc::new(CatalogueReferentiel::nouveau(parametres()));
    let services = Services {
        catalogue: catalogue.clone(),
        ..b.services()
    };
    let p = PosteNoyau::demarrer(b.config(), services).unwrap();
    p.synchroniser_referentiel(&client_poste, &catalogue)
        .await
        .unwrap();
    assert!(
        p.reprendre_commande_table(&commande.commande_id).is_err(),
        "session fermée"
    );
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    // D-CAT-31 : grille du poste de E01 sans l'article réservé à E02, saisie refusée.
    let grille = p.articles(None, None).unwrap();
    let codes: Vec<&str> = grille.articles.iter().map(|a| a.code.as_str()).collect();
    assert!(
        codes.contains(&"THE") && !codes.contains(&"PATES"),
        "{codes:?}"
    );
    assert!(p.ajouter_ligne("PATES", 1000).is_err());
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    let file = p.commandes_table().unwrap();
    assert_eq!(file.commandes.len(), 1);
    assert_eq!(file.commandes[0].commande_id, commande.commande_id);
    assert_eq!(file.demandes.len(), 1);
    assert!(file.erreur.is_none());

    // Reprise : panier recalculé par le poste, au même total que la borne (TECH-RES-03).
    let panier = p.reprendre_commande_table(&commande.commande_id).unwrap();
    assert_eq!(panier.totaux.ttc, calcule.total_ttc);
    assert_eq!(panier.totaux.ht, calcule.total_ht);
    assert_eq!(panier.totaux.tva, calcule.total_tva);
    assert_eq!(panier.lignes.len(), 2);
    assert!(
        matches!(
            p.reprendre_commande_table(&commande.commande_id),
            Err(ErreurNoyau::Interdit(_))
        ),
        "panier non vide"
    );
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    let prise = depot
        .commande_table("E01", &commande.commande_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(prise.etat, EtatCommandeTable::PriseEnCharge);

    // Panier de commande vidé ligne à ligne : la vente suivante ne solde pas la commande, qui
    // reste reprenable ici (F-RES-12, TECH-RES-02).
    for l in &panier.lignes {
        p.retirer_ligne(l.num, None).unwrap();
    }
    assert_eq!(p.commandes_table().unwrap().reprise, None);
    let autre = p.ajouter_ligne("THE", 1000).unwrap();
    assert_ne!(autre.commande, panier.commande, "identifiant abandonné");
    p.valider(&[cb(autre.totaux.ttc)]).unwrap();
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    let ouverte = depot
        .commande_table("E01", &commande.commande_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (ouverte.etat, ouverte.prise_par),
        (EtatCommandeTable::Recue, None),
        "rendue avec le panier"
    );
    let panier = p.reprendre_commande_table(&commande.commande_id).unwrap();
    assert_eq!(panier.totaux.ttc, calcule.total_ttc);
    assert!(p.commandes_table().unwrap().reprise_non_confirmee);
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    assert!(!p.commandes_table().unwrap().reprise_non_confirmee);

    // Second poste, en ligne : la commande prise par P01 lui est montrée comme telle, sa reprise
    // est refusée (F-RES-12, TECH-RES-02).
    let b2 = Banc::nouveau();
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: SourceId::nouveau(POSTE_2).unwrap(),
            libelle: "Caisse 2".to_owned(),
            spki_pq: b2.signataires.pq().spki_der().to_vec(),
            spki_cl: b2.signataires.cl().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    let client_2 = client(POSTE_2);
    let catalogue_2 = Arc::new(CatalogueReferentiel::nouveau(parametres()));
    let mut cfg = b2.config();
    cfg.source = SourceId::nouveau(POSTE_2).unwrap();
    cfg.source_formation = SourceId::nouveau("F-E01-P02").unwrap();
    let p2 = PosteNoyau::demarrer(
        cfg,
        Services {
            catalogue: catalogue_2.clone(),
            ..b2.services()
        },
    )
    .unwrap();
    p2.synchroniser_referentiel(&client_2, &catalogue_2)
        .await
        .unwrap();
    p2.connecter("OP-1", "1234").unwrap();
    p2.ouvrir_session(fond()).unwrap();
    p2.synchroniser_commandes_table(&client_2).await.unwrap();
    let r = p2.reprendre_commande_table(&commande.commande_id);
    assert!(
        matches!(&r, Err(ErreurNoyau::Interdit(m)) if m.contains(POSTE)),
        "{r:?}"
    );
    // Le serveur refuse aussi, pour un poste qui ne connaîtrait pas la prise (file périmée).
    let r = client_2
        .changer_etat_commande_table(
            "E01",
            &commande.commande_id,
            &ChangementEtatDto {
                etat: EtatCommandeTable::PriseEnCharge,
                ticket: None,
            },
        )
        .await;
    assert!(r.is_err(), "{r:?}");
    // Relance du poste qui l'a prise : idempotente.
    client_poste
        .changer_etat_commande_table(
            "E01",
            &commande.commande_id,
            &ChangementEtatDto {
                etat: EtatCommandeTable::PriseEnCharge,
                ticket: None,
            },
        )
        .await
        .unwrap();

    // Hors ligne des deux côtés, la même commande peut être reprise deux fois : la reprise est
    // admise avec un avertissement, et le refus du serveur est ensuite affiché.
    let concurrente = depot
        .enregistrer_commande_table(
            &borne,
            &calcule.lignes,
            calcule.total_ttc,
            &calcule.jeu_hash,
            instant_poste,
        )
        .await
        .unwrap()
        .commande_id;
    p2.synchroniser_commandes_table(&client_2).await.unwrap();
    client_poste
        .changer_etat_commande_table(
            "E01",
            &concurrente,
            &ChangementEtatDto {
                etat: EtatCommandeTable::PriseEnCharge,
                ticket: None,
            },
        )
        .await
        .unwrap();
    p2.reprendre_commande_table(&concurrente).unwrap();
    let vue = p2.commandes_table().unwrap();
    assert!(vue.reprise_non_confirmee, "accord du serveur attendu");
    p2.synchroniser_commandes_table(&client_2).await.unwrap();
    let vue = p2.commandes_table().unwrap();
    assert_eq!(vue.avis.len(), 1, "refus du serveur affiché");
    assert!(vue.avis[0].contains(POSTE), "{:?}", vue.avis);
    assert!(vue.reprise_non_confirmee);
    // Encaissée malgré tout sur les deux postes : le second refus est affiché et persistant.
    client_poste
        .changer_etat_commande_table(
            "E01",
            &concurrente,
            &ChangementEtatDto {
                etat: EtatCommandeTable::Encaissee,
                ticket: Some(RefTicketDto {
                    source_id: POSTE.to_owned(),
                    seq: 999,
                    numero: "E01-P01-00000999".to_owned(),
                    hash: "ab".repeat(64),
                }),
            },
        )
        .await
        .unwrap();
    let double = p2.valider(&[cb(calcule.total_ttc)]).unwrap();
    p2.synchroniser_commandes_table(&client_2).await.unwrap();
    p2.synchroniser_commandes_table(&client_2).await.unwrap();
    let avis = p2.commandes_table().unwrap().avis;
    assert!(
        avis.iter()
            .any(|a| a.contains(&double.numero) && a.contains("E01-P01-00000999")),
        "{avis:?}"
    );
    p2.masquer_avis_tables().unwrap();
    assert!(p2.commandes_table().unwrap().avis.is_empty());

    // Mise en attente : le lien suit le panier, la commande n'est pas reprenable une 2e fois.
    let attente = p.mettre_en_attente(None).unwrap()[0].id.clone();
    assert!(matches!(
        p.reprendre_commande_table(&commande.commande_id),
        Err(ErreurNoyau::Interdit(_))
    ));
    // Coupure : le lien est relu avec le panier en attente.
    drop(p);
    let p = redemarrer(&b, &catalogue);
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    assert!(matches!(
        p.reprendre_commande_table(&commande.commande_id),
        Err(ErreurNoyau::Interdit(_))
    ));
    p.reprendre_panier(&attente).unwrap();
    let suivi = b.dir.path().join(format!("commandes-table-{POSTE}.json"));
    let avant_encaissement = std::fs::read(&suivi).unwrap();

    // Encaissement : ticket fiscal chaîné et signé, cité par la commande (TECH-RES-02).
    let ticket = p.valider(&[cb(calcule.total_ttc)]).unwrap();
    assert_eq!(ticket.totaux.ttc, calcule.total_ttc);
    // Coupure entre le ticket et l'écriture du suivi : l'encaissement est retrouvé dans la
    // base, la commande n'est ni reproposée ni oubliée.
    drop(p);
    std::fs::write(&suivi, avant_encaissement).unwrap();
    let p = redemarrer(&b, &catalogue);
    assert_eq!(p.commandes_table().unwrap().en_attente_envoi, 1);
    p.traiter_demande_table(demande.demande_id).unwrap();
    p.synchroniser_commandes_table(&client_poste).await.unwrap();
    let encaissee = depot
        .commande_table("E01", &commande.commande_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(encaissee.etat, EtatCommandeTable::Encaissee);
    let reference = encaissee.ticket.unwrap();
    assert_eq!(reference.source_id, ticket.source_id);
    assert_eq!(reference.seq, ticket.seq);
    assert_eq!(reference.numero, ticket.numero);
    assert_eq!(reference.hash, ticket.hash);
    let file = p.commandes_table().unwrap();
    assert!(file.commandes.is_empty(), "{file:?}");
    assert!(file.demandes.is_empty(), "{file:?}");
    assert_eq!(file.en_attente_envoi, 0);

    // Révocation : JET inscrit, jeton refusé, plus aucune commande acceptée.
    let revoquee = depot
        .revoquer_borne(
            &serveur,
            &borne.borne_id,
            "QR code perdu",
            &auteur_test(),
            instant_poste,
        )
        .await
        .unwrap();
    assert!(!revoquee.active());
    assert!(
        depot
            .authentifier_borne(&enregistree.jeton)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        depot
            .enregistrer_commande_table(
                &revoquee,
                &calcule.lignes,
                calcule.total_ttc,
                &calcule.jeu_hash,
                instant_poste,
            )
            .await
            .is_err()
    );
    assert!(
        depot
            .revoquer_borne(
                &serveur,
                &borne.borne_id,
                "doublon",
                &auteur_test(),
                instant_poste
            )
            .await
            .is_err(),
        "révocation déjà inscrite"
    );
    let bornes = depot.bornes(Some("E01")).await.unwrap();
    assert_eq!(bornes.len(), 1);
    assert!(bornes[0].revocation.is_some());

    p.arreter().unwrap();
}
