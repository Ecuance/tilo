// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bout en bout du référentiel (schema-catalogue-prix § 6.4, D-CAT-20) : le serveur importe et
//! publie le catalogue de test (JET `REFERENTIEL_PUBLIE` doublement signé) ; le poste le
//! télécharge en mTLS, refuse un jeu altéré ou incomplet (`ANOMALIE_INTEGRITE`, I-CAT-25),
//! applique le jeu authentique (`REFERENTIEL_APPLIQUE`) et vend au prix et au taux du
//! référentiel ; après redémarrage **hors ligne**, il relit et revérifie son jeu et applique
//! lui-même le changement de prix programmé au 2027-03-01. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "../../../crates/tilo-poste-noyau/tests/commun/mod.rs"]
mod commun;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use commun::*;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P384_SHA384,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::JeuSignataires as _;
use tilo_poste_noyau::{CatalogueReferentiel, ErreurNoyau, PosteNoyau, Services};
use tilo_referentiel::ParametresVente;
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

const SERVEUR: &str = "SRV-E01";

struct Autorite {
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
    fn nouvelle(nom: &str) -> Self {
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

    fn racines(&self) -> RootCertStore {
        let mut r = RootCertStore::empty();
        r.add(self.der.clone()).unwrap();
        r
    }

    fn emettre(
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

async fn base_neuve() -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_poste_referentiel_{}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

fn parametres() -> ParametresVente {
    ParametresVente {
        etablissement: "E01".to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal: Canal::Caisse,
    }
}

fn demarrer(b: &Banc, catalogue: &Arc<CatalogueReferentiel>) -> PosteNoyau {
    let services = Services {
        catalogue: catalogue.clone(),
        ..b.services()
    };
    PosteNoyau::demarrer(b.config(), services).unwrap()
}

fn ligne(p: &PosteNoyau, code: &str) -> (i64, Option<u16>) {
    let panier = p.ajouter_ligne(code, 1000).unwrap();
    let l = panier.lignes.last().unwrap();
    (l.pu, l.taux_bp)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn publication_telechargement_application_et_bascule_hors_ligne_pg() {
    let Some(depot) = base_neuve().await else {
        return;
    };
    let b = Banc::nouveau();

    // Serveur : import du catalogue de test puis publication (JET REFERENTIEL_PUBLIE).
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
    let serveur = ChaineServeur::nouvelle(
        id_srv.clone(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        pq_srv,
        cl_srv,
        version("0.1.0"),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    let publie_le = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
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
    let ca_serveur = Autorite::nouvelle("Tilo CA serveur (test)");
    let ca_postes = Autorite::nouvelle("Tilo CA postes (test)");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = ecouteur.local_addr().unwrap();
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: Arc::new(depot),
        serveur: Arc::new(serveur),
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

    // Un poste d'un autre établissement ne lit pas le référentiel de E01.
    let intrus = client("P-E02-P01");
    assert!(matches!(
        intrus
            .telecharger_referentiel("E01", None, &BTreeSet::new())
            .await,
        Err(tilo_sync::ErreurSync::IdentiteRefusee(_))
    ));

    // Poste sans référentiel : vente impossible.
    let catalogue = Arc::new(CatalogueReferentiel::nouveau(parametres()));
    let p = demarrer(&b, &catalogue);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    assert!(matches!(
        p.ajouter_ligne("CAFE", 1000),
        Err(ErreurNoyau::Catalogue(_))
    ));

    // Jeu altéré puis jeu incomplet : refusés, inscrits au JET, aucun jeu appliqué.
    let authentique = client_poste
        .telecharger_referentiel("E01", None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(authentique.details.jeu_hash, publication.jeu_hash);
    let mut altere = authentique.clone();
    let canon = altere.canons.values_mut().next().unwrap();
    let i = canon.iter().position(|o| o.is_ascii_digit()).unwrap();
    canon[i] = if canon[i] == b'9' { b'8' } else { canon[i] + 1 };
    let mut incomplet = authentique.clone();
    let premiere = incomplet.canons.keys().next().unwrap().clone();
    incomplet.canons.remove(&premiere);
    for faux in [&altere, &incomplet] {
        assert!(matches!(
            p.appliquer_referentiel(&catalogue, &trousseau, faux),
            Err(ErreurNoyau::Catalogue(_))
        ));
        assert_eq!(catalogue.jeu_courant().unwrap(), None);
    }

    // Synchronisation descendante : jeu authentique appliqué, puis rien de nouveau (304).
    assert_eq!(
        p.synchroniser_referentiel(&client_poste, &catalogue)
            .await
            .unwrap(),
        Some(publication.jeu_hash)
    );
    assert_eq!(
        p.synchroniser_referentiel(&client_poste, &catalogue)
            .await
            .unwrap(),
        None
    );

    // Vente au prix et au taux du référentiel (E01, sur place, 2027-01-04).
    assert_eq!(ligne(&p, "CAFE"), (180, Some(1000)));
    assert_eq!(
        ligne(&p, "MUG"),
        (1000, Some(2000)),
        "liste d'établissement E01"
    );
    assert_eq!(ligne(&p, "BIERE"), (500, Some(2000)));
    assert!(p.ajouter_ligne("INCONNU", 1000).is_err());
    let ticket = p.valider(&[cb(1680)]).unwrap();
    assert_eq!(ticket.totaux.ttc, 1680);
    b.regler(d(2027, 1, 4), 20, 0);
    p.fermer_session(fond(), Some("TEST".to_owned())).unwrap();
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);

    // Redémarrage hors ligne le 2027-03-01 : jeu relu du cache et revérifié, bascule de prix
    // programmée appliquée par le poste lui-même.
    b.regler(d(2027, 3, 1), 9, 0);
    let catalogue = Arc::new(
        CatalogueReferentiel::nouveau(parametres())
            .avec_regimes(vec![RegimeConsommation::AEmporter]),
    );
    let p = demarrer(&b, &catalogue);
    assert_eq!(
        p.charger_referentiel(&catalogue, &trousseau).unwrap(),
        Some(publication.jeu_hash)
    );
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    // Grille résolue depuis le jeu appliqué (catégories du référentiel, prix du jour).
    let grille = p.articles(None, None).unwrap();
    assert_eq!(grille.total, 4);
    assert_eq!(grille.categories.len(), 3);
    assert!(
        grille
            .articles
            .iter()
            .any(|a| a.code == "CAFE" && a.pu == 190 && a.taux_bp == Some(1000))
    );
    let croissant = p.articles(None, Some("croiss")).unwrap();
    assert_eq!(croissant.articles.len(), 1);
    assert_eq!(croissant.articles[0].code, "CROISSANT");
    let panier = p.panier().unwrap();
    assert_eq!(panier.regime.as_deref(), Some("SUR_PLACE"));
    assert_eq!(panier.regimes, ["SUR_PLACE", "A_EMPORTER"]);
    assert_eq!(ligne(&p, "CAFE"), (190, Some(1000)));
    // Régime choisi avant la première ligne seulement.
    assert!(p.choisir_regime("A_EMPORTER").is_err());
    p.valider(&[cb(190)]).unwrap();
    assert!(p.choisir_regime("LIVRAISON").is_err(), "régime non proposé");
    let panier = p.choisir_regime("A_EMPORTER").unwrap();
    assert_eq!(panier.regime.as_deref(), Some("A_EMPORTER"));
    // Café à emporter : taux réduit (matrice du référentiel, CAT § 7.1).
    assert_eq!(ligne(&p, "CAFE"), (190, Some(550)));
    p.valider(&[cb(190)]).unwrap();
    assert_eq!(p.panier().unwrap().regime.as_deref(), Some("SUR_PLACE"));
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    let codes = codes_jet(&enrs);
    assert_eq!(
        codes.iter().filter(|c| *c == "ANOMALIE_INTEGRITE").count(),
        2,
        "{codes:?}"
    );
    assert_eq!(
        codes
            .iter()
            .filter(|c| *c == "REFERENTIEL_APPLIQUE")
            .count(),
        1,
        "{codes:?}"
    );
    let applique = jets(&enrs)
        .into_iter()
        .find(|e| e.code.nom() == "REFERENTIEL_APPLIQUE")
        .unwrap();
    let app = tilo_fiscal::referentiel::ApplicationJeu::depuis_evenement(&applique).unwrap();
    assert_eq!(app.hash_jeu, publication.jeu_hash);
    assert_eq!(app.publication_ref, publication.enregistrement.reference());
    assert_eq!(app.bascules_futures_nb, 1);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

/// Auteur des écritures de test (LEG-INALT-02).
fn auteur_test() -> tilo_fiscal::auteur::AuteurAction {
    tilo_fiscal::auteur::AuteurAction::nouveau(
        "ADMIN-1",
        "ADMIN",
        tilo_fiscal::auteur::OrigineAction::Cli,
        false,
    )
    .unwrap()
}
