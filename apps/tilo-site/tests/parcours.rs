// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Parcours d'achat contre un serveur factice (F-WEB-01 à F-WEB-04) : panier, créneau, commande,
//! paiement simulé, suivi, ticket, refus et sécurité.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use std::sync::Arc;
use std::time::Duration;

use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tilo_api_types::web::{EtatCommandeDto, codes};
use tilo_site::api::{ApiFactice, ApiVente, ENTETE_SIGNATURE, ErreurApi};

fn app() -> Application {
    tilo_site::testing::configure().create()
}

fn app_sans_simulation() -> Application {
    tilo_site::testing::configure()
        .with_env("TILO_SITE_PAIEMENT_SIMULE", "false")
        .create()
}

fn app_mandataire() -> Application {
    tilo_site::testing::configure()
        .with_env("TILO_MANDATAIRES_CONFIANCE", "10.0.0.1")
        .create()
}

/// Visiteur : garde ses cookies d'une requête à l'autre.
struct Visiteur<'a> {
    app: &'a Application,
    api: Arc<ApiFactice>,
    vu: Option<TestResponse>,
}

fn refus(code: &str) -> ErreurApi {
    ErreurApi::Refus {
        code: code.to_owned(),
        motif: "motif".to_owned(),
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

fn panne() -> ErreurApi {
    ErreurApi::Injoignable("connexion refusée".to_owned())
}

impl<'a> Visiteur<'a> {
    fn nouveau(app: &'a Application) -> Self {
        let api = Arc::new(ApiFactice::default());
        app.swap_as(Arc::clone(&api) as Arc<dyn ApiVente>);
        Visiteur { app, api, vu: None }
    }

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

    /// Panier de deux cafés, créneau choisi.
    async fn remplir(&mut self) {
        for _ in 0..2 {
            self.poster(
                "/panier",
                json!({"article": "CAFE", "action": "AJOUTER", "retour": "CARTE"}),
            )
            .await
            .assert_redirect_to("/");
        }
        let p = self.page("/retrait").await;
        let jour = p["jour"].as_str().unwrap().to_owned();
        let debut = p["creneaux"][0]["debut"].as_str().unwrap().to_owned();
        self.poster("/retrait", json!({"jour": jour, "debut": debut}))
            .await
            .assert_redirect_to("/coordonnees");
    }

    /// Formulaire de la page « coordonnées ».
    async fn formulaire(&mut self, mode: &str) -> Value {
        let p = self.page("/coordonnees").await;
        json!({
            "nom": "Camille Durand",
            "telephone": "06 01 02 03 04",
            "mode": mode,
            "cle": p["cle"],
            "jeu_hash": p["panier"]["jeu_hash"],
            "total_affiche": p["panier"]["total_affiche"],
        })
    }

    /// Commande passée ; rend son identifiant.
    async fn commander(&mut self, mode: &str) -> String {
        self.remplir().await;
        let f = self.formulaire(mode).await;
        self.poster("/commandes", f).await.assert_redirect();
        self.api.commandes().last().unwrap().vue.commande_id.clone()
    }

    fn message(&self) -> String {
        let v = self.vu.as_ref().unwrap();
        v.session("inertia.flash_data")
            .and_then(|f| f["message"].as_str())
            .unwrap_or_default()
            .to_owned()
    }
}

#[laravel::test(app = app)]
async fn carte_et_panier_calcules_par_le_serveur(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let p = v.page("/").await;
    assert_eq!(p["categories"][0]["articles"][0]["prix"], "1,80\u{a0}€");
    assert_eq!(
        p["categories"][1]["articles"][0]["prix_barre"],
        "1,50\u{a0}€"
    );
    assert_eq!(
        p["categories"][1]["articles"][0]["prix_par_quantite"],
        json!(["3 pour 3,00\u{a0}€"])
    );
    assert_eq!(
        p["categories"][0]["articles"][0]["prix_par_quantite"],
        json!([])
    );
    assert_eq!(p["panier"], Value::Null);
    assert_eq!(p["mention_allergenes"], "Allergènes : demandez la liste.");
    v.remplir().await;
    let p = v.page("/panier").await;
    assert_eq!(p["panier"]["lignes"][0]["quantite"], "2");
    assert_eq!(p["panier"]["lignes"][0]["total"], "3,60\u{a0}€");
    assert_eq!(p["panier"]["total"], "3,60\u{a0}€");
    v.poster(
        "/panier",
        json!({"article": "CAFE", "action": "RETIRER", "retour": "PANIER"}),
    )
    .await
    .assert_redirect_to("/panier");
    assert_eq!(v.page("/panier").await["panier"]["total"], "1,80\u{a0}€");
    v.poster(
        "/panier",
        json!({"article": "CAFE", "action": "SUPPRIMER", "retour": "PANIER"}),
    )
    .await;
    assert_eq!(v.page("/panier").await["panier"], Value::Null);
}

#[laravel::test(app = app)]
async fn article_retire_de_la_carte_ote_du_panier(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    v.poster(
        "/panier",
        json!({"article": "JUS", "action": "AJOUTER", "retour": "CARTE"}),
    )
    .await;
    v.api.retirer_article("CAFE");
    let p = v.page("/panier").await;
    assert_eq!(p["panier"]["total"], "3,50\u{a0}€");
    assert!(p["avis"].as_str().unwrap().contains("retiré"));
    assert_eq!(v.page("/panier").await["avis"], Value::Null, "dit une fois");
}

#[laravel::test(app = app)]
async fn etapes_dans_l_ordre(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.voir("/retrait").await.assert_redirect_to("/panier");
    v.voir("/coordonnees").await.assert_redirect_to("/panier");
    v.poster(
        "/panier",
        json!({"article": "CAFE", "action": "AJOUTER", "retour": "CARTE"}),
    )
    .await;
    v.voir("/coordonnees").await.assert_redirect_to("/retrait");
    // Un créneau que le serveur ne propose pas n'est jamais retenu.
    let jour = v.page("/retrait").await["jour"].clone();
    v.poster(
        "/retrait",
        json!({"jour": jour, "debut": "2020-01-01T00:00:00.000Z"}),
    )
    .await
    .assert_redirect_contains("/retrait");
    assert!(v.message().contains("créneau"));
}

#[laravel::test(app = app)]
async fn commande_au_retrait(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let id = v.commander("AU_RETRAIT").await;
    v.vu.as_ref()
        .unwrap()
        .assert_redirect_to(format!("/commandes/{id}"));
    let c = v.api.commandes().remove(0);
    assert_eq!(c.demande.nom, "Camille Durand");
    assert_eq!(c.demande.origine.as_deref().map(str::len), Some(128));
    let p = v.page(&format!("/commandes/{id}")).await;
    assert_eq!(p["commande"]["numero"], 1);
    assert_eq!(p["commande"]["total"], "3,60\u{a0}€");
    assert_eq!(p["commande"]["payable"], false);
    assert_eq!(
        p["lien"],
        format!("https://commande.exemple.fr/commandes/{id}#secret-1")
    );
    assert_eq!(
        v.page("/panier").await["panier"],
        Value::Null,
        "panier vidé"
    );
    // Ni le nom, ni le téléphone, dans la session.
    let vu = v.vu.as_ref().unwrap();
    for cle in ["achat", "commandes", "_old_input"] {
        let texte = vu.session(cle).map(Value::to_string).unwrap_or_default();
        assert!(
            !texte.contains("Camille") && !texte.contains("0601"),
            "{texte}"
        );
    }
}

#[laravel::test(app = app)]
async fn double_envoi_une_seule_commande(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    // Deux envois partis de la même page : la session du second ne connaît pas le premier.
    let avant = v.vu.take().unwrap();
    let premier = app
        .post("/commandes")
        .form(f.clone())
        .with_cookies_from(&avant)
        .await;
    let second = app
        .post("/commandes")
        .form(f.clone())
        .with_cookies_from(&avant)
        .await;
    let id = v.api.commandes()[0].vue.commande_id.clone();
    for r in [&premier, &second] {
        r.assert_redirect_to(format!("/commandes/{id}"));
    }
    assert_eq!(v.api.commandes().len(), 1);
    // Renvoi tardif depuis le même navigateur.
    v.vu = Some(second);
    v.poster("/commandes", f)
        .await
        .assert_redirect_to(format!("/commandes/{id}"));
    assert_eq!(v.api.commandes().len(), 1);
}

#[laravel::test(app = app)]
async fn paiement_simule_puis_ticket_sur_clic(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let id = v.commander("EN_LIGNE").await;
    let page = format!("/paiement-simule/TX-{id}");
    v.vu.as_ref().unwrap().assert_redirect_to(&page);
    let suivi = format!("/commandes/{id}");
    assert_eq!(v.page(&page).await["total"], "3,60\u{a0}€");
    // Les paramètres d'URL n'apprennent rien : seul le serveur dit si la commande est payée.
    let p = v.page(&format!("{suivi}?etat=PAYEE&paid=1")).await;
    assert_eq!(p["commande"]["etat"], "EN_PAIEMENT");
    assert_eq!(p["commande"]["payable"], true);
    v.poster(&page, json!({"issue": "ACCEPTER"}))
        .await
        .assert_redirect_to(&suivi);
    let p = v.page(&suivi).await;
    assert_eq!(p["commande"]["etat"], "PAYEE");
    assert_eq!(p["commande"]["ticket_disponible"], true);
    // Ni l'affichage, ni l'adresse du ticket ouverte directement ne le demandent.
    let ticket = format!("{suivi}/ticket");
    v.voir(&ticket).await.assert_redirect_to(&suivi);
    v.page(&suivi).await;
    assert_eq!(v.api.appels("ticket"), 0);
    let vu = v.poster(&ticket, json!({})).await;
    vu.assert_ok().assert_header("cache-control", "no-store");
    vu.assert_inertia().component("Ticket");
    let t = props(vu);
    assert_eq!(t["texte"], "ÉPICERIE DU PORT\nCafé      x2    3,60");
    assert_eq!(t["duplicata"], Value::Null);
    let t = props(v.poster(&ticket, json!({})).await);
    assert_eq!(t["duplicata"], 1);
    v.poster(&ticket, json!({}))
        .await
        .assert_redirect_to(&suivi);
    assert!(v.message().contains("établissement"), "{}", v.message());
}

#[laravel::test(app = app_sans_simulation)]
async fn sans_simulation_aucune_page_simulee(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let id = v.commander("EN_LIGNE").await;
    // Prestataire simulé côté serveur, mais pas ici : retour au suivi, jamais une page factice.
    v.vu.as_ref()
        .unwrap()
        .assert_redirect_to(format!("/commandes/{id}"));
    v.voir(&format!("/paiement-simule/TX-{id}"))
        .await
        .assert_not_found();
}

#[laravel::test(app = app)]
async fn prestataire_reel_en_https_seulement(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.api.url_paiement("https://paiement.exemple/p/1");
    let id = v.commander("EN_LIGNE").await;
    v.vu.as_ref()
        .unwrap()
        .assert_redirect_to("https://paiement.exemple/p/1");
    v.api.url_paiement("http://paiement.exemple/p/1");
    v.poster(&format!("/commandes/{id}/paiement"), json!({}))
        .await
        .assert_redirect_to(format!("/commandes/{id}"));
}

#[laravel::test(app = app)]
async fn refus_clairs_et_panier_conserve(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let mut vus = std::collections::BTreeSet::new();
    for (code, suite) in [
        (codes::CARTE_CHANGEE, "/coordonnees"),
        (codes::LIMITE, "/coordonnees"),
        (codes::SITE_FERME, "/coordonnees"),
        (codes::CRENEAU_INDISPONIBLE, "/retrait"),
    ] {
        let f = v.formulaire("AU_RETRAIT").await;
        v.api.casser("commander", refus(code));
        v.poster("/commandes", f).await.assert_redirect_to(suite);
        assert!(vus.insert(v.message()), "{code} : {}", v.message());
        v.api.reparer();
        let p = v.page("/panier").await;
        assert_eq!(p["panier"]["total"], "3,60\u{a0}€", "{code}");
    }
    assert!(v.api.commandes().is_empty());
}

#[laravel::test(app = app)]
async fn carte_changee_reellement(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    v.api.changer_carte();
    v.poster("/commandes", f)
        .await
        .assert_redirect_to("/coordonnees");
    let f = v.formulaire("AU_RETRAIT").await;
    v.poster("/commandes", f).await.assert_redirect();
    assert_eq!(v.api.commandes().len(), 1);
}

/// SB-01 : la bascule d'un prix programmé ne change pas la carte publiée. Le client voit l'ancien et
/// le nouveau total avant de confirmer (F-WEB-02, TECH-RES-03).
#[laravel::test(app = app)]
async fn prix_bascule_entre_l_affichage_et_l_envoi(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    assert_eq!(f["total_affiche"], 360);
    v.api.changer_prix_du_cafe(680);
    v.poster("/commandes", f)
        .await
        .assert_redirect_to("/coordonnees");
    assert!(v.message().contains("prix"), "{}", v.message());
    assert!(v.api.commandes().is_empty(), "rien n'est commandé");
    let attendu = json!({"ancien": "3,60\u{a0}€", "nouveau": "13,60\u{a0}€"});
    assert_eq!(v.page("/panier").await["changement"], attendu);
    assert_eq!(v.page("/coordonnees").await["changement"], attendu);
    let f = v.formulaire("AU_RETRAIT").await;
    v.poster("/commandes", f)
        .await
        .assert_redirect_contains("/commandes/");
    let c = v.api.commandes().remove(0);
    assert_eq!(c.vue.total_ttc, 1360);
    assert_eq!(c.demande.total_affiche, Some(1360));
    // Panier suivant : plus rien à comparer.
    v.remplir().await;
    assert_eq!(v.page("/panier").await["changement"], Value::Null);
}

/// Un formulaire sans le total affiché est refusé : le client n'a pas vu ce qu'il paie.
#[laravel::test(app = app)]
async fn envoi_sans_total_affiche_refuse(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let mut f = v.formulaire("AU_RETRAIT").await;
    f.as_object_mut().unwrap().remove("total_affiche");
    v.poster("/commandes", f)
        .await
        .assert_redirect_to("/coordonnees");
    assert_eq!(v.api.appels("commander"), 0);
}

/// SB-04 : un onglet de suivi s'actualise lentement pendant qu'un autre confirme une commande.
#[laravel::test(app = app)]
async fn requetes_simultanees_d_une_session_sans_perte(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let premiere = v.commander("AU_RETRAIT").await;
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    let cookies = v.vu.take().unwrap();
    v.api.ralentir("suivre", Duration::from_millis(150));
    let suivi = async {
        app.get(format!("/commandes/{premiere}"))
            .with_cookies_from(&cookies)
            .await
    };
    let envoi = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        app.post("/commandes")
            .form(f)
            .with_cookies_from(&cookies)
            .await
    };
    let (suivi, envoi) = tokio::join!(suivi, envoi);
    suivi.assert_ok();
    envoi.assert_redirect();
    let seconde = v.api.commandes()[1].vue.commande_id.clone();
    v.vu = Some(suivi);
    v.page(&format!("/commandes/{seconde}")).await;
    assert_eq!(v.page("/panier").await["panier"], Value::Null);
}

/// SB-14 : le navigateur coupe la connexion avant la réponse ; la session retient la commande.
#[laravel::test(app = app)]
async fn envoi_abandonne_par_le_navigateur(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    v.api.ralentir("commander", Duration::from_millis(100));
    {
        let envoi = app
            .post("/commandes")
            .form(f)
            .with_cookies_from(v.vu.as_ref().unwrap());
        let coupe = tokio::time::timeout(Duration::from_millis(40), async { envoi.await }).await;
        assert!(coupe.is_err(), "réponse reçue avant la coupure");
    }
    let id = v.api.commandes()[0].vue.commande_id.clone();
    // Page suivante, aussitôt : elle attend la fin de l'envoi.
    let p = v.page("/panier").await;
    assert_eq!(p["panier"], Value::Null);
    assert_eq!(p["commandes"], json!([id]));
}

/// SB-02 : débit limité par adresse ; un autre client n'en souffre pas.
#[laravel::test(app = app)]
async fn debit_limite_par_adresse(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let cookies = v.vu.take().unwrap();
    let voir =
        async |uri: &str, ip: [u8; 4]| app.get(uri).with_cookies_from(&cookies).with_ip(ip).await;
    for _ in 0..120 {
        voir("/retrait", [192, 0, 2, 1]).await.assert_ok();
    }
    let r = voir("/retrait", [192, 0, 2, 1]).await;
    r.assert_status(429).assert_header_present("retry-after");
    r.assert_inertia().component("Erreur");
    voir("/panier", [192, 0, 2, 1]).await.assert_ok();
    voir("/retrait", [192, 0, 2, 2]).await.assert_ok();
}

/// SB-02 : chaque visiteur sans session crée un fichier gardé plusieurs jours.
#[laravel::test(app = app)]
async fn nouvelles_sessions_limitees_par_adresse(app: Application) {
    let v = Visiteur::nouveau(&app);
    for _ in 0..120 {
        app.get("/mentions-legales").await.assert_ok();
    }
    let r = app.get("/mentions-legales").await;
    r.assert_status(429);
    assert!(r.header("set-cookie").is_none(), "aucune session créée");
    app.get("/mentions-legales")
        .with_ip([192, 0, 2, 9])
        .await
        .assert_ok();
    // Les notifications du prestataire ont leur propre compte.
    app.post("/paiements/notification")
        .body("x")
        .header(ENTETE_SIGNATURE, "bonne")
        .await
        .assert_no_content();
    assert_eq!(v.api.notifications().len(), 1);
}

/// SB-06 : le suivi d'une commande pour le septième jour reste ouvert sans le lien.
#[laravel::test(app = app)]
async fn session_gardee_huit_jours(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let r = v.voir("/").await;
    let cookie = r.header("set-cookie").unwrap().to_ascii_lowercase();
    assert!(cookie.contains("max-age=691200"), "{cookie}");
}

#[laravel::test(app = app)]
async fn serveur_en_panne_page_claire(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    for appel in ["carte", "panier"] {
        v.api.casser(appel, panne());
    }
    for uri in ["/", "/panier", "/coordonnees", "/conditions-de-vente"] {
        let r = v.voir(uri).await;
        r.assert_status(503);
        r.assert_inertia().component("Indisponible");
        let p = props(r);
        let m = p["message"].as_str().unwrap();
        assert!(m.contains("panier est conservé"), "{m}");
        assert!(!m.contains("connexion"), "cause technique affichée");
    }
    v.api.reparer();
    assert_eq!(v.page("/panier").await["panier"]["total"], "3,60\u{a0}€");
}

#[laravel::test(app = app)]
async fn reponse_perdue_aucun_doublon(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    v.api.perdre_la_reponse();
    v.poster("/commandes", f.clone())
        .await
        .assert_redirect_to("/coordonnees");
    assert!(v.message().contains("une seule fois"), "{}", v.message());
    // Même demande : la commande déjà enregistrée est retrouvée.
    v.poster("/commandes", f)
        .await
        .assert_redirect_contains("/commandes/");
    assert_eq!(v.api.commandes().len(), 1);
}

#[laravel::test(app = app)]
async fn reponse_perdue_puis_panier_modifie(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let f = v.formulaire("AU_RETRAIT").await;
    v.api.perdre_la_reponse();
    v.poster("/commandes", f).await;
    v.poster(
        "/panier",
        json!({"article": "JUS", "action": "AJOUTER", "retour": "CARTE"}),
    )
    .await;
    let f = v.formulaire("AU_RETRAIT").await;
    // La première commande est montrée au client : jamais deux commandes à son insu.
    v.poster("/commandes", f).await;
    let id = v.api.commandes()[0].vue.commande_id.clone();
    v.vu.as_ref()
        .unwrap()
        .assert_redirect_to(format!("/commandes/{id}"));
    assert!(v.message().contains("déjà"), "{}", v.message());
    assert_eq!(v.api.commandes().len(), 1);
    assert_eq!(v.page("/panier").await["panier"]["total"], "7,10\u{a0}€");
}

#[laravel::test(app = app)]
async fn lien_de_suivi(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let id = v.commander("AU_RETRAIT").await;
    let suivi = format!("/commandes/{id}");
    // Autre navigateur : la commande ne s'ouvre qu'avec le secret, et rien ne dit qu'elle existe.
    let connue = app.get(&suivi).await;
    let inconnue = app
        .get("/commandes/00000000-0000-4000-8000-000000000999")
        .await;
    for r in [&connue, &inconnue] {
        r.assert_not_found()
            .assert_header("cache-control", "no-store");
        r.assert_inertia().component("Acces");
    }
    app.get("/commandes/nimporte-quoi").await.assert_not_found();
    let acces = format!("{suivi}/acces");
    let r = app.post(&acces).form(json!({"secret": "faux"})).await;
    r.assert_not_found();
    let r = app.post(&acces).form(json!({"secret": "secret-1"})).await;
    r.assert_redirect_to(&suivi);
    app.get(&suivi).with_cookies_from(&r).await.assert_ok();
    // Sans le secret, ni paiement, ni ticket.
    for suite in ["paiement", "ticket"] {
        app.post(format!("{suivi}/{suite}"))
            .await
            .assert_not_found();
    }
    assert_eq!(v.api.appels("ticket") + v.api.appels("payer"), 0);
}

#[laravel::test(app = app)]
async fn etat_relu_a_chaque_affichage(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    let id = v.commander("AU_RETRAIT").await;
    let suivi = format!("/commandes/{id}");
    assert_eq!(v.page(&suivi).await["commande"]["actualiser"], true);
    v.api.passer_a(&id, EtatCommandeDto::Prete);
    let p = v.page(&suivi).await;
    assert_eq!(p["commande"]["etat"], "PRETE");
    v.api.passer_a(&id, EtatCommandeDto::Retiree);
    assert_eq!(v.page(&suivi).await["commande"]["actualiser"], false);
}

// LEG-WEB-02 : textes accessibles. LEG-WEB-03 : allergènes affichés avant la conclusion de l'achat.
#[laravel::test(app = app)]
async fn textes_obligatoires_accessibles(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    for (uri, texte) in [
        ("/mentions-legales", "Épicerie du Port, Marseille"),
        ("/conditions-de-vente", "Retrait au créneau choisi"),
        ("/allergenes", "Croissant : gluten, lait"),
    ] {
        assert_eq!(v.page(uri).await["texte"], texte);
    }
    // LEG-CAT-17 : l'information précède la conclusion de l'achat.
    v.remplir().await;
    let p = v.page("/coordonnees").await;
    assert_eq!(p["information_allergenes"], "Croissant : gluten, lait");
}

#[laravel::test(app = app)]
async fn notification_relayee_telle_quelle(app: Application) {
    let v = Visiteur::nouveau(&app);
    let corps = b" {\"a\" : 1}\n\xff".to_vec();
    let r = app
        .post("/paiements/notification")
        .body(corps.clone())
        .header("sec-fetch-site", "cross-site")
        .header("content-type", "application/octet-stream")
        .header(ENTETE_SIGNATURE, "bonne")
        .await;
    r.assert_no_content();
    assert!(r.header("set-cookie").is_none(), "aucun cookie");
    let n = v.api.notifications();
    assert_eq!(n[0].corps, corps);
    assert_eq!(
        n[0].type_contenu.as_deref(),
        Some("application/octet-stream")
    );
    let r = app.post("/paiements/notification").body("x").await;
    r.assert_status(401);
    let r = app
        .post("/paiements/notification")
        .body(vec![b'a'; 64 * 1024 + 1])
        .await;
    r.assert_status(413);
    v.api.casser("notifier", panne());
    let r = app.post("/paiements/notification").body("x").await;
    r.assert_status(503); // Le prestataire renotifiera.
    assert_eq!(v.api.notifications().len(), 2);
}

#[laravel::test(app = app)]
async fn csrf_exige_partout_ailleurs(app: Application) {
    let v = Visiteur::nouveau(&app);
    let id = "00000000-0000-4000-8000-000000000001";
    for uri in [
        "/panier".to_owned(),
        "/retrait".to_owned(),
        "/commandes".to_owned(),
        format!("/commandes/{id}/acces"),
        format!("/commandes/{id}/paiement"),
        format!("/commandes/{id}/ticket"),
        format!("/paiement-simule/TX-{id}"),
    ] {
        app.post(&uri)
            .header("sec-fetch-site", "cross-site")
            .form(json!({}))
            .await
            .assert_forbidden();
    }
    assert_eq!(v.api.appels("commander") + v.api.appels("simuler"), 0);
}

#[laravel::test(app = app)]
async fn en_tetes_de_securite(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    for uri in ["/", "/n-existe-pas"] {
        let r = v.voir(uri).await;
        r.assert_header("referrer-policy", "no-referrer")
            .assert_header("cache-control", "no-store")
            .assert_header("x-frame-options", "DENY")
            .assert_header("x-content-type-options", "nosniff")
            .assert_header_present("strict-transport-security");
        let csp = r.header("content-security-policy").unwrap();
        assert!(csp.starts_with("default-src 'none'") && !csp.contains("unsafe"));
    }
}

#[laravel::test(app = app_mandataire)]
async fn adresse_du_mandataire_declare_seulement(app: Application) {
    let mut origines = Vec::new();
    for (ip, annoncee) in [
        ([10, 0, 0, 1], "192.0.2.7"),
        ([10, 0, 0, 1], "192.0.2.8"),
        ([203, 0, 113, 9], "192.0.2.7"),
        ([203, 0, 113, 9], "192.0.2.8"),
    ] {
        let mut v = Visiteur::nouveau(&app);
        v.remplir().await;
        let f = v.formulaire("AU_RETRAIT").await;
        app.post("/commandes")
            .form(f)
            .with_cookies_from(v.vu.as_ref().unwrap())
            .with_ip(ip)
            .header("x-forwarded-for", annoncee)
            .await;
        origines.push(v.api.commandes()[0].demande.origine.clone().unwrap());
    }
    assert_ne!(
        origines[0], origines[1],
        "mandataire déclaré : adresse annoncée crue"
    );
    assert_eq!(origines[2], origines[3], "client direct : en-tête ignoré");
}

/// `Referrer-Policy: no-referrer` : sans page précédente connue, la dernière page vue peut être
/// celle d'un autre onglet ou une icône absente.
#[laravel::test(app = app)]
async fn erreur_de_saisie_ramene_aux_coordonnees(app: Application) {
    let mut v = Visiteur::nouveau(&app);
    v.remplir().await;
    let mut f = v.formulaire("AU_RETRAIT").await;
    f["telephone"] = json!("");
    v.voir("/allergenes").await.assert_ok();
    v.poster("/commandes", f)
        .await
        .assert_redirect_to("/coordonnees")
        .assert_invalid_messages(&[("telephone", "Indiquez un numéro de téléphone.")]);
    assert!(v.api.commandes().is_empty());
}
