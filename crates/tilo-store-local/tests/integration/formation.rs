// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Mode formation : fichier distinct, sources F-*, aucun mélange possible (INV-10).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::{Banc, canon, meta};
use tilo_fiscal::chaine::ErreurScellement;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_store_local::{ErreurStoreLocal, OptionsOuverture, StoreLocal, nom_fichier};

#[test]
fn base_formation_fonctionne_avec_sa_politique() {
    let banc = Banc::nouveau("F-E01-P03");
    let mut store = banc.ouvrir_enrole();
    assert_eq!(store.mode(), Mode::Formation);
    let e = banc.ajouter(&mut store, 1);
    assert_eq!(e.en_tete.politique_id.as_str(), "POL-FR-ECOLE-2027-1");
    drop(store);
    banc.ouvrir().unwrap().verifier_integrite().unwrap();
    assert_eq!(
        nom_fichier(&banc.source).to_string_lossy(),
        "ecole-F-E01-P03.db"
    );
    assert_eq!(
        nom_fichier(&SourceId::nouveau("P-E01-P03").unwrap()).to_string_lossy(),
        "fiscal-P-E01-P03.db"
    );
}

#[test]
fn aucune_source_d_un_autre_mode() {
    let formation = Banc::nouveau("F-E01-P03");
    let reel = Banc::nouveau("P-E01-P03");
    let mut store_f = formation.ouvrir_enrole();
    let mut store_r = reel.ouvrir_enrole();
    // Par l'API.
    assert!(matches!(
        store_f.enroler_source(&reel.enrolement()),
        Err(ErreurStoreLocal::SourceHorsMode { .. })
    ));
    assert!(matches!(
        store_r.enroler_source(&formation.enrolement()),
        Err(ErreurStoreLocal::SourceHorsMode { .. })
    ));
    assert!(matches!(
        store_r.ajouter_canon(
            &formation.source,
            TypeEnr::TICKET,
            canon(1),
            &meta(),
            &formation.politique,
            &formation.signataires(),
        ),
        Err(ErreurStoreLocal::SourceHorsMode { .. })
    ));
    // Politique réelle sur une source de formation : refus de tilo-fiscal.
    let r = store_f.ajouter_canon(
        &formation.source,
        TypeEnr::TICKET,
        canon(1),
        &meta(),
        &PolitiqueVerification::pol_fr_2027_1(),
        &formation.signataires(),
    );
    match r {
        Err(ErreurStoreLocal::Scellement(e)) => assert!(matches!(
            e.downcast_ref::<ErreurScellement>(),
            Some(ErreurScellement::PolitiqueModeIncoherent { .. })
        )),
        autre => panic!("{autre:?}"),
    }
    drop(store_f);
    drop(store_r);
    // En SQL direct : trigger INV-10.
    let conn = formation.brute();
    let err = conn
        .execute(
            "INSERT INTO source SELECT 'P-E01-P09', nature, siren, etab_id, libelle, genese_hash, \
             key_id_pq, key_id_cl, enrole_le_ms, NULL, NULL FROM source",
            [],
        )
        .unwrap_err();
    assert!(err.to_string().contains("INV-10"), "{err}");
    let conn = reel.brute();
    let err = conn
        .execute(
            "INSERT INTO source SELECT 'F-E01-P09', nature, siren, etab_id, libelle, genese_hash, \
             key_id_pq, key_id_cl, enrole_le_ms, NULL, NULL FROM source",
            [],
        )
        .unwrap_err();
    assert!(err.to_string().contains("INV-10"), "{err}");
}

#[test]
fn fichier_d_un_mode_refuse_dans_l_autre() {
    let formation = Banc::nouveau("F-E01-P03");
    let reel = Banc::nouveau("P-E01-P03");
    drop(formation.ouvrir_enrole());
    drop(reel.ouvrir_enrole());
    assert!(matches!(
        StoreLocal::ouvrir(&formation.chemin, Mode::Reel, OptionsOuverture::default()),
        Err(ErreurStoreLocal::ModeIncompatible {
            base: "FORMATION",
            demande: "REEL"
        })
    ));
    assert!(matches!(
        StoreLocal::ouvrir(&reel.chemin, Mode::Formation, OptionsOuverture::default()),
        Err(ErreurStoreLocal::ModeIncompatible {
            base: "REEL",
            demande: "FORMATION"
        })
    ));
}
