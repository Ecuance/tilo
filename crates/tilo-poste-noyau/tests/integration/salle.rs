// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios du service à table au poste (F-RES-01, F-RES-02, F-RES-04, F-RES-05) : tables
//! ouvertes retrouvées après redémarrage, envoi différentiel en préparation, transfert et fusion
//! tracés hors chaîne fiscale, partage par article (un ticket par part) et en parts égales (un
//! ticket, N règlements, D-RES-01, D-RES-02), abandon tracé (LEG-INALT-03), isolation du mode
//! formation (CLAUDE.md règle 4).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_poste_noyau::ErreurNoyau;
use tilo_poste_noyau::ipc::{ModePartageDto, PartScissionDto, Reponse, Requete};

#[test]
fn service_a_table_complet() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let plan = p.plan_salle().unwrap();
    assert_eq!(
        plan.version, None,
        "aucun plan reçu : codes de table libres"
    );
    let tete_depart = p.etat().unwrap().reel.tete.seq;

    // Table 1 : deux lignes, envoi en préparation (poste par défaut, écran de cuisine).
    let t = p.ouvrir_table("T1", Some(2)).unwrap();
    assert_eq!(t.couverts, 2);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let Reponse::Table(t) = p
        .traiter(Requete::OuvrirTable {
            table: "T1".to_owned(),
            couverts: None,
        })
        .unwrap()
    else {
        panic!("vue de table attendue")
    };
    assert_eq!(t.non_envoyees, vec![1, 2]);
    assert!(matches!(
        p.mettre_en_attente(None),
        Err(ErreurNoyau::Interdit(_))
    ));
    let envoi = p.envoyer_preparation().unwrap();
    assert_eq!(envoi.bons.len(), 1);
    assert_eq!(envoi.bons[0].poste, "CUISINE");
    assert_eq!(envoi.bons[0].nature, "ENVOI");
    assert_eq!(envoi.bons[0].sortie, "ECRAN");
    assert_eq!(envoi.bons[0].lignes.len(), 2);
    assert_eq!(envoi.bons_en_attente, 1);
    assert!(matches!(
        p.envoyer_preparation(),
        Err(ErreurNoyau::Metier(_))
    ));
    // Envoi différentiel : une ligne ajoutée, une retirée → un bon d'envoi et un d'annulation.
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.retirer_ligne(2, Some("ERREUR".to_owned())).unwrap();
    let envoi = p.envoyer_preparation().unwrap();
    let natures: Vec<_> = envoi.bons.iter().map(|b| b.nature.as_str()).collect();
    assert_eq!(natures, vec!["ENVOI", "ANNULATION"]);
    assert_eq!(envoi.bons[1].rang, 3);
    assert_eq!(envoi.bons_en_attente, 3);
    let plan = p.poser_table().unwrap();
    assert!(plan.active.is_none());
    let t1 = plan.hors_plan.iter().find(|t| t.code == "T1").unwrap();
    let o = t1.ouverte.as_ref().unwrap();
    assert_eq!(o.nb_lignes, 2);
    assert!(!o.a_envoyer);
    assert!(p.panier().unwrap().lignes.is_empty());

    // Table 2 ouverte puis transférée en T3, puis fusionnée dans T1.
    p.ouvrir_table("T2", Some(2)).unwrap();
    p.ajouter_ligne("BIERE", 2000).unwrap();
    p.poser_table().unwrap();
    let plan = p.transferer_table("T2", "T3").unwrap();
    assert!(plan.hors_plan.iter().any(|t| t.code == "T3"));
    assert!(!plan.hors_plan.iter().any(|t| t.code == "T2"));
    assert!(matches!(
        p.transferer_table("T3", "T1"),
        Err(ErreurNoyau::Interdit(_))
    ));
    let plan = p.fusionner_tables("T3", "T1").unwrap();
    let t1 = plan.hors_plan.iter().find(|t| t.code == "T1").unwrap();
    let o = t1.ouverte.as_ref().unwrap();
    assert_eq!(o.couverts, 4);
    assert_eq!(o.nb_lignes, 3);
    assert!(o.a_envoyer, "les lignes de T3 n'ont jamais été envoyées");
    let natures: Vec<_> = plan.journal.iter().map(|e| e.nature.as_str()).collect();
    assert!(natures.contains(&"TRANSFERT") && natures.contains(&"FUSION"));
    // Rien de fiscal n'a été scellé par le service à table.
    assert_eq!(
        p.etat().unwrap().reel.tete.seq,
        tete_depart + 1,
        "JET LIGNE_SUPPRIMEE seulement"
    );

    // Partage : calculs au centime par tilo-domain (somme exacte, D-RES-02).
    let t = p.ouvrir_table("T1", None).unwrap();
    let total = t.panier.totaux.ttc;
    let biere = t
        .panier
        .lignes
        .iter()
        .find(|l| l.code_article == "BIERE")
        .unwrap()
        .num;
    p.affecter_couvert(1, Some(1)).unwrap();
    p.affecter_couvert(biere, Some(3)).unwrap();
    assert!(matches!(
        p.affecter_couvert(1, Some(5)),
        Err(ErreurNoyau::Metier(_))
    ));
    let egales = p
        .calculer_partage(&ModePartageDto::PartsEgales { parts: 3 })
        .unwrap();
    assert_eq!(egales.parts.iter().sum::<i64>(), total);
    assert_eq!(egales.parts.len(), 3);
    let couverts = p.calculer_partage(&ModePartageDto::ParCouvert).unwrap();
    assert_eq!(couverts.parts.len(), 4);
    assert_eq!(couverts.parts.iter().sum::<i64>(), total);
    let montants = p
        .calculer_partage(&ModePartageDto::Montants {
            montants: vec![300],
        })
        .unwrap();
    assert_eq!(montants.parts, vec![300, total - 300]);

    // Par article : une bière sur deux forme une part, encaissée seule (un ticket).
    let part = p
        .scinder_table(&[PartScissionDto {
            num: biere,
            quantite_milli: 1000,
        }])
        .unwrap();
    assert!(part.partage_en_cours);
    assert_eq!(part.panier.lignes.len(), 1);
    assert!(matches!(
        p.abandonner_panier("ERREUR"),
        Err(ErreurNoyau::Interdit(_))
    ));
    let ttc_part = part.panier.totaux.ttc;
    assert_eq!(ttc_part, 500);
    let ticket_part = p
        .valider_commande(&[cb(ttc_part)], part.panier.commande.as_deref())
        .unwrap();
    assert_eq!(ticket_part.totaux.ttc, 500);
    let plan = p.plan_salle().unwrap();
    let o = plan
        .hors_plan
        .iter()
        .find(|t| t.code == "T1")
        .unwrap()
        .ouverte
        .clone()
        .unwrap();
    assert_eq!(o.ttc, total - 500, "le reste demeure sur la table");

    // Parts égales : un seul ticket, deux règlements calculés par Rust.
    let t = p.ouvrir_table("T1", None).unwrap();
    let reste = t.panier.totaux.ttc;
    let parts = p
        .calculer_partage(&ModePartageDto::PartsEgales { parts: 2 })
        .unwrap();
    let ticket = p
        .valider_commande(
            &[cb(parts.parts[0]), esp(parts.parts[1])],
            t.panier.commande.as_deref(),
        )
        .unwrap();
    assert_eq!(ticket.totaux.ttc, reste);
    assert_eq!(ticket.reglements.len(), 2);
    let plan = p.plan_salle().unwrap();
    assert!(
        plan.hors_plan.is_empty(),
        "table libérée après encaissement"
    );

    // Table retrouvée après redémarrage, puis abandonnée (JET VENTE_ABANDONNEE).
    p.ouvrir_table("T4", None).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.envoyer_preparation().unwrap();
    p.poser_table().unwrap();
    p.arreter().unwrap();
    drop(p);
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let plan = p.plan_salle().unwrap();
    assert_eq!(plan.hors_plan.len(), 1);
    assert_eq!(plan.bons_en_attente, 4, "file des bons conservée");
    let t = p.ouvrir_table("T4", None).unwrap();
    assert_eq!(t.panier.lignes.len(), 1);
    assert!(t.non_envoyees.is_empty());
    p.abandonner_panier("CLIENT_PARTI").unwrap();
    assert!(p.plan_salle().unwrap().hors_plan.is_empty());
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let tickets: Vec<_> = enrs
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .map(|e| TicketCanonV1::depuis_enregistrement(e).unwrap())
        .collect();
    assert_eq!(tickets.len(), 2, "un ticket pour la part, un pour le reste");
    assert!(codes_jet(&enrs).contains(&"VENTE_ABANDONNEE".to_owned()));
}

#[test]
fn service_a_table_en_formation_isole() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ouvrir_table("T1", None).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.poser_table().unwrap();
    p.entrer_formation("RESP-1", "9999").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let plan = p.plan_salle().unwrap();
    assert!(plan.hors_plan.is_empty(), "registre de formation séparé");
    p.ouvrir_table("T1", None).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let envoi = p.envoyer_preparation().unwrap();
    assert_eq!(envoi.bons.len(), 1);
    assert_eq!(
        envoi.bons_en_attente, 0,
        "aucun bon de formation transmis au serveur"
    );
    p.poser_table().unwrap();
    p.sortir_formation().unwrap();
    let plan = p.plan_salle().unwrap();
    assert_eq!(plan.hors_plan.len(), 1);
    assert_eq!(plan.bons_en_attente, 0);
    p.arreter().unwrap();
}
