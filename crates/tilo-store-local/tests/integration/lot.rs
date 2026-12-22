// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Lots d'écriture atomiques : plusieurs enregistrements, une ou plusieurs chaînes, enrôlement
//! compris, dans une seule transaction `BEGIN IMMEDIATE` ; tout ou rien, y compris après une
//! erreur, une panique ou un arrêt brutal simulé au milieu du lot (ADR 0002, CL § 6.3,
//! INA § 6.3 règle 1, LEG-INALT-03, CLAUDE.md règle 8).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::panic::{AssertUnwindSafe, catch_unwind};

use commun::{Banc, T0, canon, meta};
use tilo_fiscal::canon::{self as canonique, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::numerotation::{Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::CleVerification;
use tilo_store_local::{Enrolement, ErreurStoreLocal, OptionsOuverture, StoreLocal};

const SOURCE: &str = "P-E01-P05";

/// Canon de test d'un second type d'enregistrement (`IMPRESSION`), dans la même chaîne que les
/// tickets, comme un miroir JET (le scellement générique ne valide que t et v hors JET).
fn canon_impression(n: i64) -> Vec<u8> {
    canonique::encoder(&ValeurCanonique::objet([
        ("t", ValeurCanonique::chaine("IMPRESSION")),
        ("v", ValeurCanonique::Entier(1)),
        ("nature", ValeurCanonique::chaine("ORIGINAL")),
        ("n", ValeurCanonique::Entier(n)),
    ]))
    .unwrap()
}

fn seqs(store: &StoreLocal, source: &SourceId) -> Vec<u64> {
    store
        .lire_chaine(source, Seq::PREMIER, usize::MAX)
        .unwrap()
        .iter()
        .map(|e| e.en_tete.seq.get())
        .collect()
}

/// Fonction de scellement d'un canon pour la source du banc.
fn sceller<'a>(
    banc: &'a Banc,
    type_enr: TypeEnr,
    canon: Vec<u8>,
) -> impl FnOnce(&EtatChaine) -> Result<EnregistrementScelle, tilo_fiscal::chaine::ErreurScellement> + 'a
{
    move |etat| etat.sceller(type_enr, canon, &banc.politique, &banc.signataires())
}

#[test]
fn lot_valide_plusieurs_enregistrements_contigus() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let mut lot = store.lot().unwrap();
    let a = lot
        .sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(2)),
        )
        .unwrap();
    let b = lot
        .sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(1)),
        )
        .unwrap();
    let c = lot
        .sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(3)),
        )
        .unwrap();
    // Chaque scellement voit la tête avancée par le précédent (INV-01, INV-02).
    assert_eq!(b.en_tete.prev_hash, a.hash);
    assert_eq!(c.en_tete.prev_hash, b.hash);
    assert_eq!(c.en_tete.prev_type_hash, Some(a.hash));
    assert_eq!(lot.ecrits().len(), 3);
    let ecrits = lot.valider().unwrap();
    assert_eq!(
        ecrits
            .iter()
            .map(|e| e.en_tete.seq.get())
            .collect::<Vec<_>>(),
        [2, 3, 4]
    );
    assert_eq!(
        ecrits
            .iter()
            .map(|e| e.en_tete.num_doc.get())
            .collect::<Vec<_>>(),
        [2, 1, 3],
        "num_doc par type"
    );
    drop(store);
    let store = banc.ouvrir().unwrap();
    assert_eq!(seqs(&store, &banc.source), [1, 2, 3, 4]);
    assert!(
        store
            .verifier_integrite()
            .unwrap()
            .iter()
            .all(|r| r.est_valide())
    );
}

#[test]
fn echec_au_milieu_du_lot_aucune_ecriture_ni_trou() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    {
        let mut lot = store.lot().unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(2)),
        )
        .unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(1)),
        )
        .unwrap();
        // Troisième étape en échec (signataire indisponible) : le lot est empoisonné.
        let r = lot.sceller_et_ajouter(&banc.source, &meta(), |_| {
            Err::<EnregistrementScelle, _>(std::io::Error::other("TPM absent"))
        });
        assert!(matches!(r, Err(ErreurStoreLocal::Scellement(_))));
        let r = lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(3)),
        );
        assert!(matches!(r, Err(ErreurStoreLocal::LotAbandonne)));
        assert!(matches!(lot.valider(), Err(ErreurStoreLocal::LotAbandonne)));
    }
    // Rien n'a été écrit : la tête est inchangée et le numéro suivant est 2 (pas de trou).
    assert_eq!(seqs(&store, &banc.source), [1]);
    assert_eq!(banc.ajouter(&mut store, 2).en_tete.seq.get(), 2);
    assert!(store.verifier_integrite().is_ok());

    // Échec après l'insertion (clé non enrôlée, refusée par la clé étrangère) : tout est annulé.
    let pq2 = SignataireMlDsa87::generer().unwrap();
    let cl2 = SignataireEcdsaP384::generer().unwrap();
    let autres: [&dyn Signataire; 2] = [&pq2, &cl2];
    {
        let mut lot = store.lot().unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(2)),
        )
        .unwrap();
        let r = lot.sceller_et_ajouter(&banc.source, &meta(), |etat| {
            etat.sceller(TypeEnr::TICKET, canon(3), &banc.politique, &autres)
        });
        assert!(r.is_err());
        lot.abandonner().unwrap();
    }
    assert_eq!(seqs(&store, &banc.source), [1, 2]);
    assert!(store.verifier_integrite().is_ok());
}

#[test]
fn panique_au_milieu_du_lot_rien_n_est_ecrit() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut lot = store.lot().unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(2)),
        )
        .unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(1)),
        )
        .unwrap();
        panic!("coupure simulée au milieu du lot");
    }));
    assert!(r.is_err());
    assert_eq!(seqs(&store, &banc.source), [1]);
    assert_eq!(banc.ajouter(&mut store, 2).en_tete.seq.get(), 2);
    drop(store);
    assert!(banc.ouvrir().unwrap().verifier_integrite().is_ok());
}

/// Copie des fichiers de la base (base + WAL) telle qu'elle se trouve sur disque à l'instant
/// donné : c'est ce que verrait le poste redémarré après un arrêt brutal à cet instant.
fn instantane_disque(banc: &Banc) -> (tempfile::TempDir, std::path::PathBuf) {
    let dossier = tempfile::tempdir().unwrap();
    let fichier = banc.chemin.file_name().unwrap().to_owned();
    let cible = dossier.path().join(&fichier);
    std::fs::copy(&banc.chemin, &cible).unwrap();
    for suffixe in ["-wal", "-journal"] {
        let mut source = banc.chemin.clone().into_os_string();
        source.push(suffixe);
        let source = std::path::PathBuf::from(source);
        if source.exists() {
            let mut dest = cible.clone().into_os_string();
            dest.push(suffixe);
            std::fs::copy(&source, std::path::PathBuf::from(dest)).unwrap();
        }
    }
    (dossier, cible)
}

#[test]
fn arret_brutal_simule_au_milieu_du_lot() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    banc.ajouter(&mut store, 1);
    let (avant, pendant) = {
        let mut lot = store.lot().unwrap();
        for n in 2..=6 {
            lot.sceller_et_ajouter(
                &banc.source,
                &meta(),
                sceller(&banc, TypeEnr::TICKET, canon(n)),
            )
            .unwrap();
            lot.sceller_et_ajouter(
                &banc.source,
                &meta(),
                sceller(&banc, TypeEnr::IMPRESSION, canon_impression(n)),
            )
            .unwrap();
        }
        // Arrêt brutal ici : état du disque avant la validation.
        let pendant = instantane_disque(&banc);
        drop(lot);
        (seqs(&store, &banc.source), pendant)
    };
    assert_eq!(avant, [1]);
    // Lot validé ensuite : l'instantané pris après la validation contient tout le lot.
    let mut lot = store.lot().unwrap();
    for n in 2..=3 {
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(n)),
        )
        .unwrap();
    }
    lot.valider().unwrap();
    let apres = instantane_disque(&banc);
    drop(store);

    // Redémarrage sur l'état « pendant » : base saine, aucune écriture partielle, tête = 1.
    let (_garde, chemin) = pendant;
    let store = StoreLocal::ouvrir(&chemin, banc.mode(), OptionsOuverture::default()).unwrap();
    assert_eq!(seqs(&store, &banc.source), [1]);
    assert!(store.verifier_integrite().is_ok());
    drop(store);
    // Redémarrage sur l'état « après » : le lot validé est entier.
    let (_garde, chemin) = apres;
    let store = StoreLocal::ouvrir(&chemin, banc.mode(), OptionsOuverture::default()).unwrap();
    assert_eq!(seqs(&store, &banc.source), [1, 2, 3]);
}

#[test]
fn lot_sur_deux_chaines_tout_ou_rien() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir_enrole();
    let autre = SourceId::nouveau("P-E01-P06").unwrap();
    let pq2 = SignataireMlDsa87::generer().unwrap();
    let cl2 = SignataireEcdsaP384::generer().unwrap();
    let sig2: [&dyn Signataire; 2] = [&pq2, &cl2];
    store
        .enroler_source(&Enrolement {
            source_id: autre.clone(),
            siren: Siren::nouveau("123456789").unwrap(),
            etab_id: "E01".to_owned(),
            libelle: "Poste 6".to_owned(),
            cle_pq: CleVerification::depuis_signataire(&pq2, Some(autre.clone())),
            cle_cl: CleVerification::depuis_signataire(&cl2, Some(autre.clone())),
            precedente: None,
            enrole_le: Horodatage::depuis_ms_unix(T0).unwrap(),
        })
        .unwrap();
    // Échec sur la seconde chaîne : rien sur aucune des deux.
    {
        let mut lot = store.lot().unwrap();
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::TICKET, canon(1)),
        )
        .unwrap();
        lot.sceller_et_ajouter(&autre, &meta(), |e| {
            e.sceller(
                TypeEnr::IMPRESSION,
                canon_impression(1),
                &banc.politique,
                &sig2,
            )
        })
        .unwrap();
        let r = lot.sceller_et_ajouter(&autre, &meta(), |_| {
            Err::<EnregistrementScelle, _>(std::io::Error::other("échec"))
        });
        assert!(r.is_err());
    }
    assert!(seqs(&store, &banc.source).is_empty());
    assert!(seqs(&store, &autre).is_empty());
    // Succès : les deux chaînes avancent ensemble.
    let mut lot = store.lot().unwrap();
    lot.sceller_et_ajouter(
        &banc.source,
        &meta(),
        sceller(&banc, TypeEnr::TICKET, canon(1)),
    )
    .unwrap();
    lot.sceller_et_ajouter(&autre, &meta(), |e| {
        e.sceller(
            TypeEnr::IMPRESSION,
            canon_impression(1),
            &banc.politique,
            &sig2,
        )
    })
    .unwrap();
    lot.sceller_et_ajouter(
        &banc.source,
        &meta(),
        sceller(&banc, TypeEnr::IMPRESSION, canon_impression(2)),
    )
    .unwrap();
    lot.valider().unwrap();
    assert_eq!(seqs(&store, &banc.source), [1, 2]);
    assert_eq!(seqs(&store, &autre), [1]);
    assert!(store.verifier_integrite().is_ok());
}

#[test]
fn enrolement_et_premier_enregistrement_atomiques() {
    let banc = Banc::nouveau(SOURCE);
    let mut store = banc.ouvrir().unwrap();
    {
        let mut lot = store.lot().unwrap();
        let (_, nouvelle) = lot.enroler_source(&banc.enrolement()).unwrap();
        assert!(nouvelle);
        lot.sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(1)),
        )
        .unwrap();
        // Abandon (arrêt avant validation) : ni source, ni enregistrement.
    }
    assert!(store.sources().unwrap().is_empty());
    let mut lot = store.lot().unwrap();
    let (genese, nouvelle) = lot.enroler_source(&banc.enrolement()).unwrap();
    assert!(nouvelle);
    let premier = lot
        .sceller_et_ajouter(
            &banc.source,
            &meta(),
            sceller(&banc, TypeEnr::IMPRESSION, canon_impression(1)),
        )
        .unwrap();
    assert_eq!(premier.en_tete.prev_hash, genese);
    lot.valider().unwrap();
    assert_eq!(store.sources().unwrap(), std::slice::from_ref(&banc.source));
    assert_eq!(seqs(&store, &banc.source), [1]);
    // Idempotent : la même demande ne recrée rien.
    let mut lot = store.lot().unwrap();
    assert_eq!(
        lot.enroler_source(&banc.enrolement()).unwrap(),
        (genese, false)
    );
    lot.abandonner().unwrap();
    assert!(store.verifier_integrite().is_ok());
}
