// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Planning de préparation (F-RES-07, F-WEB-03) sur une base PostgreSQL réelle : sources, écran
//! limité à son poste, rôles, cohérence avec les bons et les commandes du site, annulations,
//! écrans simultanés et demandes répétées. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{Value, json};
use tilo_api_types::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto};
use tilo_api_types::restauration::{BonPreparationDto, LigneBon, NatureBon};
use tilo_borne::{ConfigBorne, EtatBorne, HorlogeFixe, routeur};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_preparation::{ParametresPreparation, TempsPreparation};
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::restauration::RoleEcran;
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, DefinitionSite, EtatCommandeWeb, ModePaiementWeb,
    NouvelleCommandeWeb, RegleCreneau,
};
use tilo_store_pg::{ChaineServeur, DepotPg};

use crate::cuisine_pg::{appel, auteur, base_neuve, demande_ecran, plan};

/// Lundi 2027-01-04, 11:45 à Paris.
const MAINTENANT: &str = "2027-01-04T10:45:00.000Z";
const VUE: &str = "/api/cuisine/planning";

fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

struct Banc {
    depot: Arc<DepotPg>,
    serveur: ChaineServeur,
    app: axum::Router,
    horloge: Arc<HorlogeFixe>,
    /// Connexion du propriétaire : ce que le service ne peut pas faire.
    proprietaire: sqlx::PgPool,
}

/// Plan de salle (CAFE au bar, le reste en cuisine) et catalogue publié.
async fn banc(rang: u8) -> Option<Banc> {
    let (depot, url) = base_neuve(rang).await?;
    let proprietaire = sqlx::PgPool::connect(&url).await.unwrap();
    let serveur = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    let t0 = h("2027-01-04T07:00:00.000Z");
    depot
        .importer_catalogue(
            &serveur,
            &catalogue_test().unwrap().versions_scellees().unwrap(),
            &auteur(),
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            t0,
        )
        .await
        .unwrap();
    depot
        .publier_catalogue(&serveur, "POSTE", t0, None, &auteur())
        .await
        .unwrap();
    depot
        .definir_plan_salle(&serveur, "E01", &plan(4), &auteur(), t0)
        .await
        .unwrap();
    let depot = Arc::new(depot);
    let horloge = Arc::new(HorlogeFixe::nouvelle(h(MAINTENANT).ms_unix()));
    let app = routeur(
        EtatBorne::nouveau(depot.clone(), ConfigBorne::default(), horloge.clone()),
        None,
    );
    Some(Banc {
        depot,
        serveur,
        app,
        horloge,
        proprietaire,
    })
}

impl Banc {
    async fn ecran(&self, poste: Option<&str>, role: RoleEcran) -> String {
        self.depot
            .enregistrer_ecran_cuisine(
                &self.serveur,
                &demande_ecran(poste, role),
                &auteur(),
                h(MAINTENANT),
            )
            .await
            .unwrap()
            .jeton
    }

    async fn preparateur(&self, nom: &str) -> String {
        self.depot
            .definir_preparateur(
                &self.serveur,
                "E01",
                None,
                nom,
                true,
                &auteur(),
                h(MAINTENANT),
            )
            .await
            .unwrap()
            .preparateur
            .preparateur_id
    }

    async fn vue(&self, jeton: &str) -> Value {
        let (s, v) = appel(&self.app, "GET", VUE, Some(jeton), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn agir(&self, jeton: &str, tache: &Value, action: &str) -> (StatusCode, Value) {
        self.agir_avec(jeton, tache, action, None).await
    }

    async fn agir_avec(
        &self,
        jeton: &str,
        tache: &Value,
        action: &str,
        preparateur: Option<&str>,
    ) -> (StatusCode, Value) {
        let chemin = format!(
            "/api/cuisine/taches/{}",
            tache["id"].as_str().unwrap().replace(':', "%3A")
        );
        let corps = json!({"action": action, "rang": tache["rang"], "preparateur": preparateur});
        appel(&self.app, "POST", &chemin, Some(jeton), Some(corps)).await
    }

    async fn ok(&self, jeton: &str, tache: &Value, action: &str) -> Value {
        let (s, v) = self.agir(jeton, tache, action).await;
        assert_eq!(s, StatusCode::OK, "{action} : {v}");
        v
    }

    async fn bons(&self, bons: &[BonPreparationDto]) {
        self.depot
            .enregistrer_bons_preparation("E01", "P-E01-P01", bons, h(MAINTENANT))
            .await
            .unwrap();
    }

    /// Bouton « Prêt » ou « Servi » de l'écran `/cuisine`.
    async fn marquer(&self, jeton: &str, bon_id: &str, etat: &str) -> (StatusCode, Value) {
        let chemin = format!("/api/cuisine/bons/{}/etat", bon_id.replace(':', "%3A"));
        let corps = Some(json!({"etat": etat}));
        appel(&self.app, "POST", &chemin, Some(jeton), corps).await
    }

    async fn sql(&self, sql: &'static str) {
        sqlx::query(sql).execute(&self.proprietaire).await.unwrap();
    }

    async fn historique(&self) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT tache, string_agg(etat, ',' ORDER BY rang) FROM preparation.tache_etat \
             GROUP BY tache ORDER BY tache",
        )
        .fetch_all(&self.proprietaire)
        .await
        .unwrap()
    }

    async fn etat_bon(&self, bon_id: &str) -> String {
        self.depot
            .sources_planning("E01", h(MAINTENANT))
            .await
            .unwrap()
            .bons
            .iter()
            .find(|b| b.bon_id == bon_id)
            .unwrap()
            .etat
            .code()
            .to_owned()
    }

    /// Commande du site à payer au retrait, à remettre à 12:00 (Paris) : deux lignes.
    async fn commande_du_site(&self) -> String {
        let site = DefinitionSite {
            site: "SHOP1".into(),
            etablissement: "E01".into(),
            libelle: "Commande en ligne".into(),
            actif: true,
            creneaux: vec![RegleCreneau {
                jour_semaine: 1,
                debut_min: 720,
                fin_min: 780,
                duree_min: 15,
                capacite: 5,
                delai_min: 30,
            }],
        };
        let matin = h("2027-01-04T08:00:00.000Z");
        let midi = h("2027-01-04T11:00:00.000Z");
        self.depot
            .definir_site(&self.serveur, &site, &auteur(), matin)
            .await
            .unwrap();
        let mode = ModePaiementWeb::AuRetrait;
        let demandes = ["CAFE", "PIZZA"].map(|code| LigneDemandeeDto {
            code_article: code.into(),
            quantite_milli: 1000,
        });
        let cle = "00000000-0000-4000-8000-000000000001";
        self.depot
            .creer_commande_web(&NouvelleCommandeWeb {
                site: "SHOP1".into(),
                cle: CleCommandeWeb::nouvelle(cle, &demandes, midi, mode).unwrap(),
                mode,
                lignes: vec![ligne_commande("CAFE"), ligne_commande("PIZZA")],
                total_ttc: 1000,
                jeu_hash: "ab".repeat(64),
                creneau_debut: midi,
                client: ClientWeb {
                    nom: "Camille".into(),
                    telephone: "06 00 00 00 00".into(),
                },
                recue_le: matin,
                tz_min: 60,
            })
            .await
            .unwrap();
        self.depot
            .sources_planning("E01", h(MAINTENANT))
            .await
            .unwrap()
            .site[0]
            .commande_id
            .clone()
    }

    async fn etat_site(&self, id: &str) -> EtatCommandeWeb {
        self.depot
            .commande_web("SHOP1", id)
            .await
            .unwrap()
            .unwrap()
            .etat
    }
}

fn ligne_commande(code: &str) -> LigneCommandeTableDto {
    LigneCommandeTableDto {
        code_article: code.into(),
        libelle: code.into(),
        quantite_milli: 1000,
        pu_ttc: 500,
        total_ttc: 500,
        taux_bp: Some(1000),
    }
}

/// Bon de la commande CMD-1 : lignes (num, libellé, quantité).
fn bon(
    rang: u32,
    poste: &str,
    nature: NatureBon,
    lignes: &[(u32, &str, i64)],
) -> BonPreparationDto {
    BonPreparationDto {
        bon_id: format!("P-E01-P01:CMD-1:{rang}:{poste}"),
        commande: "CMD-1".into(),
        table: Some("T1".into()),
        couverts: Some(2),
        poste_preparation: poste.into(),
        libelle_poste: poste.into(),
        nature,
        rang,
        lignes: lignes
            .iter()
            .map(|(num, libelle, q)| LigneBon {
                num: *num,
                code_article: (*libelle).to_uppercase(),
                libelle: (*libelle).into(),
                quantite_milli: q * 1000,
            })
            .collect(),
        serveur: Some("Alice".into()),
        emis_le: MAINTENANT.into(),
    }
}

fn libelles(vue: &Value) -> Vec<&str> {
    let mut noms: Vec<&str> = vue["taches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["libelle"].as_str().unwrap())
        .collect();
    noms.sort_unstable();
    noms
}

fn tache<'a>(vue: &'a Value, libelle: &str) -> &'a Value {
    vue["taches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["libelle"] == libelle)
        .unwrap_or_else(|| panic!("{libelle} absente : {vue}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ecran_d_un_poste_ne_voit_que_le_sien() {
    let Some(b) = banc(10).await else { return };
    b.bons(&[
        bon(1, "CUISINE", NatureBon::Envoi, &[(1, "Pizza", 3)]),
        bon(1, "BAR", NatureBon::Envoi, &[(2, "Café", 1)]),
    ])
    .await;
    b.commande_du_site().await;
    let bar = b.ecran(Some("BAR"), RoleEcran::Preparateur).await;
    let tous = b.ecran(None, RoleEcran::Preparateur).await;
    assert_eq!(libelles(&b.vue(&bar).await), ["CAFE", "Café"]);
    let vue = b.vue(&tous).await;
    assert_eq!(libelles(&vue), ["CAFE", "Café", "PIZZA", "Pizza"]);
    // Quantité et origine lisibles, aucun prix ni coordonnée de client.
    let pizza = tache(&vue, "Pizza");
    assert_eq!(pizza["quantite"], "3");
    assert_eq!(pizza["origine"], "Table T1");
    let texte = vue.to_string();
    for interdit in ["prix", "ttc", "Camille", "06 00"] {
        assert!(!texte.contains(interdit), "{interdit}");
    }
    // Ni lecture, ni action sur la tâche d'un autre poste.
    let (s, _) = b.agir(&bar, pizza, "PRENDRE").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = appel(&b.app, "GET", VUE, None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // Une tâche en retard passe devant celles qui commencent aussi maintenant, même plus longue.
    let longue = ParametresPreparation {
        articles: [(
            "CAFE".to_owned(),
            TempsPreparation {
                fixe_s: 900,
                par_unite_s: 0,
            },
        )]
        .into(),
        ..ParametresPreparation::default()
    };
    b.depot
        .definir_temps_preparation(&b.serveur, "E01", &longue, &auteur(), h(MAINTENANT))
        .await
        .unwrap();
    b.bons(&[bon(3, "BAR", NatureBon::Envoi, &[(5, "Eau", 1)])])
        .await;
    b.horloge.regler(h("2027-01-04T11:06:00.000Z").ms_unix());
    let vue = b.vue(&tous).await;
    assert_eq!(vue["en_retard"], 2);
    for t in &vue["taches"].as_array().unwrap()[..2] {
        assert!(
            t["retard"].as_str().unwrap().starts_with("En retard"),
            "{vue}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn toutes_taches_terminees_bon_pret() {
    let Some(b) = banc(11).await else { return };
    let envoi = bon(
        1,
        "CUISINE",
        NatureBon::Envoi,
        &[(1, "Pizza", 1), (2, "Lasagnes", 1)],
    );
    b.bons(std::slice::from_ref(&envoi)).await;
    let (e1, e2) = (
        b.ecran(None, RoleEcran::Preparateur).await,
        b.ecran(None, RoleEcran::Preparateur).await,
    );
    let sam = b.preparateur("Sam").await;
    let vue = b.vue(&e1).await;
    let pizza = tache(&vue, "Pizza");
    // Deux écrans prennent la même tâche : un seul l'obtient, l'autre sait pourquoi.
    let (x, y) = tokio::join!(
        b.agir_avec(&e1, pizza, "PRENDRE", Some(&sam)),
        b.agir_avec(&e2, pizza, "PRENDRE", Some(&sam))
    );
    let mut statuts = [x.0, y.0];
    statuts.sort();
    assert_eq!(statuts, [StatusCode::OK, StatusCode::CONFLICT]);
    let refus = if x.0 == StatusCode::CONFLICT {
        &x.1
    } else {
        &y.1
    };
    assert!(
        refus["message"].as_str().unwrap().contains("Sam"),
        "{refus}"
    );
    let vue = b.vue(&e1).await;
    assert_eq!(tache(&vue, "Pizza")["preparateur"], "Sam");
    let vue = b.ok(&e1, tache(&vue, "Lasagnes"), "PRENDRE").await;
    assert_eq!(b.etat_bon(&envoi.bon_id).await, "RECU");
    // Les deux dernières tâches sont terminées en même temps, puis la demande est répétée.
    let (pizza, lasagnes) = (tache(&vue, "Pizza"), tache(&vue, "Lasagnes"));
    tokio::join!(
        b.ok(&e1, pizza, "TERMINER"),
        b.ok(&e2, lasagnes, "TERMINER")
    );
    assert_eq!(b.etat_bon(&envoi.bon_id).await, "PRET");
    let vue = b.ok(&e1, pizza, "TERMINER").await;
    assert!(libelles(&vue).is_empty());
}

/// Panne entre la dernière tâche terminée et le passage du bon à « prêt » : la lecture suivante
/// rattrape.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bon_rattrape_a_la_lecture_suivante() {
    use tilo_preparation::EtatTache;
    use tilo_store_pg::preparation::RefTache;
    let Some(b) = banc(12).await else { return };
    let envoi = bon(1, "CUISINE", NatureBon::Envoi, &[(1, "Pizza", 1)]);
    b.bons(std::slice::from_ref(&envoi)).await;
    let r = RefTache::LigneBon {
        bon_id: envoi.bon_id.clone(),
        num: 1,
    };
    for etat in [EtatTache::EnCours, EtatTache::Terminee] {
        b.depot
            .changer_tache("E01", &r, etat, None, "KDS:x", h(MAINTENANT))
            .await
            .unwrap();
    }
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    tokio::join!(b.vue(&e), b.vue(&e));
    assert_eq!(b.etat_bon(&envoi.bon_id).await, "PRET");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bon_pret_depuis_le_kds_termine_les_taches() {
    let Some(b) = banc(13).await else { return };
    let envoi = bon(
        1,
        "CUISINE",
        NatureBon::Envoi,
        &[(1, "Pizza", 1), (2, "Lasagnes", 1)],
    );
    b.bons(std::slice::from_ref(&envoi)).await;
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    let vue = b.vue(&e).await;
    let vue = b.ok(&e, tache(&vue, "Pizza"), "PRENDRE").await;
    let (s, v) = b.marquer(&e, &envoi.bon_id, "PRET").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(libelles(&b.vue(&e).await).is_empty());
    // Terminées par la suite prévue (prise, puis fin), jamais directement.
    let etats = b.historique().await;
    assert_eq!(etats.len(), 2);
    assert!(etats.iter().all(|(_, e)| e == "EN_COURS,TERMINEE"));
    // Un écran resté sur l'affichage précédent : terminer revient au même, prendre est refusé.
    b.ok(&e, tache(&vue, "Pizza"), "TERMINER").await;
    let (s, _) = b.agir(&e, tache(&vue, "Lasagnes"), "PRENDRE").await;
    assert_eq!(s, StatusCode::CONFLICT);
}

/// STO-01 : si le bon ne peut pas être marqué, ses tâches ne sont pas terminées ; sinon elles
/// quitteraient l'écran alors que rien n'est prêt. « Prêt » puis « Servi » sous `caisse_app`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bon_non_marque_ses_taches_restent_a_faire() {
    let Some(b) = banc(18).await else { return };
    let envoi = bon(
        1,
        "CUISINE",
        NatureBon::Envoi,
        &[(1, "Pizza", 1), (2, "Lasagnes", 1)],
    );
    b.bons(std::slice::from_ref(&envoi)).await;
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    b.sql("REVOKE INSERT ON restauration.bon_etat FROM caisse_app")
        .await;
    let (s, v) = b.marquer(&e, &envoi.bon_id, "PRET").await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert!(b.historique().await.is_empty(), "aucune tâche touchée");
    assert_eq!(libelles(&b.vue(&e).await), ["Lasagnes", "Pizza"]);

    b.sql("GRANT INSERT ON restauration.bon_etat TO caisse_app")
        .await;
    for (etat, attendu) in [("PRET", "PRET"), ("SERVI", "SERVI")] {
        let (s, v) = b.marquer(&e, &envoi.bon_id, etat).await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
        assert_eq!(b.etat_bon(&envoi.bon_id).await, attendu);
    }
    assert!(
        b.historique()
            .await
            .iter()
            .all(|(_, h)| h == "EN_COURS,TERMINEE")
    );
    // Bon marqué, tâches en panne : le bon fait foi, elles ne reviennent pas à l'écran.
    let autre = bon(2, "CUISINE", NatureBon::Envoi, &[(3, "Salade", 1)]);
    b.bons(std::slice::from_ref(&autre)).await;
    b.sql("REVOKE INSERT ON preparation.tache_etat FROM caisse_app")
        .await;
    let (s, v) = b.marquer(&e, &autre.bon_id, "PRET").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert!(libelles(&b.vue(&e).await).is_empty());
}

/// SB-08 : une cuisine équipée de `/cuisine` seul voit les commandes du site, à l'heure promise,
/// par poste ; leur état se suit au planning.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commandes_du_site_sur_l_ecran_des_bons() {
    let Some(b) = banc(19).await else { return };
    let id = b.commande_du_site().await;
    let bar = b.ecran(Some("BAR"), RoleEcran::Preparateur).await;
    let bons = async || {
        let (s, v) = appel(&b.app, "GET", "/api/cuisine/bons", Some(&bar), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["bons"].as_array().unwrap().clone()
    };
    let lus = bons().await;
    assert_eq!(lus.len(), 1, "{lus:?}");
    assert_eq!(lus[0]["origine"], "SITE");
    assert_eq!(lus[0]["source"], "Site n° 1");
    assert_eq!(lus[0]["pour"], "12:00");
    assert_eq!(lus[0]["lignes"].as_array().unwrap().len(), 1);
    assert!(!lus[0].to_string().contains("Camille"));
    let (s, v) = b
        .marquer(&bar, lus[0]["bon_id"].as_str().unwrap(), "PRET")
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    for etat in [EtatCommandeWeb::EnPreparation, EtatCommandeWeb::Prete] {
        assert_eq!(bons().await.len(), 1);
        b.depot
            .changer_etat_commande_web("SHOP1", &id, etat, "KDS:x", None, h(MAINTENANT))
            .await
            .unwrap();
    }
    assert!(bons().await.is_empty(), "prête : retirée");
}

/// DOM-05 : la borne et le site partagent `tilo_preparation::travail` ; une annulation reçue par la
/// cuisine n'arrête pas la même ligne partie au bar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn annulation_vise_d_abord_son_poste() {
    let Some(b) = banc(20).await else { return };
    let mut bar = bon(2, "BAR", NatureBon::Envoi, &[(1, "Planche", 1)]);
    bar.emis_le = "2027-01-04T10:45:01.000Z".into();
    b.bons(&[
        bon(1, "CUISINE", NatureBon::Envoi, &[(1, "Planche", 1)]),
        bar,
        bon(3, "CUISINE", NatureBon::Annulation, &[(1, "Planche", 1)]),
    ])
    .await;
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    let vue = b.vue(&e).await;
    assert_eq!(libelles(&vue), ["Planche"]);
    assert_eq!(tache(&vue, "Planche")["poste"], "BAR");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preparateur_ne_reaffecte_pas() {
    let Some(b) = banc(14).await else { return };
    b.bons(&[bon(1, "CUISINE", NatureBon::Envoi, &[(1, "Pizza", 1)])])
        .await;
    let (sam, lea) = (b.preparateur("Sam").await, b.preparateur("Léa").await);
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    let r = b.ecran(None, RoleEcran::Responsable).await;
    let vue = b.vue(&e).await;
    assert!(vue["pilotage"].is_null());
    let (s, vue) = b
        .agir_avec(&e, tache(&vue, "Pizza"), "PRENDRE", Some(&sam))
        .await;
    assert_eq!(s, StatusCode::OK);
    let pizza = tache(&vue, "Pizza");
    let (s, v) = b.agir_avec(&e, pizza, "REAFFECTER", Some(&lea)).await;
    assert_eq!(
        (s, v["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("ROLE"))
    );
    let avance = json!({
        "id": "00000000-0000-4000-8000-0000000000aa", "libelle": "Pâtons", "quantite": "20",
        "poste": "CUISINE", "duree_min": 30, "echeance": "17:00", "jours": [],
    });
    let chemin = "/api/cuisine/taches-avance";
    let (s, _) = appel(&b.app, "POST", chemin, Some(&e), Some(avance.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Le responsable : réaffectation répétée sans effet, tâche d'avance envoyée deux fois.
    for _ in 0..2 {
        let (s, vue) = b.agir_avec(&r, pizza, "REAFFECTER", Some(&lea)).await;
        assert_eq!(s, StatusCode::OK, "{vue}");
        assert_eq!(tache(&vue, "Pizza")["preparateur"], "Léa");
        let (s, vue) = appel(&b.app, "POST", chemin, Some(&r), Some(avance.clone())).await;
        assert_eq!(s, StatusCode::OK, "{vue}");
        assert_eq!(libelles(&vue), ["Pizza", "Pâtons"]);
        assert_eq!(tache(&vue, "Pâtons")["groupe"], "AVANCE");
        assert_eq!(tache(&vue, "Pâtons")["promesse"], "avant 17:00");
        assert_eq!(
            vue["pilotage"]["taches_avance"].as_array().unwrap().len(),
            1
        );
    }
    // L'acteur inscrit est l'écran, jamais un prénom.
    let acteurs: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT acteur FROM preparation.tache_etat")
            .fetch_all(&b.proprietaire)
            .await
            .unwrap();
    assert!(acteurs.iter().all(|a| a.starts_with("KDS:")), "{acteurs:?}");
    // Retrait : réservé au responsable ; une occurrence en cours reste affichée.
    let vue = b.vue(&r).await;
    b.ok(&e, tache(&vue, "Pâtons"), "PRENDRE").await;
    let retrait = "/api/cuisine/taches-avance/00000000-0000-4000-8000-0000000000aa/retrait";
    let (s, _) = appel(&b.app, "POST", retrait, Some(&e), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    for _ in 0..2 {
        let (s, vue) = appel(&b.app, "POST", retrait, Some(&r), None).await;
        assert_eq!(s, StatusCode::OK, "{vue}");
        assert_eq!(libelles(&vue), ["Pizza", "Pâtons"]);
    }
    for faux in [
        json!({"quantite": "0"}),
        json!({"quantite": "abc"}),
        json!({"echeance": "25:00"}),
        json!({"poste": "INCONNU"}),
    ] {
        let mut corps = avance.clone();
        corps["id"] = json!("00000000-0000-4000-8000-0000000000ab");
        for (k, v) in faux.as_object().unwrap() {
            corps[k] = v.clone();
        }
        let (s, v) = appel(&b.app, "POST", chemin, Some(&r), Some(corps)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{faux} : {v}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commande_du_site_dans_le_planning() {
    let Some(b) = banc(15).await else { return };
    let id = b.commande_du_site().await;
    let (bar, cuisine) = (
        b.ecran(Some("BAR"), RoleEcran::Preparateur).await,
        b.ecran(Some("CUISINE"), RoleEcran::Preparateur).await,
    );
    assert_eq!(b.etat_site(&id).await, EtatCommandeWeb::PayeeARetirer);
    let (v1, v2) = tokio::join!(b.vue(&bar), b.vue(&cuisine));
    let (cafe, pizza) = (tache(&v1, "CAFE"), tache(&v2, "PIZZA"));
    assert_eq!(cafe["origine"], "Site n° 1");
    assert_eq!(cafe["promesse"], "pour 12:00");
    let (v1, v2) = tokio::join!(
        b.ok(&bar, cafe, "PRENDRE"),
        b.ok(&cuisine, pizza, "PRENDRE")
    );
    assert_eq!(b.etat_site(&id).await, EtatCommandeWeb::EnPreparation);
    let (cafe, pizza) = (tache(&v1, "CAFE").clone(), tache(&v2, "PIZZA").clone());
    b.ok(&bar, &cafe, "TERMINER").await;
    assert_eq!(b.etat_site(&id).await, EtatCommandeWeb::EnPreparation);
    // Retard dit par un mot, une fois l'heure promise passée.
    b.horloge.regler(h("2027-01-04T11:06:00.000Z").ms_unix());
    let vue = b.vue(&cuisine).await;
    assert_eq!(tache(&vue, "PIZZA")["retard"], "En retard de 6 min");
    assert_eq!(vue["en_retard"], 1);
    for _ in 0..2 {
        b.ok(&cuisine, &pizza, "TERMINER").await;
        assert_eq!(b.etat_site(&id).await, EtatCommandeWeb::Prete);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn annulation_retire_les_taches() {
    let Some(b) = banc(16).await else { return };
    let envoi = bon(
        1,
        "CUISINE",
        NatureBon::Envoi,
        &[
            (1, "Pizza", 3),
            (2, "Lasagnes", 1),
            (3, "Salade", 1),
            (4, "Soupe", 1),
        ],
    );
    b.bons(std::slice::from_ref(&envoi)).await;
    let e = b.ecran(None, RoleEcran::Preparateur).await;
    let vue = b.vue(&e).await;
    let vue = b.ok(&e, tache(&vue, "Pizza"), "PRENDRE").await;
    let vue = b.ok(&e, tache(&vue, "Lasagnes"), "PRENDRE").await;
    b.bons(&[bon(
        2,
        "CUISINE",
        NatureBon::Annulation,
        &[(1, "Pizza", 1), (2, "Lasagnes", 1), (3, "Salade", 1)],
    )])
    .await;
    // Pas commencée : retirée. En cours : signalée, avec la nouvelle quantité ou l'arrêt.
    let avant = tache(&vue, "Lasagnes").clone();
    let salade = tache(&vue, "Salade").clone();
    let vue = b.vue(&e).await;
    assert_eq!(libelles(&vue), ["Lasagnes", "Pizza", "Soupe"]);
    assert_eq!(tache(&vue, "Pizza")["quantite"], "2");
    assert_eq!(tache(&vue, "Pizza")["signal"]["nature"], "REDUITE");
    assert_eq!(tache(&vue, "Lasagnes")["signal"]["nature"], "ANNULEE");
    assert_eq!(tache(&vue, "Lasagnes")["actions"], json!(["RETIRER"]));
    // Écran en retard d'une lecture : ni terminer ni prendre une tâche annulée.
    for (t, action) in [(&avant, "TERMINER"), (&salade, "PRENDRE")] {
        let (s, v) = b.agir(&e, t, action).await;
        assert_eq!(s, StatusCode::CONFLICT, "{action} : {v}");
        assert!(v["message"].as_str().unwrap().contains("annulée"), "{v}");
    }
    let (s, _) = b.agir(&e, tache(&vue, "Pizza"), "RETIRER").await;
    assert_eq!(s, StatusCode::CONFLICT, "tâche non annulée");
    let vue = b.ok(&e, tache(&vue, "Lasagnes"), "RETIRER").await;
    assert_eq!(libelles(&vue), ["Pizza", "Soupe"]);
    // Le reste terminé suffit à rendre le bon prêt.
    let vue = b.ok(&e, tache(&vue, "Pizza"), "TERMINER").await;
    let vue = b.ok(&e, tache(&vue, "Soupe"), "PRENDRE").await;
    b.ok(&e, tache(&vue, "Soupe"), "TERMINER").await;
    assert_eq!(b.etat_bon(&envoi.bon_id).await, "PRET");

    // Commande du site annulée pendant sa préparation.
    let id = b.commande_du_site().await;
    let vue = b.vue(&e).await;
    b.ok(&e, tache(&vue, "PIZZA"), "PRENDRE").await;
    b.depot
        .changer_etat_commande_web(
            "SHOP1",
            &id,
            EtatCommandeWeb::Annulee,
            "RESP-1",
            Some("client absent"),
            h(MAINTENANT),
        )
        .await
        .unwrap();
    let vue = b.vue(&e).await;
    assert_eq!(libelles(&vue), ["PIZZA"]);
    assert_eq!(tache(&vue, "PIZZA")["signal"]["nature"], "ANNULEE");
}

/// L'écran est servi sous `/cuisine/planning` avec la CSP stricte ; sans front construit, 404 et
/// non la PWA de commande.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn front_du_planning_servi_sous_son_chemin() {
    use tilo_borne::statique::Statique;
    use tower::ServiceExt as _;
    let Some(b) = banc(17).await else { return };
    let dossier = std::env::temp_dir().join(format!("tilo-planning-{}", std::process::id()));
    std::fs::create_dir_all(dossier.join("assets")).unwrap();
    std::fs::write(dossier.join("index.html"), "planning").unwrap();
    std::fs::write(dossier.join("assets/a.js"), "1").unwrap();
    let front = Statique::nouveau(&dossier).unwrap();
    let etat = || EtatBorne::nouveau(b.depot.clone(), ConfigBorne::default(), b.horloge.clone());
    let avec = tilo_borne::routeur_avec_planning(etat(), None, Some(front.clone()));
    let sans = routeur(etat(), Some(front));
    for (app, chemin, statut, mime) in [
        (&avec, "/cuisine/planning", 200, "text/html"),
        (&avec, "/cuisine/planning/", 200, "text/html"),
        (
            &avec,
            "/cuisine/planning/assets/a.js",
            200,
            "text/javascript",
        ),
        (&avec, "/cuisine/planning/assets/b.js", 404, ""),
        (&avec, "/cuisine", 200, "text/html"),
        (&sans, "/cuisine/planning", 404, "text/plain"),
    ] {
        let requete = axum::http::Request::get(chemin)
            .body(axum::body::Body::empty())
            .unwrap();
        let r = app.clone().oneshot(requete).await.unwrap();
        assert_eq!(r.status().as_u16(), statut, "{chemin}");
        let entete = |nom| r.headers().get(nom).map_or("", |v| v.to_str().unwrap());
        assert!(entete("content-type").starts_with(mime), "{chemin}");
        assert!(entete("content-security-policy").starts_with("default-src 'self'"));
    }
    std::fs::remove_dir_all(dossier).unwrap();
}
