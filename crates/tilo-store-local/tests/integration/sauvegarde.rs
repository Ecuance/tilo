// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sauvegarde en ligne vérifiée et restauration sans recul (F-ADM-04, F-SYN-08, LEG-ARCH-09,
//! TECH-NUM-01).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::Banc;
use tilo_store_local::{ErreurStoreLocal, TeteSource, restaurer, restaurer_avec, verifier_fichier};

const SOURCE: &str = "P-E01-P03";

#[test]
fn sauvegarde_en_ligne_verifiee_et_identique() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    for n in 1..=4 {
        banc.ajouter(&mut store, n);
    }
    let dest = banc.dossier.path().join("sauvegardes").join("s1.db");
    let rapport = store.sauvegarder(&dest).unwrap();
    assert_eq!(rapport.tetes, store.tetes().unwrap());
    assert_eq!(rapport.tetes[0].seq, 4);
    assert_eq!(rapport.enregistrements_verifies, 4);
    assert!(rapport.octets > 0);
    // La caisse continue d'écrire pendant et après la sauvegarde (connexion inchangée).
    banc.ajouter(&mut store, 5);
    // Copie relisible et revérifiable seule ; jamais écrasée par une seconde sauvegarde.
    let (tetes, n) = verifier_fichier(&dest, banc.mode()).unwrap();
    assert_eq!((tetes[0].seq, n), (4, 4));
    assert!(matches!(
        store.sauvegarder(&dest),
        Err(ErreurStoreLocal::Sauvegarde(_))
    ));
    assert!(
        !banc
            .dossier
            .path()
            .join("sauvegardes")
            .join("s1.db.partiel")
            .exists()
    );
}

#[test]
fn restauration_refusee_si_la_base_courante_est_plus_longue() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dest = banc.dossier.path().join("s.db");
    store.sauvegarder(&dest).unwrap();
    banc.ajouter(&mut store, 2);
    drop(store);
    // F-ADM-04 : une restauration ne fait reculer aucun compteur.
    let err = restaurer(&dest, &banc.chemin, banc.mode(), &[], 1).unwrap_err();
    assert!(
        matches!(err, ErreurStoreLocal::Sauvegarde(ref m) if m.contains("recule")),
        "{err}"
    );
    // Rien n'a bougé : la base courante est intacte et complète.
    let store = banc.ouvrir().unwrap();
    assert_eq!(store.tetes().unwrap()[0].seq, 2);
}

#[test]
fn restauration_d_une_base_absente_ou_alteree_au_dessus_du_plancher() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    for n in 1..=3 {
        banc.ajouter(&mut store, n);
    }
    let tetes = store.tetes().unwrap();
    let dest = banc.dossier.path().join("s.db");
    store.sauvegarder(&dest).unwrap();
    drop(store);
    // Base courante détruite (illisible) : la restauration est admise, l'ancienne est conservée.
    std::fs::write(&banc.chemin, b"ceci n'est plus une base").unwrap();
    let rapport = restaurer(&dest, &banc.chemin, banc.mode(), &tetes, 42).unwrap();
    assert_eq!(rapport.point_restaure, tetes);
    assert!(rapport.tetes_avant.is_none());
    assert!(rapport.motif.starts_with("BASE_"), "{}", rapport.motif);
    let conservee = rapport.base_remplacee.unwrap();
    assert_eq!(
        std::fs::read(&conservee).unwrap(),
        b"ceci n'est plus une base"
    );
    let store = banc.ouvrir().unwrap();
    assert_eq!(store.tetes().unwrap(), tetes);
    drop(store);
    // Sauvegarde intacte (copie de travail seulement) ; base absente : restauration admise.
    std::fs::remove_file(&banc.chemin).unwrap();
    let rapport = restaurer(&dest, &banc.chemin, banc.mode(), &tetes, 43).unwrap();
    assert_eq!(rapport.motif, "BASE_ABSENTE");
}

#[test]
fn restauration_refusee_sous_le_dernier_accuse_du_serveur() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dest = banc.dossier.path().join("s.db");
    store.sauvegarder(&dest).unwrap();
    let e2 = banc.ajouter(&mut store, 2);
    drop(store);
    std::fs::remove_file(&banc.chemin).unwrap();
    // Le serveur a déjà acquitté le n° 2 : restaurer le n° 1 réémettrait un numéro publié.
    let plancher = [TeteSource {
        source_id: SOURCE.to_owned(),
        seq: 2,
        hash: e2.hash.en_hex(),
    }];
    let err = restaurer(&dest, &banc.chemin, banc.mode(), &plancher, 1).unwrap_err();
    assert!(matches!(err, ErreurStoreLocal::Sauvegarde(_)), "{err}");
    assert!(!banc.chemin.exists());
    // Plancher divergent (même numéro, autre empreinte) : refus également.
    let plancher = [TeteSource {
        source_id: SOURCE.to_owned(),
        seq: 1,
        hash: "00".repeat(64),
    }];
    assert!(restaurer(&dest, &banc.chemin, banc.mode(), &plancher, 2).is_err());
}

#[test]
fn base_alteree_ses_accuses_restent_un_plancher() {
    use tilo_store_local::{AccuseReception, FileEnvoi};
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dest = banc.dossier.path().join("s.db");
    store.sauvegarder(&dest).unwrap();
    let e2 = banc.ajouter(&mut store, 2);
    store
        .enregistrer_accuse(&AccuseReception {
            source_id: banc.source.clone(),
            seq_fin: e2.en_tete.seq,
            hash_fin: e2.hash,
            lot_ref: "SRV-E01/1".to_owned(),
            recu_le: tilo_fiscal::temps::Horodatage::depuis_ms_unix(commun::T0).unwrap(),
            canon: b"{}".to_vec(),
            signatures: Vec::new(),
        })
        .unwrap();
    drop(store);
    // Base altérée (trigger supprimé) mais accusés encore lisibles : la sauvegarde du n° 1 est
    // antérieure au n° 2 acquitté par le serveur, restauration refusée.
    {
        let conn = rusqlite::Connection::open(&banc.chemin).unwrap();
        conn.execute_batch("DROP TRIGGER enregistrement_no_upd;")
            .unwrap();
    }
    assert!(matches!(
        banc.ouvrir(),
        Err(ErreurStoreLocal::BaseAlteree(_))
    ));
    let err = restaurer(&dest, &banc.chemin, banc.mode(), &[], 1).unwrap_err();
    assert!(err.to_string().contains("accusé"), "{err}");
}

#[test]
fn sauvegarde_alteree_refusee_a_la_restauration() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dest = banc.dossier.path().join("s.db");
    store.sauvegarder(&dest).unwrap();
    drop(store);
    // Altération de la copie hors application : trigger d'ajout seul supprimé.
    {
        let conn = rusqlite::Connection::open(&dest).unwrap();
        conn.execute_batch("DROP TRIGGER enregistrement_no_upd;")
            .unwrap();
    }
    std::fs::remove_file(&banc.chemin).unwrap();
    assert!(restaurer(&dest, &banc.chemin, banc.mode(), &[], 1).is_err());
    assert!(!banc.chemin.exists());
}

#[test]
fn restauration_tracee_avant_le_remplacement_et_plancher_connu_signale() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dest = banc.dossier.path().join("s.db");
    let tetes = store.sauvegarder(&dest).unwrap().tetes;
    drop(store);
    std::fs::write(&banc.chemin, b"illisible").unwrap();
    // Aucun plancher connu : l'appelant le sait avant tout remplacement et peut refuser.
    let r = restaurer_avec(&dest, &banc.chemin, banc.mode(), &[], 7, |r| {
        assert!(r.planchers.is_empty());
        assert_eq!(std::fs::read(&banc.chemin).unwrap(), b"illisible");
        Err(ErreurStoreLocal::Sauvegarde("refus".to_owned()))
    });
    assert!(r.is_err());
    assert_eq!(std::fs::read(&banc.chemin).unwrap(), b"illisible");
    let r = restaurer(&dest, &banc.chemin, banc.mode(), &tetes, 8).unwrap();
    assert_eq!(r.planchers, tetes);
    assert!(r.base_remplacee.unwrap().exists());
}

#[test]
fn copie_abandonnee_sans_fichier_residuel() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let dossier = banc.dossier.path().join("sauvegardes");
    let copie = store.copier_pour_sauvegarde(&dossier.join("s.db")).unwrap();
    // La caisse écrit pendant que la copie attend d'être vérifiée.
    banc.ajouter(&mut store, 2);
    drop(copie);
    assert_eq!(std::fs::read_dir(&dossier).unwrap().count(), 0);
    let copie = store.copier_pour_sauvegarde(&dossier.join("s.db")).unwrap();
    banc.ajouter(&mut store, 3);
    assert_eq!(copie.verifier().unwrap().tetes[0].seq, 2);
}
