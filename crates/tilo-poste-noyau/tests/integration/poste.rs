// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénarios du noyau hors ligne : démarrage → connexion → session → ventes → annulation →
//! retours → mouvement → fermeture → Z ; cascade M / A et exercice suivant ; redémarrage avec
//! état identique ; changement de version ; base altérée refusée ; isolation de la formation ;
//! IPC sérialisée.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::verifier_journal;
use tilo_poste_noyau::ErreurNoyau;
use tilo_poste_noyau::ipc::{
    ComptageDto, CoupureDto, LigneRetourDto, ModePoste, NatureMouvementDto, RemiseDto, Reponse,
    Requete, TypeRemiseDto,
};

fn comptage(coupures: &[(u32, u32)], cb: i64) -> ComptageDto {
    ComptageDto {
        coupures: coupures
            .iter()
            .map(|&(valeur, nombre)| CoupureDto { valeur, nombre })
            .collect(),
        autres: BTreeMap::from([("CB".to_owned(), cb)]),
    }
}

fn retour(num: u32, milli: i64) -> Vec<LigneRetourDto> {
    vec![LigneRetourDto {
        num,
        quantite_milli: milli,
    }]
}

#[test]
fn scenario_complet_hors_ligne_jusqu_au_z() {
    let b = Banc::nouveau();
    let p = b.demarrer();

    // Connexion exigée ; PIN refusé journalisé (ECHEC_CONNEXION).
    assert!(matches!(
        p.ouvrir_session(fond()),
        Err(ErreurNoyau::NonConnecte)
    ));
    assert!(matches!(
        p.connecter("OP-1", "0000"),
        Err(ErreurNoyau::AuthentificationRefusee)
    ));
    assert_eq!(p.connecter("OP-1", "1234").unwrap().role, "CAISSIER");
    assert!(matches!(
        p.ajouter_ligne("CAFE", 1000),
        Err(ErreurNoyau::SessionRequise)
    ));
    b.regler(d(2027, 1, 4), 8, 30);
    assert_eq!(p.ouvrir_session(fond()).unwrap().fond, 10_000);

    // Vente 1 : 2 cafés (10 %), 1 bière (20 %), 1,5 kg de pommes (5,5 %), 20 € en espèces.
    b.regler(d(2027, 1, 4), 9, 0);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let vp = p.ajouter_ligne("POMMES", 1500).unwrap();
    assert_eq!(vp.totaux.ttc, 1524);
    let v1 = p.valider(&[esp(2000)]).unwrap();
    assert_eq!((v1.totaux.ttc, v1.reglements[0].rendu), (1524, 476));
    assert!(v1.hors_ligne, "aucune synchronisation : vente hors ligne");
    assert!(v1.marquages.is_empty());
    assert_eq!(v1.numero, "E01-P01-00000001");

    // Vente 2 : ligne retirée (JET LIGNE_SUPPRIMEE), remise de 10 % sur 3 cafés, CB.
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.ajouter_ligne("CAFE", 3000).unwrap();
    p.retirer_ligne(2, Some("ERREUR".to_owned())).unwrap();
    let vp = p
        .remise_ligne(
            3,
            RemiseDto {
                type_remise: TypeRemiseDto::Pourcent {
                    points_de_base: 1000,
                },
                libelle: "Fidélité".to_owned(),
                motif: Some("FIDELITE".to_owned()),
            },
        )
        .unwrap();
    assert_eq!(vp.totaux.ttc, 500 + 675);
    let v2 = p.valider(&[cb(1175)]).unwrap();
    assert_eq!(
        v2.lignes.iter().map(|l| l.num).collect::<Vec<_>>(),
        [1, 3],
        "numéros non contigus après suppression"
    );

    // Vente 3 : 4 cafés avec remise de ticket de 1 €.
    p.ajouter_ligne("CAFE", 4000).unwrap();
    p.remise_ticket(RemiseDto {
        type_remise: TypeRemiseDto::Montant { centimes: 100 },
        libelle: "Geste commercial".to_owned(),
        motif: None,
    })
    .unwrap();
    let v3 = p.valider(&[cb(900)]).unwrap();
    assert_eq!(v3.totaux.ttc, 900);

    // Abandon d'un panier (JET VENTE_ABANDONNEE).
    p.ajouter_ligne("BIERE", 2000).unwrap();
    p.abandonner_panier("CLIENT_PARTI").unwrap();

    // Annulation de la vente 2 (reconstruction vérifiée : trous de numéros, remise manuelle).
    b.regler(d(2027, 1, 4), 10, 0);
    let a2 = p.annuler(&v2.numero, "ERREUR_SAISIE", None).unwrap();
    assert_eq!((a2.nature.as_str(), a2.totaux.ttc), ("ANNULATION", -1175));
    assert_eq!(a2.origine.as_deref(), Some(v2.numero.as_str()));
    assert!(matches!(
        p.annuler(&v2.numero, "ERREUR_SAISIE", None),
        Err(ErreurNoyau::Fiscal(_))
    ));

    // Retours partiels de la vente 1 : un café, deux fois ; le troisième est refusé.
    let r1 = p
        .retourner(&v1.numero, &retour(1, 1000), &[esp(-250)], "RETOUR", None)
        .unwrap();
    assert_eq!((r1.nature.as_str(), r1.totaux.ttc), ("RETOUR", -250));
    p.retourner(&v1.numero, &retour(1, 1000), &[esp(-250)], "RETOUR", None)
        .unwrap();
    assert!(
        p.retourner(&v1.numero, &retour(1, 1000), &[esp(-250)], "RETOUR", None)
            .is_err()
    );
    // Retour d'un café de la vente 3 : part de remise de ticket reprise au prorata (25).
    let r3 = p
        .retourner(&v3.numero, &retour(1, 1000), &[cb(-225)], "RETOUR", None)
        .unwrap();
    assert_eq!(r3.totaux.ttc, -225);
    assert!(matches!(
        p.annuler("E01-P01-99999999", "X", None),
        Err(ErreurNoyau::DocumentInconnu(_))
    ));

    // Prélèvement de 50 € vers le coffre.
    let s = p
        .mouvement_especes(
            NatureMouvementDto::Prelevement,
            5000,
            "COFFRE",
            None,
            Some("PIECE-1".to_owned()),
        )
        .unwrap();
    let attendu = 10_000 + 1524 - 250 - 250 - 5000;
    assert_eq!(s.attendu_especes, attendu);
    assert_eq!(s.nb_tickets, 7);

    // Fermeture : 60 € comptés, écart −0,24 € (sous le seuil) ; CB conforme.
    b.regler(d(2027, 1, 4), 19, 0);
    let f = p
        .fermer_session(comptage(&[(2000, 3)], 900 - 225), None)
        .unwrap();
    assert_eq!(
        (f.attendu, f.compte, f.ecart),
        (attendu, Some(6000), Some(-24))
    );

    // Z : CA = ventes − corrections ; grand total perpétuel ; espèces séparées du CA.
    b.regler(d(2027, 1, 4), 20, 0);
    let z = p.cloture_z(None).unwrap();
    assert_eq!(z.len(), 1, "pas de M le 4 janvier");
    let ca = 1524 + 1175 + 900 - 1175 - 250 - 250 - 225;
    assert_eq!((z[0].niveau.as_str(), z[0].ca.ttc), ("J", ca));
    assert_eq!(z[0].perpetuel_ttc, ca);
    assert_eq!(z[0].especes_attendu, Some(attendu));

    // Journée close : plus aucune écriture datée du 4 (LEG-CLOT-05).
    assert!(matches!(
        p.ouvrir_session(fond()),
        Err(ErreurNoyau::Fiscal(_))
    ));

    // Duplicatas (JET DUPLICATA, rang croissant).
    assert_eq!(
        p.duplicata(&v1.numero, "CLIENT").unwrap().marquages,
        ["DUPLICATA 1"]
    );
    // Dès le 2e duplicata : accord d'un responsable (D-INA-06).
    let accord = tilo_poste_noyau::ipc::AutorisationDto {
        responsable_id: "RESP-1".to_owned(),
        pin: "9999".to_owned(),
    };
    assert_eq!(
        p.duplicata_autorise(&v1.numero, "CLIENT", Some(accord))
            .unwrap()
            .marquages,
        ["DUPLICATA 2"]
    );

    let etat = p.etat().unwrap();
    assert_eq!(etat.reel.date_close.as_deref(), Some("2027-01-04"));
    assert_eq!(etat.reel.nb_tickets, 7);
    assert!(!etat.en_ligne);
    assert_eq!(etat.en_attente_sync, etat.reel.tete.seq);
    p.deconnecter().unwrap();
    p.arreter().unwrap();
    drop(p);

    // Relecture vérifiée de la chaîne réelle : JET conformes, journal sans anomalie.
    let enrs = b.relire(POSTE);
    let codes = codes_jet(&enrs);
    for attendu in [
        "DEMARRAGE",
        "ECHEC_CONNEXION",
        "CONNEXION",
        "LIGNE_SUPPRIMEE",
        "VENTE_ABANDONNEE",
        "CLOTURE_EFFECTUEE",
        "DUPLICATA",
        "DECONNEXION",
        "ARRET",
    ] {
        assert!(
            codes.iter().any(|c| c == attendu),
            "{attendu} absent : {codes:?}"
        );
    }
    // Premier enregistrement : enrôlement de la source (même lot que la genèse), puis DEMARRAGE.
    assert_eq!(
        codes.iter().take(2).map(String::as_str).collect::<Vec<_>>(),
        ["CLE_ENROLEMENT", "DEMARRAGE"]
    );
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let echec = jets(&enrs)
        .into_iter()
        .find(|e| e.code.nom() == "ECHEC_CONNEXION")
        .unwrap();
    assert!(
        !format!("{:?}", echec.details).contains("0000"),
        "le PIN n'est jamais journalisé"
    );
}

// TECH-CLOT-01 : cascade J, M, A. LEG-CLOT-03, TECH-CLOT-02 : perpétuel conservé d'un exercice à
// l'autre.
#[test]
fn cascade_mensuelle_puis_exercice_et_exercice_suivant() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let vendre = |p: &tilo_poste_noyau::PosteNoyau, date| {
        b.regler(date, 9, 0);
        p.ouvrir_session(fond()).unwrap();
        p.ajouter_ligne("CAFE", 1000).unwrap();
        p.valider(&[cb(250)]).unwrap();
        b.regler(date, 20, 0);
        p.cloture_z(None).unwrap()
    };
    // 31 janvier : Z puis M en cascade ; la session ouverte est fermée d'office avant le Z.
    let c = vendre(&p, d(2027, 1, 31));
    assert_eq!(
        c.iter().map(|c| c.niveau.as_str()).collect::<Vec<_>>(),
        ["J", "M"]
    );
    // 28 février, fin d'exercice : Z, M, A ; l'exercice suivant est ouvert.
    let c = vendre(&p, d(2027, 2, 28));
    assert_eq!(
        c.iter().map(|c| c.niveau.as_str()).collect::<Vec<_>>(),
        ["J", "M", "A"]
    );
    assert_eq!(c[2].ca.ttc, 500);
    assert_eq!(c[2].perpetuel_ttc, 500, "perpétuel jamais remis à zéro");
    assert_eq!(p.etat().unwrap().reel.exercice, "2027-2028");
    let c = vendre(&p, d(2027, 3, 1));
    assert_eq!(c[0].perpetuel_ttc, 750);
    p.arreter().unwrap();
    drop(p);

    // Redémarrage : moteur reconstruit à travers la clôture d'exercice.
    let p = b.demarrer();
    assert_eq!(p.etat().unwrap().reel.exercice, "2027-2028");
    p.connecter("OP-1", "1234").unwrap();
    let c = vendre(&p, d(2027, 3, 2));
    assert_eq!(c[0].perpetuel_ttc, 1000);
}

#[test]
fn redemarrage_reconstruit_un_etat_identique() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("POMMES", 1500).unwrap();
    let v1 = p.valider(&[esp(1100)]).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.valider(&[cb(500)]).unwrap();
    p.mouvement_especes(NatureMouvementDto::Apport, 2000, "MONNAIE", None, None)
        .unwrap();
    let avant = p.etat().unwrap();
    drop(p); // arrêt brutal : pas de JET ARRET

    let p = b.demarrer();
    let apres = p.etat().unwrap();
    assert_eq!(apres.reel.session, avant.reel.session);
    assert_eq!(apres.reel.date_close, avant.reel.date_close);
    assert_eq!(apres.reel.dernieres_clotures, avant.reel.dernieres_clotures);
    assert_eq!(apres.reel.exercice, avant.reel.exercice);
    assert_eq!(apres.reel.nb_tickets, avant.reel.nb_tickets);
    assert_eq!(apres.formation, avant.formation);
    assert_eq!(
        apres.reel.tete.seq,
        avant.reel.tete.seq + 1,
        "un DEMARRAGE de plus"
    );
    assert!(apres.operateur.is_none());

    // Le travail continue : annulation d'un ticket d'avant le redémarrage, fermeture, Z.
    p.connecter("OP-1", "1234").unwrap();
    let a = p.annuler(&v1.numero, "ERREUR_SAISIE", None).unwrap();
    assert_eq!(a.totaux.ttc, -v1.totaux.ttc);
    let z = p.cloture_z(None).unwrap();
    assert_eq!(z[0].ca.ttc, 500);
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    let demarrages: Vec<_> = jets(&enrs)
        .into_iter()
        .filter(|e| e.code.nom() == "DEMARRAGE")
        .collect();
    assert_eq!(demarrages.len(), 2);
    assert_eq!(
        demarrages[1].details.get("arret_anormal"),
        Some(&ValeurCanonique::Booleen(true))
    );
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

// LEG-VERS-03 : version visible dans l'état du poste et changement inscrit au JET.
#[test]
fn changement_de_version_justifie_au_jet() {
    let mut b = Banc::nouveau();
    let p = b.demarrer();
    p.arreter().unwrap();
    drop(p);
    b.version = version("0.2.0");
    let p = b.demarrer();
    assert_eq!(p.etat().unwrap().version, b.version.as_str());
    drop(p);
    let enrs = b.relire(POSTE);
    assert_eq!(
        codes_jet(&enrs),
        [
            "CLE_ENROLEMENT",
            "DEMARRAGE",
            "ARRET",
            "DEMARRAGE",
            "VERSION_LOGICIEL"
        ]
    );
    let vl = jets(&enrs).pop().unwrap();
    assert_eq!(
        vl.details.get("justification_ref"),
        Some(&ValeurCanonique::chaine("ATTESTATION-TEST-1"))
    );
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

#[test]
fn base_alteree_refus_de_demarrer() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let v = p.valider(&[cb(500)]).unwrap();
    p.arreter().unwrap();
    drop(p);

    // Un administrateur contourne les triggers et remplace le canon d'une vente.
    let conn = rusqlite::Connection::open(b.chemin(POSTE)).unwrap();
    let mut recreer = Vec::new();
    for t in ["enregistrement_no_upd", "enregistrement_no_del"] {
        let ddl: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name = ?1", [t], |r| {
                r.get(0)
            })
            .unwrap();
        conn.execute_batch(&format!("DROP TRIGGER {t}")).unwrap();
        recreer.push(ddl);
    }
    conn.execute(
        "UPDATE enregistrement SET canon = (SELECT canon FROM enregistrement WHERE seq = ?1 - 1)          WHERE seq = ?1",
        [i64::try_from(v.seq).unwrap()],
    )
    .unwrap();
    for ddl in recreer {
        conn.execute_batch(&ddl).unwrap();
    }
    drop(conn);

    let refus = tilo_poste_noyau::PosteNoyau::demarrer(b.config(), b.services());
    assert!(
        matches!(refus, Err(ErreurNoyau::BaseAlteree(_))),
        "{refus:?}"
    );
}

// TECH-ECOLE-01, LEG-SECU-04 : chaîne séparée, marquage, opérateur, aucun effet sur les totaux
// réels.
#[test]
fn formation_strictement_isolee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let reel = p.valider(&[esp(500)]).unwrap();
    let session_reelle = p.etat().unwrap().reel.session;

    // Entrée réservée à un responsable.
    assert!(matches!(
        p.entrer_formation("OP-1", "1234"),
        Err(ErreurNoyau::Habilitation(_))
    ));
    let etat = p.entrer_formation("RESP-1", "9999").unwrap();
    assert_eq!(
        (etat.mode, etat.marquages.clone()),
        (ModePoste::Formation, vec!["FORMATION".to_owned()])
    );
    assert!(matches!(
        p.ajouter_ligne("CAFE", 1000),
        Err(ErreurNoyau::SessionRequise)
    ));
    p.ouvrir_session(fond()).unwrap();
    let vp = p.ajouter_ligne("CAFE", 3000).unwrap();
    assert_eq!(vp.marquages, ["FORMATION"]);
    let f = p.valider(&[esp(1000)]).unwrap();
    assert_eq!(
        (f.mode, f.source_id.as_str()),
        (ModePoste::Formation, FORMATION)
    );
    assert!(f.marquages.contains(&"FORMATION".to_owned()));
    assert!(f.numero.starts_with("F-E01-P01-"));
    p.annuler(&f.numero, "EXERCICE", None).unwrap();
    // Les documents réels sont hors d'atteinte depuis la formation.
    assert!(matches!(
        p.annuler(&reel.numero, "X", None),
        Err(ErreurNoyau::DocumentInconnu(_))
    ));
    let etat = p.sortir_formation().unwrap();
    assert_eq!(etat.mode, ModePoste::Reel);
    assert_eq!(
        etat.reel.session, session_reelle,
        "aucun effet sur la session réelle"
    );
    assert_eq!(etat.formation.nb_tickets, 2);

    // Totaux réels : la formation n'y entre pas.
    let z = p.cloture_z(None).unwrap();
    assert_eq!(z[0].ca.ttc, 500);
    p.arreter().unwrap();
    drop(p);

    assert!(b.chemin(POSTE).exists() && b.chemin(FORMATION).exists());
    assert!(b.chemin(FORMATION).ends_with("ecole-F-E01-P01.db"));
    let enrs_reels = b.relire(POSTE);
    let ev = jets(&enrs_reels);
    let entree = ev.iter().find(|e| e.code.nom() == "ENTREE_ECOLE").unwrap();
    assert_eq!(entree.responsable.as_ref().unwrap().id, "RESP-1");
    let sortie = ev.iter().find(|e| e.code.nom() == "SORTIE_ECOLE").unwrap();
    assert_eq!(
        sortie.details.get("nb_tickets_formation"),
        Some(&ValeurCanonique::Entier(2))
    );
    assert!(mode_de(&enrs_reels).iter().all(|m| *m == Mode::Reel));
    let enrs_formation = b.relire(FORMATION);
    assert!(
        mode_de(&enrs_formation)
            .iter()
            .all(|m| *m == Mode::Formation)
    );
    assert!(
        enrs_formation
            .iter()
            .all(|e| e.en_tete.politique_id.as_str() == "POL-FR-ECOLE-2027-1")
    );
}

/// Vrai si aucun nombre JSON n'est flottant (montants en centimes entiers, ADR 0004).
fn sans_flottant(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Number(n) => n.is_i64() || n.is_u64(),
        serde_json::Value::Array(a) => a.iter().all(sans_flottant),
        serde_json::Value::Object(o) => o.values().all(sans_flottant),
        _ => true,
    }
}

#[test]
fn ipc_serialisee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let requete: Requete =
        serde_json::from_str(r#"{"type":"CONNEXION","operateur_id":"OP-1","pin":"1234"}"#).unwrap();
    let reponse = p.traiter(requete).unwrap();
    let json = serde_json::to_value(&reponse).unwrap();
    assert_eq!(json["type"], "OPERATEUR");
    assert_eq!(json["donnees"]["nom_affiche"], "Alice");

    let erreur = p
        .traiter(Requete::AjouterLigne {
            code_article: "CAFE".to_owned(),
            quantite_milli: 1000,
        })
        .unwrap_err();
    assert_eq!(erreur.code, "SESSION_REQUISE");

    p.traiter(
        serde_json::from_str(
            r#"{"type":"OUVRIR_SESSION","fond":{"coupures":[{"valeur":2000,"nombre":5}]}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    p.traiter(Requete::AjouterLigne {
        code_article: "CAFE".to_owned(),
        quantite_milli: 2000,
    })
    .unwrap();
    let Reponse::Ticket(t) = p
        .traiter(
            serde_json::from_str(
                r#"{"type":"VALIDER","reglements":[{"moyen":"ESPECES","montant":1000}]}"#,
            )
            .unwrap(),
        )
        .unwrap()
    else {
        panic!("ticket attendu");
    };
    assert_eq!((t.totaux.ttc, t.reglements[0].rendu), (500, 500));
    let json = serde_json::to_value(Reponse::Ticket(t)).unwrap();
    assert_eq!(json["type"], "TICKET");
    assert!(sans_flottant(&json), "aucun flottant : {json}");
    let Reponse::Etat(e) = p.traiter(Requete::Etat).unwrap() else {
        panic!("état attendu");
    };
    assert_eq!(e.reel.nb_tickets, 1);
}
