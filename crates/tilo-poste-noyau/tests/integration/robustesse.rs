// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Coupures, reprises et contournements du poste : états de travail non fiscaux cohérents avec la
//! chaîne après une coupure (F-ENC-09, F-ENC-16, F-RES-04), aucun double débit ni remboursement
//! libre au TPE (F-PAI-04, INA § 4.3 règle 11), accord d'un responsable jamais essayable à
//! l'infini (F-SEC-02, F-SEC-04), caisse verrouillée intouchable (F-SEC-03), restauration sans
//! plancher connu jamais silencieuse (F-ADM-04, TECH-NUM-01).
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
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement};
use tilo_domain::valeurs::{Code, Libelle};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet, sceller_evenement};
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::referentiel::PublicationJeu;
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::ipc::*;
use tilo_poste_noyau::ipc_tpe::StatutPaiementCarte;
use tilo_poste_noyau::pilotes::config::ConfigPeripheriques;
use tilo_poste_noyau::pilotes::transport::TransportSimule;
use tilo_poste_noyau::tpe::{
    DemandeTpe, DescriptionTerminal, ErreurTpe, EtatTransaction, ReglagesReprise, ReponseTpe,
    Scenario, TerminalPaiement, TpeSimule,
};
use tilo_poste_noyau::{
    CatalogueReferentiel, DemandeRestauration, ErreurNoyau, Peripheriques, PosteNoyau,
    derniere_sauvegarde, restaurer_poste,
};
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_store_local::CacheReferentiel;
use tilo_sync::referentiel::JeuTelecharge;

const VITE: ReglagesReprise = ReglagesReprise {
    interrogations: 2,
    pause: Duration::ZERO,
};

fn pret(b: &Banc) -> PosteNoyau {
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p
}

/// Redémarre après une coupure (aucun arrêt propre).
fn redemarrer(b: &Banc, p: PosteNoyau) -> PosteNoyau {
    drop(p);
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    p
}

fn avec_tpe(b: &Banc) -> (PosteNoyau, Arc<TpeSimule>) {
    let p = pret(b);
    let tpe = Arc::new(TpeSimule::nouveau("TPE-1"));
    p.brancher_tpe(tpe.clone()).unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
    (p, tpe)
}

fn reg(moyen: &str, montant: i64, reference: Option<&str>) -> ReglementDto {
    ReglementDto {
        moyen: moyen.to_owned(),
        montant,
        ref_externe: reference.map(str::to_owned),
    }
}

fn salle(b: &Banc) -> std::path::PathBuf {
    b.dir.path().join(format!("salle-{POSTE}.json"))
}

fn attente(b: &Banc) -> std::path::PathBuf {
    b.dir.path().join(format!("attente-{POSTE}.json"))
}

fn part(num: u32) -> PartScissionDto {
    PartScissionDto {
        num,
        quantite_milli: 1000,
    }
}

/// Références externes des règlements scellés, dans l'ordre de la chaîne.
fn references(b: &Banc) -> Vec<String> {
    b.relire(POSTE)
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .flat_map(|e| TicketCanonV1::depuis_enregistrement(e).unwrap().reglements)
        .filter_map(|r| r.ref_externe)
        .collect()
}

// ---------------------------------------------------------------- Double débit au TPE

#[test]
fn tentative_sans_issue_interdit_tout_nouvel_envoi_au_tpe() {
    let b = Banc::nouveau();
    let (p, tpe) = avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    tpe.programmer(Scenario::CoupureApresDebit);
    tpe.panne_interrogation(2);
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Incertain);
    // Le client a peut-être été débité : ni nouvel envoi, ni encaissement par un autre moyen.
    assert!(matches!(
        p.payer_carte(500, None, false),
        Err(ErreurNoyau::Interdit(_))
    ));
    assert!(matches!(
        p.valider(&[esp(500)]),
        Err(ErreurNoyau::Interdit(_))
    ));
    assert_eq!(tpe.debits().len(), 1);
    // Issue ordinaire : la réconciliation retrouve le débit, qui paie le ticket.
    let r = p.reconcilier_paiements().unwrap();
    assert_eq!(r[0].statut, StatutPaiementCarte::Accepte);
    p.valider(&[reg("CB", 500, r[0].reference_reglement.as_deref())])
        .unwrap();
    assert_eq!(tpe.debits().len(), 1);
}

// ---------------------------------------------------------------- Coupures : tables, attente

#[test]
fn part_en_cours_rendue_a_la_table_apres_une_coupure() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ouvrir_table("T1", Some(2)).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.scinder_table(&[part(2)]).unwrap();
    let p = redemarrer(&b, p);
    let t = p.ouvrir_table("T1", None).unwrap();
    assert_eq!(t.panier.totaux.ttc, 1000);
    assert_eq!(t.panier.lignes.len(), 2);
}

#[test]
fn part_encaissee_n_est_pas_rendue_a_la_table() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ouvrir_table("T1", Some(2)).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.scinder_table(&[part(2)]).unwrap();
    let avant = std::fs::read(salle(&b)).unwrap();
    p.valider(&[cb(500)]).unwrap();
    // Coupure entre la validation du ticket et la réécriture du fichier de salle.
    std::fs::write(salle(&b), avant).unwrap();
    let p = redemarrer(&b, p);
    let t = p.ouvrir_table("T1", None).unwrap();
    assert_eq!(t.panier.totaux.ttc, 500, "seul le reste demeure");
}

#[test]
fn transfert_pendant_un_partage_conserve_apres_annulation_du_partage() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ouvrir_table("T1", Some(2)).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.scinder_table(&[part(2)]).unwrap();
    p.transferer_table("T1", "T2").unwrap();
    p.poser_table().unwrap();
    let t = p.ouvrir_table("T2", None).unwrap();
    assert_eq!(t.panier.totaux.ttc, 1000);
}

#[test]
fn table_encaissee_ne_reapparait_pas_apres_une_coupure() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ouvrir_table("T1", Some(2)).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.poser_table().unwrap();
    p.ouvrir_table("T1", None).unwrap();
    let avant = std::fs::read(salle(&b)).unwrap();
    p.valider(&[cb(500)]).unwrap();
    std::fs::write(salle(&b), avant).unwrap();
    let p = redemarrer(&b, p);
    assert!(p.plan_salle().unwrap().hors_plan.is_empty());
    assert_eq!(p.ouvrir_table("T1", None).unwrap().panier.lignes.len(), 0);
}

#[test]
fn panier_repris_conserve_jusqu_a_l_encaissement() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let id = p.mettre_en_attente(None).unwrap()[0].id.clone();
    p.reprendre_panier(&id).unwrap();
    // Repris : il n'est plus proposé, ni reprenable une seconde fois.
    assert!(p.paniers_attente().unwrap().is_empty());
    let p = redemarrer(&b, p);
    assert_eq!(p.paniers_attente().unwrap()[0].id, id);
    // Repris puis encaissé ; la coupure qui suit ne le fait pas réapparaître.
    p.reprendre_panier(&id).unwrap();
    let avant = std::fs::read(attente(&b)).unwrap();
    p.valider(&[cb(500)]).unwrap();
    std::fs::write(attente(&b), avant).unwrap();
    let p = redemarrer(&b, p);
    assert!(p.paniers_attente().unwrap().is_empty());
}

#[test]
fn relance_de_validation_reconnue_apres_un_redemarrage() {
    let b = Banc::nouveau();
    let p = pret(&b);
    let id = p.ajouter_ligne("BIERE", 1000).unwrap().commande.unwrap();
    let t = p.valider_commande(&[cb(500)], Some(&id)).unwrap();
    let p = redemarrer(&b, p);
    let r = p.valider_commande(&[cb(500)], Some(&id)).unwrap();
    assert_eq!((r.numero, r.seq), (t.numero, t.seq));
}

// ---------------------------------------------------------------- PIN d'un responsable

#[test]
fn accord_de_responsable_trace_et_temporise() {
    let b = Banc::nouveau();
    let p = pret(&b);
    for i in 0..5 {
        assert!(matches!(
            p.entrer_formation("RESP-1", &format!("000{i}")),
            Err(ErreurNoyau::AuthentificationRefusee)
        ));
    }
    // Compte verrouillé : même le bon PIN attend, sur tous les chemins.
    assert!(p.entrer_formation("RESP-1", "9999").is_err());
    assert!(p.corriger_heure("RESP-1", "9999").is_err());
    p.deconnecter().unwrap();
    assert!(p.connecter("RESP-1", "9999").is_err());
    // Un autre compte n'est pas bloqué.
    p.connecter("OP-1", "1234").unwrap();
    // Le verrouillage survit à un redémarrage, puis expire.
    let p = redemarrer(&b, p);
    assert!(p.entrer_formation("RESP-1", "9999").is_err());
    b.regler(d(2027, 1, 4), 9, 0);
    p.entrer_formation("RESP-1", "9999").unwrap();
    p.sortir_formation().unwrap();
    p.arreter().unwrap();
    drop(p);
    let enrs = b.relire(POSTE);
    let evs = jets(&enrs);
    let echecs: Vec<_> = evs
        .iter()
        .filter(|e| e.code == CodeJet::EchecConnexion)
        .collect();
    assert_eq!(echecs.len(), 5);
    assert_eq!(
        evs.iter()
            .filter(|e| e.code == CodeJet::CompteVerrouille)
            .count(),
        1
    );
    // Jamais la saisie dans le journal.
    for e in &enrs {
        assert!(!String::from_utf8_lossy(&e.canon).contains("\"0001\""));
    }
}

// ---------------------------------------------------------------- Remboursement au TPE

#[test]
fn remboursement_libre_au_tpe_refuse() {
    let b = Banc::nouveau();
    let (p, tpe) = avec_tpe(&b);
    assert!(p.payer_carte(99_900, None, true).is_err());
    assert!(tpe.debits().is_empty());
}

#[test]
fn annulation_cb_rembourse_au_tpe_avant_de_sceller() {
    let b = Banc::nouveau();
    let (p, tpe) = avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v = p.payer_carte(500, None, false).unwrap();
    let t = p
        .valider(&[reg("CB", 500, v.reference_reglement.as_deref())])
        .unwrap();
    // TPE en refus : rien n'est scellé, le ticket reste annulable.
    tpe.programmer(Scenario::Refuser {
        code: "51".to_owned(),
    });
    assert!(p.annuler(&t.numero, "ERREUR", None).is_err());
    assert_eq!(tpe.debits().len(), 1);
    p.annuler(&t.numero, "ERREUR", None).unwrap();
    // Un seul crédit de 5,00 € (le simulateur inscrit débits et crédits au même journal).
    assert_eq!(tpe.debits().len(), 2);
    assert_eq!(tpe.debits()[1].1, 500);
    // Annulation déjà faite : refusée sans nouveau crédit.
    assert!(p.annuler(&t.numero, "ERREUR", None).is_err());
    assert_eq!(tpe.debits().len(), 2);
}

#[test]
fn credit_obtenu_puis_coupure_non_rembourse_deux_fois() {
    let b = Banc::nouveau();
    let (p, tpe) = avec_tpe(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v = p.payer_carte(500, None, false).unwrap();
    let t = p
        .valider(&[reg("CB", 500, v.reference_reglement.as_deref())])
        .unwrap();
    // Le TPE crédite puis se tait : l'annulation attend la réconciliation.
    tpe.programmer(Scenario::CoupureApresDebit);
    tpe.panne_interrogation(2);
    let demande = [LigneRetourDto {
        num: 1,
        quantite_milli: 2000,
    }];
    let retour = |p: &PosteNoyau| {
        p.retourner(
            &t.numero,
            &demande,
            &[reg("CB", -500, None)],
            "RETOUR",
            None,
        )
    };
    assert!(retour(&p).is_err());
    assert!(retour(&p).is_err());
    let p = redemarrer(&b, p);
    p.brancher_tpe(tpe.clone()).unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
    assert_eq!(
        p.reconcilier_paiements().unwrap()[0].statut,
        StatutPaiementCarte::Accepte
    );
    // Le crédit déjà obtenu est réutilisé et cité par le ticket de retour.
    retour(&p).unwrap();
    assert_eq!(tpe.debits().len(), 2, "un débit et un seul crédit");
    drop(p);
    let refs = references(&b);
    assert!(refs.last().unwrap().contains("TENT:"));
    assert_ne!(refs[0], refs[1]);
}

#[test]
fn tpe_autonome_annulation_et_retour_cb_inchanges() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let t = p.valider(&[cb(500)]).unwrap();
    p.annuler(&t.numero, "ERREUR", None).unwrap();
}

// ---------------------------------------------------------------- Mineurs

#[test]
fn bon_d_avoir_avec_espaces_non_reutilisable() {
    let b = Banc::nouveau();
    let mut cfg = b.config();
    let mp = |c: &str, famille: FamilleMoyen, rendu: bool| MoyenPaiement {
        code: Code::nouveau(c).unwrap(),
        libelle: Libelle::nouveau(c).unwrap(),
        famille,
        rendu_autorise: rendu,
        remboursement_autorise: true,
        actif: true,
    };
    cfg.moyens = MoyensPaiement::nouveau(vec![
        mp("ESPECES", FamilleMoyen::Especes, true),
        mp("CB", FamilleMoyen::Electronique, false),
        mp("AVOIR_EMIS", FamilleMoyen::Bon, false),
        mp("AVOIR_UTILISE", FamilleMoyen::Bon, false),
    ])
    .unwrap();
    let p = PosteNoyau::demarrer(cfg, b.services()).unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let v = p.valider(&[cb(500)]).unwrap();
    let r = p
        .retourner(
            &v.numero,
            &[LigneRetourDto {
                num: 1,
                quantite_milli: 1000,
            }],
            &[reg("AVOIR_EMIS", -500, None)],
            "RETOUR",
            None,
        )
        .unwrap();
    let avec_espaces = format!(" {} ", r.numero);
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.valider(&[reg("AVOIR_UTILISE", 500, Some(&avec_espaces))])
        .unwrap();
    assert_eq!(p.solde_avoir(&r.numero).unwrap().solde, 0);
    p.ajouter_ligne("BIERE", 1000).unwrap();
    assert!(
        p.valider(&[reg("AVOIR_UTILISE", 500, Some(&avec_espaces))])
            .is_err()
    );
    drop(p);
    assert_eq!(references(&b).last(), Some(&r.numero));
}

#[test]
fn caisse_verrouillee_panier_intouchable() {
    let b = Banc::nouveau();
    let p = pret(&b);
    let id = p.ajouter_ligne("CAFE", 2000).unwrap().commande.unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    p.verrouiller(MotifVerrouillageDto::Operateur).unwrap();
    let offert = || RemiseDto {
        type_remise: TypeRemiseDto::Offert,
        libelle: "x".to_owned(),
        motif: None,
    };
    let dix = RemiseDto {
        type_remise: TypeRemiseDto::Pourcent {
            points_de_base: 1000,
        },
        ..offert()
    };
    let refus = [
        p.remise_ligne(1, offert()).err(),
        p.remise_ticket(dix).err(),
        p.retirer_ligne(2, None).err(),
        p.retirer_remise_ligne(1).err(),
        p.retirer_remise_ticket(0).err(),
        p.abandonner_panier("X").err(),
        p.valider_commande(&[cb(1000)], Some(&id)).err(),
    ];
    for (i, e) in refus.iter().enumerate() {
        assert!(matches!(e, Some(ErreurNoyau::NonConnecte)), "{i} : {e:?}");
    }
    p.connecter("OP-1", "1234").unwrap();
    assert_eq!(p.panier().unwrap().totaux.ttc, 1000);
}

#[test]
fn relance_de_validation_sans_ouverture_du_tiroir() {
    let b = Banc::nouveau();
    let p = pret(&b);
    let (transport, controle) = TransportSimule::nouveau();
    p.brancher_peripheriques(
        Peripheriques::avec_transport(ConfigPeripheriques::default(), Box::new(transport)).unwrap(),
    )
    .unwrap();
    let id = p.ajouter_ligne("CAFE", 1000).unwrap().commande.unwrap();
    p.valider_commande(&[esp(500)], Some(&id)).unwrap();
    let n = controle.envois().unwrap().len();
    for _ in 0..3 {
        p.valider_commande(&[esp(500)], Some(&id)).unwrap();
    }
    assert_eq!(controle.envois().unwrap().len(), n);
}

// ---------------------------------------------------------------- Intégrité sans bloquer la vente

#[test]
fn verification_d_integrite_sans_bloquer_la_vente() {
    let b = Banc::nouveau();
    let p = pret(&b);
    for _ in 0..150 {
        p.ajouter_ligne("CAFE", 1000).unwrap();
        p.valider(&[cb(250)]).unwrap();
    }
    let q = p.clone();
    let debut = std::time::Instant::now();
    let tache = std::thread::spawn(move || q.verifier_integrite().unwrap());
    let mut ventes = 0u32;
    let mut pire = Duration::ZERO;
    while !tache.is_finished() {
        let t = std::time::Instant::now();
        p.ajouter_ligne("CAFE", 1000).unwrap();
        pire = pire.max(t.elapsed());
        ventes += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    let duree = debut.elapsed();
    let v = tache.join().unwrap();
    assert!(v.integre && v.enregistrements >= 150);
    assert!(
        pire < duree / 4,
        "ajout retenu {pire:?} sur une vérification de {duree:?} ({ventes} ajouts)"
    );
}

// ---------------------------------------------------------------- Montant autorisé par le TPE

/// TPE qui annonce un montant autorisé différent du montant demandé.
struct TpeInfidele(TpeSimule);

fn tronquer(r: ReponseTpe) -> ReponseTpe {
    match r {
        ReponseTpe::Acceptee { mut ticket } => {
            ticket.montant -= 100;
            ReponseTpe::Acceptee { ticket }
        }
        autre => autre,
    }
}

impl TerminalPaiement for TpeInfidele {
    fn description(&self) -> DescriptionTerminal {
        self.0.description()
    }
    fn payer(&self, d: &DemandeTpe) -> Result<ReponseTpe, ErreurTpe> {
        self.0.payer(d).map(tronquer)
    }
    fn interroger(&self, id: &str) -> Result<EtatTransaction, ErreurTpe> {
        self.0.interroger(id).map(|e| match e {
            EtatTransaction::Terminee { reponse } => EtatTransaction::Terminee {
                reponse: tronquer(reponse),
            },
            autre => autre,
        })
    }
    fn annuler(&self, id: &str) -> Result<ReponseTpe, ErreurTpe> {
        self.0.annuler(id)
    }
}

#[test]
fn montant_autorise_different_jamais_accepte() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.brancher_tpe(Arc::new(TpeInfidele(TpeSimule::nouveau("TPE-1"))))
        .unwrap();
    p.regler_reprise_tpe(VITE).unwrap();
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v = p.payer_carte(500, None, false).unwrap();
    assert_eq!(v.statut, StatutPaiementCarte::Incertain);
    assert!(v.reference_reglement.is_none());
    let r = p.reconcilier_paiements().unwrap();
    assert_eq!(r[0].statut, StatutPaiementCarte::Incertain);
}

// ---------------------------------------------------------------- Restauration

fn restaurer(b: &Banc, accepte: bool) -> Result<std::path::PathBuf, ErreurNoyau> {
    let source = SourceId::nouveau(POSTE).unwrap();
    let sauvegarde = derniere_sauvegarde(b.dir.path(), &source).unwrap();
    restaurer_poste(
        &DemandeRestauration {
            repertoire: b.dir.path(),
            source: &source,
            sauvegarde: &sauvegarde,
            plancher: &[],
            accepte_plancher_inconnu: accepte,
            maintenant_ms: 42,
        },
        b.services().authentificateur.as_ref(),
        "RESP-1",
        "9999",
    )
}

/// Vend, sauvegarde, vend encore, puis rend la tête finale.
fn ventes_autour_d_une_sauvegarde(b: &Banc) -> (u64, String) {
    let p = pret(b);
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    p.sauvegarder(None).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap();
    let tete = p.etat().unwrap().reel.tete;
    (tete.seq, tete.hash)
}

#[test]
fn restauration_sans_plancher_connu_exige_un_accord_explicite() {
    let b = Banc::nouveau();
    ventes_autour_d_une_sauvegarde(&b);
    std::fs::write(b.chemin(POSTE), b"perdue").unwrap();
    assert!(matches!(
        restaurer(&b, false),
        Err(ErreurNoyau::PlancherInconnu)
    ));
    assert_eq!(std::fs::read(b.chemin(POSTE)).unwrap(), b"perdue");
    restaurer(&b, true).unwrap();
    let (successeur, p) = b.demarrer_successeur();
    drop(p);
    let ev = jets(&b.relire(successeur.as_str()))
        .into_iter()
        .find(|e| e.code == CodeJet::Restauration)
        .unwrap();
    assert_eq!(
        ev.details.get("dernier_ancrage"),
        Some(&ValeurCanonique::chaine("AUCUN"))
    );
    assert_eq!(ev.responsable.unwrap().id, "RESP-1");
}

#[test]
fn dernier_accuse_hors_base_interdit_le_recul() {
    let b = Banc::nouveau();
    let (seq, hash) = ventes_autour_d_une_sauvegarde(&b);
    std::fs::write(
        b.dir.path().join(format!("dernier-accuse-{POSTE}.json")),
        format!(r#"{{"source_id":"{POSTE}","seq":{seq},"hash":"{hash}"}}"#),
    )
    .unwrap();
    // Base supprimée : jamais recréée vide (la numérotation repartirait de 1).
    std::fs::remove_file(b.chemin(POSTE)).unwrap();
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::BaseAlteree(_))
    ));
    // Sauvegarde antérieure au n° acquitté : refusée même avec l'accord d'un responsable.
    assert!(restaurer(&b, true).is_err());
    // Base ancienne recopiée à la main : démarrage refusé.
    let source = SourceId::nouveau(POSTE).unwrap();
    std::fs::copy(
        derniere_sauvegarde(b.dir.path(), &source).unwrap(),
        b.chemin(POSTE),
    )
    .unwrap();
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::BaseAlteree(_))
    ));
}

#[test]
fn restauration_interrompue_jamais_suivie_d_une_base_vide() {
    let b = Banc::nouveau();
    ventes_autour_d_une_sauvegarde(&b);
    std::fs::write(b.chemin(POSTE), b"perdue").unwrap();
    restaurer(&b, true).unwrap();
    // Coupure juste avant la mise en place de la copie restaurée.
    std::fs::remove_file(b.chemin(POSTE)).unwrap();
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::BaseAlteree(_))
    ));
    restaurer(&b, true).unwrap();
    assert!(matches!(
        PosteNoyau::demarrer(b.config(), b.services()),
        Err(ErreurNoyau::SourceFigee { .. })
    ));
}

#[test]
fn pin_de_restauration_compte_et_trace_au_demarrage() {
    let b = Banc::nouveau();
    let p = pret(&b);
    p.sauvegarder(None).unwrap();
    drop(p);
    let source = SourceId::nouveau(POSTE).unwrap();
    let sauvegarde = derniere_sauvegarde(b.dir.path(), &source).unwrap();
    let maintenant_ms = instant(d(2027, 1, 4), 8, 0).horodatage.ms_unix();
    for i in 0..6 {
        let r = restaurer_poste(
            &DemandeRestauration {
                repertoire: b.dir.path(),
                source: &source,
                sauvegarde: &sauvegarde,
                plancher: &[],
                accepte_plancher_inconnu: false,
                maintenant_ms,
            },
            b.services().authentificateur.as_ref(),
            "RESP-1",
            if i < 5 { "0000" } else { "9999" },
        );
        assert_eq!(
            matches!(r, Err(ErreurNoyau::CompteVerrouille { .. })),
            i == 5
        );
    }
    drop(b.demarrer());
    let codes = codes_jet(&b.relire(POSTE));
    assert_eq!(codes.iter().filter(|c| *c == "ECHEC_CONNEXION").count(), 5);
    assert_eq!(
        codes.iter().filter(|c| *c == "COMPTE_VERROUILLE").count(),
        1
    );
}

// ---------------------------------------------------------------- Référentiel

#[test]
fn publication_anterieure_refusee_sauf_nouvelle_publication() {
    let b = Banc::nouveau();
    let (pq, cl) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let srv = SourceId::nouveau("SRV-E01").unwrap();
    let mut trousseau = Trousseau::new();
    for c in [
        CleVerification::depuis_signataire(&pq, Some(srv.clone())),
        CleVerification::depuis_signataire(&cl, Some(srv.clone())),
    ] {
        trousseau.ajouter(c).unwrap();
    }
    let jeu = JeuCatalogue::construire(catalogue_test().unwrap().versions_scellees().unwrap())
        .and_then(|j| {
            j.pour_etablissement(
                "E01",
                instant(d(2027, 1, 4), 8, 0).horodatage.ms_unix(),
                d(2027, 1, 4),
            )
        })
        .unwrap();
    let details = PublicationJeu {
        perimetre: "POSTE".to_owned(),
        etablissement: "E01".to_owned(),
        jeu_hash: jeu.jeu_hash(),
        jeu_precedent: None,
        nb_versions: u64::try_from(jeu.versions().len()).unwrap(),
        nb_nouvelles: 1,
        bascules_futures: Vec::new(),
        bascules_futures_nb: 0,
        version_logicielle_min: None,
        auteur: None,
    };
    // Publications successives d'une même chaîne de serveur, à l'heure `h`.
    let publier = |etat: &mut EtatChaine, h: &str| {
        let mut ev = EvenementJet::nouveau(
            CodeJet::ReferentielPublie,
            Horodatage::depuis_rfc3339(h).unwrap(),
            d(2027, 1, 4),
            srv.clone(),
            "Serveur",
            version("0.1.0"),
        );
        for (cle, v) in details.details().unwrap() {
            ev = ev.avec_detail(cle, v);
        }
        let politique = PolitiqueVerification::pol_fr_2027_1();
        let enr = sceller_evenement(etat, &ev, &politique, &[&pq, &cl]).unwrap();
        etat.avancer(&enr, &politique).unwrap();
        JeuTelecharge {
            publication: enr,
            details: details.clone(),
            manifeste: jeu.manifeste().unwrap(),
            canons: jeu.canons(),
        }
    };
    let genese = || EtatChaine::depuis_genese(srv.clone(), Empreinte512::depuis_octets([7; 64]));
    let mut chaine = genese();
    let ancienne = publier(&mut chaine, "2027-01-04T05:00:00.000Z");
    let courante = publier(&mut chaine, "2027-01-04T06:00:00.000Z");
    // Serveur restauré à zéro, qui publie de nouveau après l'application du poste.
    let republiee = publier(&mut genese(), "2027-01-04T10:00:00.000Z");

    let catalogue = || {
        CatalogueReferentiel::nouveau(ParametresVente {
            etablissement: "E01".to_owned(),
            territoire: TerritoireTva::Metropole,
            regime_defaut: RegimeConsommation::SurPlace,
            canal: Canal::Caisse,
        })
    };
    let p = pret(&b);
    p.appliquer_referentiel(&catalogue(), &trousseau, &courante)
        .unwrap();
    let p = redemarrer(&b, p);
    let c = catalogue();
    for _ in 0..3 {
        assert!(matches!(
            p.appliquer_referentiel(&c, &trousseau, &ancienne),
            Err(ErreurNoyau::Catalogue(_))
        ));
    }
    assert_eq!(c.jeu_courant().unwrap(), None);
    b.regler(d(2027, 1, 4), 12, 0);
    let cache = b.dir.path().join(CacheReferentiel::nom_fichier(
        &SourceId::nouveau(POSTE).unwrap(),
    ));
    let ancien_cache = std::fs::read(&cache).unwrap();
    p.appliquer_referentiel(&c, &trousseau, &republiee).unwrap();
    let p = redemarrer(&b, p);
    p.charger_referentiel(&catalogue(), &trousseau)
        .unwrap()
        .unwrap();
    drop(p);
    let codes = codes_jet(&b.relire(POSTE));
    assert_eq!(
        codes.iter().filter(|c| *c == "ANOMALIE_INTEGRITE").count(),
        1,
        "refus inscrit une seule fois"
    );
    // Cache remplacé par une version sans la dernière application : jeu périmé non rechargé.
    std::fs::write(&cache, ancien_cache).unwrap();
    let p = b.demarrer();
    assert!(p.charger_referentiel(&catalogue(), &trousseau).is_err());
}
