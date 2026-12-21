// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bout en bout poste ↔ serveur réel sur PostgreSQL, en mTLS : accusés signés et indexés,
//! renvoi idempotent (accusé d'origine), trou et fork inscrits au JET serveur, blocage de la
//! source (MS § 7.2-7.3). Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "commun_sync/mod.rs"]
mod commun;

use std::sync::Arc;

use commun::*;
use sqlx::Row as _;
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::jet::EvenementJet;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement, ResultatLot};
use tilo_sync::{ErreurSync, FileEnvoi, FileMemoire};

const POSTE: &str = "P-E01-P03";

async fn base_neuve() -> Option<(DepotPg, sqlx::PgPool)> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_sync_{}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url_test = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url_test).await.unwrap();
    depot.migrer().await.unwrap();
    drop(cluster);
    let pool = sqlx::PgPool::connect(&url_test).await.unwrap();
    Some((depot, pool))
}

async fn codes_jet(pool: &sqlx::PgPool) -> Vec<String> {
    let lignes = sqlx::query(
        "SELECT canon FROM fiscal.enregistrement WHERE source_id = $1 AND type_enr = 'JET' \
         ORDER BY seq",
    )
    .bind(SERVEUR)
    .fetch_all(pool)
    .await
    .unwrap();
    lignes
        .iter()
        .map(|l| {
            let canon: Vec<u8> = l.get("canon");
            EvenementJet::depuis_canon(&canon)
                .unwrap()
                .code
                .nom()
                .to_owned()
        })
        .collect()
}

async fn compter(pool: &sqlx::PgPool, requete: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(requete.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn synchronisation_bout_en_bout_postgresql() {
    let Some((depot, pool)) = base_neuve().await else {
        return;
    };
    let pki = Pki::nouvelle();
    let cles = ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let serveur = ChaineServeur::nouvelle(
        cles.id.clone(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        cles.pq,
        cles.cl,
        version(),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    depot.enroler_serveur(&serveur).await.unwrap(); // idempotent

    let mut poste = Poste::nouveau(
        POSTE,
        tilo_fiscal::hachage::Empreinte512::depuis_octets([0; 64]),
    );
    let genese = depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: poste.source.clone(),
            libelle: "Caisse 3".to_owned(),
            spki_pq: tilo_fiscal::signature::Signataire::spki_der(&poste.pq).to_vec(),
            spki_cl: tilo_fiscal::signature::Signataire::spki_der(&poste.cl).to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    poste.etat = EtatChaine::depuis_genese(poste.source.clone(), genese);

    let depot = Arc::new(depot);
    let serveur = Arc::new(serveur);
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: depot.clone(),
        serveur: serveur.clone(),
        exiger_mtls: true,
    });
    let (e, addr) = ecouteur().await;
    let _srv = demarrer(e, pki.config_serveur(), routeur);
    let client = client(&pki, POSTE, addr, trousseau.clone());

    // 1. Sept ventes, trois lots, trois accusés signés vérifiés par le poste.
    let file = FileMemoire::nouvelle(poste.source.clone());
    poste.vendre(&file, 7);
    let bilan = client.synchroniser(&file).await.unwrap();
    assert_eq!((bilan.lots, bilan.seq_a), (3, Some(7)));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM fiscal.accuse_lot").await,
        3
    );
    let srv = SourceId::nouveau(SERVEUR).unwrap();
    assert_eq!(depot.tete(&srv).await.unwrap().unwrap().dernier_seq, 3);

    // 2. Renvoi complet (accusés perdus) : idempotent, accusés d'origine, rien d'ajouté.
    let copie = FileMemoire::nouvelle(poste.source.clone());
    for enr in file.enregistrements_depuis(1, 100).unwrap() {
        copie.ajouter(enr).unwrap();
    }
    client.synchroniser(&copie).await.unwrap();
    let hashes =
        |f: &FileMemoire| -> Vec<_> { f.accuses().unwrap().iter().map(|(e, _)| e.hash).collect() };
    assert_eq!(hashes(&copie), hashes(&file));
    assert_eq!(depot.tete(&srv).await.unwrap().unwrap().dernier_seq, 3);

    // 3. Trou (lot qui commence après l'attendu) : 409 et JET TROU_DETECTE.
    poste.vendre(&file, 3);
    let suite = file.enregistrements_depuis(9, 10).unwrap();
    let issue = depot
        .ingerer_lot_contresigne(
            &poste.source,
            &suite,
            b"{}",
            &serveur,
            Horodatage::depuis_ms_unix(1_800_000_000_000).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(issue.resultat, ResultatLot::Trou { attendu: 8 });
    assert_eq!(codes_jet(&pool).await, ["TROU_DETECTE"]);
    client.synchroniser(&file).await.unwrap();
    assert_eq!(file.dernier_acquitte().unwrap(), 10);

    // 4. Fork : même seq, autre contenu (mêmes clés) → 422, quarantaine, JET, blocage → 423.
    let divergente = FileMemoire::nouvelle(poste.source.clone());
    let mut etat = EtatChaine::depuis_genese(poste.source.clone(), genese);
    poste.vendre_sur(&mut etat, &divergente, 2, 99);
    let erreur = client.synchroniser(&divergente).await.unwrap_err();
    assert!(
        matches!(&erreur, ErreurSync::LotRefuse { code, seq: Some(1), .. } if code == "FORK"),
        "{erreur:?}"
    );
    assert_eq!(
        codes_jet(&pool).await,
        ["TROU_DETECTE", "FORK_DETECTE", "SOURCE_BLOQUEE"]
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM fiscal.quarantaine").await,
        1
    );
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM fiscal.blocage_source").await,
        1
    );
    assert!(depot.tete(&poste.source).await.unwrap().unwrap().bloquee);
    poste.vendre(&file, 1);
    let erreur = client.synchroniser(&file).await.unwrap_err();
    assert!(matches!(erreur, ErreurSync::SourceBloquee), "{erreur:?}");

    // 5. Chaîne serveur : 4 accusés (lots 1-3, 7-8... selon découpage) + 3 JET, toujours
    //    contiguë (triggers) ; la tête de la chaîne bloquée n'a pas bougé.
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        10
    );
    let n_srv: i64 = compter(
        &pool,
        "SELECT count(*) FROM fiscal.chaine_index WHERE source_id = 'SRV-E01'",
    )
    .await;
    let n_accuses = compter(&pool, "SELECT count(*) FROM fiscal.accuse_lot").await;
    assert_eq!(n_srv, n_accuses + 3);
}
