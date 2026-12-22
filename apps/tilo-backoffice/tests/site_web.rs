// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Pages du site de vente (F-WEB-01 à 04) : droits et second facteur, réglages et textes tracés au
//! JET (TECH-JET-01), annulation demandée au serveur (LEG-INALT-02), levée d'une réservation,
//! alertes. Registre propre au processus.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;
#[path = "commun/signe.rs"]
mod signe;

use app::models::Compte;
use app::services::registre::{Registre, maintenant};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use signe::{app_signee, evenements};
use tilo_domain::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto, RefTicketDto};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::DepotPg;
use tilo_store_pg::suivi_web::NatureAlerte;
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, CommandeWeb, EtatCommandeWeb, ModePaiementWeb, NouvelleCommandeWeb,
    ReceptionCommandeWeb,
};

const ID: &str = "00000000-0000-4000-8000-000000000001";
const P1: &str = "P-E01-P01";

fn reglages(version: u32, etablissement: &str, fin: &str) -> Value {
    json!({ "site": "SHOP1", "etablissement": etablissement, "libelle": "Commande en ligne",
        "actif": true, "version": version,
        "creneaux": (1..=7).map(|jour| json!({ "jour": jour, "debut": "00:00", "fin": fin,
            "duree": "60", "capacite": "5", "delai": "0" })).collect::<Vec<_>>() })
}

fn textes(version: u32, allergenes: &str) -> Value {
    json!({ "site": "SHOP1", "version": version, "mentions_legales": "Mentions d'essai",
        "conditions_vente": "Conditions d'essai", "information_allergenes": allergenes })
}

/// Commande pour demain, à l'instant réel : le back-office date ses écritures de l'heure du poste.
async fn commander(depot: &DepotPg, n: u32, mode: ModePaiementWeb) -> CommandeWeb {
    let recue_le = maintenant().unwrap();
    let demain = Horodatage::depuis_ms_unix(recue_le.ms_unix() + 86_400_000)
        .unwrap()
        .en_rfc3339();
    let jour = DateMetier::depuis_texte(&demain[..10]).unwrap();
    let creneau = depot
        .creneaux_libres("SHOP1", jour, recue_le)
        .await
        .unwrap()[0]
        .creneau;
    let demandes = [LigneDemandeeDto {
        code_article: "CAFE".to_owned(),
        quantite_milli: 1000,
    }];
    let cle = format!("00000000-0000-4000-8000-{n:012}");
    let r = depot
        .creer_commande_web(&NouvelleCommandeWeb {
            site: "SHOP1".to_owned(),
            cle: CleCommandeWeb::nouvelle(&cle, &demandes, creneau.debut, mode).unwrap(),
            mode,
            lignes: vec![LigneCommandeTableDto {
                code_article: "CAFE".to_owned(),
                libelle: "Café".to_owned(),
                quantite_milli: 1000,
                pu_ttc: 180,
                total_ttc: 180,
                taux_bp: Some(1000),
            }],
            total_ttc: 180,
            jeu_hash: sha512(b"jeu").en_hex(),
            creneau_debut: creneau.debut,
            client: ClientWeb {
                nom: "Camille Durand".to_owned(),
                telephone: format!("060000{n:04}"),
            },
            recue_le,
            tz_min: 60,
        })
        .await
        .unwrap();
    match r {
        ReceptionCommandeWeb::Nouvelle(c) => c,
        autre => panic!("{autre:?}"),
    }
}

#[laravel::test(app = commun::app)]
async fn droits_et_second_facteur_exiges(app: Application) -> laravel::Result<()> {
    let lecteur = Compte::factory().create().await?;
    let gestionnaire = Compte::factory().gestionnaire().create().await?;
    app.get("/site/reglages")
        .acting_as(&lecteur)
        .await
        .assert_forbidden();
    let annulation = json!({ "site": "SHOP1", "motif_code": "AUTRE", "motif": "Essai" });
    for (route, corps) in [
        (
            format!("/site/commandes/{ID}/annulation"),
            annulation.clone(),
        ),
        (
            format!("/site/commandes/{ID}/liberation"),
            json!({ "site": "SHOP1", "poste": P1, "risque_accepte": true }),
        ),
        (
            "/site/alertes/1/traitement".to_owned(),
            json!({ "site": "SHOP1", "detail": "Vu" }),
        ),
        ("/site/reglages".to_owned(), reglages(0, "E01", "24:00")),
        ("/site/textes".to_owned(), textes(0, "Gluten")),
    ] {
        // Lecteur au second facteur vérifié, puis gestionnaire sans second facteur (D-REF-06).
        app.post(&route)
            .acting_as(&lecteur)
            .with_session(commun::session_verifiee(&lecteur))
            .json(corps.clone())
            .await
            .assert_forbidden();
        app.post(&route)
            .acting_as(&gestionnaire)
            .json(corps)
            .await
            .assert_invalid(&["second_facteur"]);
    }
    // L'administrateur règle le site mais n'annule pas une vente (REF § 9.2).
    let admin = Compte::factory().administrateur().create().await?;
    app.post(format!("/site/commandes/{ID}/annulation"))
        .acting_as(&admin)
        .with_session(commun::session_verifiee(&admin))
        .json(annulation)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = app_signee)]
async fn site_regle_commandes_annulees_et_alertes_traitees(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    let lecteur = Compte::factory().create().await?;
    let poster = |route: String, corps: Value| {
        app.post(route)
            .acting_as(&compte)
            .with_session(commun::session_verifiee(&compte))
            .json(corps)
    };
    app.get("/site/commandes")
        .acting_as(&lecteur)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Commandes")
        .has_count("sites", 0);

    // Réglages : refus lisibles, puis version contrôlée.
    let sans = |champ: &str, valeur: Value| {
        let mut r = reglages(0, "E01", "24:00");
        r["creneaux"][0][champ] = valeur;
        r
    };
    for (corps, motif) in [
        (reglages(0, "E99", "24:00"), "établissement inconnu"),
        (reglages(0, "E01", "25:00"), "heure"),
        (reglages(3, "E01", "24:00"), "version dépassée"),
        (sans("capacite", json!("dix")), "capacité"),
        (sans("jour", json!(8)), "jour"),
    ] {
        eprintln!("refus attendu : {motif}");
        poster("/site/reglages".to_owned(), corps)
            .await
            .assert_invalid(&["formulaire"]);
    }
    poster("/site/reglages".to_owned(), reglages(0, "E01", "24:00"))
        .await
        .assert_redirect_to("/site/reglages?site=SHOP1");
    // Actif, mais fermé tant que les textes manquent ; aucun texte n'est proposé.
    app.get("/site/reglages")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Reglages")
        .equals("reglages.version", 1)
        .equals("reglages.actif", true)
        .equals("reglages.ouvert", false)
        .equals("reglages.mentions_legales", "")
        .equals("reglages.information_allergenes", "")
        .equals("reglages.creneaux.0.fin", "24:00");
    poster("/site/textes".to_owned(), textes(0, " "))
        .await
        .assert_invalid(&["information_allergenes"]);
    poster("/site/textes".to_owned(), textes(0, "Gluten : pains"))
        .await
        .assert_redirect_to("/site/reglages?site=SHOP1");
    poster("/site/textes".to_owned(), textes(0, "Autre"))
        .await
        .assert_invalid(&["formulaire"]);
    app.get("/site/reglages?site=SHOP1")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("reglages.ouvert", true)
        .equals("reglages.version_textes", 1);
    app.get("/site/reglages?site=SHOP9")
        .acting_as(&compte)
        .await
        .assert_not_found();
    let traces = evenements(CodeJet::ParamModifie).await;
    for table in ["web.site", "web.site_mentions"] {
        assert!(
            traces
                .iter()
                .map(|e| format!("{e:?}"))
                .any(|t| t.contains(&format!("\"{table}\"")) && t.contains(&compte.identifiant)),
            "{table}"
        );
    }

    // Réservée par un poste : l'annulation attend, la levée exige l'avertissement lu.
    let registre = laravel::resolve::<Registre>().await?;
    let depot = registre.depot();
    let c = commander(depot, 1, ModePaiementWeb::AuRetrait).await;
    let id = &c.commande_id;
    let page = format!("/site/commandes/{id}?site=SHOP1");
    depot
        .reserver_retrait("E01", id, P1, maintenant()?)
        .await?
        .unwrap();
    let annuler = |id: &str, code: &str| {
        poster(
            format!("/site/commandes/{id}/annulation"),
            json!({ "site": "SHOP1", "motif_code": code, "motif": "Appel du client" }),
        )
    };
    annuler(id, "ANNULATION_CLIENT")
        .await
        .assert_invalid(&["formulaire"]);
    app.get(&page)
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Site/Commande")
        .equals("commande.reservee_par", P1)
        .equals("commande.annulable", false)
        .equals("commande.client", "Camille Durand — 0600000001");
    app.get(&page)
        .acting_as(&lecteur)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("commande.client", Value::Null)
        .equals("peut_annuler", false);
    let lever = |poste: &str, lu: bool| {
        poster(
            format!("/site/commandes/{id}/liberation"),
            json!({ "site": "SHOP1", "poste": poste, "risque_accepte": lu }),
        )
    };
    lever(P1, false).await.assert_invalid(&["formulaire"]);
    lever("P-E01-P02", true)
        .await
        .assert_invalid(&["formulaire"]);
    lever(P1, true).await.assert_redirect_to(&page);
    let acteur: String =
        sqlx::query_scalar("SELECT acteur FROM web.retrait_reservation WHERE nature = 'LIBEREE'")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    assert_eq!(acteur, compte.identifiant, "auteur réel de la levée");
    annuler(id, "INVENTE").await.assert_invalid(&["formulaire"]);
    annuler(id, "ANNULATION_CLIENT")
        .await
        .assert_redirect_to(&page);
    let etat = async |id: &str| depot.commande_web("SHOP1", id).await.unwrap().unwrap().etat;
    assert_eq!(etat(id).await, EtatCommandeWeb::Annulee);

    // Vente payée en ligne : seulement une demande, au nom de son auteur. Le ticket est simulé ; le
    // scellement réel est testé avec le serveur (tilo-serveur, annulation).
    let v = commander(depot, 2, ModePaiementWeb::EnLigne).await;
    let ticket = serde_json::to_string(&RefTicketDto {
        source_id: "WEB-SHOP1".to_owned(),
        seq: 1,
        numero: "SHOP1-00000001".to_owned(),
        hash: sha512(b"t").en_hex(),
    })?;
    sqlx::query(
        "INSERT INTO web.commande_etat (commande_id, rang, etat, horodatage, acteur, ticket) \
         VALUES ($1::uuid, 2, 'PAYEE', now(), 'WEB-SHOP1', $2::jsonb)",
    )
    .bind(&v.commande_id)
    .bind(ticket)
    .execute(depot.pool())
    .await
    .unwrap();
    for _ in 0..2 {
        annuler(&v.commande_id, "ANNULATION_CLIENT")
            .await
            .assert_redirect_to(format!("/site/commandes/{}?site=SHOP1", v.commande_id));
    }
    assert_eq!(etat(&v.commande_id).await, EtatCommandeWeb::Payee);
    let demandes = depot.annulations_web_a_executer("SHOP1").await?;
    assert_eq!(demandes.len(), 1);
    assert_eq!(demandes[0].auteur.id, compte.identifiant);
    annuler(ID, "AUTRE").await.assert_not_found();

    // Alertes et liste.
    depot
        .lever_alerte_web(
            NatureAlerte::DoubleEncaissement,
            &c,
            "E01-P02-00000009",
            180,
            maintenant()?,
        )
        .await?;
    let alerte = depot.alertes_web("SHOP1").await?[0].alerte_id;
    app.get("/site/commandes?site=SHOP1")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("commandes", 1)
        .equals("commandes.0.annulation", "EN_COURS")
        .has_count("alertes", 1)
        .equals("alertes.0.traitable", true)
        .equals("peut_traiter", true);
    let traiter = |id: i64| {
        poster(
            format!("/site/alertes/{id}/traitement"),
            json!({ "site": "SHOP1", "detail": "Ticket annulé au poste 2" }),
        )
    };
    traiter(alerte + 100).await.assert_not_found();
    traiter(alerte)
        .await
        .assert_redirect_to("/site/commandes?site=SHOP1");
    assert!(depot.alertes_web("SHOP1").await?.is_empty());
    app.get("/site/commandes?site=SHOP1&filtre=CLOSES")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("commandes", 1)
        .equals("commandes.0.etat", "Annulée");
    // Payée en ligne et jamais remise : montrée à part, jamais close d'office.
    sqlx::raw_sql(
        "INSERT INTO web.commande (commande_id, site, site_version, etablissement, mode_paiement, \
           lignes, total_ttc, jeu_hash, recue_le, tz_min, cle_client, contenu_hash) \
         SELECT md5(m)::uuid, 'SHOP1', 1, 'E01', m, '[]', 100, repeat('a', 128), \
           now() - interval '3 days', 60, md5('k' || m)::uuid, sha512(m::bytea) \
           FROM unnest(ARRAY['EN_LIGNE', 'AU_RETRAIT']) m; \
         INSERT INTO web.commande_etat SELECT commande_id, 1, \
           CASE mode_paiement WHEN 'EN_LIGNE' THEN 'PAYEE' ELSE 'PAYEE_A_RETIRER' END, recue_le, 'x', NULL, \
           CASE mode_paiement WHEN 'EN_LIGNE' THEN \
           '{\"numero\":\"1\",\"source_id\":\"WEB-SHOP1\",\"seq\":1,\"hash\":\"00\"}'::jsonb END \
           FROM web.commande WHERE total_ttc = 100; \
         INSERT INTO web.creneau_reservation SELECT commande_id, 'E01', recue_le, \
           recue_le + interval '15 min' FROM web.commande WHERE total_ttc = 100;",
    )
    .execute(depot.pool())
    .await
    .unwrap();
    for _ in 0..2 {
        app.get("/site/commandes?site=SHOP1")
            .acting_as(&compte)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("anciennes", 1)
            .equals("anciennes.0.mode", "En ligne")
            .equals("anciennes.0.etat", "Payée")
            .equals("anciennes_tronquees", false);
    }
    app.get("/site/commandes?filtre=AUTRE")
        .acting_as(&compte)
        .await
        .assert_not_found();
    Ok(())
}
