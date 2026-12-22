// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios fiscaux du lot « encaissement » du poste : paniers en attente retrouvés après
//! redémarrage et abandon tracé (F-ENC-09, LEG-INALT-03), prix modifié avec accord d'un
//! responsable et JET `PRIX_MODIFIE` scellé avec le ticket (F-ENC-07, TECH-JET-01),
//! idempotence de la validation (F-ENC-16), bons d'avoir émis par un retour et consommés sans
//! dépasser leur solde (F-COR-03, F-PAI-08, LEG-INALT-02), isolation du mode formation.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement};
use tilo_domain::valeurs::{Code, Libelle};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_poste_noyau::ipc::{
    AutorisationDto, LigneRetourDto, ReglementDto, Reponse, Requete, TypeRemiseDto,
};
use tilo_poste_noyau::{ErreurNoyau, PosteNoyau};

fn responsable() -> Option<AutorisationDto> {
    Some(AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "9999".to_owned(),
    })
}

fn bon(moyen: &str, montant: i64, reference: Option<&str>) -> ReglementDto {
    ReglementDto {
        moyen: moyen.to_owned(),
        montant,
        ref_externe: reference.map(str::to_owned),
    }
}

/// Moyens du banc complétés des bons d'avoir (famille `BON`).
fn moyens_avec_bons() -> MoyensPaiement {
    let mp = |c: &str, f: FamilleMoyen, rendu: bool| MoyenPaiement {
        code: Code::nouveau(c).unwrap(),
        libelle: Libelle::nouveau(c).unwrap(),
        famille: f,
        rendu_autorise: rendu,
        remboursement_autorise: true,
        actif: true,
    };
    MoyensPaiement::nouveau(vec![
        mp("ESPECES", FamilleMoyen::Especes, true),
        mp("CB", FamilleMoyen::Electronique, false),
        mp("AVOIR_EMIS", FamilleMoyen::Bon, false),
        mp("AVOIR_UTILISE", FamilleMoyen::Bon, false),
    ])
    .unwrap()
}

fn demarrer_avec_bons(b: &Banc) -> PosteNoyau {
    let mut cfg = b.config();
    cfg.moyens = moyens_avec_bons();
    PosteNoyau::demarrer(cfg, b.services()).unwrap()
}

#[test]
fn panier_en_attente_retrouve_apres_redemarrage_puis_valide_avec_prix_modifie() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.ajouter_ligne("POMMES", 375).unwrap();
    p.retirer_ligne(2, Some("ERREUR".to_owned())).unwrap();
    // Prix modifié : refusé à un caissier sans accord, accepté avec l'accord d'un responsable.
    assert!(matches!(
        p.modifier_prix(1, 200, "GESTE", None),
        Err(ErreurNoyau::Habilitation(_))
    ));
    assert!(matches!(
        p.modifier_prix(
            1,
            200,
            "GESTE",
            Some(AutorisationDto {
                responsable_id: "OP-1".to_owned(),
                pin: "1234".to_owned(),
            })
        ),
        Err(ErreurNoyau::Habilitation(_))
    ));
    let vue = p.modifier_prix(1, 200, "GESTE", responsable()).unwrap();
    assert_eq!(vue.lignes[0].pu, 200);
    assert_eq!(vue.lignes[0].prix_reference, Some(250));
    let avant = p
        .remise_ligne(
            3,
            tilo_poste_noyau::ipc::RemiseDto {
                type_remise: TypeRemiseDto::Pourcent {
                    points_de_base: 1000,
                },
                libelle: "-10 %".to_owned(),
                motif: None,
            },
        )
        .unwrap();
    let commande = avant.commande.clone().unwrap();
    let attente = p.mettre_en_attente(Some("Table 4".to_owned())).unwrap();
    assert_eq!(attente.len(), 1);
    assert_eq!(attente[0].nom.as_deref(), Some("Table 4"));
    assert_eq!(attente[0].ttc, avant.totaux.ttc);
    assert_eq!(attente[0].nb_lignes, 2);
    let vide = p.panier().unwrap();
    assert!(vide.lignes.is_empty());
    assert_eq!(vide.nb_en_attente, 1);
    // Rien n'est scellé par la mise en attente (panier non fiscal).
    let tete = p.etat().unwrap().reel.tete.seq;
    p.arreter().unwrap();
    drop(p);

    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let liste = p.paniers_attente().unwrap();
    assert_eq!(liste.len(), 1, "panier retrouvé intact après redémarrage");
    let repris = p.reprendre_panier(&liste[0].id).unwrap();
    assert_eq!(repris.lignes, avant.lignes);
    assert_eq!(repris.totaux, avant.totaux);
    assert_eq!(repris.commande.as_deref(), Some(commande.as_str()));
    assert!(p.paniers_attente().unwrap().is_empty());
    assert!(p.etat().unwrap().reel.tete.seq > tete);
    let ttc = repris.totaux.ttc;
    let t = p.valider_commande(&[cb(ttc)], Some(&commande)).unwrap();
    // Idempotence : la relance rend le même ticket, sans second scellement.
    let tete = p.etat().unwrap().reel.tete.seq;
    let relance = p.valider_commande(&[cb(ttc)], Some(&commande)).unwrap();
    assert_eq!(relance.numero, t.numero);
    assert_eq!(p.etat().unwrap().reel.tete.seq, tete);
    assert!(matches!(
        p.valider_commande(&[cb(ttc)], Some("P-E01-P01-PANIER-0-99")),
        Err(ErreurNoyau::Interdit(_))
    ));
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    // Le JET PRIX_MODIFIE suit immédiatement le ticket et le cite.
    let i = enrs
        .iter()
        .position(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .unwrap();
    let canon = TicketCanonV1::depuis_enregistrement(&enrs[i]).unwrap();
    assert_eq!(canon.lignes[0].prix_reference, Some(250));
    assert_eq!(canon.lignes[0].pu, 200);
    let ev = tilo_fiscal::jet::EvenementJet::depuis_canon(&enrs[i + 1].canon).unwrap();
    assert_eq!(ev.code.nom(), "PRIX_MODIFIE");
    assert_eq!(
        ev.details.get("prix_reference"),
        Some(&ValeurCanonique::Entier(250))
    );
    assert_eq!(
        ev.details.get("prix_applique"),
        Some(&ValeurCanonique::Entier(200))
    );
    assert_eq!(
        ev.details.get("article"),
        Some(&ValeurCanonique::chaine("CAFE"))
    );
    assert_eq!(
        ev.details.get("motif"),
        Some(&ValeurCanonique::chaine("GESTE"))
    );
    assert_eq!(
        codes_jet(&enrs)
            .iter()
            .filter(|c| *c == "PRIX_MODIFIE")
            .count(),
        1
    );
}

#[test]
fn abandon_d_un_panier_en_attente_trace_et_formation_isolee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("BIERE", 2000).unwrap();
    let id = p.mettre_en_attente(None).unwrap()[0].id.clone();
    assert!(matches!(
        p.mettre_en_attente(None),
        Err(ErreurNoyau::PanierVide)
    ));
    // Reprise refusée avec un panier non vide en cours.
    p.ajouter_ligne("CAFE", 1000).unwrap();
    assert!(matches!(
        p.reprendre_panier(&id),
        Err(ErreurNoyau::Interdit(_))
    ));
    p.abandonner_panier("CLIENT_PARTI").unwrap();
    // Formation : les paniers en attente du réel n'y sont pas visibles.
    p.entrer_formation("RESP-1", "9999").unwrap();
    assert!(p.paniers_attente().unwrap().is_empty());
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    assert_eq!(p.mettre_en_attente(None).unwrap().len(), 1);
    p.sortir_formation().unwrap();
    assert_eq!(p.paniers_attente().unwrap().len(), 1);
    assert!(matches!(
        p.abandonner_attente(&id, "  "),
        Err(ErreurNoyau::Metier(_))
    ));
    assert!(
        p.abandonner_attente(&id, "CLIENT_PARTI")
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        p.reprendre_panier(&id),
        Err(ErreurNoyau::Metier(_))
    ));
    p.arreter().unwrap();
    drop(p);
    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let abandons: Vec<_> = jets(&enrs)
        .into_iter()
        .filter(|e| e.code.nom() == "VENTE_ABANDONNEE")
        .collect();
    assert_eq!(abandons.len(), 2);
    let a = &abandons[1];
    assert_eq!(
        a.details.get("commande"),
        Some(&ValeurCanonique::chaine(&id))
    );
    assert_eq!(
        a.details.get("nb_lignes"),
        Some(&ValeurCanonique::Entier(1))
    );
    assert_eq!(
        a.details.get("montant_ttc"),
        Some(&ValeurCanonique::Entier(1000))
    );
    // Le panier de formation reste dans son fichier, séparé.
    assert!(b.dir.path().join("attente-F-E01-P01.json").exists());
}

#[test]
fn bon_d_avoir_emis_par_un_retour_puis_consomme_sans_depasser_son_solde() {
    let b = Banc::nouveau();
    let p = demarrer_avec_bons(&b);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    // AVOIR_EMIS interdit sur une vente.
    p.ajouter_ligne("BIERE", 2000).unwrap();
    assert!(matches!(
        p.valider(&[bon("AVOIR_EMIS", 1000, None)]),
        Err(ErreurNoyau::Metier(_))
    ));
    let vente = p.valider(&[cb(1000)]).unwrap();
    // Retour d'une bière remboursé par un bon : le bon porte le numéro du ticket de retour.
    let lignes = [LigneRetourDto {
        num: 1,
        quantite_milli: 1000,
    }];
    let eval = p.evaluer_retour(&vente.numero, &lignes).unwrap();
    assert_eq!(eval.remboursement, -500);
    assert!(matches!(
        p.retourner(
            &vente.numero,
            &lignes,
            &[bon("AVOIR_UTILISE", -500, Some(&vente.numero))],
            "RETOUR_CLIENT",
            None
        ),
        Err(ErreurNoyau::Metier(_))
    ));
    let retour = p
        .retourner(
            &vente.numero,
            &lignes,
            &[bon("AVOIR_EMIS", -500, None)],
            "RETOUR_CLIENT",
            None,
        )
        .unwrap();
    let s = p.solde_avoir(&retour.numero).unwrap();
    assert_eq!((s.emis, s.utilise, s.solde), (500, 0, 500));
    assert!(matches!(
        p.solde_avoir(&vente.numero),
        Err(ErreurNoyau::Metier(_))
    ));

    // Utilisation partielle : 250 sur 500.
    p.ajouter_ligne("CAFE", 1000).unwrap();
    let achat = p
        .valider(&[bon("AVOIR_UTILISE", 250, Some(&retour.numero))])
        .unwrap();
    assert_eq!(p.solde_avoir(&retour.numero).unwrap().solde, 250);
    // Au-delà du solde, sans référence, ou bon inconnu : refusé, rien n'est scellé.
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let tete = p.etat().unwrap().reel.tete.seq;
    for r in [
        vec![bon("AVOIR_UTILISE", 300, Some(&retour.numero)), cb(200)],
        vec![bon("AVOIR_UTILISE", 200, None), cb(300)],
        vec![bon("AVOIR_UTILISE", 200, Some("E01-P99-1")), cb(300)],
        vec![
            bon("AVOIR_UTILISE", 200, Some(&retour.numero)),
            bon("AVOIR_UTILISE", 100, Some(&retour.numero)),
            cb(200),
        ],
    ] {
        assert!(
            matches!(p.valider(&r), Err(ErreurNoyau::Metier(_))),
            "{r:?}"
        );
    }
    assert_eq!(p.etat().unwrap().reel.tete.seq, tete);
    p.valider(&[bon("AVOIR_UTILISE", 250, Some(&retour.numero)), cb(250)])
        .unwrap();
    assert_eq!(p.solde_avoir(&retour.numero).unwrap().solde, 0);
    // L'annulation d'un achat payé par bon restitue le solde (déduit des enregistrements).
    p.annuler(&achat.numero, "ERREUR_CAISSE", None).unwrap();
    let s = p.solde_avoir(&retour.numero).unwrap();
    assert_eq!((s.utilise, s.solde), (250, 250));
    // Z : les avoirs émis et utilisés sont ventilés par moyen.
    b.regler(d(2027, 1, 4), 20, 0);
    let rx = p.rapport_x(false).unwrap();
    let moyens: Vec<&str> = rx.moyens.iter().map(|m| m.moyen.as_str()).collect();
    assert!(
        moyens.contains(&"AVOIR_EMIS") && moyens.contains(&"AVOIR_UTILISE"),
        "{moyens:?}"
    );
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);
    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

#[test]
fn ipc_json_des_paniers_en_attente_et_du_solde() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    let r: Requete =
        serde_json::from_str(r#"{"type":"MODIFIER_PRIX","num":1,"pu":100,"motif":"GESTE"}"#)
            .unwrap();
    assert_eq!(p.traiter(r).unwrap_err().code, "HABILITATION");
    let r: Requete =
        serde_json::from_str(r#"{"type":"METTRE_EN_ATTENTE","nom":"Comptoir"}"#).unwrap();
    let Reponse::PaniersAttente(l) = p.traiter(r).unwrap() else {
        panic!("PANIERS_ATTENTE attendu");
    };
    let r: Requete = serde_json::from_str(&format!(
        r#"{{"type":"REPRENDRE_PANIER","id":"{}"}}"#,
        l[0].id
    ))
    .unwrap();
    let Reponse::Panier(v) = p.traiter(r).unwrap() else {
        panic!("PANIER attendu");
    };
    let r: Requete = serde_json::from_str(&format!(
        r#"{{"type":"VALIDER","reglements":[{{"moyen":"CB","montant":250}}],"commande":"{}"}}"#,
        v.commande.unwrap()
    ))
    .unwrap();
    assert!(matches!(p.traiter(r).unwrap(), Reponse::Ticket(_)));
    // Ancienne forme de VALIDER (sans commande) toujours acceptée.
    let r: Requete = serde_json::from_str(r#"{"type":"VALIDER","reglements":[]}"#).unwrap();
    assert_eq!(p.traiter(r).unwrap_err().code, "PANIER_VIDE");
    let r: Requete = serde_json::from_str(r#"{"type":"SOLDE_AVOIR","numero":"X"}"#).unwrap();
    assert_eq!(p.traiter(r).unwrap_err().code, "REFUS_METIER");
}
