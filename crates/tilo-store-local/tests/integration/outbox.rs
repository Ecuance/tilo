// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! File d'envoi : lots bornés, accusés en ajout seul, idempotence.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::{Banc, T0};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::temps::Horodatage;
use tilo_store_local::{AccuseReception, BornesLot, ErreurStoreLocal, FileEnvoi, ResultatAccuse};

fn accuse(banc: &Banc, e: &EnregistrementScelle, lot: &str) -> AccuseReception {
    AccuseReception {
        source_id: banc.source.clone(),
        seq_fin: e.en_tete.seq,
        hash_fin: e.hash,
        lot_ref: lot.to_owned(),
        recu_le: Horodatage::depuis_ms_unix(T0 + 1_000).unwrap(),
        canon: format!("{{\"lot\":\"{lot}\"}}").into_bytes(),
        signatures: vec![0xAB; 16],
    }
}

fn bornes(n: usize) -> BornesLot {
    BornesLot {
        max_enregistrements: n,
        ..BornesLot::default()
    }
}

fn seqs(lot: &tilo_store_local::LotSortant) -> Vec<u64> {
    lot.enregistrements
        .iter()
        .map(|e| e.en_tete.seq.get())
        .collect()
}

#[test]
fn lots_acquittements_et_idempotence() {
    let banc = Banc::nouveau("P-E01-P03");
    let mut store = banc.ouvrir_enrole();
    let ajoutes: Vec<_> = (1..=10).map(|n| banc.ajouter(&mut store, n)).collect();
    assert_eq!(store.nb_en_attente(&banc.source).unwrap(), 10);
    assert_eq!(store.dernier_acquitte(&banc.source).unwrap(), None);

    let lot = store.prochain_lot(&banc.source, bornes(4)).unwrap();
    assert_eq!(seqs(&lot), vec![1, 2, 3, 4]);
    assert_eq!(lot.enregistrements, ajoutes[..4].to_vec());
    // Sans accusé, le même lot est reproposé (renvoi après coupure réseau).
    assert_eq!(store.prochain_lot(&banc.source, bornes(4)).unwrap(), lot);

    let a1 = accuse(&banc, &ajoutes[3], "SRV-E01/1");
    assert_eq!(
        store.enregistrer_accuse(&a1).unwrap(),
        ResultatAccuse::Enregistre
    );
    assert_eq!(
        store.enregistrer_accuse(&a1).unwrap(),
        ResultatAccuse::DejaEnregistre
    );
    assert_eq!(
        store.dernier_acquitte(&banc.source).unwrap(),
        Some((ajoutes[3].en_tete.seq, ajoutes[3].hash))
    );
    assert_eq!(store.nb_en_attente(&banc.source).unwrap(), 6);
    assert_eq!(
        seqs(&store.prochain_lot(&banc.source, bornes(4)).unwrap()),
        vec![5, 6, 7, 8]
    );

    // Accusé plus ancien, cohérent : déjà couvert, rien n'est écrit.
    let ancien = accuse(&banc, &ajoutes[1], "SRV-E01/0");
    assert_eq!(
        store.enregistrer_accuse(&ancien).unwrap(),
        ResultatAccuse::DejaCouvert
    );

    // Même enregistrement acquitté deux fois (réponse perdue, serveur qui signe à nouveau, ECDSA
    // non déterministe) : déjà couvert, l'outbox ne se bloque pas.
    let mut resigne = a1.clone();
    resigne.lot_ref = "SRV-E01/99".to_owned();
    resigne.canon = b"{}".to_vec();
    assert_eq!(
        store.enregistrer_accuse(&resigne).unwrap(),
        ResultatAccuse::DejaCouvert
    );
    // Même seq_fin, autre empreinte : conflit.
    let mut conflit = a1.clone();
    conflit.hash_fin = Empreinte512::depuis_octets([9; 64]);
    assert!(matches!(
        store.enregistrer_accuse(&conflit),
        Err(ErreurStoreLocal::AccuseRefuse(_))
    ));

    // Divergence de hash (fork) refusée.
    let mut divergent = accuse(&banc, &ajoutes[6], "SRV-E01/2");
    divergent.hash_fin = Empreinte512::depuis_octets([7; 64]);
    assert!(matches!(
        store.enregistrer_accuse(&divergent),
        Err(ErreurStoreLocal::AccuseRefuse(_))
    ));

    // Au-delà de la tête locale refusé.
    let mut futur = accuse(&banc, &ajoutes[9], "SRV-E01/3");
    futur.seq_fin = futur.seq_fin.succ().unwrap();
    assert!(matches!(
        store.enregistrer_accuse(&futur),
        Err(ErreurStoreLocal::AccuseRefuse(_))
    ));

    let a2 = accuse(&banc, &ajoutes[9], "SRV-E01/2");
    assert_eq!(
        store.enregistrer_accuse(&a2).unwrap(),
        ResultatAccuse::Enregistre
    );
    assert_eq!(store.nb_en_attente(&banc.source).unwrap(), 0);
    assert!(
        store
            .prochain_lot(&banc.source, bornes(4))
            .unwrap()
            .est_vide()
    );

    // Persistance : l'état acquitté se déduit des accusés après réouverture.
    drop(store);
    let mut store = banc.ouvrir().unwrap();
    assert_eq!(store.nb_en_attente(&banc.source).unwrap(), 0);
    assert_eq!(
        store.enregistrer_accuse(&a2).unwrap(),
        ResultatAccuse::DejaEnregistre
    );
    let e11 = banc.ajouter(&mut store, 11);
    let lot = store
        .prochain_lot(&banc.source, BornesLot::default())
        .unwrap();
    assert_eq!(lot.de_seq(), Some(e11.en_tete.seq));
    assert_eq!(lot.a_seq(), Some(e11.en_tete.seq));
}

#[test]
fn lot_borne_en_octets_contient_au_moins_un_enregistrement() {
    let banc = Banc::nouveau("P-E01-P03");
    let mut store = banc.ouvrir_enrole();
    for n in 1..=3 {
        banc.ajouter(&mut store, n);
    }
    let minuscule = BornesLot {
        max_enregistrements: 500,
        max_octets: 1,
    };
    assert_eq!(
        seqs(&store.prochain_lot(&banc.source, minuscule).unwrap()),
        vec![1]
    );
    // ML-DSA-87 (4 627 o) + P-384 (96 o) + canon : deux enregistrements tiennent dans 10 000 o.
    let moyen = BornesLot {
        max_enregistrements: 500,
        max_octets: 10_000,
    };
    assert_eq!(
        seqs(&store.prochain_lot(&banc.source, moyen).unwrap()),
        vec![1, 2]
    );
}
