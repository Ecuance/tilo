// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Continuité de la source et des écritures annexes : base supprimée jamais recréée vide, source
//! restaurée figée puis remplacée par une source successeur (TECH-NUM-01, ADR 0002, D-INA-10),
//! transaction TPE jamais réutilisée (F-PAI-04), sauvegarde après tout Z (F-ADM-04), Z différé
//! par un paiement sans issue (F-SES-13), `SYNC_OK` avant chaque Z (D-INA-09).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::sync::Arc;
use std::time::Duration;

use commun::*;
use tilo_fiscal::accuse::AccuseReception;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_poste_noyau::ipc::ReglementDto;
use tilo_poste_noyau::ipc_tpe::{ActionTpe, StatutPaiementCarte};
use tilo_poste_noyau::tpe::{ReglagesReprise, Scenario, TpeSimule};
use tilo_poste_noyau::{
    DemandeRestauration, DemandeSuccesseur, ErreurNoyau, OrigineClotureAuto, PosteNoyau,
    PredecesseurEnrole, SuccesseurEnrole, derniere_sauvegarde, designer_successeur,
    lire_ticket_fige, restaurer_poste, source_figee, tickets_figes,
};
use tilo_sync::FileEnvoi;

const VITE: ReglagesReprise = ReglagesReprise {
    interrogations: 1,
    pause: Duration::ZERO,
};

fn source() -> SourceId {
    SourceId::nouveau(POSTE).unwrap()
}

fn pret(b: &Banc) -> PosteNoyau {
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p
}

fn vendre(p: &PosteNoyau) -> String {
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap().numero
}

fn supprimer_base(b: &Banc) {
    for s in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{s}", b.chemin(POSTE).display()));
    }
}

fn brancher(p: &PosteNoyau, tpe: &Arc<TpeSimule>) {
    p.brancher_tpe(tpe.clone()).unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
}

// ---------------------------------------------------------------- Base supprimée (PST-03)

#[test]
fn base_supprimee_jamais_recreee_vide_malgre_ses_sauvegardes() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);
    supprimer_base(&b);
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::BaseAlteree(_))
    ));
    assert!(!b.chemin(POSTE).exists(), "aucune base vide créée");
}

#[test]
fn base_supprimee_jamais_recreee_vide_meme_sans_sauvegarde() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    drop(p);
    assert!(derniere_sauvegarde(b.dir.path(), &source()).is_none());
    supprimer_base(&b);
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::BaseAlteree(_))
    ));
}

// ---------------------------------------------------------------- Source successeur (PST-04)

fn restaurer(b: &Banc) -> Result<std::path::PathBuf, ErreurNoyau> {
    restaurer_poste(
        &DemandeRestauration {
            repertoire: b.dir.path(),
            source: &source(),
            sauvegarde: &derniere_sauvegarde(b.dir.path(), &source()).unwrap(),
            plancher: &[],
            accepte_plancher_inconnu: true,
            maintenant_ms: 42,
        },
        b.services().authentificateur.as_ref(),
        "RESP-1",
        "9999",
    )
}

fn designer(b: &Banc, s: &SourceId) -> Result<SourceId, ErreurNoyau> {
    designer_successeur(
        &DemandeSuccesseur {
            repertoire: b.dir.path(),
            source: s,
            maintenant_ms: 43,
            enrole: None,
        },
        b.services().authentificateur.as_ref(),
        "RESP-1",
        "9999",
    )
}

#[test]
fn source_restauree_figee_consultable_et_remplacee_sans_reutiliser_un_numero() {
    let b = Banc::nouveau();
    let p = pret(&b);
    let premier = vendre(&p);
    p.cloture_z(None).unwrap(); // sauvegarde
    b.regler(d(2027, 1, 5), 9, 0);
    p.ouvrir_session(fond()).unwrap();
    let perdu = vendre(&p); // remis au client, absent de la sauvegarde
    drop(p);
    std::fs::write(b.chemin(POSTE), b"perdue").unwrap();
    restaurer(&b).unwrap();

    // Figée : refus stable, aucune écriture dans la chaîne restaurée.
    let avant = b.relire(POSTE);
    for _ in 0..2 {
        assert!(matches!(
            PosteNoyau::demarrer(b.config(), b.services()),
            Err(ErreurNoyau::SourceFigee { .. })
        ));
    }
    assert_eq!(b.relire(POSTE), avant);
    // Consultable.
    let page = tickets_figes(b.dir.path(), &source(), &Default::default()).unwrap();
    assert_eq!(page.tickets.len(), 1);
    let t = lire_ticket_fige(b.dir.path(), &source(), &premier).unwrap();
    assert_eq!(t.totaux.ttc, 250);

    // Successeur : même réponse à une demande répétée, numéros neufs, vente reprise.
    let (s, p) = b.demarrer_successeur();
    assert_eq!(s.as_str(), "P-E01-P01B");
    assert_eq!(designer(&b, &source()).unwrap(), s);
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    let neuf = vendre(&p);
    assert!(neuf != premier && neuf != perdu, "{neuf}");
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);
    // Redémarrage ordinaire (genèse relue dans la base), même sans le fichier d'état.
    let etat = b.dir.path().join(format!("source-figee-{POSTE}.json"));
    let cote = b.dir.path().join("cote.json");
    std::fs::rename(&etat, &cote).unwrap();
    drop(PosteNoyau::demarrer(b.config_de(&s), b.services()).unwrap());
    std::fs::rename(&cote, &etat).unwrap();

    let enrs = b.relire(s.as_str());
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    let evs = jets(&enrs);
    let codes: Vec<_> = evs.iter().take(4).map(|e| e.code.nom()).collect();
    assert_eq!(
        codes,
        [
            "CLE_ENROLEMENT",
            "RESTAURATION",
            "COMPTEURS_REPORT",
            "DEMARRAGE"
        ]
    );
    assert_eq!(
        evs[1].details.get("lecture_seule"),
        Some(&ValeurCanonique::Booleen(true))
    );
    assert_eq!(evs[2].responsable.as_ref().unwrap().id, "RESP-1");
    // La genèse engage la dernière tête connue de la source remplacée.
    let store = tilo_store_local::StoreLocal::ouvrir(
        &b.chemin(s.as_str()),
        s.mode(),
        tilo_store_local::OptionsOuverture::default(),
    )
    .unwrap();
    let prec = store.source_precedente(&s).unwrap().unwrap();
    assert_eq!(prec.source_id, source());
    assert_eq!(prec.tete, avant.last().unwrap().hash);
    drop(store);

    // Le successeur perdu à son tour : la génération suivante.
    std::fs::write(b.chemin(s.as_str()), b"perdue").unwrap();
    assert_eq!(designer(&b, &s).unwrap().as_str(), "P-E01-P01C");
}

/// Poste synchronisé : la genèse du successeur engage la tête du serveur, pas la tête locale ; un
/// dossier étranger ou une base divergente sont refusés sans rien désigner.
#[test]
fn successeur_enrole_engage_la_tete_du_serveur() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    p.cloture_z(None).unwrap();
    b.regler(d(2027, 1, 5), 9, 0);
    p.ouvrir_session(fond()).unwrap();
    vendre(&p);
    drop(p);
    std::fs::write(b.chemin(POSTE), b"perdue").unwrap();
    restaurer(&b).unwrap();
    let chaine = b.relire(POSTE);
    let recu = &chaine[chaine.len() - 3]; // le serveur n'a pas tout reçu
    let s = SourceId::nouveau("P-E01-P01B").unwrap();
    let bon = PredecesseurEnrole {
        source_id: POSTE.to_owned(),
        seq: recu.en_tete.seq.get(),
        hash: recu.hash.en_hex(),
        motif: "essai".to_owned(),
        responsable: "Mme Martin".to_owned(),
        dernier_z: None,
    };
    let designer = |p: &PredecesseurEnrole| {
        designer_successeur(
            &DemandeSuccesseur {
                repertoire: b.dir.path(),
                source: &source(),
                maintenant_ms: 43,
                enrole: Some(SuccesseurEnrole {
                    source: &s,
                    predecesseur: p,
                }),
            },
            b.services().authentificateur.as_ref(),
            "RESP-1",
            "9999",
        )
    };
    let autre = PredecesseurEnrole {
        source_id: "P-E01-P02".to_owned(),
        ..bon.clone()
    };
    assert!(matches!(designer(&autre), Err(ErreurNoyau::Interdit(_))));
    let divergent = PredecesseurEnrole {
        hash: chaine[0].hash.en_hex(),
        ..bon.clone()
    };
    assert!(matches!(designer(&divergent), Err(ErreurNoyau::Donnee(_))));
    let figee = || source_figee(b.dir.path(), &source()).unwrap().unwrap();
    assert_eq!(figee().successeur, None);
    assert_eq!(figee().non_transmis(b.dir.path()), chaine.len() as u64);

    assert_eq!(designer(&bon).unwrap(), s);
    assert_eq!(designer(&bon).unwrap(), s, "rejouable après une coupure");
    assert_eq!(figee().non_transmis(b.dir.path()), 0);
    drop(PosteNoyau::demarrer(b.config_de(&s), b.services()).unwrap());
    let enrs = b.relire(s.as_str());
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let store = tilo_store_local::StoreLocal::ouvrir(
        &b.chemin(s.as_str()),
        s.mode(),
        tilo_store_local::OptionsOuverture::default(),
    )
    .unwrap();
    let engagee = store.source_precedente(&s).unwrap().unwrap().tete;
    assert_eq!(engagee, recu.hash);
    // Le Z local, plus récent que celui du serveur, reste celui reporté (CL § 4.6).
    let report = jets(&enrs)
        .into_iter()
        .find(|e| e.code.nom() == "COMPTEURS_REPORT")
        .unwrap();
    assert!(matches!(
        report.details.get("perpetuel_reporte"),
        Some(ValeurCanonique::Objet(_))
    ));
}

#[test]
fn restauration_prouvee_egale_reprend_la_meme_source() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    p.sauvegarder(None).unwrap();
    drop(p);
    // Base lisible, de même tête que la sauvegarde : aucun numéro n'a pu être perdu.
    restaurer(&b).unwrap();
    drop(b.demarrer());
    let codes = codes_jet(&b.relire(POSTE));
    assert_eq!(codes.iter().filter(|c| *c == "RESTAURATION").count(), 1);
}

#[test]
fn successeur_ouvert_sans_aucune_sauvegarde_et_refuse_si_la_base_est_integre() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    drop(p);
    assert!(matches!(
        designer(&b, &source()),
        Err(ErreurNoyau::Interdit(_))
    ));
    drop(b.demarrer());
    supprimer_base(&b);
    let (s, p) = b.demarrer_successeur();
    drop(p);
    let enrs = b.relire(s.as_str());
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    let codes = codes_jet(&enrs);
    assert_eq!(codes[..2], ["CLE_ENROLEMENT", "COMPTEURS_REPORT"]);
    // La source d'origine ne revient jamais en service.
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::SourceFigee { .. })
    ));
}

// ---------------------------------------------------------------- Transaction TPE (PST-05)

#[test]
fn transaction_tpe_jamais_reutilisee_quand_la_numerotation_repart() {
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    // Deux chaînes de même source partant de 1, un seul TPE qui garde ses transactions.
    for tour in 1..=2 {
        let b = Banc::nouveau();
        let p = pret(&b);
        brancher(&p, &tpe);
        p.ajouter_ligne("CAFE", 1000).unwrap();
        let v = p.payer_carte(250, None, false).unwrap();
        assert_eq!(v.statut, StatutPaiementCarte::Accepte);
        assert!(v.transaction_id.len() <= 64, "{}", v.transaction_id);
        assert_eq!(tpe.debits().len(), tour, "un débit par vente");
    }
}

// ---------------------------------------------------------------- Sauvegardes (PST-08, PST-09)

#[test]
fn z_automatique_suivi_d_une_sauvegarde() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    b.regler(d(2027, 1, 5), 3, 5);
    let c = p
        .cloture_automatique(OrigineClotureAuto::Periodique)
        .unwrap();
    assert!(!c.is_empty());
    assert!(derniere_sauvegarde(b.dir.path(), &source()).is_some());
}

#[tokio::test]
async fn z_automatique_periodique_suivi_d_une_sauvegarde() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    b.regler(d(2027, 1, 5), 3, 5);
    let t = p.demarrer_clotures_automatiques(Duration::from_millis(20));
    let debut = std::time::Instant::now();
    while derniere_sauvegarde(b.dir.path(), &source()).is_none() {
        assert!(debut.elapsed() < Duration::from_secs(30), "sauvegarde");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    t.arreter().await;
}

#[test]
fn rotation_des_sauvegardes_selon_la_chaine_et_non_l_horloge() {
    let b = Banc::nouveau();
    let rep = b.dir.path().join("sauvegardes");
    // Sept sauvegardes de l'ancien nommage, datées d'une horloge en avance.
    std::fs::create_dir_all(&rep).unwrap();
    for i in 0..7u64 {
        let ms = 4_000_000_000_000u64 + i;
        std::fs::write(rep.join(format!("fiscal-{POSTE}-{ms}.db")), b"ancienne").unwrap();
    }
    std::fs::create_dir_all(b.dir.path()).unwrap();
    let p = {
        // Première base : les fausses sauvegardes sont écartées le temps de la créer.
        let cote = b.dir.path().join("cote");
        std::fs::rename(&rep, &cote).unwrap();
        let p = pret(&b);
        std::fs::rename(&cote, &rep).unwrap();
        p
    };
    vendre(&p);
    let s = p.sauvegarder(None).unwrap();
    let neuve = std::path::PathBuf::from(&s.fichiers[0].chemin);
    assert!(neuve.exists(), "la copie qui vient d'être faite est gardée");
    assert_eq!(derniere_sauvegarde(b.dir.path(), &source()), Some(neuve));
    // Horloge un peu en retard (dans la tolérance) : la plus avancée reste la dernière.
    vendre(&p);
    b.regler(d(2027, 1, 4), 7, 59);
    let s = p.sauvegarder(None).unwrap();
    assert_eq!(
        derniere_sauvegarde(b.dir.path(), &source()),
        Some(std::path::PathBuf::from(&s.fichiers[0].chemin))
    );
}

// ---------------------------------------------------------------- Z et paiement sans issue

/// Remboursement interrompu : tentative sans issue, sans panier en cours.
fn remboursement_interrompu(b: &Banc, tpe: &Arc<TpeSimule>) -> PosteNoyau {
    let p = pret(b);
    brancher(&p, tpe);
    p.ajouter_ligne("CAFE", 1000).unwrap();
    let v = p.payer_carte(250, None, false).unwrap();
    let t = p
        .valider(&[ReglementDto {
            moyen: v.moyen,
            montant: v.montant,
            ref_externe: v.reference_reglement,
        }])
        .unwrap();
    tpe.programmer(Scenario::CoupureApresDebit);
    tpe.panne_interrogation(1000);
    assert!(p.annuler(&t.numero, "ERREUR", None).is_err());
    p
}

fn differees(b: &Banc) -> Vec<tilo_fiscal::jet::EvenementJet> {
    let enrs = b.relire(POSTE);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);
    jets(&enrs)
        .into_iter()
        .filter(|e| e.code.nom() == "CLOTURE_DIFFEREE")
        .collect()
}

#[test]
fn z_differe_tant_qu_un_paiement_est_sans_issue() {
    let b = Banc::nouveau();
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    let p = remboursement_interrompu(&b, &tpe);
    for _ in 0..2 {
        assert!(matches!(p.cloture_z(None), Err(ErreurNoyau::Interdit(_))));
    }
    // La réconciliation retrouve le crédit : le Z passe.
    tpe.panne_interrogation(0);
    p.action_tpe(ActionTpe::Reconcilier).unwrap();
    assert_eq!(p.cloture_z(None).unwrap().len(), 1);
    drop(p);
    let ev = differees(&b);
    assert_eq!(ev.len(), 1, "une seule fois par journée");
    assert_eq!(
        ev[0].details.get("motif"),
        Some(&ValeurCanonique::chaine("TENTATIVE_NON_RESOLUE"))
    );
}

#[test]
fn z_differe_jamais_sans_issue_meme_tpe_debranche() {
    let b = Banc::nouveau();
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    drop(remboursement_interrompu(&b, &tpe));
    // Lendemain, poste redémarré sans TPE : Z de secours différé, puis issue forcée.
    b.regler(d(2027, 1, 5), 9, 0);
    let p = b.demarrer();
    for _ in 0..2 {
        assert!(
            p.cloture_automatique(OrigineClotureAuto::Demarrage)
                .unwrap()
                .is_empty()
        );
    }
    p.connecter("RESP-1", "9999").unwrap();
    assert!(p.cloture_z(None).is_err());
    let vue = p.action_tpe(ActionTpe::Etat).unwrap();
    assert!(!vue.terminal.integre);
    let id = vue.tentatives[0].transaction_id.clone();
    p.action_tpe(ActionTpe::ForcerInconnue {
        transaction_id: id,
        motif: "TPE remplacé".to_owned(),
        responsable: None,
    })
    .unwrap();
    assert_eq!(p.cloture_z(None).unwrap()[0].date_fin, "2027-01-04");
    p.ouvrir_session(fond()).unwrap();
    vendre(&p);
    drop(p);
    assert_eq!(differees(&b).len(), 1);
}

#[test]
fn z_automatique_differe_puis_produit_apres_reconciliation() {
    let b = Banc::nouveau();
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    let p = remboursement_interrompu(&b, &tpe);
    b.regler(d(2027, 1, 5), 3, 5);
    let auto = || {
        p.cloture_automatique(OrigineClotureAuto::Periodique)
            .unwrap()
    };
    assert!(auto().is_empty());
    assert_eq!(
        p.etat().unwrap().journee_non_cloturee.as_deref(),
        Some("2027-01-04")
    );
    tpe.panne_interrogation(0);
    p.action_tpe(ActionTpe::Reconcilier).unwrap();
    assert_eq!(auto().len(), 1);
}

// ---------------------------------------------------------------- SYNC_OK et Z (PST-06)

/// Accusé (déjà vérifié par `ClientSync`) couvrant la chaîne jusqu'à sa tête.
fn acquitter(p: &PosteNoyau) -> u64 {
    let f = p.file_envoi();
    let de = f.dernier_acquitte().unwrap() + 1;
    let lot = f.enregistrements_depuis(de, usize::MAX).unwrap();
    let dernier = lot.last().unwrap();
    f.enregistrer_accuse(
        dernier,
        &AccuseReception {
            source_id: source(),
            de_seq: Seq::depuis_lecture(de).unwrap(),
            a_seq: dernier.en_tete.seq,
            tete_hash: dernier.hash,
            horodatage: instant(d(2027, 1, 4), 8, 0).horodatage,
            serveur_id: SourceId::nouveau("SRV-E01").unwrap(),
            idempotent: false,
            version_logicielle: version("0.1.0"),
        },
    )
    .unwrap();
    dernier.en_tete.seq.get()
}

/// `(seq_de, seq_a, lots)` des `SYNC_OK`, et vérification qu'ils précèdent le premier Z.
fn sync_ok(b: &Banc) -> Vec<(i64, i64, i64)> {
    let enrs = b.relire(POSTE);
    let entier = |e: &tilo_fiscal::jet::EvenementJet, c: &str| match e.details.get(c) {
        Some(ValeurCanonique::Entier(n)) => *n,
        autre => panic!("{c} : {autre:?}"),
    };
    let evs = jets(&enrs);
    let z = evs
        .iter()
        .position(|e| e.code.nom() == "CLOTURE_EFFECTUEE")
        .unwrap();
    evs[..z]
        .iter()
        .filter(|e| e.code.nom() == "SYNC_OK")
        .map(|e| (entier(e, "seq_de"), entier(e, "seq_a"), entier(e, "lots")))
        .collect()
}

#[test]
fn sync_ok_precede_le_z_des_l_accuse_enregistre() {
    let b = Banc::nouveau();
    let p = pret(&b);
    vendre(&p);
    // Lot 1 acquitté ; le cycle n'est pas fini (ou son second lot échoue) quand le Z passe.
    let a = i64::try_from(acquitter(&p)).unwrap();
    p.cloture_z(None).unwrap();
    drop(p);
    assert_eq!(sync_ok(&b), vec![(1, a, 1)]);
}

#[test]
fn acquittements_retrouves_apres_une_coupure() {
    let b = Banc::nouveau();
    let p = pret(&b);
    acquitter(&p);
    vendre(&p);
    let a = i64::try_from(acquitter(&p)).unwrap();
    drop(p); // coupure avant tout SYNC_OK
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.cloture_z(None).unwrap();
    // Le seul acquittement du SYNC_OK et du Z suivants est un nouveau lot, pas l'ancien.
    drop(p);
    assert_eq!(sync_ok(&b), vec![(1, a, 2)]);
}

// ---------------------------------------------------------------- Débit sans vente (PST-12)

#[test]
fn debit_accepte_sans_ticket_signale_sans_bloquer() {
    let b = Banc::nouveau();
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    let p = pret(&b);
    brancher(&p, &tpe);
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.payer_carte(250, None, false).unwrap();
    let signales = |p: &PosteNoyau| p.etat().unwrap().paiements_sans_ticket;
    assert!(signales(&p).is_empty(), "panier en cours de paiement");
    p.abandonner_panier("CLIENT_PARTI").unwrap();
    assert_eq!(signales(&p).len(), 1);
    // Ni l'abandon ni le Z ne sont bloqués ; l'avertissement demeure, redémarrage compris.
    p.cloture_z(None).unwrap();
    drop(p);
    let p = b.demarrer();
    brancher(&p, &tpe);
    p.connecter("OP-1", "1234").unwrap();
    let s = signales(&p);
    assert_eq!((s.len(), s[0].montant), (1, 250));
    p.action_tpe(ActionTpe::Annuler {
        transaction_id: s[0].transaction_id.clone(),
    })
    .unwrap();
    assert!(signales(&p).is_empty());
}

// ---------------------------------------------------------------- Coupure du réseau (PST-15)

#[test]
fn premiere_tentative_echouee_passe_la_vente_hors_ligne() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.file_envoi().tentative_echouee("connexion refusée");
    let e = p.etat().unwrap();
    assert!(!e.en_ligne && e.derniere_erreur_sync.is_some());
    // Coupure non confirmée : aucun JET.
    drop(p);
    assert!(!codes_jet(&b.relire(POSTE)).contains(&"HORS_LIGNE".to_owned()));
}

// ---------------------------------------------------------------- Cuisine (PST-14)

#[test]
fn bons_non_marques_envoyes_si_l_ecriture_echoue() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ouvrir_table("T1", Some(2)).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    // Fichier de salle remplacé par un dossier : toute écriture échoue (comme un disque plein).
    let salle = b.dir.path().join(format!("salle-{POSTE}.json"));
    std::fs::remove_file(&salle).unwrap();
    std::fs::create_dir(&salle).unwrap();
    std::fs::write(salle.join("x"), b"").unwrap();
    assert!(p.envoyer_preparation().is_err());
    std::fs::remove_dir_all(&salle).unwrap();
    let envoi = p.envoyer_preparation().unwrap();
    assert_eq!(envoi.bons.len(), 1, "le bon part au second essai");
    assert_eq!((envoi.bons[0].rang, envoi.bons_en_attente), (1, 1));
}
