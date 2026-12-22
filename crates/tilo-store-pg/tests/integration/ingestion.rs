// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ingestion des lots sur PostgreSQL réel (MS § 7.2, § 7.3 ; ADR 0002 ; LEG-INALT-01 à 03).
//! Ignorés sans TILO_TEST_DATABASE_URL (URL d'un rôle autorisé à créer des bases).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::Arc;

use commun::ticket_reel::ticket_date;
use commun::{Poste, base_neuve, proprietaire, ticket};
use sqlx::Row;
use tilo_fiscal::numerotation::SourceId;
use tilo_store_pg::ResultatLot;
use tilo_store_pg::demarrage::AnomalieDemarrage;

fn accepte(r: &ResultatLot) -> (u64, u64, bool) {
    match r {
        ResultatLot::Accepte {
            de_seq,
            a_seq,
            idempotent,
            ..
        } => (*de_seq, *a_seq, *idempotent),
        autre => panic!("attendu Accepte, obtenu {autre:?}"),
    }
}

async fn nb_quarantaine(depot: &tilo_store_pg::DepotPg) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM fiscal.quarantaine")
        .fetch_one(depot.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn lot_accepte_puis_idempotent_puis_recouvrement() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let tete0 = depot.tete(&poste.source).await.unwrap().unwrap();
    assert_eq!(tete0.dernier_seq, 0);

    let lot = poste.tickets(&mut etat, 1, 5);
    let r = depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    assert_eq!(accepte(&r), (1, 5, false));
    let tete = depot.tete(&poste.source).await.unwrap().unwrap();
    assert_eq!(tete.dernier_seq, 5);
    assert_eq!(tete.dernier_hash, lot[4].hash);

    // Renvoi à l'identique : sans effet (MS § 7.3).
    let r = depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    assert_eq!(accepte(&r), (1, 5, true));

    // Recouvrement partiel : 4..7, seuls 6 et 7 sont ajoutés.
    let suite = poste.tickets(&mut etat, 6, 7);
    let mut recouvrant = lot[3..].to_vec();
    recouvrant.extend(suite);
    let r = depot
        .ingerer_lot(&poste.source, &recouvrant, b"{}")
        .await
        .unwrap();
    assert_eq!(accepte(&r), (4, 7, false));
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        7
    );

    // Partition mensuelle dérivée de la date métier du canon, signatures stockées.
    let ligne =
        sqlx::query("SELECT count(*) AS n, min(mois)::text AS mois FROM fiscal.enregistrement")
            .fetch_one(depot.pool())
            .await
            .unwrap();
    assert_eq!(ligne.get::<i64, _>("n"), 7);
    assert_eq!(ligne.get::<String, _>("mois"), "2027-01-01");
    let nb_sig: i64 = sqlx::query_scalar("SELECT count(*) FROM fiscal.signature")
        .fetch_one(depot.pool())
        .await
        .unwrap();
    assert_eq!(nb_sig, 14);
}

#[tokio::test]
async fn trou_refuse_sans_rien_ecrire() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 4);
    let r = depot
        .ingerer_lot(&poste.source, &lot[2..], b"{}")
        .await
        .unwrap();
    assert_eq!(r, ResultatLot::Trou { attendu: 1 });
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        0
    );
}

#[tokio::test]
async fn fork_et_falsification_en_quarantaine() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let etat0 = poste.enroler(&depot).await;
    let mut etat = etat0.clone();
    let lot = poste.tickets(&mut etat, 1, 3);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();

    // Fork : autre contenu signé pour les mêmes seq.
    let mut autre = etat0.clone();
    let mut divergent = vec![poste.sceller(&mut autre, ticket(&poste.source, 100))];
    divergent.extend(poste.tickets(&mut autre, 2, 3));
    let r = depot
        .ingerer_lot(&poste.source, &divergent, b"fork")
        .await
        .unwrap();
    assert_eq!(r, ResultatLot::Fork { seq: 1 });

    // Canon altéré après signature : INV-INALT-01.
    let mut suite = poste.tickets(&mut etat, 4, 4);
    let dernier = suite[0].canon.len() - 3;
    suite[0].canon[dernier] ^= 0x01;
    let r = depot
        .ingerer_lot(&poste.source, &suite, b"altere")
        .await
        .unwrap();
    assert!(
        matches!(r, ResultatLot::Invalide { seq: Some(4), .. }),
        "{r:?}"
    );

    // Signature classique retirée : une seule signature est refusée (ADR 0001 règle 1).
    // L'état local a avancé sur le ticket altéré : on repart de la tête serveur (seq 3).
    let mut etat2 = etat0.clone();
    for enr in &lot {
        etat2.avancer(enr, &poste.politique).unwrap();
    }
    let mut seul = poste.tickets(&mut etat2, 4, 4);
    seul[0].signatures.retain(|s| s.alg_id.est_post_quantique());
    let r = depot
        .ingerer_lot(&poste.source, &seul, b"seul")
        .await
        .unwrap();
    match r {
        ResultatLot::Invalide { motif, .. } => assert!(
            motif.contains("ECDSA") || motif.contains("manquante"),
            "{motif}"
        ),
        autre => panic!("{autre:?}"),
    }

    assert_eq!(nb_quarantaine(&depot).await, 3);
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        3
    );
}

// TECH-MULTI-01 : clés propres à chaque source.
#[tokio::test]
async fn cle_d_une_autre_source_refusee() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let p3 = Poste::nouveau("P-E01-P03");
    let p4 = Poste::nouveau("P-E01-P04");
    p3.enroler(&depot).await;
    let etat4 = p4.enroler(&depot).await;
    // P04 signe avec les clés de P03 : rejet (clé non autorisée pour la source).
    let signataires: [&dyn tilo_fiscal::signature::Signataire; 2] = [&p3.pq, &p3.cl];
    let enr = etat4
        .sceller(
            tilo_fiscal::numerotation::TypeEnr::TICKET,
            ticket(&p4.source, 1),
            &p4.politique,
            &signataires,
        )
        .unwrap();
    let lot = vec![enr];
    let r = depot.ingerer_lot(&p4.source, &lot, b"{}").await.unwrap();
    assert!(matches!(r, ResultatLot::Invalide { .. }), "{r:?}");
}

#[tokio::test]
async fn source_inconnue() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P09");
    let mut etat = tilo_fiscal::chaine::EtatChaine::depuis_genese(
        poste.source.clone(),
        tilo_fiscal::hachage::Empreinte512::depuis_octets([0; 64]),
    );
    let lot = poste.tickets(&mut etat, 1, 1);
    let r = depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    assert_eq!(r, ResultatLot::SourceInconnue);
    assert!(
        depot
            .tete(&SourceId::nouveau("P-E01-P09").unwrap())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn ingestions_concurrentes_du_meme_lot() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let depot = Arc::new(depot);
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = Arc::new(poste.tickets(&mut etat, 1, 3));
    let taches: Vec<_> = (0..4)
        .map(|_| {
            let (depot, lot, source) = (depot.clone(), lot.clone(), poste.source.clone());
            tokio::spawn(async move { depot.ingerer_lot(&source, &lot, b"{}").await.unwrap() })
        })
        .collect();
    let mut nouveaux = 0;
    for t in taches {
        let (_, a, idempotent) = accepte(&t.await.unwrap());
        assert_eq!(a, 3);
        if !idempotent {
            nouveaux += 1;
        }
    }
    assert_eq!(
        nouveaux, 1,
        "un seul ajout effectif (verrou de tête, ADR 0002)"
    );
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        3
    );
}

// TECH-STO-01 : ajout seul imposé par la base du serveur.
#[tokio::test]
async fn base_refuse_modification_suppression_et_trou() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    let pool = &proprio;
    // LEG-INALT-01 : UPDATE, DELETE, TRUNCATE refusés même pour le propriétaire.
    for sql in [
        "UPDATE fiscal.enregistrement SET canon = '\\x00' WHERE seq = 1",
        "DELETE FROM fiscal.signature WHERE seq = 2",
        "UPDATE fiscal.chaine_index SET hash = hash WHERE seq = 1",
        "DELETE FROM fiscal.source",
        "TRUNCATE fiscal.chaine_index CASCADE",
        "TRUNCATE fiscal.enregistrement",
        "UPDATE fiscal.tete_chaine SET dernier_seq = 0",
        "DELETE FROM fiscal.tete_compteur",
    ] {
        let r = sqlx::query(sql).execute(pool).await;
        assert!(r.is_err(), "doit être refusé : {sql}");
    }
    // INV-INALT-02 : insertion directe avec un trou refusée par le trigger de contiguïté.
    let r = sqlx::query(
        "INSERT INTO fiscal.chaine_index (source_id, seq, type_enr, num_doc, prev_hash, hash) \
         VALUES ('P-E01-P03', 5, 'TICKET', 5, decode(repeat('00', 64), 'hex'), \
         decode(repeat('11', 64), 'hex'))",
    )
    .execute(pool)
    .await;
    assert!(r.is_err(), "trou accepté par la base");
    // Aucune trace des tentatives : la tête n'a pas bougé.
    let tete = depot.tete(&poste.source).await.unwrap().unwrap();
    assert_eq!(tete.dernier_seq, 2);
    assert_eq!(tete.dernier_hash, lot[1].hash);
}

// TECH-STO-01 : le rôle applicatif ne peut ni modifier, ni supprimer, ni retirer un trigger.
#[tokio::test]
async fn role_applicatif_moindre_privilege() {
    let Some((_, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    // Rôle de cluster : LOGIN donné ici pour le test seulement (sql/roles-admin.sql en réel).
    // Sous verrou de cluster : un autre processus de test peut migrer ou modifier le rôle en même
    // temps (« tuple concurrently updated » observé, docs/dev/productivite.md).
    let cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    sqlx::query("ALTER ROLE caisse_app LOGIN PASSWORD 'tilo_test_app'")
        .execute(&proprio)
        .await
        .unwrap();
    drop(cluster);
    let (prefixe, reste) = url.split_once("://").unwrap();
    let (_, hote_base) = reste.split_once('@').unwrap();
    let url_app = format!("{prefixe}://caisse_app:tilo_test_app@{hote_base}");
    let app = tilo_store_pg::DepotPg::connecter(&url_app).await.unwrap();
    // Connecté comme en production, le service n'a rien de trop (INA § 3.2 règle 1).
    let controle = app.controler_demarrage().await.unwrap();
    assert!(
        controle
            .anomalies
            .iter()
            .all(|a| matches!(a, AnomalieDemarrage::Parametre { .. })),
        "{controle:?}"
    );

    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&app).await;
    let r = app
        .ingerer_lot(&poste.source, &poste.tickets(&mut etat, 1, 2), b"{}")
        .await
        .unwrap();
    assert_eq!(accepte(&r), (1, 2, false));
    // Quarantaine accessible au rôle applicatif (enregistrement altéré).
    let mut altere = poste.tickets(&mut etat, 3, 3);
    altere[0].canon[5] ^= 0x01;
    let r = app
        .ingerer_lot(&poste.source, &altere, b"altere")
        .await
        .unwrap();
    assert!(matches!(r, ResultatLot::Invalide { .. }), "{r:?}");
    // Aucun droit de modification, ni sur les registres ni sur les têtes (I-INA-02).
    for sql in [
        "UPDATE fiscal.enregistrement SET canon = canon",
        "DELETE FROM fiscal.quarantaine",
        "UPDATE fiscal.tete_chaine SET bloquee = true",
        "INSERT INTO fiscal.tete_compteur VALUES ('P-E01-P03', 'X', 0, NULL)",
        "CREATE TABLE fiscal.pirate (x int)",
        "DROP TRIGGER t_no_upd_del ON fiscal.signature",
    ] {
        let r = sqlx::query(sql).execute(app.pool()).await;
        assert!(r.is_err(), "doit être refusé au rôle applicatif : {sql}");
    }
}

#[tokio::test]
async fn reprise_apres_redemarrage_du_serveur() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    depot
        .ingerer_lot(&poste.source, &poste.tickets(&mut etat, 1, 3), b"{}")
        .await
        .unwrap();
    drop(depot);
    // Nouveau dépôt : l'état de chaîne est reconstruit depuis les registres.
    let depot = tilo_store_pg::DepotPg::connecter(&url).await.unwrap();
    let r = depot
        .ingerer_lot(&poste.source, &poste.tickets(&mut etat, 4, 6), b"{}")
        .await
        .unwrap();
    assert_eq!(accepte(&r), (4, 6, false));
}

/// INV-INALT-09, TECH-HORO-01 : un lot dont les horodatages reculent dans la chaîne de la source
/// (au-delà de la tolérance de la politique, 120 s), par rapport au lot précédent ou à
/// l'intérieur du lot, est rejeté sans rien écrire, mis en quarantaine et inscrit au JET serveur
/// (`ANOMALIE_INTEGRITE`, invariant INV-INALT-09).
#[tokio::test]
async fn horodatage_recule_rejete_et_inscrit_au_jet() {
    use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
    use tilo_fiscal::numerotation::Siren;
    use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
    use tilo_fiscal::temps::Horodatage;
    use tilo_store_pg::ChaineServeur;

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
    depot.enroler_serveur(&srv).await.unwrap();
    let recu = Horodatage::depuis_rfc3339("2027-01-15T12:00:00.000Z").unwrap();
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;

    let lot1 = vec![
        poste.sceller(
            &mut etat,
            ticket_date(&poste.source, 1, "2027-01-15T10:00:00.000Z"),
        ),
        poste.sceller(
            &mut etat,
            ticket_date(&poste.source, 2, "2027-01-15T10:05:00.000Z"),
        ),
    ];
    let issue = depot
        .ingerer_lot_contresigne(&poste.source, &lot1, b"{}", &srv, recu)
        .await
        .unwrap();
    assert_eq!(accepte(&issue.resultat), (1, 2, false));

    // Recul d'une minute : dans la tolérance, accepté.
    let lot2 = vec![poste.sceller(
        &mut etat,
        ticket_date(&poste.source, 3, "2027-01-15T10:04:00.000Z"),
    )];
    let issue = depot
        .ingerer_lot_contresigne(&poste.source, &lot2, b"{}", &srv, recu)
        .await
        .unwrap();
    assert_eq!(accepte(&issue.resultat), (3, 3, false));

    // Recul d'une heure par rapport au dernier enregistrement accepté : rejeté.
    let mut etat_bis = etat.clone();
    let lot3 = vec![poste.sceller(
        &mut etat_bis,
        ticket_date(&poste.source, 4, "2027-01-15T09:04:00.000Z"),
    )];
    let issue = depot
        .ingerer_lot_contresigne(&poste.source, &lot3, b"{\"lot\":3}", &srv, recu)
        .await
        .unwrap();
    match &issue.resultat {
        ResultatLot::Invalide { seq, invariant, .. } => {
            assert_eq!(*seq, Some(4));
            assert_eq!(*invariant, "INV-INALT-09");
        }
        autre => panic!("attendu Invalide, obtenu {autre:?}"),
    }
    assert!(issue.accuse.is_none());

    // Recul à l'intérieur d'un lot : rejeté aussi, rien n'est écrit.
    let lot4 = vec![
        poste.sceller(
            &mut etat,
            ticket_date(&poste.source, 4, "2027-01-15T10:30:00.000Z"),
        ),
        poste.sceller(
            &mut etat,
            ticket_date(&poste.source, 5, "2027-01-15T10:00:00.000Z"),
        ),
    ];
    let issue = depot
        .ingerer_lot_contresigne(&poste.source, &lot4, b"{\"lot\":4}", &srv, recu)
        .await
        .unwrap();
    assert!(
        matches!(
            &issue.resultat,
            ResultatLot::Invalide {
                seq: Some(5),
                invariant: "INV-INALT-09",
                ..
            }
        ),
        "{:?}",
        issue.resultat
    );
    assert_eq!(
        depot
            .tete(&poste.source)
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        3
    );
    assert_eq!(nb_quarantaine(&depot).await, 2);

    // Deux ANOMALIE_INTEGRITE (INV-INALT-09) dans la chaîne serveur.
    let mut anomalies = 0;
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement("SRV-E01", seq).await.unwrap() {
        if let Ok(ev) = EvenementJet::depuis_canon(&enr.canon)
            && ev.code == CodeJet::AnomalieIntegrite
        {
            assert_eq!(
                ev.details.get("invariant_id").and_then(|v| v.en_chaine()),
                Some("INV-INALT-09")
            );
            anomalies += 1;
        }
        seq += 1;
    }
    assert_eq!(anomalies, 2);
}
