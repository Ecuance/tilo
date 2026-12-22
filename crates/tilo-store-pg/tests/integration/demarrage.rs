// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle de démarrage (INA § 3.2 règle 3, § 3.6, § 3.8 ; I-INA-02, I-INA-04) : base neuve
//! conforme sous le rôle du service, puis chaque protection retirée est signalée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::demarrage::{
    AnomalieDemarrage, EMPREINTE_SCHEMA, RapportDemarrage, SuiteDemarrage,
};
use tilo_store_pg::{ChaineServeur, DepotPg};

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

/// Une anomalie est inscrite au JET de la chaîne serveur, une fois même si le service redémarre
/// en boucle (INA § 3.2 règle 3).
#[tokio::test]
async fn anomalie_inscrite_une_fois_au_jet() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    let mut r = depot.controler_demarrage().await.unwrap();
    r.anomalies = vec![
        AnomalieDemarrage::Tete {
            source_id: "P-E01-P03".to_owned(),
            motif: "essai".to_owned(),
        },
        AnomalieDemarrage::Parametre {
            nom: "fsync",
            attendu: "on",
            obtenu: "off".to_owned(),
        },
    ];
    let t = Horodatage::depuis_rfc3339("2027-01-04T08:00:00.000Z").unwrap();
    let inscrire = async |r| {
        depot
            .inscrire_anomalies_demarrage(&srv, r, t)
            .await
            .unwrap()
    };
    assert!(!inscrire(&r).await, "chaîne pas encore enrôlée");
    depot.enroler_serveur(&srv).await.unwrap();
    assert!(inscrire(&r).await);
    assert!(!inscrire(&r).await, "même anomalie : pas de doublon");
    assert_eq!(
        depot
            .tete(srv.source_id())
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        1
    );
    let canon: Vec<u8> =
        sqlx::query_scalar("SELECT canon FROM fiscal.enregistrement WHERE source_id = 'SRV-E01'")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    let ev = EvenementJet::depuis_canon(&canon).unwrap();
    assert_eq!(ev.code, CodeJet::AnomalieIntegrite);
    assert_eq!(ev.details["nature"].en_chaine(), Some("CONFIGURATION"));
    let detail = ev.details["detail"].en_chaine().unwrap();
    assert!(
        detail.contains("fsync") && detail.contains("P-E01-P03"),
        "{detail}"
    );
    let conforme = depot.controler_demarrage().await.unwrap();
    let conforme = RapportDemarrage {
        anomalies: Vec::new(),
        ..conforme
    };
    assert!(!inscrire(&conforme).await, "base conforme");
}
