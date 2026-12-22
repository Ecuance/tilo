// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vérification par tranches (F-FIS-06, LEG-INALT-06) et liens d'encaissement (F-ENC-16).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::Banc;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_store_local::{ErreurStoreLocal, StoreLocal, VerificationEnCours};

const SOURCE: &str = "P-E01-P07";

fn derouler(store: &StoreLocal, v: &mut VerificationEnCours) -> Result<u64, ErreurStoreLocal> {
    while let Some(t) = store.lire_tranche(v)? {
        v.verifier_tranche(&t)?;
    }
    store.conclure_verification(v)
}

#[test]
fn tranches_couvrent_la_chaine_figee_meme_si_la_caisse_ecrit_entre_deux() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    // Plus de deux tranches de 200.
    for n in 1..=450 {
        banc.ajouter(&mut store, n);
    }
    let mut v = store.preparer_verification().unwrap();
    // Conclure sans avoir vérifié est refusé.
    assert!(store.conclure_verification(&v).is_err());
    let t = store.lire_tranche(&v).unwrap().unwrap();
    banc.ajouter(&mut store, 451); // la caisse n'est pas bloquée
    v.verifier_tranche(&t).unwrap();
    assert_eq!(derouler(&store, &mut v).unwrap(), 450);
    // Vérification suivante : le nouvel enregistrement est couvert.
    let mut v = store.preparer_verification().unwrap();
    assert_eq!(derouler(&store, &mut v).unwrap(), 451);
}

#[test]
fn alteration_detectee_dans_chaque_tranche_comme_d_un_seul_tenant() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    for n in 1..=260 {
        banc.ajouter(&mut store, n);
    }
    drop(store);
    // Une seule chaîne scellée ; chaque altération part de ce fichier intact (journal WAL
    // réintégré à la fermeture : le fichier principal est complet).
    let mut journal = banc.chemin.clone().into_os_string();
    journal.push("-wal");
    let journal = std::path::PathBuf::from(journal);
    assert!(!journal.exists());
    let intacte = std::fs::read(&banc.chemin).unwrap();
    for cible in [3, 230, 260] {
        assert!(!journal.exists());
        std::fs::write(&banc.chemin, &intacte).unwrap();
        let store = banc.ouvrir_partage();
        store.verifier_integrite().unwrap();
        // Administrateur qui lève le trigger, falsifie, puis remet le trigger à l'identique.
        let brute = banc.brute();
        let sql: String = brute
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'enregistrement_no_upd'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        brute
            .execute_batch("DROP TRIGGER enregistrement_no_upd")
            .unwrap();
        brute
            .execute(
                "UPDATE enregistrement SET canon = CAST('{}' AS BLOB) WHERE seq = ?1",
                [cible],
            )
            .unwrap();
        brute.execute_batch(&sql).unwrap();
        let mut v = store.preparer_verification().unwrap();
        assert!(
            matches!(
                derouler(&store, &mut v),
                Err(ErreurStoreLocal::BaseAlteree(_))
            ),
            "altération du seq {cible} non détectée"
        );
        assert!(store.verifier_integrite().is_err());
    }
}

#[test]
fn encaissement_unique_dans_la_transaction_du_ticket() {
    let banc = Banc::nouveau(SOURCE);
    let source = SourceId::nouveau(SOURCE).unwrap();
    let un = Seq::depuis_lecture(1).unwrap();
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    // Lot abandonné : pas de lien.
    let mut lot = store.lot().unwrap();
    lot.noter_encaissement(&source, "PANIER:A", un).unwrap();
    lot.abandonner().unwrap();
    assert_eq!(store.encaissement(&source, "PANIER:A").unwrap(), None);
    let mut lot = store.lot().unwrap();
    lot.noter_encaissement(&source, "PANIER:A", un).unwrap();
    lot.valider().unwrap();
    assert_eq!(store.encaissement(&source, "PANIER:A").unwrap(), Some(un));
    // Seconde fois : refusée, et le lot est inutilisable (aucun ticket ne passerait).
    let mut lot = store.lot().unwrap();
    assert!(lot.noter_encaissement(&source, "PANIER:A", un).is_err());
    assert!(matches!(lot.valider(), Err(ErreurStoreLocal::LotAbandonne)));
    drop(store);
    // Ajout seul, même en SQL direct.
    let brute = banc.brute();
    assert!(brute.execute("DELETE FROM encaissement", []).is_err());
    assert!(
        brute
            .execute("UPDATE encaissement SET seq = 1", [])
            .is_err()
    );
}

// TECH-CLOT-02 : la migration du schéma du poste conserve les têtes de chaîne.
#[test]
fn base_de_version_1_migree_sans_toucher_aux_enregistrements() {
    let banc = Banc::nouveau(SOURCE);
    let source = SourceId::nouveau(SOURCE).unwrap();
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let avant = store.tetes().unwrap();
    drop(store);
    // Ramène le fichier au schéma 1 (base d'un poste déjà en service).
    let brute = banc.brute();
    brute
        .execute_batch(
            "DROP TABLE encaissement; DROP TRIGGER migration_no_del; \
             DELETE FROM migration WHERE version = 2; PRAGMA user_version = 1;",
        )
        .unwrap();
    let trigger = tilo_store_local::schema::migrations()[0]
        .split("CREATE TRIGGER ")
        .find(|t| t.starts_with("migration_no_del"))
        .map(|t| format!("CREATE TRIGGER {t}"))
        .unwrap();
    brute.execute_batch(&trigger).unwrap();
    drop(brute);
    let mut store = banc.ouvrir().unwrap();
    assert_eq!(store.tetes().unwrap(), avant);
    let mut lot = store.lot().unwrap();
    lot.noter_encaissement(&source, "PANIER:B", Seq::depuis_lecture(1).unwrap())
        .unwrap();
    lot.valider().unwrap();
}
