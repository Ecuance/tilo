// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Écritures concurrentes, sous les droits de `caisse_app` : verrous, version attendue, décision
//! unique d'une proposition (I-INA-02, ADR 0002, TECH-CAT-04, F-DOC-01, F-RES-12).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::time::Instant;

use tilo_domain::commandes_table::NatureDemandeTable;
use tilo_domain::restauration::{BonPreparationDto, EtatBon, LigneBon, NatureBon};
use tilo_referentiel::VersionScellee;
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::modele::Contenu;
use tilo_store_pg::borne::DemandeBorne;
use tilo_store_pg::catalogue::{ConditionsImport, ValidationFiscale, VersionAttendue};
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::{DepotPg, ErreurDepot};

use crate::commun::{base_neuve, proprietaire};
use crate::facturation::{boutique, demande_ticket};
use crate::vente_en_ligne::{MATIN, auteur, definition, h, serveur, site};

/// Le dépôt des tests a les droits du service, et chaque connexion son délai de verrou.
#[tokio::test]
async fn depot_de_test_sous_les_droits_du_service() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let (role, delai): (String, String) =
        sqlx::query_as("SELECT current_user::text, current_setting('lock_timeout')")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    assert_eq!((role.as_str(), delai.as_str()), ("caisse_app", "5s"));
    // Les migrations attendent sans délai, puis rendent la connexion réglée.
    let migration = DepotPg::connecter(&url).await.unwrap();
    migration.migrer().await.unwrap();
    let delai: String = sqlx::query_scalar("SELECT current_setting('lock_timeout')")
        .fetch_one(migration.pool())
        .await
        .unwrap();
    assert_eq!(delai, "5s");
}

/// Le schéma du back-office existe et le service y crée ses tables, sans droit de plus ailleurs.
#[tokio::test]
async fn schema_backoffice_utilisable_par_le_service() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    sqlx::raw_sql(
        "CREATE TABLE backoffice.essai (id BIGINT GENERATED ALWAYS AS IDENTITY, x TEXT); \
         INSERT INTO backoffice.essai (x) VALUES ('a'); UPDATE backoffice.essai SET x = 'b'; \
         DELETE FROM backoffice.essai; DROP TABLE backoffice.essai;",
    )
    .execute(depot.pool())
    .await
    .unwrap();
    for schema in ["fiscal", "referentiel", "web", "borne", "public"] {
        let sql = format!("CREATE TABLE {schema}.essai (x TEXT)");
        let r = sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(depot.pool())
            .await;
        assert!(r.is_err(), "création admise dans {schema}");
    }
}

/// Un bon se marque sans droit `UPDATE`, et deux écrans simultanés n'inscrivent qu'un état.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bon_marque_sous_les_droits_du_service() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let bon = BonPreparationDto {
        bon_id: "E01-P01:c1:1:FOUR".to_owned(),
        commande: "c1".to_owned(),
        table: Some("T4".to_owned()),
        couverts: Some(2),
        poste_preparation: "FOUR".to_owned(),
        libelle_poste: "Four".to_owned(),
        nature: NatureBon::Envoi,
        rang: 1,
        lignes: vec![LigneBon {
            num: 1,
            code_article: "PIZZA".to_owned(),
            libelle: "Pizza".to_owned(),
            quantite_milli: 1000,
        }],
        serveur: None,
        emis_le: MATIN.to_owned(),
    };
    depot
        .enregistrer_bons_preparation("E01", "P-E01-P01", &[bon], h(MATIN))
        .await
        .unwrap();
    let marquer = || {
        depot.marquer_bon(
            "E01",
            "E01-P01:c1:1:FOUR",
            EtatBon::Pret,
            "cuisine",
            h(MATIN),
        )
    };
    let (a, b, c) = tokio::join!(marquer(), marquer(), marquer());
    let reussis = [&a, &b, &c].iter().filter(|r| r.is_ok()).count();
    assert_eq!(reussis, 1, "{a:?} / {b:?} / {c:?}");
    let etats: i64 =
        sqlx::query_scalar("SELECT count(*) FROM restauration.bon_etat WHERE etat = 'PRET'")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    assert_eq!(etats, 1);
}

/// Appuis simultanés sur une borne : une seule demande.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demandes_de_table_simultanees_uniques() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur();
    depot.enroler_serveur(&srv).await.unwrap();
    let borne = depot
        .enregistrer_borne(
            &srv,
            &DemandeBorne {
                etablissement: "E01".to_owned(),
                table: "T4".to_owned(),
                libelle: "Table 4".to_owned(),
            },
            &auteur(),
            h(MATIN),
        )
        .await
        .unwrap()
        .borne;
    let depot = std::sync::Arc::new(depot);
    let mut appuis = tokio::task::JoinSet::new();
    for _ in 0..12 {
        let (depot, borne) = (std::sync::Arc::clone(&depot), borne.clone());
        appuis.spawn(async move {
            depot
                .demander_table(&borne, NatureDemandeTable::AppelServeur, h(MATIN))
                .await
                .unwrap()
                .demande_id
        });
    }
    let mut ids = appuis.join_all().await;
    ids.dedup();
    assert_eq!(ids.len(), 1, "{ids:?}");
}

/// Un verrou tenu trop longtemps rend une erreur typée au bout de cinq secondes, partout.
#[tokio::test]
async fn attente_de_verrou_bornee_et_typee() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let mut tx = proprietaire(&url).await.begin().await.unwrap();
    sqlx::query("LOCK TABLE web.site IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let debut = Instant::now();
    let r = depot.sites_web().await;
    assert!(matches!(r, Err(ErreurDepot::VerrouOccupe)), "{r:?}");
    assert!((4..15).contains(&debut.elapsed().as_secs()));
}

/// F-DOC-01 : la facturation d'un ticket prend le verrou du ticket, quelle que soit la chaîne
/// émettrice ; deux chaînes n'ont pas de verrou de tête en commun.
#[tokio::test]
async fn facturation_d_un_ticket_serialisee() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let (srv, _, _) = boutique(&depot).await;
    let quand = h("2027-03-20T09:00:00.000Z");
    let mut autre = proprietaire(&url).await.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('fiscal.facture_ticket:P-E01-P01:1', 0))",
    )
    .execute(&mut *autre)
    .await
    .unwrap();
    let r = depot.emettre_facture(&srv, &demande_ticket(1), quand).await;
    assert!(matches!(r, Err(ErreurDepot::VerrouOccupe)), "{r:?}");
    autre.rollback().await.unwrap();
    depot
        .emettre_facture(&srv, &demande_ticket(1), quand)
        .await
        .unwrap();
    assert!(
        depot
            .emettre_facture(&srv, &demande_ticket(1), quand)
            .await
            .is_err()
    );
}

/// Horloge en recul : la facture est refusée sans relire toute la chaîne (INV-INALT-09).
#[tokio::test]
async fn facture_anterieure_a_la_chaine_refusee() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let (srv, _, _) = boutique(&depot).await;
    depot
        .emettre_facture(&srv, &demande_ticket(1), h("2027-03-20T09:00:00.000Z"))
        .await
        .unwrap();
    let e = depot
        .emettre_facture(&srv, &demande_ticket(2), h("2027-03-20T08:00:00.000Z"))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("horloge"), "{e}");
}

fn perimee<T: std::fmt::Debug>(r: Result<T, ErreurDepot>, versions: (u32, u32)) {
    match r {
        Err(ErreurDepot::VersionPerimee {
            attendue, courante, ..
        }) => assert_eq!((attendue, courante), versions),
        autre => panic!("version périmée attendue : {autre:?}"),
    }
}

/// Réglages et textes d'un site : deux enregistrements partis de la même version, un seul passe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reglages_et_textes_refuses_sur_version_perimee() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = site(&depot, 5).await;
    let d = definition(6);
    let acteur = auteur();
    let ecrire = || depot.definir_site_depuis(&srv, &d, Some(1), &acteur, h(MATIN));
    let (a, b) = tokio::join!(ecrire(), ecrire());
    let (gagnant, perdant) = if a.is_ok() { (a, b) } else { (b, a) };
    assert_eq!(gagnant.unwrap().version, 2);
    perimee(perdant, (1, 2));
    perimee(
        depot
            .definir_site_depuis(&srv, &d, Some(0), &acteur, h(MATIN))
            .await,
        (0, 2),
    );
    let textes = TextesSite {
        mentions_legales: "M".to_owned(),
        conditions_vente: "C".to_owned(),
        information_allergenes: "A".to_owned(),
    };
    let ecrire = |attendue| {
        depot.definir_textes_site_depuis(&srv, "SHOP1", &textes, attendue, &acteur, h(MATIN))
    };
    assert_eq!(ecrire(Some(0)).await.unwrap(), 1);
    perimee(ecrire(Some(0)).await, (0, 1));
    assert_eq!(ecrire(Some(1)).await.unwrap(), 2);
    assert_eq!(ecrire(None).await.unwrap(), 3);
}

/// Temps de préparation : même règle, y compris pour un contenu identique au courant.
#[tokio::test]
async fn temps_de_preparation_refuses_sur_version_perimee() {
    let Some((depot, _, srv)) = crate::preparation::banc().await else {
        return;
    };
    let courante = depot
        .temps_preparation("E01")
        .await
        .unwrap()
        .map_or(0, |t| t.version);
    let p = tilo_preparation::ParametresPreparation::default();
    let r = depot
        .definir_temps_preparation_depuis(&srv, "E01", &p, Some(courante + 1), &auteur(), h(MATIN))
        .await;
    perimee(r, (courante + 1, courante));
    let t = depot
        .definir_temps_preparation_depuis(&srv, "E01", &p, Some(courante), &auteur(), h(MATIN))
        .await
        .unwrap();
    assert_eq!(t.version, courante + 1);
}

/// Catégorie du catalogue d'essai en version `n`, de code `code`.
fn categorie(n: u32, code: &str) -> VersionScellee {
    let mut v = catalogue_test().unwrap().versions[0].clone();
    let Contenu::Categorie(c) = &mut v.contenu else {
        panic!("catégorie attendue");
    };
    code.clone_into(&mut c.code);
    v.version = n;
    VersionScellee::nouvelle(v).unwrap()
}

/// TECH-CAT-04 : une proposition n'est décidée qu'une fois ; un refus simultané à l'acceptation
/// n'empêche ni ne contredit l'écriture, et rien n'est inscrit si le refus est passé avant.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn proposition_decidee_une_seule_fois() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur();
    depot.enroler_serveur(&srv).await.unwrap();
    let acteur = auteur();
    let importer = async |versions: &[VersionScellee], attendue: u32, reference: &str| {
        let attendues = [VersionAttendue {
            domaine: versions[0].version.domaine(),
            id: versions[0].version.id.clone(),
            version: attendue,
        }];
        depot
            .importer_catalogue_sous_conditions(
                &srv,
                versions,
                &acteur,
                ValidationFiscale::Validateurs(&[]),
                ConditionsImport {
                    attendues: &attendues,
                    propositions: &[reference.to_owned()],
                },
                h(MATIN),
            )
            .await
    };
    let tete = async || {
        depot
            .tete(srv.source_id())
            .await
            .unwrap()
            .unwrap()
            .dernier_seq
    };

    // Acceptation et refus simultanés : une seule décision, cohérente avec le registre.
    for tour in 0..6_u32 {
        let reference = format!("lot-{tour}");
        let avant = tete().await;
        let courante = u32::try_from(avant).unwrap();
        let lot = [categorie(courante + 1, &format!("C{tour}"))];
        let (accepte, refuse) = tokio::join!(
            importer(&lot, courante, &reference),
            depot.refuser_propositions(std::slice::from_ref(&reference), &acteur, h(MATIN))
        );
        assert_ne!(accepte.is_ok(), refuse.is_ok(), "{accepte:?} / {refuse:?}");
        let d = depot
            .decision_proposition(&reference)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d.validee, accepte.is_ok());
        assert_eq!(tete().await, avant + u64::from(accepte.is_ok()));
        assert_eq!(d.jets.is_some(), accepte.is_ok());
        let perdant = accepte.err().or(refuse.err()).unwrap();
        assert!(
            matches!(perdant, ErreurDepot::PropositionDecidee { .. }),
            "{perdant:?}"
        );
    }

    // Refusée d'abord : aucune version, aucun JET.
    depot
        .refuser_propositions(&["lot-refuse".to_owned()], &acteur, h(MATIN))
        .await
        .unwrap();
    let avant = tete().await;
    let suivante = u32::try_from(avant).unwrap() + 1;
    let lot = [categorie(suivante, "Z")];
    let r = importer(&lot, suivante - 1, "lot-refuse").await;
    assert!(
        matches!(r, Err(ErreurDepot::PropositionDecidee { .. })),
        "{r:?}"
    );
    assert_eq!(tete().await, avant);
    // Version périmée : ni versions, ni décision.
    perimee(
        importer(&lot, suivante, "lot-perime").await,
        (suivante, suivante - 1),
    );
    assert!(
        depot
            .decision_proposition("lot-perime")
            .await
            .unwrap()
            .is_none()
    );
    // Acceptée : la décision cite les JET.
    let b = importer(&lot, suivante - 1, "lot-bon").await.unwrap();
    let d = depot
        .decision_proposition("lot-bon")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        d.jets,
        Some((
            "SRV-E01".to_owned(),
            b.jet_premier.unwrap(),
            b.jet_dernier.unwrap()
        ))
    );
    assert_eq!(d.decidee_le, h(MATIN));
    // Un lot se décide en entier : une proposition déjà décidée retient les autres.
    let references = ["lot-neuf".to_owned(), "lot-bon".to_owned()];
    let r = depot
        .refuser_propositions(&references, &acteur, h(MATIN))
        .await;
    assert!(
        matches!(&r, Err(ErreurDepot::PropositionDecidee { reference, .. }) if reference == "lot-bon"),
        "{r:?}"
    );
    let neuve = depot.decision_proposition("lot-neuf").await.unwrap();
    assert!(neuve.is_none());
}
