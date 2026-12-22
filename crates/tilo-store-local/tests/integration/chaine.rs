// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Allocation sans trou, concurrence, reprise après crash, triggers d'ajout seul, base altérée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::Arc;
use std::time::Duration;

use commun::{Banc, canon, meta};
use rusqlite::params;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::numerotation::{Seq, TypeEnr};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::trousseau::CleVerification;
use tilo_store_local::{Alteration, ErreurStoreLocal, OptionsOuverture, StoreLocal};

const SOURCE: &str = "P-E01-P03";

fn seqs(store: &StoreLocal, banc: &Banc) -> Vec<u64> {
    store
        .lire_chaine(&banc.source, Seq::PREMIER, usize::MAX)
        .unwrap()
        .iter()
        .map(|e| e.en_tete.seq.get())
        .collect()
}

#[test]
fn allocation_sequentielle_et_relecture() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    for n in 1..=5 {
        let e = banc.ajouter(&mut store, n);
        assert_eq!(e.en_tete.seq.get(), u64::try_from(n).unwrap());
        assert_eq!(e.en_tete.num_doc.get(), u64::try_from(n).unwrap());
    }
    let jet_like = store
        .ajouter_canon(
            &banc.source,
            TypeEnr::IMPRESSION,
            tilo_fiscal::canon::encoder(&tilo_fiscal::canon::ValeurCanonique::objet([
                (
                    "t",
                    tilo_fiscal::canon::ValeurCanonique::chaine("IMPRESSION"),
                ),
                ("v", tilo_fiscal::canon::ValeurCanonique::Entier(1)),
            ]))
            .unwrap(),
            &meta(),
            &banc.politique,
            &banc.signataires(),
        )
        .unwrap();
    // INV-02 : num_doc par type, seq par source.
    assert_eq!(jet_like.en_tete.seq.get(), 6);
    assert_eq!(jet_like.en_tete.num_doc.get(), 1);
    let relus = store.lire_chaine(&banc.source, Seq::PREMIER, 100).unwrap();
    assert_eq!(relus.len(), 6);
    assert_eq!(relus[5], jet_like);
    assert_eq!(relus[0].signatures.len(), 2);
    assert_eq!(
        store
            .lire_metadonnees(&banc.source, Seq::PREMIER)
            .unwrap()
            .unwrap(),
        meta()
    );
    drop(store);
    // Reconstruction de la tête au démarrage.
    let store = banc.ouvrir().unwrap();
    let etat = store.etat_chaine(&banc.source).unwrap();
    assert_eq!(etat.tete().unwrap().0.get(), 6);
    assert_eq!(etat.tete().unwrap().1, jet_like.hash);
    let rapports = store.verifier_integrite().unwrap();
    assert!(rapports.iter().all(|r| r.est_valide()));
}

#[test]
fn allocation_concurrente_sans_trou_ni_doublon() {
    let banc = Arc::new(Banc::nouveau(SOURCE));
    {
        let mut store = banc.ouvrir_partage();
        store.enroler_source(&banc.enrolement()).unwrap();
    }
    let fils: Vec<_> = (0..4)
        .map(|t| {
            let banc = Arc::clone(&banc);
            std::thread::spawn(move || {
                let mut store = banc.ouvrir_partage();
                (0..15)
                    .map(|i| banc.ajouter(&mut store, t * 100 + i).en_tete.seq.get())
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut tous: Vec<u64> = fils.into_iter().flat_map(|f| f.join().unwrap()).collect();
    tous.sort_unstable();
    assert_eq!(tous, (1..=60).collect::<Vec<u64>>());
    let store = banc.ouvrir_partage();
    assert_eq!(seqs(&store, &banc), (1..=60).collect::<Vec<u64>>());
    let rapports = store.verifier_integrite().unwrap();
    assert_eq!(rapports[0].nb_enregistrements, 60);
}

#[test]
fn verrou_exclusif_refuse_une_seconde_ouverture() {
    let banc = Banc::nouveau(SOURCE);
    let _store = banc.ouvrir_enrole();
    let second = StoreLocal::ouvrir(
        &banc.chemin,
        Mode::Reel,
        OptionsOuverture {
            attente_verrou: Duration::from_millis(100),
            ..OptionsOuverture::default()
        },
    );
    assert!(matches!(second, Err(ErreurStoreLocal::Sql(_))));
}

#[test]
fn echec_en_cours_de_transaction_ne_consomme_aucun_numero() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    // Échec du scellement demandé par l'appelant.
    let r = store.sceller_et_ajouter(&banc.source, &meta(), |_| {
        Err::<tilo_fiscal::chaine::EnregistrementScelle, _>(std::io::Error::other("TPM absent"))
    });
    assert!(matches!(r, Err(ErreurStoreLocal::Scellement(_))));
    // Échec après l'insertion de l'enregistrement : signature d'une clé non enrôlée (clé
    // étrangère) → toute la transaction est annulée.
    let pq2 = SignataireMlDsa87::generer().unwrap();
    let cl2 = SignataireEcdsaP384::generer().unwrap();
    let autres: [&dyn Signataire; 2] = [&pq2, &cl2];
    let r = store.ajouter_canon(
        &banc.source,
        TypeEnr::TICKET,
        canon(2),
        &meta(),
        &banc.politique,
        &autres,
    );
    assert!(matches!(r, Err(ErreurStoreLocal::Sql(_))), "{r:?}");
    let e = banc.ajouter(&mut store, 2);
    assert_eq!(e.en_tete.seq.get(), 2);
    assert_eq!(e.en_tete.num_doc.get(), 2);
    assert_eq!(seqs(&store, &banc), vec![1, 2]);
}

// TECH-STO-06 : une transaction interrompue ne laisse ni enregistrement ni trou.
#[test]
fn crash_simule_transaction_interrompue_sans_trou() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    banc.ajouter(&mut store, 2);
    let etat = store.etat_chaine(&banc.source).unwrap();
    drop(store);
    // Un processus prend le verrou, scelle et insère la position 3, puis meurt avant COMMIT.
    let scelle = etat
        .sceller(
            TypeEnr::TICKET,
            canon(3),
            &banc.politique,
            &banc.signataires(),
        )
        .unwrap();
    {
        let conn = banc.brute();
        conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        conn.execute(
            "INSERT INTO enregistrement (source_id, seq, type_enr, num_doc, hash_alg, canon_v, \
             politique_id, prev_hash, prev_type_hash, hash, canon, date_metier, horodatage_ms, \
             tz_min, version_logicielle) VALUES (?1, 3, 'TICKET', 3, 1, 1, ?2, ?3, ?4, ?5, ?6, \
             '2027-01-15', 0, 0, 'x')",
            params![
                banc.source.as_str(),
                banc.politique.id().as_str(),
                scelle.en_tete.prev_hash.octets().as_slice(),
                scelle.en_tete.prev_type_hash.unwrap().octets().as_slice(),
                scelle.hash.octets().as_slice(),
                scelle.canon,
            ],
        )
        .unwrap();
        // Fin brutale de la connexion : pas de COMMIT.
    }
    let mut store = banc.ouvrir().unwrap();
    assert_eq!(
        store
            .etat_chaine(&banc.source)
            .unwrap()
            .tete()
            .unwrap()
            .0
            .get(),
        2
    );
    let e = banc.ajouter(&mut store, 33);
    assert_eq!(e.en_tete.seq.get(), 3);
    assert_ne!(e.hash, scelle.hash);
    assert_eq!(seqs(&store, &banc), vec![1, 2, 3]);
    store.verifier_integrite().unwrap();
}

fn premiere_colonne(conn: &rusqlite::Connection, table: &str) -> String {
    conn.query_row(
        &format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid LIMIT 1"),
        [],
        |r| r.get(0),
    )
    .unwrap()
}

// TECH-STO-01 : ajout seul imposé par la base du poste.
#[test]
fn triggers_refusent_update_et_delete_en_sql_direct() {
    use tilo_store_local::{AccuseReception, FileEnvoi};
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let e2 = banc.ajouter(&mut store, 2);
    store
        .enregistrer_accuse(&AccuseReception {
            source_id: banc.source.clone(),
            seq_fin: e2.en_tete.seq,
            hash_fin: e2.hash,
            lot_ref: "SRV-E01/1".to_owned(),
            recu_le: tilo_fiscal::temps::Horodatage::depuis_ms_unix(commun::T0).unwrap(),
            canon: b"{}".to_vec(),
            signatures: vec![1, 2, 3],
        })
        .unwrap();
    drop(store);
    let conn = banc.brute();
    for table in tilo_store_local::schema::TABLES_AJOUT_SEUL {
        let col = premiere_colonne(&conn, table);
        let upd = conn
            .execute(&format!("UPDATE {table} SET {col} = {col}"), [])
            .unwrap_err();
        assert!(upd.to_string().contains("ajout seul"), "{table} : {upd}");
        let del = conn
            .execute(&format!("DELETE FROM {table}"), [])
            .unwrap_err();
        assert!(del.to_string().contains("ajout seul"), "{table} : {del}");
    }
    // Trou de séquence refusé par le trigger de contiguïté (INV-01).
    let trou = conn
        .execute(
            "INSERT INTO enregistrement SELECT source_id, seq + 2, type_enr, num_doc + 2, \
             hash_alg, canon_v, politique_id, hash, hash, randomblob(64), canon, date_metier, \
             horodatage_ms, tz_min, version_logicielle FROM enregistrement WHERE seq = 2",
            [],
        )
        .unwrap_err();
    assert!(trou.to_string().contains("INV-01"), "{trou}");
    // Mauvais num_doc refusé (INV-02).
    let num = conn
        .execute(
            "INSERT INTO enregistrement SELECT source_id, seq + 1, type_enr, num_doc + 5, \
             hash_alg, canon_v, politique_id, hash, hash, randomblob(64), canon, date_metier, \
             horodatage_ms, tz_min, version_logicielle FROM enregistrement WHERE seq = 2",
            [],
        )
        .unwrap_err();
    assert!(num.to_string().contains("INV-02"), "{num}");
    drop(conn);
    banc.ouvrir().unwrap().verifier_integrite().unwrap();
}

#[test]
fn trigger_supprime_detecte_au_demarrage() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    drop(store);
    banc.brute()
        .execute_batch("DROP TRIGGER enregistrement_no_upd")
        .unwrap();
    let r = banc.ouvrir();
    assert!(
        matches!(r, Err(ErreurStoreLocal::BaseAlteree(Alteration::Schema(_)))),
        "{r:?}"
    );
}

/// Altère une table en contournant ses triggers puis les recrée à l'identique : le schéma
/// redevient conforme, seule la cryptographie peut détecter l'altération.
fn alterer(banc: &Banc, tables: &[&str], sql: &str) {
    let conn = banc.brute();
    let mut recreer = Vec::new();
    for t in tables {
        for suffixe in ["no_upd", "no_del"] {
            let nom = format!("{t}_{suffixe}");
            let ddl: String = conn
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE name = ?1",
                    [&nom],
                    |r| r.get(0),
                )
                .unwrap();
            conn.execute_batch(&format!("DROP TRIGGER {nom}")).unwrap();
            recreer.push(ddl);
        }
    }
    conn.execute_batch(sql).unwrap();
    for ddl in recreer {
        conn.execute_batch(&ddl).unwrap();
    }
}

#[test]
fn canon_altere_detecte_au_demarrage() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    for n in 1..=4 {
        banc.ajouter(&mut store, n);
    }
    drop(store);
    alterer(
        &banc,
        &["enregistrement"],
        "UPDATE enregistrement SET canon = (SELECT canon FROM enregistrement WHERE seq = 3) \
         WHERE seq = 2",
    );
    match banc.ouvrir() {
        Err(ErreurStoreLocal::BaseAlteree(Alteration::Chaine { source_id, rapport })) => {
            assert_eq!(source_id, SOURCE);
            assert!(rapport.anomalies.iter().any(|a| a.seq == Some(2)));
        }
        autre => panic!("altération non détectée : {autre:?}"),
    }
}

#[test]
fn signature_alteree_detectee_au_demarrage() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    banc.ajouter(&mut store, 2);
    drop(store);
    alterer(
        &banc,
        &["signature"],
        "UPDATE signature SET valeur = randomblob(96) WHERE seq = 1 AND length(valeur) = 96",
    );
    assert!(matches!(
        banc.ouvrir(),
        Err(ErreurStoreLocal::BaseAlteree(Alteration::Chaine { .. }))
    ));
}

#[test]
fn enregistrement_forge_avec_une_cle_ajoutee_detecte() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let etat = store.etat_chaine(&banc.source).unwrap();
    drop(store);
    // L'attaquant ajoute ses propres clés (INSERT autorisé) et insère un enregistrement
    // correctement chaîné et signé par elles.
    let pq = SignataireMlDsa87::generer().unwrap();
    let cl = SignataireEcdsaP384::generer().unwrap();
    let forge = etat
        .sceller(TypeEnr::TICKET, canon(2), &banc.politique, &[&pq, &cl])
        .unwrap();
    let conn = banc.brute();
    for s in [&pq as &dyn Signataire, &cl] {
        let c = CleVerification::depuis_signataire(s, Some(banc.source.clone()));
        conn.execute(
            "INSERT INTO cle_publique VALUES (?1, ?2, ?3, ?4)",
            params![
                c.key_id().octets().as_slice(),
                i64::from(c.alg_id().code()),
                c.spki_der(),
                banc.source.as_str()
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO enregistrement VALUES (?1, 2, 'TICKET', 2, 1, 1, ?2, ?3, ?4, ?5, ?6, \
         '2027-01-15', 0, 0, 'x')",
        params![
            banc.source.as_str(),
            banc.politique.id().as_str(),
            forge.en_tete.prev_hash.octets().as_slice(),
            forge.en_tete.prev_type_hash.unwrap().octets().as_slice(),
            forge.hash.octets().as_slice(),
            forge.canon,
        ],
    )
    .unwrap();
    for (idx, s) in forge.signatures.iter().enumerate() {
        conn.execute(
            "INSERT INTO signature VALUES (?1, 2, ?2, 'EMETTEUR', ?3, ?4, ?5)",
            params![
                banc.source.as_str(),
                i64::try_from(idx).unwrap(),
                i64::from(s.alg_id.code()),
                s.key_id.octets().as_slice(),
                s.valeur
            ],
        )
        .unwrap();
    }
    drop(conn);
    assert!(matches!(
        banc.ouvrir(),
        Err(ErreurStoreLocal::BaseAlteree(Alteration::Chaine { .. }))
    ));
}

#[test]
fn troncature_sous_un_accuse_detectee() {
    use tilo_store_local::{AccuseReception, FileEnvoi};
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    let mut dernier = None;
    for n in 1..=3 {
        dernier = Some(banc.ajouter(&mut store, n));
    }
    let dernier = dernier.unwrap();
    store
        .enregistrer_accuse(&AccuseReception {
            source_id: banc.source.clone(),
            seq_fin: dernier.en_tete.seq,
            hash_fin: dernier.hash,
            lot_ref: "SRV-E01/1".to_owned(),
            recu_le: tilo_fiscal::temps::Horodatage::depuis_ms_unix(commun::T0).unwrap(),
            canon: b"{}".to_vec(),
            signatures: Vec::new(),
        })
        .unwrap();
    drop(store);
    // Suppression de la queue acquittée (la chaîne restante reste cohérente en elle-même).
    alterer(
        &banc,
        &["enregistrement", "signature"],
        "PRAGMA foreign_keys = OFF; DELETE FROM signature WHERE seq = 3; \
         DELETE FROM enregistrement WHERE seq = 3;",
    );
    assert!(matches!(
        banc.ouvrir(),
        Err(ErreurStoreLocal::BaseAlteree(_))
    ));
}

#[test]
fn fichier_etranger_refuse() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("autre.db");
    {
        let conn = rusqlite::Connection::open(&chemin).unwrap();
        conn.execute_batch("CREATE TABLE t (x INTEGER)").unwrap();
    }
    assert!(matches!(
        StoreLocal::ouvrir(&chemin, Mode::Reel, OptionsOuverture::default()),
        Err(ErreurStoreLocal::FichierEtranger { .. })
    ));
}
