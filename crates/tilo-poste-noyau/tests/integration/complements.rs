// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Compléments de l'API du poste : consultation des tickets scellés (persistante, paginée,
//! filtrée), ouverture du tiroir sans vente (JET `TIROIR_SANS_VENTE`, droit, point
//! d'extension), retrait des remises du panier, retour partiel évalué au prorata (INV-INALT-06),
//! Z automatique et Z de secours avec horloge injectée (CL § 5.2, § 5.3).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::{Arc, Mutex};

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::cloture::{ClotureScellee, Declenchement};
use tilo_fiscal::jet::{Gravite, verifier_journal};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_poste_noyau::ipc::{
    AutorisationDto, FiltreTicketsDto, LigneRetourDto, MotifTiroirDto, RemiseDto, Reponse, Requete,
    TypeRemiseDto,
};
use tilo_poste_noyau::{
    CommandeTiroir, ErreurNoyau, OrigineClotureAuto, PermisTiroir, PosteNoyau, SEUIL_TIROIR_SESSION,
};

fn vendre(p: &PosteNoyau, code: &str, milli: i64, ttc: i64) -> String {
    p.ajouter_ligne(code, milli).unwrap();
    p.valider(&[cb(ttc)]).unwrap().numero
}

fn filtre() -> FiltreTicketsDto {
    FiltreTicketsDto::default()
}

#[test]
fn consultation_des_tickets_persistante_paginee_filtree() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let s1 = p.ouvrir_session(fond()).unwrap().seq;
    let mut jour1 = Vec::new();
    for _ in 0..5 {
        jour1.push(vendre(&p, "CAFE", 1000, 250));
    }
    let annulation = p.annuler(&jour1[0], "ERREUR_SAISIE", None).unwrap();
    p.cloture_z(None).unwrap();
    b.regler(d(2027, 1, 5), 9, 0);
    let s2 = p.ouvrir_session(fond()).unwrap().seq;
    let mut jour2 = Vec::new();
    for _ in 0..3 {
        jour2.push(vendre(&p, "BIERE", 1000, 500));
    }

    // Toutes les pages, du plus récent au plus ancien, sans doublon ni manque.
    let mut vus = Vec::new();
    let mut f = FiltreTicketsDto {
        limite: Some(4),
        ..filtre()
    };
    loop {
        let page = p.tickets(&f).unwrap();
        assert!(page.tickets.len() <= 4);
        vus.extend(page.tickets.iter().map(|t| t.numero.clone()));
        match page.suivant {
            Some(s) => f.avant_seq = Some(s),
            None => break,
        }
    }
    let mut attendu: Vec<String> = jour1.clone();
    attendu.push(annulation.numero.clone());
    attendu.extend(jour2.iter().cloned());
    attendu.reverse();
    assert_eq!(vus, attendu);

    // Filtres par journée et par session ; ticket corrigé signalé.
    let page = p
        .tickets(&FiltreTicketsDto {
            date_du: Some("2027-01-04".to_owned()),
            date_au: Some("2027-01-04".to_owned()),
            ..filtre()
        })
        .unwrap();
    assert_eq!(page.tickets.len(), 6);
    assert!(page.suivant.is_none());
    let premier = page.tickets.iter().find(|t| t.numero == jour1[0]).unwrap();
    assert!(premier.corrige);
    assert_eq!(premier.session_seq, Some(s1));
    let page = p
        .tickets(&FiltreTicketsDto {
            session_seq: Some(s2),
            limite: Some(2),
            ..filtre()
        })
        .unwrap();
    assert_eq!(page.tickets.len(), 2);
    let suite = p
        .tickets(&FiltreTicketsDto {
            session_seq: Some(s2),
            avant_seq: page.suivant,
            limite: Some(2),
            ..filtre()
        })
        .unwrap();
    assert_eq!(suite.tickets.len(), 1);
    assert!(suite.suivant.is_none());
    assert!(matches!(
        p.tickets(&FiltreTicketsDto {
            date_du: Some("04/01/2027".to_owned()),
            ..filtre()
        }),
        Err(ErreurNoyau::Metier(_))
    ));

    // Lecture : identique à la vue rendue à la validation.
    let lu = p.lire_ticket(&annulation.numero).unwrap();
    assert_eq!(lu, annulation);
    assert!(matches!(
        p.lire_ticket("E01-P01-999999"),
        Err(ErreurNoyau::DocumentInconnu(_))
    ));
    p.arreter().unwrap();
    drop(p);

    // Après redémarrage : mêmes tickets, relus depuis la base.
    let p = b.demarrer();
    let apres: Vec<String> = p
        .tickets(&FiltreTicketsDto {
            limite: Some(200),
            ..filtre()
        })
        .unwrap()
        .tickets
        .into_iter()
        .map(|t| t.numero)
        .collect();
    assert_eq!(apres, attendu);
    assert_eq!(p.lire_ticket(&annulation.numero).unwrap(), annulation);

    // Formation : seule la base de formation est consultée.
    p.connecter("OP-1", "1234").unwrap();
    p.entrer_formation("RESP-1", "9999").unwrap();
    let page = p.tickets(&filtre()).unwrap();
    assert!(page.tickets.is_empty());
    assert_eq!(page.marquages, ["FORMATION"]);
    assert!(matches!(
        p.lire_ticket(&jour2[0]),
        Err(ErreurNoyau::DocumentInconnu(_))
    ));

    // IPC.
    let r = p
        .traiter(Requete::LireTicket {
            numero: "X".to_owned(),
        })
        .unwrap_err();
    assert_eq!(r.code, "DOCUMENT_INCONNU");
    let json: Requete = serde_json::from_str(r#"{"type":"TICKETS"}"#).unwrap();
    assert!(matches!(p.traiter(json).unwrap(), Reponse::Tickets(_)));
}

/// Pilote de test : enregistre les permis reçus.
#[derive(Default)]
struct PiloteTest(Mutex<Vec<PermisTiroir>>);

impl CommandeTiroir for PiloteTest {
    fn ouvrir(&self, permis: &PermisTiroir) -> Result<(), String> {
        self.0.lock().unwrap().push(permis.clone());
        Ok(())
    }
}

#[test]
fn tiroir_sans_vente_journalise_avec_droit_et_extension() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    let motif = MotifTiroirDto::Monnaie;
    assert!(matches!(
        p.ouvrir_tiroir(motif, None, None),
        Err(ErreurNoyau::NonConnecte)
    ));
    p.connecter("OP-1", "1234").unwrap();
    assert!(matches!(
        p.ouvrir_tiroir(motif, None, None),
        Err(ErreurNoyau::SessionRequise)
    ));
    p.ouvrir_session(fond()).unwrap();
    // Sans pilote : journalisé, signalé.
    let v = p
        .ouvrir_tiroir(
            MotifTiroirDto::Controle,
            Some(" vérification ".to_owned()),
            None,
        )
        .unwrap();
    assert_eq!((v.rang_session, v.alerte), (1, false));
    assert_eq!(v.commande, "AUCUN_PILOTE");
    // Avec pilote : le permis cite le JET validé.
    let pilote = Arc::new(PiloteTest::default());
    p.brancher_tiroir(pilote.clone()).unwrap();
    for rang in 2..=SEUIL_TIROIR_SESSION {
        let v = p.ouvrir_tiroir(motif, None, None).unwrap();
        assert_eq!(v.rang_session, rang);
        assert_eq!(v.commande, "COMMANDEE");
    }
    let permis = pilote.0.lock().unwrap().clone();
    assert_eq!(
        permis.len(),
        usize::try_from(SEUIL_TIROIR_SESSION).unwrap() - 1
    );
    // Au-delà du seuil : responsable exigé, gravité ALERTE.
    assert!(matches!(
        p.ouvrir_tiroir(motif, None, None),
        Err(ErreurNoyau::Habilitation(_))
    ));
    assert!(matches!(
        p.ouvrir_tiroir(
            motif,
            None,
            Some(AutorisationDto {
                responsable_id: "RESP-1".to_owned(),
                pin: "0000".to_owned()
            })
        ),
        Err(ErreurNoyau::AuthentificationRefusee)
    ));
    let rep = p
        .traiter(Requete::OuvrirTiroir {
            motif: MotifTiroirDto::Fond,
            commentaire: None,
            responsable: Some(AutorisationDto {
                responsable_id: "RESP-1".to_owned(),
                pin: "9999".to_owned(),
            }),
        })
        .unwrap();
    let Reponse::Tiroir(v) = rep else {
        panic!("réponse inattendue")
    };
    assert!(v.alerte);
    assert_eq!(v.rang_session, SEUIL_TIROIR_SESSION + 1);
    let dernier = pilote.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!(dernier.justifie_par().seq.get(), v.seq);
    p.arreter().unwrap();
    drop(p);

    // Le compte par session survit au redémarrage ; formation : tiroir désactivé.
    let p = b.demarrer();
    p.connecter("RESP-1", "9999").unwrap();
    let v = p.ouvrir_tiroir(MotifTiroirDto::Autre, None, None).unwrap();
    assert_eq!(v.rang_session, SEUIL_TIROIR_SESSION + 2);
    assert!(
        v.alerte,
        "un responsable connecté n'a pas à s'autoriser lui-même"
    );
    p.entrer_formation("RESP-1", "9999").unwrap();
    let e = p
        .traiter(Requete::OuvrirTiroir {
            motif,
            commentaire: None,
            responsable: None,
        })
        .unwrap_err();
    assert_eq!(e.code, "INTERDIT");
    p.sortir_formation().unwrap();
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let tiroirs: Vec<_> = jets(&enrs)
        .into_iter()
        .filter(|e| e.code.nom() == "TIROIR_SANS_VENTE")
        .collect();
    assert_eq!(
        tiroirs.len(),
        usize::try_from(SEUIL_TIROIR_SESSION).unwrap() + 2
    );
    assert_eq!(
        tiroirs[0].details.get("motif"),
        Some(&ValeurCanonique::chaine("CONTROLE"))
    );
    assert_eq!(
        tiroirs[0].details.get("commentaire"),
        Some(&ValeurCanonique::chaine("vérification"))
    );
    assert_eq!(tiroirs[0].gravite, Gravite::Info);
    let alerte = &tiroirs[usize::try_from(SEUIL_TIROIR_SESSION).unwrap()];
    assert_eq!(alerte.gravite, Gravite::Alerte);
    assert_eq!(alerte.responsable.as_ref().unwrap().id, "RESP-1");
    assert!(tiroirs.iter().all(|e| e.session.is_some()));
    // Aucun JET de tiroir dans la base de formation.
    assert!(
        !codes_jet(&b.relire(FORMATION))
            .iter()
            .any(|c| c == "TIROIR_SANS_VENTE")
    );
}

#[test]
fn retrait_des_remises_du_panier() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let panier = p.ajouter_ligne("BIERE", 2000).unwrap();
    let num = panier.lignes[0].num;
    let sans = panier.totaux;
    let remise = |type_remise, libelle: &str| RemiseDto {
        type_remise,
        libelle: libelle.to_owned(),
        motif: None,
    };
    let v = p
        .remise_ligne(num, remise(TypeRemiseDto::Offert, "Offert"))
        .unwrap();
    assert_eq!(v.lignes[0].remise_manuelle.as_deref(), Some("Offert"));
    assert_eq!(v.totaux.ttc, 0);
    let v = p.retirer_remise_ligne(num).unwrap();
    assert_eq!(v.totaux, sans);
    assert!(v.lignes[0].remise_manuelle.is_none());
    assert!(matches!(
        p.retirer_remise_ligne(num),
        Err(ErreurNoyau::Metier(_))
    ));
    p.remise_ticket(remise(
        TypeRemiseDto::Pourcent {
            points_de_base: 1000,
        },
        "Dix",
    ))
    .unwrap();
    p.remise_ticket(remise(TypeRemiseDto::Montant { centimes: 100 }, "Un euro"))
        .unwrap();
    let Reponse::Panier(v) = p
        .traiter(Requete::RetirerRemiseTicket { indice: 0 })
        .unwrap()
    else {
        panic!("panier attendu")
    };
    assert_eq!(v.remises_ticket, ["Un euro"]);
    assert_eq!(v.totaux.ttc, sans.ttc - 100);
    assert_eq!(
        p.traiter(Requete::RetirerRemiseTicket { indice: 3 })
            .unwrap_err()
            .code,
        "REFUS_METIER"
    );
    // Aucune trace fiscale : le retrait d'une remise n'écrit rien.
    let tete = p.etat().unwrap().reel.tete.seq;
    p.retirer_remise_ticket(0).unwrap();
    assert_eq!(p.etat().unwrap().reel.tete.seq, tete);
    let t = p.valider(&[cb(sans.ttc)]).unwrap();
    assert_eq!(t.totaux, sans);
}

#[test]
fn retour_partiel_evalue_au_prorata_et_cumule() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 3000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let v = p
        .remise_ticket(RemiseDto {
            type_remise: TypeRemiseDto::Pourcent {
                points_de_base: 333,
            },
            libelle: "Remise fidélité".to_owned(),
            motif: None,
        })
        .unwrap();
    let vente = p.valider(&[cb(v.totaux.ttc)]).unwrap();
    let cafe = vente.lignes[0].clone();

    let e = p.evaluer_retour(&vente.numero, &[]).unwrap();
    assert_eq!(e.remboursement, 0);
    assert_eq!(e.lignes.len(), 2);
    assert_eq!(
        (e.lignes[0].retournable, e.lignes[0].deja_retournee),
        (3000, 0)
    );

    // 1,5 café puis le reste : la somme des remboursements est exactement le net de la ligne.
    let mut rembourse = 0;
    for milli in [1500, 1500] {
        let lignes = [LigneRetourDto {
            num: cafe.num,
            quantite_milli: milli,
        }];
        let e = p.evaluer_retour(&vente.numero, &lignes).unwrap();
        assert!(e.remboursement < 0);
        assert_eq!(e.montants.ttc, e.remboursement);
        let r = p
            .retourner(
                &vente.numero,
                &lignes,
                &[cb(e.remboursement)],
                "RETOUR_CLIENT",
                None,
            )
            .unwrap();
        assert_eq!(r.totaux.ttc, e.remboursement);
        rembourse += e.remboursement;
    }
    assert_eq!(rembourse, -cafe.net.ttc);
    let e = p.evaluer_retour(&vente.numero, &[]).unwrap();
    assert_eq!(
        (e.lignes[0].retournable, e.lignes[0].deja_retournee),
        (0, 3000)
    );
    assert_eq!(e.lignes[1].retournable, 1000);
    // Au-delà du restant : refus (INV-INALT-06).
    let e = p
        .traiter(Requete::EvaluerRetour {
            numero: vente.numero.clone(),
            lignes: vec![LigneRetourDto {
                num: cafe.num,
                quantite_milli: 1,
            }],
        })
        .unwrap_err();
    assert_eq!(e.code, "REFUS_METIER");
    // Un ticket de retour n'est pas retournable ; un ticket annulé non plus.
    let autre = vendre(&p, "CAFE", 1000, 250);
    p.annuler(&autre, "ERREUR_SAISIE", None).unwrap();
    assert!(matches!(
        p.evaluer_retour(&autre, &[]),
        Err(ErreurNoyau::Metier(_))
    ));
    p.arreter().unwrap();
    drop(p);
    // Après redémarrage, le cumul est rejoué depuis les canons.
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let e = p.evaluer_retour(&vente.numero, &[]).unwrap();
    assert_eq!(e.lignes[0].retournable, 0);
}

/// Déclenchement des Z d'une chaîne relue.
fn declenchements_z(b: &Banc) -> Vec<(String, Declenchement)> {
    b.relire(POSTE)
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        .map(|e| ClotureScellee::depuis_enregistrement(e).unwrap())
        .filter(|c| c.cloture.niveau == tilo_fiscal::cloture::Niveau::J)
        .map(|c| (c.cloture.date_fin.en_texte(), c.cloture.declenchement))
        .collect()
}

#[test]
fn z_de_secours_au_demarrage_sans_session() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", 1000, 250);
    p.fermer_session(fond(), None).unwrap();
    p.deconnecter().unwrap();
    p.arreter().unwrap();
    drop(p);
    // Poste éteint au passage de la coupure, rallumé le lendemain.
    b.regler(d(2027, 1, 5), 7, 0);
    let p = b.demarrer();
    assert_eq!(
        p.etat().unwrap().journee_non_cloturee.as_deref(),
        Some("2027-01-04")
    );
    let c = p
        .cloture_automatique(OrigineClotureAuto::Demarrage)
        .unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(
        (c[0].niveau.as_str(), c[0].date_fin.as_str()),
        ("J", "2027-01-04")
    );
    assert!(p.etat().unwrap().journee_non_cloturee.is_none());
    // Rien de plus à faire ensuite.
    assert!(
        p.cloture_automatique(OrigineClotureAuto::Periodique)
            .unwrap()
            .is_empty()
    );
    p.arreter().unwrap();
    drop(p);
    assert_eq!(
        declenchements_z(&b),
        [("2027-01-04".to_owned(), Declenchement::Secours)]
    );
    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

#[test]
fn z_de_secours_a_confirmer_si_session_ouverte_au_demarrage() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", 1000, 250);
    p.arreter().unwrap();
    drop(p);
    b.regler(d(2027, 1, 5), 7, 0);
    let p = b.demarrer();
    assert!(
        p.cloture_automatique(OrigineClotureAuto::Demarrage)
            .unwrap()
            .is_empty()
    );
    // Démarré après la coupure : pas d'AUTO_HEURE_FIXE, la confirmation reste exigée.
    assert!(
        p.cloture_automatique(OrigineClotureAuto::Periodique)
            .unwrap()
            .is_empty()
    );
    let etat = p.etat().unwrap();
    assert_eq!(etat.journee_non_cloturee.as_deref(), Some("2027-01-04"));
    assert!(etat.reel.session.is_some());
    // Confirmation par un opérateur : Z de la journée en retard.
    p.connecter("OP-1", "1234").unwrap();
    let c = p.cloture_z(None).unwrap();
    assert_eq!(c[0].date_fin, "2027-01-04");
    p.arreter().unwrap();
    drop(p);
    assert_eq!(
        declenchements_z(&b),
        [("2027-01-04".to_owned(), Declenchement::Manuel)]
    );
}

#[test]
fn z_automatique_a_la_coupure_avec_fermeture_forcee() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", 1000, 250);
    // Rien n'est dû le jour même.
    assert!(
        p.cloture_automatique(OrigineClotureAuto::Periodique)
            .unwrap()
            .is_empty()
    );
    // Panier en cours au passage de la coupure : Z reporté au contrôle suivant.
    p.ajouter_ligne("BIERE", 1000).unwrap();
    b.regler(d(2027, 1, 5), 3, 5);
    assert!(
        p.cloture_automatique(OrigineClotureAuto::Periodique)
            .unwrap()
            .is_empty()
    );
    p.abandonner_panier("FERMETURE").unwrap();
    let c = p
        .cloture_automatique(OrigineClotureAuto::Periodique)
        .unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].date_fin, "2027-01-04");
    let etat = p.etat().unwrap();
    assert!(etat.reel.session.is_none(), "session fermée d'office");
    assert_eq!(etat.reel.date_close.as_deref(), Some("2027-01-04"));
    // La journée suivante continue normalement.
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", 1000, 250);
    p.arreter().unwrap();
    drop(p);
    assert_eq!(
        declenchements_z(&b),
        [("2027-01-04".to_owned(), Declenchement::AutoHeureFixe)]
    );
    let enrs = b.relire(POSTE);
    let ev = jets(&enrs);
    let fermee = ev
        .iter()
        .find(|e| e.code.nom() == "SESSION_FERMEE")
        .unwrap();
    assert_eq!(
        fermee.details.get("forcee_par_z"),
        Some(&ValeurCanonique::Booleen(true))
    );
    assert_eq!(
        fermee.details.get("comptage_effectue"),
        Some(&ValeurCanonique::Booleen(false))
    );
    let miroir = ev
        .iter()
        .find(|e| e.code.nom() == "CLOTURE_EFFECTUEE")
        .unwrap();
    assert_eq!(
        miroir.details.get("declenchement"),
        Some(&ValeurCanonique::chaine("AUTO_HEURE_FIXE"))
    );
    assert!(
        miroir.operateur.is_none(),
        "clôture automatique : opérateur « système »"
    );
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
}

#[tokio::test(flavor = "multi_thread")]
async fn tache_periodique_des_clotures_automatiques() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    vendre(&p, "CAFE", 1000, 250);
    let tache = p.demarrer_clotures_automatiques(std::time::Duration::from_millis(20));
    b.regler(d(2027, 1, 5), 4, 1);
    let mut close = None;
    for _ in 0..200 {
        close = p.etat().unwrap().reel.date_close;
        if close.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    tache.arreter().await;
    assert_eq!(close.as_deref(), Some("2027-01-04"));
    p.arreter().unwrap();
}
