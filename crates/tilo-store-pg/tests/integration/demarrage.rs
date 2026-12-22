// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle de démarrage (INA § 3.2 règle 3, § 3.6, § 3.8 ; I-INA-02, I-INA-04) : base neuve
//! conforme sous le rôle du service, puis chaque protection retirée est signalée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_store_pg::DepotPg;
use tilo_store_pg::demarrage::{AnomalieDemarrage, EMPREINTE_SCHEMA, SuiteDemarrage};

use crate::commun::{Poste, base_neuve, proprietaire, url_sous_role};

/// Anomalies, hors réglages de durabilité que le serveur de test coupe parfois (fsync en CI) et
/// hors rôle : le banc prend celui du service après une connexion de superutilisateur (la
/// connexion réelle est vérifiée par `ingestion::role_applicatif_moindre_privilege`).
async fn anomalies(depot: &DepotPg) -> Vec<AnomalieDemarrage> {
    let mut a = depot.controler_demarrage().await.unwrap().anomalies;
    a.retain(|a| {
        !matches!(a, AnomalieDemarrage::Role { .. })
            && !matches!(a, AnomalieDemarrage::Parametre { nom, .. }
            if ["fsync", "full_page_writes", "synchronous_commit"].contains(nom))
    });
    a
}

/// L'empreinte embarquée est celle du schéma produit par les migrations de cette version.
#[tokio::test]
async fn schema_attendu() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let r = depot.controler_demarrage().await.unwrap();
    assert_eq!(
        r.empreinte_schema.en_hex(),
        EMPREINTE_SCHEMA,
        "schéma modifié : reporter la nouvelle empreinte dans demarrage.rs"
    );
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 3);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    assert_eq!(anomalies(&depot).await, []);
}

/// Chaque protection retirée est signalée ; la description ne dépend pas de la base.
#[tokio::test]
async fn protections_retirees_signalees() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let p = proprietaire(&url).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    let executer = async |sql: &'static str| {
        sqlx::raw_sql(sql).execute(&p).await.unwrap();
    };

    executer("ALTER TABLE fiscal.signature DISABLE TRIGGER t_no_upd_del").await;
    let a = anomalies(&depot).await;
    assert!(
        a.iter()
            .any(|a| matches!(a, AnomalieDemarrage::Trigger { table, motif }
            if table == "fiscal.signature" && motif.contains("t_no_upd_del"))),
        "{a:?}"
    );
    assert!(
        a.iter()
            .any(|a| matches!(a, AnomalieDemarrage::Schema { .. }))
    );
    assert!(a.iter().all(|a| a.nature() == "SCHEMA"));
    executer("ALTER TABLE fiscal.signature ENABLE TRIGGER t_no_upd_del").await;
    assert_eq!(anomalies(&depot).await, []);

    // Partition ajoutée à la main, sans son trigger TRUNCATE.
    executer(
        "CREATE TABLE fiscal.enregistrement_oubliee PARTITION OF fiscal.enregistrement_transaction \
         FOR VALUES FROM ('2090-01-01') TO ('2090-02-01')",
    )
    .await;
    let a = anomalies(&depot).await;
    assert!(
        a.iter()
            .any(|a| matches!(a, AnomalieDemarrage::Trigger { table, motif }
            if table == "fiscal.enregistrement_oubliee" && motif.contains("TRUNCATE"))),
        "{a:?}"
    );
    executer("DROP TABLE fiscal.enregistrement_oubliee").await;

    executer("GRANT UPDATE ON fiscal.enregistrement TO caisse_app").await;
    let a = anomalies(&depot).await;
    assert!(
        a.contains(&AnomalieDemarrage::Droit {
            table: "fiscal.enregistrement".to_owned(),
            privilege: "UPDATE".to_owned()
        }),
        "{a:?}"
    );
    executer("REVOKE UPDATE ON fiscal.enregistrement FROM caisse_app").await;

    // Fin de chaîne effacée par un administrateur : le registre monotone la dénonce.
    executer(
        "SET session_replication_role = replica; \
         DELETE FROM fiscal.chaine_index WHERE seq = 2; \
         SET session_replication_role = origin;",
    )
    .await;
    let a = anomalies(&depot).await;
    assert!(!a.is_empty());
    assert!(
        a.iter()
            .all(|a| matches!(a, AnomalieDemarrage::Tete { source_id, .. }
        if source_id == "P-E01-P03")),
        "{a:?}"
    );
    assert_eq!(a[0].nature(), "INVARIANT");
}

/// Rôle propriétaire ou réglage de session dangereux : refus de démarrer.
#[tokio::test]
async fn configuration_dangereuse_refusee() {
    let Some((_, url)) = base_neuve().await else {
        return;
    };
    let r = DepotPg::connecter(&url)
        .await
        .unwrap()
        .controler_demarrage()
        .await
        .unwrap();
    assert!(
        r.anomalies
            .iter()
            .any(|a| matches!(a, AnomalieDemarrage::Role { .. })),
        "{r:?}"
    );
    assert_eq!(r.suite(), Some(SuiteDemarrage::RefuserDemarrage));

    let url = format!(
        "{}&options[synchronous_commit]=off",
        url_sous_role(&url, "caisse_app")
    );
    let r = DepotPg::connecter(&url)
        .await
        .unwrap()
        .controler_demarrage()
        .await
        .unwrap();
    assert!(
        r.anomalies.contains(&AnomalieDemarrage::Parametre {
            nom: "synchronous_commit",
            attendu: "on",
            obtenu: "off".to_owned()
        }),
        "{r:?}"
    );
    assert_eq!(r.suite(), Some(SuiteDemarrage::RefuserDemarrage));
}
