// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! API HTTP de bout en bout sur PostgreSQL réel (MS § 7.2). Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt as _;
use tilo_api_types::{AccuseDto, LotDto, RefusDto, TeteDto};
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tower::ServiceExt as _;

/// Ticket d'essai réel (l'ingestion refuse un canon factice).
#[path = "../../../../crates/tilo-store-pg/tests/commun/ticket_reel.rs"]
mod ticket_reel;

async fn base_neuve() -> Option<DepotPg> {
    let url = std::env::var("TILO_TEST_DATABASE_URL").ok()?;
    let nom = format!("tilo_srv_{}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

async fn appel(app: &axum::Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let rep = app.clone().oneshot(req).await.unwrap();
    let statut = rep.status();
    (
        statut,
        rep.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}

fn post(uri: &str, corps: &LotDto) -> Request<Body> {
    Request::post(uri)
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(corps).unwrap()))
        .unwrap()
}

#[tokio::test]
async fn synchronisation_de_bout_en_bout() {
    let Some(depot) = base_neuve().await else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test ignoré");
        return;
    };
    let source = SourceId::nouveau("P-E01-P03").unwrap();
    let pq = SignataireMlDsa87::generer().unwrap();
    let cl = SignataireEcdsaP384::generer().unwrap();
    let genese = depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: source.clone(),
            libelle: "Caisse 3".to_owned(),
            spki_pq: pq.spki_der().to_vec(),
            spki_cl: cl.spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    let serveur = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    // Sans TLS (oneshot) : identité mTLS non exigée ; le mTLS est testé dans tilo-sync.
    let app = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: Arc::new(depot),
        serveur: Arc::new(serveur),
        exiger_mtls: false,
    });

    let politique = PolitiqueVerification::pol_fr_2027_1();
    let signataires: [&dyn Signataire; 2] = [&pq, &cl];
    let mut etat = EtatChaine::depuis_genese(source.clone(), genese);
    let mut enrs = Vec::new();
    for n in 1..=4 {
        let canon = ticket_reel::ticket(&source, n);
        let enr = etat
            .sceller(TypeEnr::TICKET, canon, &politique, &signataires)
            .unwrap();
        etat.avancer(&enr, &politique).unwrap();
        enrs.push(enr);
    }

    let (s, _) = appel(&app, Request::get("/sante").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);

    let uri = "/v1/sources/P-E01-P03/lots";
    // Trou : 409 avec le seq attendu.
    let (s, corps) = appel(&app, post(uri, &LotDto::depuis_enregistrements(&enrs[1..]))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let refus: RefusDto = serde_json::from_slice(&corps).unwrap();
    assert_eq!((refus.code.as_str(), refus.attendu_seq), ("TROU", Some(1)));

    // Lot complet : 200.
    let (s, corps) = appel(&app, post(uri, &LotDto::depuis_enregistrements(&enrs))).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&corps));
    let accuse: AccuseDto = serde_json::from_slice(&corps).unwrap();
    assert_eq!(
        (accuse.de_seq, accuse.a_seq, accuse.idempotent),
        (1, 4, false)
    );
    assert_eq!(accuse.accuse.entete.source_id, "SRV-E01");
    assert_eq!(accuse.accuse.entete.type_enr, "ACCUSE_RECEPTION");
    assert_eq!(accuse.accuse.signatures.len(), 2);

    // Tête.
    let (s, corps) = appel(
        &app,
        Request::get("/v1/sources/P-E01-P03/tete")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let tete: TeteDto = serde_json::from_slice(&corps).unwrap();
    assert_eq!(tete.dernier_seq, 4);
    assert_eq!(tete.dernier_hash, enrs[3].hash.en_hex());

    // Lot dans l'URL d'une autre source : 422 sans toucher à la base.
    let (s, _) = appel(
        &app,
        post(
            "/v1/sources/P-E01-P04/lots",
            &LotDto::depuis_enregistrements(&enrs),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Source inconnue : 404 ; JSON invalide : 400.
    let (s, _) = appel(
        &app,
        Request::get("/v1/sources/P-E01-P09/tete")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = appel(
        &app,
        Request::post(uri).body(Body::from("{pas du json")).unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Routes d'établissement : poste enrôlé et non bloqué exigé (MS § 7.2 étape 1).
    let commandes = "/v1/etablissements/E01/commandes-table";
    let referentiel = "/v1/etablissements/E01/referentiel/tete";
    assert_eq!(statut(&app, commandes, "P-E01-P03").await, StatusCode::OK);
    // Aucun jeu publié : 404 métier, l'accès est accordé (chaîne de formation comprise).
    for id in ["P-E01-P03", "F-E01-P03"] {
        assert_eq!(statut(&app, referentiel, id).await, StatusCode::NOT_FOUND);
    }
    // Certificat valide d'un poste jamais enrôlé.
    for uri in [commandes, referentiel] {
        assert_eq!(statut(&app, uri, "P-E01-P04").await, StatusCode::FORBIDDEN);
    }
    // Fork : source bloquée ; seule sa tête reste lisible, pour son diagnostic.
    let autre = EtatChaine::depuis_genese(source.clone(), genese)
        .sceller(
            TypeEnr::TICKET,
            ticket_reel::ticket(&source, 99),
            &politique,
            &signataires,
        )
        .unwrap();
    let (s, _) = appel(&app, post(uri, &LotDto::depuis_enregistrements(&[autre]))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    for uri in [commandes, referentiel] {
        assert_eq!(statut(&app, uri, "P-E01-P03").await, StatusCode::LOCKED);
    }
    assert_eq!(
        statut(&app, referentiel, "F-E01-P03").await,
        StatusCode::LOCKED
    );
    let tete = "/v1/sources/P-E01-P03/tete";
    assert_eq!(statut(&app, tete, "P-E01-P03").await, StatusCode::OK);
}

/// Statut d'un GET émis avec l'identité mTLS `id`.
async fn statut(app: &axum::Router, uri: &str, id: &str) -> StatusCode {
    let mut req = Request::get(uri).body(Body::empty()).unwrap();
    req.extensions_mut()
        .insert(tilo_serveur::IdentiteClient(SourceId::nouveau(id).unwrap()));
    appel(app, req).await.0
}
