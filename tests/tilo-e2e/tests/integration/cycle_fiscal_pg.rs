// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Cycle fiscal d'un poste vu par le serveur réel (PostgreSQL, mTLS) : vente, annulation, avoir,
//! clôtures Z, mensuelles et d'exercice synchronisées puis recalculées depuis la base du serveur ;
//! opérations de formation jamais reçues et refusées si on tente de les envoyer (LEG-INALT-02,
//! CLAUDE.md règles 1, 4 et 5). Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;
use crate::commun_sync as sync;

use std::sync::Arc;

use commun::*;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::Niveau;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::ticket::{NatureTicket, TicketCanonV1};
use tilo_poste_noyau::JeuSignataires as _;
use tilo_poste_noyau::ipc::LigneRetourDto;
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement, ResultatLot};
use tilo_sync::{ErreurSync, FileMemoire};

async fn base_neuve() -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_poste_noyau_{}_1", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

/// Chaîne d'une source relue dans la base du serveur (empreintes recalculées par le dépôt).
async fn relire_serveur(depot: &DepotPg, source: &SourceId) -> Vec<EnregistrementScelle> {
    let dernier = depot.tete(source).await.unwrap().unwrap().dernier_seq;
    let mut enrs = Vec::new();
    for seq in 1..=dernier {
        enrs.push(
            depot
                .lire_enregistrement(source.as_str(), seq)
                .await
                .unwrap()
                .unwrap(),
        );
    }
    enrs
}

// LEG-CONS-03, LEG-CONS-04, LEG-INALT-05 : lignes, corrections et cumuls conservés au serveur à
// l'identique.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn annulation_avoir_clotures_et_formation_vus_du_serveur() {
    let Some(depot) = base_neuve().await else {
        return;
    };
    let depot = Arc::new(depot);
    let b = Banc::nouveau();
    let (reelle, formation) = (
        SourceId::nouveau(POSTE).unwrap(),
        SourceId::nouveau(FORMATION).unwrap(),
    );
    let cles = sync::ClesServeur::nouvelles();
    let trousseau = cles.trousseau();
    let serveur = Arc::new(
        ChaineServeur::nouvelle(
            cles.id.clone(),
            "Serveur de test",
            Siren::nouveau("123456789").unwrap(),
            cles.pq,
            cles.cl,
            version("0.1.0"),
        )
        .unwrap(),
    );
    depot.enroler_serveur(&serveur).await.unwrap();
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: reelle.clone(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: b.signataires.pq().spki_der().to_vec(),
            spki_cl: b.signataires.cl().spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    let pki = sync::Pki::nouvelle();
    let (ecouteur, addr) = sync::ecouteur().await;
    let _srv = sync::demarrer(
        ecouteur,
        pki.config_serveur(),
        tilo_serveur::routeur(tilo_serveur::EtatServeur {
            depot: depot.clone(),
            serveur: serveur.clone(),
            exiger_mtls: true,
        }),
    );
    let client = sync::client(&pki, POSTE, addr, trousseau.clone());

    // 4 janvier : une vente gardée, une vente annulée, un retour partiel (avoir).
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("BIERE", 2000).unwrap();
    let vente = p.valider(&[cb(1000)]).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    let erreur = p.valider(&[cb(250)]).unwrap();
    let annulation = p.annuler(&erreur.numero, "ERREUR_SAISIE", None).unwrap();
    let avoir = p
        .retourner(
            &vente.numero,
            &[LigneRetourDto {
                num: 1,
                quantite_milli: 1000,
            }],
            &[cb(-500)],
            "RETOUR_CLIENT",
            None,
        )
        .unwrap();
    client.synchroniser(&p.file_envoi()).await.unwrap();

    // Formation : une vente et son annulation, dans leur propre chaîne.
    p.entrer_formation("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("BIERE", 9000).unwrap();
    let ecole = p.valider(&[esp(4500)]).unwrap();
    p.annuler(&ecole.numero, "EXERCICE", None).unwrap();
    p.sortir_formation().unwrap();

    // Z du 4 janvier ; au 1er mars, M de janvier et de février puis A de l'exercice 2027.
    b.regler(d(2027, 1, 4), 20, 0);
    p.cloture_z(None).unwrap();
    b.regler(d(2027, 3, 1), 8, 0);
    p.ouvrir_session(fond()).unwrap();
    client.synchroniser(&p.file_envoi()).await.unwrap();
    let seq_local = p.etat().unwrap().reel.tete.seq;
    p.arreter().unwrap();
    drop(p);

    // Le serveur détient exactement la chaîne du poste.
    let recus = relire_serveur(&depot, &reelle).await;
    assert_eq!(u64::try_from(recus.len()).unwrap(), seq_local);
    let locaux = b.relire(POSTE);
    for (recu, local) in recus.iter().zip(&locaux) {
        assert_eq!((recu.hash, &recu.canon), (local.hash, &local.canon));
    }
    verifier_miroirs(&recus);
    assert_eq!(verifier_journal(&recus, 120_000), vec![]);

    // LEG-INALT-02 : annulation et avoir sont de nouvelles écritures, l'original est conservé.
    let tickets: Vec<TicketCanonV1> = recus
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .map(|e| TicketCanonV1::depuis_enregistrement(e).unwrap())
        .collect();
    let natures: Vec<NatureTicket> = tickets.iter().map(|t| t.nature).collect();
    assert_eq!(
        natures,
        [
            NatureTicket::Vente,
            NatureTicket::Vente,
            NatureTicket::Annulation,
            NatureTicket::Retour
        ]
    );
    assert!(annulation.numero != erreur.numero && avoir.numero != vente.numero);

    // Clôtures recalculées depuis les enregistrements du serveur, au code de tilo-verify.
    let clotures = verifier_clotures(&recus);
    let vues: Vec<(Niveau, i64)> = clotures
        .iter()
        .map(|c| (c.cloture.niveau, c.cloture.agregats.ca.ttc))
        .collect();
    // 10,00 + 2,50 - 2,50 - 5,00 : la vente de formation (45,00) n'y entre pas.
    assert_eq!(
        vues,
        [
            (Niveau::J, 500),
            (Niveau::M, 500),
            (Niveau::M, 0),
            (Niveau::A, 500)
        ]
    );

    // Règle 4 : rien de la formation côté serveur, seulement ses deux JET dans la chaîne réelle.
    assert!(recus.iter().all(|e| e.en_tete.source_id == reelle));
    let codes = codes_jet(&recus);
    for code in ["ENTREE_ECOLE", "SORTIE_ECOLE"] {
        assert_eq!(codes.iter().filter(|c| *c == code).count(), 1, "{code}");
    }
    assert!(depot.tete(&formation).await.unwrap().is_none());

    // Un envoi forcé de la chaîne de formation est refusé, même avec un certificat à son nom.
    let enrs_ecole = b.relire(FORMATION);
    assert!(mode_de(&enrs_ecole).iter().all(|m| *m == Mode::Formation));
    let file = FileMemoire::nouvelle(formation.clone());
    for e in &enrs_ecole {
        file.ajouter(e.clone()).unwrap();
    }
    let refus = sync::client(&pki, FORMATION, addr, trousseau)
        .synchroniser(&file)
        .await
        .unwrap_err();
    assert!(matches!(refus, ErreurSync::IdentiteRefusee(_)), "{refus:?}");
    // Ni sous l'identité du poste réel.
    let issue = depot
        .ingerer_lot(&reelle, &enrs_ecole, b"{}")
        .await
        .unwrap();
    assert!(matches!(issue, ResultatLot::Invalide { .. }), "{issue:?}");
    assert!(depot.tete(&formation).await.unwrap().is_none());
    let tete = depot.tete(&reelle).await.unwrap().unwrap();
    assert_eq!((tete.dernier_seq, tete.bloquee), (seq_local, false));
}
