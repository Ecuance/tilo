// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue de bout en bout (F-CAT, REF § 1.5, D-REF-06) : clés de la chaîne
//! serveur **chargées depuis des fichiers PKCS#8** (exportés par `tilo-fiscal`), import avec
//! double validation, création d'article et de prix non rétroactif, promotion annoncée avec prix
//! de référence 30 jours calculé en Rust (LEG-CAT-11), proposition puis validation d'une classe
//! fiscale par un autre compte, aperçu, publication signée, puis **lecture par un poste**
//! (`tilo-sync`, serveur réel en mTLS) qui revérifie le jeu. Base fiscale propre au processus.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

#[path = "../../../apps/tilo-backoffice/tests/commun/mod.rs"]
mod commun;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use app::models::{Compte, DecisionProposition, Proposition};
use commun::session_verifiee;
use laravel::testing::prelude::*;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyIdMethod, KeyPair,
    PKCS_ECDSA_P384_SHA384,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_referentiel::modele::{Contenu, TypeListe};
use tilo_referentiel::{JeuCatalogue, VersionScellee};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

const SERVEUR: &str = "SRV-E01";

struct Banc {
    url: String,
    cle_pq: PathBuf,
    cle_cl: PathBuf,
}

static BANC: OnceLock<Banc> = OnceLock::new();

/// Base fiscale neuve (pid) et clés serveur exportées en PKCS#8 dans un dossier temporaire.
fn banc() -> &'static Banc {
    BANC.get_or_init(|| {
        let admin =
            std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
        let nom = format!("tilo_backoffice_edition_{}", std::process::id());
        let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
        let url = format!("{racine}/{nom}");
        let cible = url.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
                let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                // Nom construit localement (pid) : aucune entrée externe.
                cluster.creer_base_neuve(&nom).await.unwrap();
                DepotPg::connecter(&cible)
                    .await
                    .unwrap()
                    .migrer()
                    .await
                    .unwrap();
            });
        })
        .join()
        .unwrap();
        let dossier = tempfile::tempdir().unwrap().keep();
        let cle_pq = dossier.join("mldsa87.pk8");
        let cle_cl = dossier.join("ecdsa-p384.pk8");
        tilo_tls::fichiers::creer_secret(
            &cle_pq,
            SignataireMlDsa87::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets(),
        )
        .unwrap();
        tilo_tls::fichiers::creer_secret(
            &cle_cl,
            SignataireEcdsaP384::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets(),
        )
        .unwrap();
        Banc {
            url,
            cle_pq,
            cle_cl,
        }
    })
}

/// Application dont la chaîne serveur est chargée depuis les fichiers PKCS#8.
fn app_signee() -> Application {
    let b = banc();
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", b.url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", b.cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
        .create()
}

fn dans(ms: i64) -> String {
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(maintenant).unwrap() + ms)
        .unwrap()
        .en_rfc3339()
}

async fn versions() -> Vec<VersionScellee> {
    DepotPg::connecter(&banc().url)
        .await
        .unwrap()
        .versions_catalogue_completes()
        .await
        .unwrap()
}

fn id_ou(versions: &[VersionScellee], f: impl Fn(&Contenu) -> bool) -> String {
    versions
        .iter()
        .find(|v| f(&v.version.contenu))
        .map(|v| v.version.id.clone())
        .unwrap()
}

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

#[laravel::test(app = app_signee)]
async fn edition_double_validation_publication_et_lecture_par_un_poste(
    app: Application,
) -> laravel::Result<()> {
    let a = Compte::factory().gestionnaire().create().await?;
    let b = Compte::factory().gestionnaire().create().await?;

    // Import du catalogue de test (données fiscales) : proposition de A, rien n'est écrit avant
    // l'acceptation de B dans sa propre session (REF § 1.5).
    let importer = |catalogue: &'static str| {
        app.post("/catalogue/import")
            .acting_as(&a)
            .with_session(session_verifiee(&a))
            .form([("catalogue", catalogue)])
    };
    importer(tilo_referentiel::exemple::CATALOGUE_TEST_JSON)
        .await
        .assert_redirect_to("/catalogue/propositions");
    assert!(versions().await.is_empty());
    let fichier = Proposition::query()
        .filter(Proposition::compte_id.eq(a.id))
        .filter(Proposition::nature.eq("FICHIER"))
        .first()
        .await?
        .unwrap();
    for (compte, ecrit) in [(&a, false), (&b, true)] {
        app.post(format!("/catalogue/propositions/{}/validation", fichier.id))
            .acting_as(compte)
            .with_session(session_verifiee(compte))
            .await
            .assert_redirect_to("/catalogue/propositions");
        assert_eq!(!versions().await.is_empty(), ecrit);
    }
    // Le même fichier, déjà inscrit, n'apporte plus de donnée fiscale : écriture directe.
    let n = versions().await.len();
    importer(tilo_referentiel::exemple::CATALOGUE_TEST_JSON)
        .await
        .assert_redirect_to("/catalogue");
    assert_eq!(versions().await.len(), n);
    let vs = versions().await;
    let categorie = id_ou(&vs, |c| matches!(c, Contenu::Categorie(_)));
    let classe = id_ou(&vs, |c| matches!(c, Contenu::ClasseFiscale(k) if k.actif));
    let base = id_ou(
        &vs,
        |c| matches!(c, Contenu::ListePrix(l) if l.type_liste == TypeListe::Base),
    );
    let cafe = id_ou(
        &vs,
        |c| matches!(c, Contenu::Article(x) if x.code == "CAFE"),
    );

    // Article créé avec son prix initial et un code-barres GS1.
    let article = json!({
        "code": "THE", "libelle": "Thé vert", "categorie": categorie, "classe_fiscale": classe,
        "nature": "STANDARD", "nature_operation": "BIEN", "unite": "PIECE",
        "mode_quantite": "ENTIERE", "codes_barres": ["4006381333931"], "liste": base, "prix": "2,50",
    });
    // Sans second facteur : refus (D-REF-06).
    app.post("/catalogue/articles")
        .acting_as(&a)
        .json(article.clone())
        .await
        .assert_invalid(&["second_facteur"]);
    app.post("/catalogue/articles")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .json(article)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Article")
        .equals("article.code", "THE")
        .equals("article.codes_barres.0", "4006381333931")
        .equals("prix.0.montant", "2,50\u{202f}€")
        .has_count("historique", 1);

    // Prix : rétroactivité refusée, changement programmé accepté (I-CAT-06).
    app.post(format!("/catalogue/articles/{cafe}/prix"))
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .form([
            ("liste", base.as_str()),
            ("montant", "1,95"),
            ("debut", "2026-01-01T00:00:00.000Z"),
        ])
        .await
        .assert_invalid(&["montant"]);
    let debut_prix = dans(3_600_000);
    app.post(format!("/catalogue/articles/{cafe}/prix"))
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .form([
            ("liste", base.as_str()),
            ("montant", "1,95"),
            ("debut", debut_prix.as_str()),
        ])
        .await
        .assert_redirect_to(format!("/catalogue/articles/{cafe}"));

    // Promotion annoncée : prix de référence (plus bas prix des 30 jours) figé par Rust.
    app.post("/catalogue/promotions")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .json(json!({
            "code": "PROMO-CAFE", "libelle": "Café -10 %", "type_valeur": "REMISE_POURCENT",
            "valeur": "10", "debut": dans(7_200_000), "articles": [cafe], "annonce_reduction": true,
        }))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Promotions");
    let vs = versions().await;
    let promo = vs
        .iter()
        .find_map(|v| match &v.version.contenu {
            Contenu::ReglePrix(r) if r.code == "PROMO-CAFE" => Some(r.clone()),
            _ => None,
        })
        .unwrap();
    assert!(promo.annonce_reduction);
    assert_eq!(promo.prix_reference.len(), 1);
    assert_eq!(promo.prix_reference[0].article, cafe);
    assert_eq!(
        promo.prix_reference[0].montant, 180,
        "café : 1,80 € pratiqué ces 30 derniers jours"
    );

    // Classe fiscale : proposée par A, refusée à A lui-même, validée par B.
    app.post("/catalogue/propositions/classes")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .json(json!({ "code": "CLASSE_TEST", "actif": false }))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Propositions");
    let proposition = Proposition::query()
        .filter(Proposition::compte_id.eq(a.id))
        .filter(Proposition::nature.eq("CLASSE_FISCALE"))
        .first()
        .await?
        .unwrap();
    app.post(format!(
        "/catalogue/propositions/{}/validation",
        proposition.id
    ))
    .acting_as(&a)
    .with_session(session_verifiee(&a))
    .await
    .assert_redirect_to("/catalogue/propositions");
    assert!(
        !DecisionProposition::query()
            .filter(DecisionProposition::proposition_id.eq(proposition.id))
            .exists()
            .await?
    );
    assert!(!versions().await.iter().any(
        |v| matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.code == "CLASSE_TEST")
    ));
    // Le validateur doit lui aussi avoir vérifié son second facteur.
    app.post(format!(
        "/catalogue/propositions/{}/validation",
        proposition.id
    ))
    .acting_as(&b)
    .await
    .assert_invalid(&["second_facteur"]);
    app.post(format!(
        "/catalogue/propositions/{}/validation",
        proposition.id
    ))
    .acting_as(&b)
    .with_session(session_verifiee(&b))
    .await
    .assert_redirect_to("/catalogue/propositions");
    let decision = DecisionProposition::query()
        .filter(DecisionProposition::proposition_id.eq(proposition.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(decision.decision, "VALIDEE");
    assert_eq!(decision.validateur, b.identifiant);
    assert!(versions().await.iter().any(
        |v| matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.code == "CLASSE_TEST")
    ));

    // Taux : proposé par A, refusé par B, rien n'est écrit.
    app.post("/catalogue/propositions/taux")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .json(json!({ "code_taux": "NORMAL", "territoire": "METROPOLE", "debut": "2027-06-01", "taux": "21", "categorie": "S" }))
        .await
        .assert_redirect_to("/catalogue/propositions");
    let taux = Proposition::query()
        .filter(Proposition::nature.eq("TAUX_TVA"))
        .filter(Proposition::compte_id.eq(a.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/catalogue/propositions/{}/refus", taux.id))
        .acting_as(&b)
        .form([("motif", "Taux non voté")])
        .await
        .assert_redirect_to("/catalogue/propositions");
    let refus = DecisionProposition::query()
        .filter(DecisionProposition::proposition_id.eq(taux.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(refus.decision, "REFUSEE");
    assert!(!versions().await.iter().any(|v| matches!(&v.version.contenu, Contenu::TauxTva(t) if t.periodes.iter().any(|p| p.taux_bp == 2100))));

    // Lot (D-MCP-02) : deux classes proposées par A, une seule décision de B pour le lot entier,
    // inscrit en une écriture (JET PARAM_FISCAL_MODIFIE, deux validateurs).
    for code in ["CLASSE_LOT_1", "CLASSE_LOT_2"] {
        app.post("/catalogue/propositions/classes")
            .acting_as(&a)
            .with_session(session_verifiee(&a))
            .json(json!({ "code": code, "actif": false }))
            .await
            .assert_redirect_to("/catalogue/propositions");
    }
    let lot: Vec<u64> = Proposition::query()
        .filter(Proposition::compte_id.eq(a.id))
        .filter(Proposition::nature.eq("CLASSE_FISCALE"))
        .get()
        .await?
        .iter()
        .filter(|p| p.resume.contains("CLASSE_LOT_"))
        .map(|p| p.id)
        .collect();
    assert_eq!(lot.len(), 2);
    // L'auteur ne décide pas de son propre lot.
    app.post("/catalogue/lots/acceptation")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .json(json!({ "ids": lot }))
        .await
        .assert_redirect_to("/catalogue/propositions");
    assert!(
        !DecisionProposition::query()
            .filter(DecisionProposition::proposition_id.eq(lot[0]))
            .exists()
            .await?
    );
    app.post("/catalogue/lots/acceptation")
        .acting_as(&b)
        .with_session(session_verifiee(&b))
        .json(json!({ "ids": lot }))
        .await
        .assert_redirect_to("/catalogue/propositions");
    let mut traces = Vec::new();
    for id in &lot {
        let d = DecisionProposition::query()
            .filter(DecisionProposition::proposition_id.eq(*id))
            .first()
            .await?
            .unwrap();
        assert_eq!(d.decision, "VALIDEE");
        assert_eq!(d.validateur, b.identifiant);
        assert_eq!(d.mandat, Some(false));
        traces.push((d.jet_source.clone(), d.jet_premier, d.jet_dernier));
    }
    assert!(traces[0].1.is_some());
    assert_eq!(traces[0], traces[1], "une seule écriture pour le lot");
    for code in ["CLASSE_LOT_1", "CLASSE_LOT_2"] {
        assert!(
            versions()
                .await
                .iter()
                .any(|v| matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.code == code))
        );
    }
    app.get("/catalogue/propositions")
        .acting_as(&b)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Propositions");

    // Aperçu puis publication signée.
    app.get("/catalogue/apercu")
        .acting_as(&a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Apercu")
        .equals("apercu.erreur", Value::Null)
        .equals("apercu.identique", false)
        .equals("apercu.etablissement", "E01");
    app.post("/catalogue/publications")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalogue/Index")
        .has("publication.jeu");
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let (jeu_hash, publie) = depot
        .publication_courante("E01", "POSTE")
        .await
        .unwrap()
        .unwrap();
    // Auteur de la publication inscrit dans REFERENTIEL_PUBLIE (LEG-INALT-02).
    let ev = tilo_fiscal::jet::EvenementJet::depuis_canon(&publie.canon).unwrap();
    let auteur = tilo_fiscal::referentiel::PublicationJeu::depuis_evenement(&ev)
        .unwrap()
        .auteur
        .unwrap();
    assert_eq!(auteur.compte, a.identifiant);
    assert_eq!(auteur.role, a.role);
    assert_eq!(
        auteur.origine,
        tilo_fiscal::auteur::OrigineAction::Backoffice
    );
    assert!(auteur.second_facteur);

    // Poste : téléchargement en mTLS et revérification avec les clés relues des fichiers PKCS#8.
    let pq = SignataireMlDsa87::depuis_pkcs8(&std::fs::read(&banc().cle_pq).unwrap()).unwrap();
    let cl = SignataireEcdsaP384::depuis_pkcs8(&std::fs::read(&banc().cle_cl).unwrap()).unwrap();
    let id_srv = SourceId::nouveau(SERVEUR).unwrap();
    let mut trousseau = Trousseau::new();
    trousseau
        .ajouter(CleVerification::depuis_signataire(
            &pq,
            Some(id_srv.clone()),
        ))
        .unwrap();
    trousseau
        .ajouter(CleVerification::depuis_signataire(
            &cl,
            Some(id_srv.clone()),
        ))
        .unwrap();
    let serveur = ChaineServeur::nouvelle(
        id_srv.clone(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        pq,
        cl,
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    // Seul un poste enrôlé lit le référentiel et les commandes de son établissement.
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: SourceId::nouveau("P-E01-P01").unwrap(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: SignataireMlDsa87::generer().unwrap().spki_der().to_vec(),
            spki_cl: SignataireEcdsaP384::generer().unwrap().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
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
    let (chaine, cle) = ca_postes.emettre("P-E01-P01", Vec::new());
    let tls = tilo_tls::config_client(ca_serveur.racines(), chaine, cle).unwrap();
    let mut config = ConfigSync::nouvelle(&format!("https://{addr}"), id_srv, trousseau);
    config.tentatives_max = 1;
    config.delai_requete = Duration::from_secs(10);
    let client = ClientSync::nouveau(config, tls).unwrap();
    let jeu = client
        .telecharger_referentiel("E01", None, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(jeu.details.jeu_hash, jeu_hash);
    let recu = JeuCatalogue::recu(&jeu.manifeste, &jeu.details.jeu_hash, &jeu.canons).unwrap();
    let contenus: Vec<&Contenu> = recu.versions().iter().map(|v| &v.version.contenu).collect();
    assert!(contenus.iter().any(|c| matches!(c, Contenu::Article(x) if x.code == "THE" && x.codes_barres == ["4006381333931"])));
    assert!(contenus.iter().any(|c| matches!(c, Contenu::ReglePrix(r) if r.code == "PROMO-CAFE" && r.prix_reference.len() == 1)));
    assert!(
        contenus
            .iter()
            .any(|c| matches!(c, Contenu::ClasseFiscale(k) if k.code == "CLASSE_TEST"))
    );
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn les_saisies_invalides_sont_refusees(app: Application) -> laravel::Result<()> {
    let a = Compte::factory().gestionnaire().create().await?;
    app.post("/catalogue/articles")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .form([
            ("code", "X1"),
            ("libelle", "X"),
            ("categorie", "inconnue"),
            ("classe_fiscale", "inconnue"),
            ("nature", "STANDARD"),
            ("nature_operation", "BIEN"),
            ("unite", "PIECE"),
            ("mode_quantite", "ENTIERE"),
        ])
        .await
        .assert_invalid(&["formulaire"]);
    app.post("/catalogue/articles/inconnu/prix")
        .acting_as(&a)
        .with_session(session_verifiee(&a))
        .form([("liste", "x"), ("montant", "1,234")])
        .await
        .assert_invalid(&["montant"]);
    app.get("/catalogue/articles/inconnu")
        .acting_as(&a)
        .await
        .assert_not_found();
    Ok(())
}
