// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Achat en ligne de bout en bout (F-WEB-01 à F-WEB-04, D-FON-03) : pages du site, client mTLS,
//! routeur réel de `tilo-serveur`, PostgreSQL et prestataire simulé ; carte, commande, paiement,
//! ticket, un duplicata, puis refus. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use laravel::Application;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tilo_simulateur::SiteSimule;
use tilo_store_pg::DepotPg;

/// Navigateur : garde ses cookies d'une requête à l'autre.
struct Navigateur<'a> {
    app: &'a Application,
    vu: Option<TestResponse>,
}

impl Navigateur<'_> {
    async fn voir(&mut self, uri: &str) -> &TestResponse {
        let mut r = self.app.get(uri);
        if let Some(v) = &self.vu {
            r = r.with_cookies_from(v);
        }
        self.vu.insert(r.await)
    }

    async fn poster(&mut self, uri: &str, corps: Value) -> &TestResponse {
        let mut r = self.app.post(uri).form(corps);
        if let Some(v) = &self.vu {
            r = r.with_cookies_from(v);
        }
        self.vu.insert(r.await)
    }

    async fn page(&mut self, uri: &str) -> Value {
        props(self.voir(uri).await.assert_ok())
    }

    /// Chemin de la dernière redirection.
    fn destination(&self) -> String {
        let r = self.vu.as_ref().unwrap();
        let lieu = r.header("location").expect("redirection").to_owned();
        lieu.replacen("https://commande.exemple.fr", "", 1)
    }
}

/// Propriétés de la page Inertia rendue.
fn props(r: &TestResponse) -> Value {
    let html = r.text();
    let (_, suite) = html
        .split_once(r#"type="application/json">"#)
        .expect("page Inertia");
    let (json, _) = suite.split_once("</script>").unwrap();
    serde_json::from_str::<Value>(json).unwrap()["props"].clone()
}

async fn parcours(app: &Application) {
    let mut n = Navigateur { app, vu: None };

    // Carte publiée pour le site : la bière (alcool) n'y est pas.
    let carte = n.page("/").await;
    let articles: Vec<&str> = carte["categories"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["articles"].as_array().unwrap())
        .map(|a| a["code"].as_str().unwrap())
        .collect();
    assert!(articles.contains(&"CAFE"), "{articles:?}");
    assert!(!articles.contains(&"BIERE"), "{articles:?}");

    for _ in 0..2 {
        let geste = json!({"article": "CAFE", "action": "AJOUTER", "retour": "CARTE"});
        n.poster("/panier", geste).await.assert_redirect_to("/");
    }
    // Demain : il reste des créneaux à toute heure.
    let demain = n.page("/retrait").await["jours"][1]["valeur"]
        .as_str()
        .unwrap()
        .to_owned();
    let p = n.page(&format!("/retrait?jour={demain}")).await;
    let choix = json!({"jour": demain, "debut": p["creneaux"][0]["debut"]});
    n.poster("/retrait", choix)
        .await
        .assert_redirect_to("/coordonnees");

    let p = n.page("/coordonnees").await;
    let total = p["panier"]["total"].clone();
    let formulaire = json!({
        "nom": "Camille Durand",
        "telephone": "06 01 02 03 04",
        "mode": "EN_LIGNE",
        "cle": p["cle"],
        "jeu_hash": p["panier"]["jeu_hash"],
        "total_affiche": p["panier"]["total_affiche"],
    });
    n.poster("/commandes", formulaire).await.assert_redirect();
    let paiement = n.destination();
    assert!(paiement.starts_with("/paiement-simule/"), "{paiement}");

    // Rien n'est payé tant que le prestataire n'a pas répondu.
    let page = n.page(&paiement).await;
    assert_eq!(page["total"], total);
    let suivi = format!("/commandes/{}", page["commande"].as_str().unwrap());
    let c = n.page(&suivi).await["commande"].clone();
    assert_eq!(c["ticket_disponible"], false, "{c}");

    n.poster(&paiement, json!({"issue": "ACCEPTER"}))
        .await
        .assert_redirect();
    let c = n.page(&suivi).await["commande"].clone();
    assert_eq!(c["ticket_disponible"], true, "{c}");
    assert_eq!(c["total"], total);

    // Relire le suivi ne consomme aucune remise : original, un duplicata, puis refus.
    let ticket = format!("{suivi}/ticket");
    n.voir(&ticket).await.assert_redirect();
    let original = props(n.poster(&ticket, json!({})).await.assert_ok());
    assert_eq!(original["duplicata"], Value::Null, "{original}");
    assert!(
        original["texte"]
            .as_str()
            .unwrap()
            .contains("Épicerie du Port"),
        "{original}"
    );
    let duplicata = props(n.poster(&ticket, json!({})).await.assert_ok());
    assert_eq!(duplicata["duplicata"], 1, "{duplicata}");
    n.poster(&ticket, json!({})).await.assert_redirect();

    // Un autre navigateur n'ouvre pas la commande sans son secret.
    let mut autre = Navigateur { app, vu: None };
    autre.voir(&suivi).await.assert_not_found();
}

#[test]
fn achat_en_ligne_de_la_carte_au_ticket() {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("ignoré : TILO_TEST_DATABASE_URL absente");
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let nom = format!("tilo_simulateur_{}_{}", std::process::id(), 7);
        let (racine, _) = url.rsplit_once('/').unwrap();
        let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
        cluster.creer_base_neuve(&nom).await.unwrap();
        let depot = DepotPg::connecter(&format!("{racine}/{nom}"))
            .await
            .unwrap();
        depot.migrer().await.unwrap();
        cluster.liberer().await.unwrap();

        let dossier = tempfile::tempdir().unwrap();
        let serveur = SiteSimule::demarrer(depot, dossier.path()).await.unwrap();
        let app = tilo_site::testing::configure()
            .with_envs(serveur.environnement())
            .create();
        parcours(&app).await;
        serveur.arreter().await;
    });
}
