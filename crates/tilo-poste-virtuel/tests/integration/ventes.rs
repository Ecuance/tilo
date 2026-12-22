// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ventes et annulations : un paiement, un ticket, une chaîne sans trou.

use tilo_fiscal::jet::EvenementJet;
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::paiement::{PaiementTentativeCanonV1, SensPaiement};
use tilo_fiscal::referentiel::ApplicationJeu;
use tilo_fiscal::ticket::{NatureTicket, RefDocument, TicketCanonV1};
use tilo_poste_virtuel::{DemandeAnnulation, ErreurPosteVirtuel};
use tilo_store_pg::vente_en_ligne::EtatCommandeWeb;

use crate::banc::*;

const T1: &str = "2027-01-04T09:00:00.000Z";
const T2: &str = "2027-01-04T09:05:00.000Z";

// LEG-CHAMP-04, LEG-CHAMP-09 : vente en ligne scellée dans la chaîne du site.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vente_en_ligne_scellee_dans_la_chaine_web() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let (c, r) = b.vendre(2, T1).await;
    assert_eq!(
        b.suite().await,
        [
            "REFERENTIEL_APPLIQUE",
            "PAIEMENT INITIEE",
            "PAIEMENT ACCEPTEE",
            "TICKET"
        ]
    );
    let chaine = b.chaine().await;
    let enr = chaine.last().unwrap();
    assert_eq!(
        (r.source_id.as_str(), r.numero.as_str(), r.hash.as_str()),
        (SOURCE, "WSHOP1-00000001", enr.hash.en_hex().as_str())
    );
    let t = TicketCanonV1::depuis_enregistrement(enr).unwrap();
    assert_eq!((t.nature, t.totaux.ttc), (NatureTicket::Vente, c.total_ttc));
    assert_eq!((t.date_metier, t.horodatage), (jour(2027, 1, 4), h(T1)));
    assert!(
        t.lignes
            .iter()
            .all(|l| { l.taux.as_ref().unwrap().regime_conso == "A_EMPORTER" })
    );
    // La tentative citée par le règlement est celle de la commande, scellée avant le ticket.
    let tentative = PaiementTentativeCanonV1::depuis_enregistrement(&chaine[2]).unwrap();
    assert_eq!(tentative.commande.as_deref(), Some(c.commande_id.as_str()));
    assert_eq!(tentative.initiale.unwrap().hash, chaine[1].hash);
    assert_eq!(
        t.reglements[0].ref_externe.as_deref(),
        Some("AUT:A123 TENT:WEB-SHOP1-T00000001")
    );
    let lue = b.commande(&c.commande_id).await;
    assert_eq!((lue.etat, lue.ticket), (EtatCommandeWeb::Payee, Some(r)));
    // Aucune donnée personnelle dans un enregistrement scellé (RGPD).
    for e in &chaine {
        let texte = String::from_utf8_lossy(&e.canon);
        assert!(!texte.contains("Camille") && !texte.contains("0600000000"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn double_confirmation_un_seul_ticket() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let autre = b.autre_instance("ab", OUVERTURE).await;
    let c = b.commander(1, T1).await;
    // Double clic sur « payer » : une seule tentative.
    let (p, q) = tokio::join!(
        b.pv.initier_paiement(&c.commande_id, h(T1)),
        autre.initier_paiement(&c.commande_id, h(T1))
    );
    let p = p.unwrap();
    assert_eq!(p, q.unwrap());
    let (t, issue) = (b.ticket(&c, &p), acceptee(&p));
    // Notification et lecture directe en même temps, par deux processus, plusieurs fois.
    let (r1, r2, r3, r4) = tokio::join!(
        b.pv.sceller_vente_payee(&c.commande_id, &t, &issue, h(T1)),
        autre.sceller_vente_payee(&c.commande_id, &t, &issue, h(T1)),
        b.pv.sceller_vente_payee(&c.commande_id, &t, &issue, h(T2)),
        autre.sceller_vente_payee(&c.commande_id, &t, &issue, h(T2)),
    );
    let r1 = r1.unwrap();
    for r in [r2, r3, r4] {
        assert_eq!(r.unwrap(), r1);
    }
    let chaine = b.chaine().await;
    assert_eq!(de_type(&chaine, &TypeEnr::TICKET).len(), 1);
    assert_eq!(de_type(&chaine, &TypeEnr::PAIEMENT_TENTATIVE).len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn montant_different_rien_scelle() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander(1, T1).await;
    let p = b.pv.initier_paiement(&c.commande_id, h(T1)).await.unwrap();
    let avant = b.suite().await;
    let t = b.ticket(&c, &p);
    for ecart in [-1, 1] {
        let mut issue = acceptee(&p);
        issue.montant += ecart;
        let r =
            b.pv.sceller_vente_payee(&c.commande_id, &t, &issue, h(T1))
                .await;
        assert!(
            matches!(r, Err(ErreurPosteVirtuel::MontantDifferent { attendu, recu })
                if attendu == c.total_ttc && recu == c.total_ttc + ecart),
            "{r:?}"
        );
    }
    // Ticket d'une autre commande, même si le paiement est exact.
    let autre = b.commander(3, T1).await;
    let mut etranger = p.clone();
    etranger.montant = autre.total_ttc;
    let r =
        b.pv.sceller_vente_payee(
            &c.commande_id,
            &b.ticket(&autre, &etranger),
            &acceptee(&p),
            h(T1),
        )
        .await;
    assert!(matches!(r, Err(ErreurPosteVirtuel::Metier(_))), "{r:?}");
    // Même total et même règlement, mais d'autres lignes que celles de la commande figée.
    let mut inversee = c.clone();
    inversee.lignes.reverse();
    let r =
        b.pv.sceller_vente_payee(
            &c.commande_id,
            &b.ticket(&inversee, &p),
            &acceptee(&p),
            h(T1),
        )
        .await;
    assert!(matches!(r, Err(ErreurPosteVirtuel::Metier(_))), "{r:?}");
    assert_eq!(b.suite().await, avant);
    let lue = b.commande(&c.commande_id).await;
    assert_eq!((lue.etat, lue.ticket), (EtatCommandeWeb::EnPaiement, None));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn annulation_inverse_exacte() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let (c, vente) = b.vendre(2, T1).await;
    let debit = b.pv.paiement(&format!("{}-P1", c.commande_id)).await;
    let debit = debit.unwrap().unwrap();
    let demande = DemandeAnnulation {
        motif_code: "ERREUR_CLIENT".to_owned(),
        motif: "Commande passée deux fois".to_owned(),
        auteur: responsable(),
    };
    // Sans remboursement accepté, aucune annulation.
    let r =
        b.pv.annuler_vente(&c.commande_id, &acceptee(&debit), &demande, h(T2))
            .await;
    assert!(r.is_err());
    let remb =
        b.pv.initier_remboursement(&c.commande_id, &debit.transaction_id, &responsable(), h(T2))
            .await
            .unwrap();
    assert_eq!(
        (remb.sens, remb.montant),
        (SensPaiement::Remboursement, c.total_ttc)
    );
    let a =
        b.pv.annuler_vente(&c.commande_id, &acceptee(&remb), &demande, h(T2))
            .await
            .unwrap();
    assert_eq!(
        b.suite().await[4..],
        [
            "PAIEMENT INITIEE",
            "PAIEMENT ACCEPTEE",
            "TICKET",
            "CONTRE_PASSATION"
        ]
    );
    let chaine = b.chaine().await;
    let tickets = de_type(&chaine, &TypeEnr::TICKET);
    let (v, n) = (
        TicketCanonV1::depuis_enregistrement(&tickets[0]).unwrap(),
        TicketCanonV1::depuis_enregistrement(&tickets[1]).unwrap(),
    );
    assert_eq!(n.nature, NatureTicket::Annulation);
    assert_eq!(
        (n.totaux.ht, n.totaux.tva, n.totaux.ttc),
        (-v.totaux.ht, -v.totaux.tva, -v.totaux.ttc)
    );
    assert_eq!(n.lignes.len(), v.lignes.len());
    for (x, y) in n.lignes.iter().zip(&v.lignes) {
        assert_eq!(
            (x.quantite_milli, x.net.ht, x.net.tva, x.net.ttc),
            (-y.quantite_milli, -y.net.ht, -y.net.tva, -y.net.ttc)
        );
    }
    for (x, y) in n.tva.iter().zip(&v.tva) {
        assert_eq!(
            (x.taux_tva_bp, x.montants.tva),
            (y.taux_tva_bp, -y.montants.tva)
        );
    }
    let corr = n.correction.unwrap();
    assert_eq!(
        (corr.origine.numero.as_str(), corr.origine.hash.en_hex()),
        (vente.numero.as_str(), vente.hash.clone())
    );
    assert_eq!(corr.motif.as_deref(), Some("Commande passée deux fois"));
    assert_eq!(corr.responsable, Some(responsable()));
    // L'original est intact et la commande cite les deux tickets.
    assert_eq!(tickets[0].hash.en_hex(), vente.hash);
    let lue = b.commande(&c.commande_id).await;
    assert_eq!(
        (lue.etat, lue.ticket, lue.annulation),
        (EtatCommandeWeb::Annulee, Some(vente), Some(a.clone()))
    );
    // Demande répétée : même annulation, rien de plus dans la chaîne.
    let encore =
        b.pv.annuler_vente(&c.commande_id, &acceptee(&remb), &demande, h(T2))
            .await
            .unwrap();
    assert_eq!(encore, a);
    assert_eq!(b.chaine().await.len(), chaine.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn referentiel_applique_avant_usage() {
    let Some(mut b) = Banc::nouveau().await else {
        return;
    };
    let ancien = b.catalogue(OUVERTURE);
    let (premiere, _) = b.vendre(1, T1).await;
    // Commande figée avec l'ancien jeu, payée après la publication du suivant.
    let en_attente = b.commander(1, T1).await;
    let p =
        b.pv.initier_paiement(&en_attente.commande_id, h(T1))
            .await
            .unwrap();
    b.renommer_cafe(T1).await;
    let nouveau = b.catalogue(T2);
    assert_ne!(nouveau.jeu_hash(), ancien.jeu_hash());
    let c = b.commander_avec(&nouveau, 1, T2).await;
    let q = b.pv.initier_paiement(&c.commande_id, h(T2)).await.unwrap();
    let t = b.ticket_avec(&nouveau, &c, &q);
    b.pv.sceller_vente_payee(&c.commande_id, &t, &acceptee(&q), h(T2))
        .await
        .unwrap();
    let t = b.ticket_avec(&ancien, &en_attente, &p);
    b.pv.sceller_vente_payee(&en_attente.commande_id, &t, &acceptee(&p), h(T2))
        .await
        .unwrap();

    // Chaque ticket suit l'application de son propre jeu ; les applications s'enchaînent.
    let attendus = [
        premiere.jeu_hash.as_str(),
        c.jeu_hash.as_str(),
        en_attente.jeu_hash.as_str(),
    ];
    let (mut courant, mut jeux) = (None, Vec::new());
    for e in b.chaine().await {
        match resume(&e).as_str() {
            "REFERENTIEL_APPLIQUE" => {
                let a = ApplicationJeu::depuis_evenement(
                    &EvenementJet::depuis_canon(&e.canon).unwrap(),
                )
                .unwrap();
                assert_eq!(a.jeu_precedent, courant);
                courant = Some(a.hash_jeu);
            }
            "TICKET" => jeux.push(courant.unwrap().en_hex()),
            "PAIEMENT INITIEE" => assert!(courant.is_some()),
            _ => {}
        }
    }
    assert_eq!(jeux, attendus);
    // Jeu jamais publié pour ce site : rien n'est scellé.
    let avant = b.chaine().await.len();
    let mut faux = b.commander_fausse_racine(T2).await;
    let r = b.pv.initier_paiement(&faux.commande_id, h(T2)).await;
    assert!(r.is_err());
    faux = b.commande(&faux.commande_id).await;
    assert_eq!(faux.etat, EtatCommandeWeb::EnPaiement);
    assert_eq!(b.chaine().await.len(), avant);
}

/// Connexion coupée pendant la transaction, ticket déjà inséré, avant le `COMMIT`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn coupure_entre_scellement_et_commit_sans_trou() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.vendre(1, T1).await;
    let c = b.commander(1, T1).await;
    let p = b.pv.initier_paiement(&c.commande_id, h(T1)).await.unwrap();
    let (t, issue) = (b.ticket(&c, &p), acceptee(&p));
    let avant = b.chaine().await;

    // L'inscription de l'état PAYEE, dernière écriture, attend ce verrou : le ticket est alors
    // inséré mais pas validé.
    let mut verrou = b.depot.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE web.commande_etat IN EXCLUSIVE MODE")
        .execute(&mut *verrou)
        .await
        .unwrap();
    let coupure = async {
        for _ in 0..100 {
            let coupees: Vec<bool> = sqlx::query_scalar(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock' \
                 AND query LIKE '%INSERT INTO web.commande_etat%'",
            )
            // Hors de la transaction du verrou, qui figerait la vue des activités.
            .fetch_all(b.depot.pool())
            .await
            .unwrap();
            if !coupees.is_empty() {
                return coupees.len();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        0
    };
    let (r, coupees) = tokio::join!(
        b.pv.sceller_vente_payee(&c.commande_id, &t, &issue, h(T1)),
        coupure
    );
    assert_eq!(coupees, 1);
    assert!(matches!(r, Err(ErreurPosteVirtuel::Depot(_))), "{r:?}");
    verrou.rollback().await.unwrap();
    // Rien ne subsiste : ni acceptation, ni ticket, ni état.
    assert_eq!(b.chaine().await, avant);
    assert_eq!(
        b.commande(&c.commande_id).await.etat,
        EtatCommandeWeb::EnPaiement
    );
    // Reprise : le numéro de la tentative perdue est repris, sans trou.
    let r =
        b.pv.sceller_vente_payee(&c.commande_id, &t, &issue, h(T2))
            .await
            .unwrap();
    assert_eq!(r.numero, "WSHOP1-00000002");
    for (i, e) in b.chaine().await.iter().enumerate() {
        assert_eq!(e.en_tete.seq.get(), i as u64 + 1);
    }
    assert_eq!(
        b.commande(&c.commande_id).await.etat,
        EtatCommandeWeb::Payee
    );
}

/// Second paiement accepté d'une commande vendue : tracé, remboursable, jamais un second ticket.
/// Paiement accepté après l'expiration : honoré.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paiement_tardif_honore_et_double_paiement_rembourse() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander(1, T1).await;
    let p1 = b.pv.initier_paiement(&c.commande_id, h(T1)).await.unwrap();
    b.pv.sceller_echec_paiement(&c.commande_id, &abandonnee(&p1), h(T1))
        .await
        .unwrap();
    let p2 = b.pv.initier_paiement(&c.commande_id, h(T2)).await.unwrap();
    assert_ne!(p1.transaction_id, p2.transaction_id);
    b.depot
        .changer_etat_commande_web(
            "SHOP1",
            &c.commande_id,
            EtatCommandeWeb::Expiree,
            "SYSTEME",
            None,
            h(T2),
        )
        .await
        .unwrap();
    let vente =
        b.pv.sceller_vente_payee(&c.commande_id, &b.ticket(&c, &p1), &acceptee(&p1), h(T2))
            .await
            .unwrap();
    assert_eq!(
        b.commande(&c.commande_id).await.etat,
        EtatCommandeWeb::Payee
    );
    for _ in 0..2 {
        let r =
            b.pv.sceller_vente_payee(&c.commande_id, &b.ticket(&c, &p2), &acceptee(&p2), h(T2))
                .await;
        assert!(
            matches!(&r, Err(ErreurPosteVirtuel::PaiementEnDouble { ticket, transaction_id })
                if **ticket == vente && *transaction_id == p2.transaction_id),
            "{r:?}"
        );
    }
    let chaine = b.chaine().await;
    assert_eq!(de_type(&chaine, &TypeEnr::TICKET).len(), 1);
    assert_eq!(de_type(&chaine, &TypeEnr::PAIEMENT_TENTATIVE).len(), 5);
    let remb =
        b.pv.initier_remboursement(&c.commande_id, &p2.transaction_id, &responsable(), h(T2))
            .await
            .unwrap();
    // Le remboursement du second paiement n'autorise pas l'annulation de la vente.
    let demande = DemandeAnnulation {
        motif_code: "ERREUR_CLIENT".to_owned(),
        motif: "Essai".to_owned(),
        auteur: responsable(),
    };
    let r =
        b.pv.annuler_vente(&c.commande_id, &acceptee(&remb), &demande, h(T2))
            .await;
    assert!(matches!(r, Err(ErreurPosteVirtuel::Metier(_))), "{r:?}");
    // Remboursé, il ne retient plus la clôture ; celui de la vente ne passe pas par là.
    for _ in 0..2 {
        b.pv.sceller_remboursement(&c.commande_id, &acceptee(&remb), h(T2))
            .await
            .unwrap();
    }
    assert!(b.pv.paiements_en_attente().await.unwrap().is_empty());
    let vente =
        b.pv.initier_remboursement(&c.commande_id, &p1.transaction_id, &responsable(), h(T2))
            .await
            .unwrap();
    assert!(
        b.pv.sceller_remboursement(&c.commande_id, &acceptee(&vente), h(T2))
            .await
            .is_err()
    );
    assert_eq!(b.pv.paiements_en_attente().await.unwrap().len(), 1);
}

/// Original scellé à la première remise, un duplicata, puis un responsable (INA § 8, D-INA-06).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ticket_remis_original_puis_un_duplicata() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let attente = b.commander(1, T1).await;
    assert!(matches!(
        b.pv.remettre_ticket(&attente.commande_id, h(T1)).await,
        Err(ErreurPosteVirtuel::TicketAbsent)
    ));
    let (c, vente) = b.vendre(2, T1).await;
    let original = b.pv.remettre_ticket(&c.commande_id, h(T1)).await.unwrap();
    assert_eq!(
        (original.numero.as_str(), original.duplicata),
        (vente.numero.as_str(), None)
    );
    assert!(original.texte.contains(&vente.numero) && !original.texte.contains("DUPLICATA"));
    // Lisible à l'écran : ni commande d'imprimante, ni code ; données du QR et mentions gardées.
    for absent in ["[QR", "[COUPE]", "PAIEMENT_EN_LIGNE"] {
        assert!(!original.texte.contains(absent), "{}", original.texte);
    }
    for present in [
        "Paiement en ligne",
        "SIRET",
        "TOTAL TTC",
        "Total TVA",
        "Empreinte",
        "Logiciel Tilo",
    ] {
        assert!(
            original.texte.contains(present),
            "{present} : {}",
            original.texte
        );
    }
    let verification = format!("tilo:v1:{}:{}:{}", vente.source_id, vente.seq, vente.hash);
    let sans_retours: String = original.texte.split_whitespace().collect();
    assert!(sans_retours.contains(&verification), "{}", original.texte);
    assert!(b.pv.ticket_remettable(vente.seq).await.unwrap());
    // Autre processus : le rang vient de la chaîne, pas de la mémoire.
    let autre = b.autre_instance("ab", T2).await;
    let double = autre.remettre_ticket(&c.commande_id, h(T2)).await.unwrap();
    assert_eq!(double.duplicata, Some(1));
    assert!(double.texte.contains("DUPLICATA n° 1"), "{}", double.texte);
    assert!(matches!(
        b.pv.remettre_ticket(&c.commande_id, h(T2)).await,
        Err(ErreurPosteVirtuel::DuplicataResponsable(_))
    ));
    assert!(!b.pv.ticket_remettable(vente.seq).await.unwrap());
    let suite = b.suite().await;
    assert_eq!(
        suite[suite.len() - 3..],
        ["IMPRESSION", "IMPRESSION", "DUPLICATA"]
    );
}

/// Clés étrangères, coupure autre que minuit, source d'un poste, état sans ticket : refusés.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ouvertures_et_ecritures_refusees() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let autres = Banc::cles_neuves();
    let r = essayer_ouvrir(&b.depot, &b.srv, &autres, ("ab", "00:00"), T1).await;
    assert!(matches!(r, Err(ErreurPosteVirtuel::Depot(_))), "{r:?}");
    let r = essayer_ouvrir(&b.depot, &b.srv, &b.cles, ("ab", "02:00"), T1).await;
    assert!(matches!(r, Err(ErreurPosteVirtuel::Metier(_))), "{r:?}");
    // L'écriture directe est réservée aux sources tenues par le serveur.
    for source in ["SRV-E01", "P-E01-P01"] {
        let source = SourceId::nouveau(source).unwrap();
        assert!(b.depot.ecrire_source(&source).await.is_err());
    }
    // Un état PAYEE ne peut pas citer un ticket d'une autre transaction.
    b.vendre(1, T1).await;
    let c = b.commander(1, T1).await;
    let ancien = b.chaine().await.pop().unwrap();
    let source = SourceId::nouveau(SOURCE).unwrap();
    let mut e = b.depot.ecrire_source(&source).await.unwrap();
    let r = e
        .changer_etat_vente(
            &c,
            EtatCommandeWeb::Payee,
            &RefDocument::depuis_enregistrement(&ancien),
            "ESSAI",
            None,
            h(T1),
        )
        .await;
    assert!(r.is_err());
    // Un enregistrement déjà inscrit ne l'est pas deux fois.
    assert!(e.inscrire(&[ancien]).await.is_err());
}
