// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clôtures du poste virtuel : à la coupure, en rattrapage avant une vente, différées.

use tilo_fiscal::cloture::{ClotureScellee, Declenchement, Niveau};
use tilo_fiscal::jet::EvenementJet;
use tilo_poste_virtuel::ErreurPosteVirtuel;

use crate::banc::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn z_automatique_a_la_coupure() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let (a, _) = b.vendre(1, "2027-01-04T10:00:00.000Z").await;
    let (c, _) = b.vendre(2, "2027-01-04T22:30:00.000Z").await;
    // 23:59 à Paris : journée encore ouverte.
    let avant =
        b.pv.cloturer_echeances(h("2027-01-04T22:59:00.000Z"))
            .await
            .unwrap();
    assert!(avant.is_empty());
    // Minuit à Paris.
    let faites =
        b.pv.cloturer_echeances(h("2027-01-04T23:00:00.000Z"))
            .await
            .unwrap();
    assert_eq!(faites.len(), 1);
    let z = &faites[0].cloture;
    assert_eq!((z.niveau, z.date_fin), (Niveau::J, jour(2027, 1, 4)));
    assert_eq!(z.declenchement, Declenchement::Serveur);
    assert_eq!(z.agregats.ca.ttc, a.total_ttc + c.total_ttc);
    assert_eq!(z.perpetuel.ttc, a.total_ttc + c.total_ttc);
    let suite = b.suite().await;
    assert_eq!(
        suite[suite.len() - 2..],
        ["J 2027-01-04", "CLOTURE_EFFECTUEE"]
    );
    // Rappel de l'échéance, par un autre processus : rien de plus.
    let autre = b.autre_instance("ab", "2027-01-04T23:01:00.000Z").await;
    for pv in [&b.pv, &autre] {
        let r = pv.cloturer_echeances(h("2027-01-04T23:01:00.000Z")).await;
        assert!(r.unwrap().is_empty());
    }
    assert_eq!(b.suite().await.len(), suite.len());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clotures_dues_rattrapees_avant_la_vente() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    // Payée à 23:59 le 4, confirmée à 00:01 le 5.
    let c = b.commander(1, "2027-01-04T22:59:00.000Z").await;
    let p =
        b.pv.initier_paiement(&c.commande_id, h("2027-01-04T22:59:00.000Z"))
            .await
            .unwrap();
    b.vendre(1, "2027-01-04T22:59:10.000Z").await;
    b.pv.sceller_vente_payee(
        &c.commande_id,
        &b.ticket(&c, &p),
        &acceptee(&p),
        h("2027-01-04T23:01:00.000Z"),
    )
    .await
    .unwrap();
    let suite = b.suite().await;
    assert_eq!(
        suite[suite.len() - 4..],
        [
            "PAIEMENT ACCEPTEE",
            "J 2027-01-04",
            "CLOTURE_EFFECTUEE",
            "TICKET"
        ]
    );
    // Aucune vente pendant plus de deux mois : Z du 5, puis janvier et février, avant la vente.
    let n = suite.len();
    b.vendre(1, "2027-03-10T10:00:00.000Z").await;
    assert_eq!(
        b.suite().await[n..],
        [
            "J 2027-01-05",
            "M 2027-01-31",
            "M 2027-02-28",
            "CLOTURE_EFFECTUEE",
            "PAIEMENT INITIEE",
            "PAIEMENT ACCEPTEE",
            "TICKET"
        ]
    );
    // Changement d'exercice, après redémarrage : M restantes, A, puis vente de 2028.
    let n = b.suite().await.len();
    let autre = b.autre_instance("ab", "2028-01-02T10:00:00.000Z").await;
    let faites = autre
        .cloturer_echeances(h("2028-01-02T10:00:00.000Z"))
        .await
        .unwrap();
    assert_eq!(faites.len(), 12); // Z du 10 mars, dix M (mars à décembre), A
    assert_eq!(faites.last().unwrap().cloture.niveau, Niveau::A);
    b.vendre(1, "2028-01-02T10:00:00.000Z").await;
    assert_eq!(b.suite().await.len(), n + 13 + 3);
    let dernier: Vec<_> = b
        .chaine()
        .await
        .iter()
        .filter_map(|e| ClotureScellee::depuis_enregistrement(e).ok())
        .collect();
    assert!(
        dernier
            .windows(2)
            .all(|w| w[0].cloture.perpetuel.ttc <= w[1].cloture.perpetuel.ttc)
    );
}

/// Un paiement sans issue diffère la clôture de sa journée (CL § 5.3), sans l'oublier ; une
/// journée dont tous les paiements ont échoué se clôt aussi.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paiement_sans_issue_differe_la_cloture() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander(1, "2027-01-04T22:59:00.000Z").await;
    let p =
        b.pv.initier_paiement(&c.commande_id, h("2027-01-04T22:59:00.000Z"))
            .await
            .unwrap();
    let minuit = h("2027-01-04T23:00:00.000Z");
    for _ in 0..2 {
        let r = b.pv.cloturer_echeances(minuit).await;
        assert!(
            matches!(&r, Err(ErreurPosteVirtuel::ClotureDifferee { journee, transactions })
                if journee == "2027-01-04" && *transactions == [p.transaction_id.clone()]),
            "{r:?}"
        );
    }
    let suite = b.suite().await;
    // Un seul événement, quel que soit le nombre de rappels.
    assert_eq!(
        suite[suite.len() - 2..],
        ["PAIEMENT INITIEE", "CLOTURE_DIFFEREE"]
    );
    let jet = b.chaine().await.pop().unwrap();
    let ev = EvenementJet::depuis_canon(&jet.canon).unwrap();
    assert_eq!(
        ev.details["motif"].en_chaine(),
        Some("TENTATIVE_NON_RESOLUE")
    );
    assert_eq!(
        b.pv.paiements_en_attente().await.unwrap(),
        std::slice::from_ref(&p)
    );
    b.pv.sceller_echec_paiement(&c.commande_id, &abandonnee(&p), minuit)
        .await
        .unwrap();
    // L'issue scellée, la clôture due suit aussitôt.
    let suite = b.suite().await;
    assert_eq!(
        suite[suite.len() - 3..],
        ["PAIEMENT ABANDONNEE", "J 2027-01-04", "CLOTURE_EFFECTUEE"]
    );
    assert!(b.pv.cloturer_echeances(minuit).await.unwrap().is_empty());
    // Le client a finalement payé : la journée de la tentative est close, la vente est du 5.
    let matin = h("2027-01-05T08:00:00.000Z");
    b.pv.sceller_vente_payee(&c.commande_id, &b.ticket(&c, &p), &acceptee(&p), matin)
        .await
        .unwrap();
    let suite = b.suite().await;
    assert_eq!(suite[suite.len() - 2..], ["PAIEMENT ACCEPTEE", "TICKET"]);
    b.pv.cloturer_echeances(h("2027-01-06T08:00:00.000Z"))
        .await
        .unwrap();
    // Le mois se clôt ensuite normalement.
    let faites =
        b.pv.cloturer_echeances(h("2027-02-01T10:00:00.000Z"))
            .await
            .unwrap();
    assert_eq!(faites.len(), 1);
    assert_eq!(faites[0].cloture.niveau, Niveau::M);
}

/// Vente payée alors que le paiement d'un autre client diffère encore la clôture de la veille :
/// l'acceptation est acquise, le ticket attend la clôture, puis est émis à la reprise.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vente_payee_attend_la_cloture_differee() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let soir = "2027-01-04T22:58:00.000Z";
    let (c, autre) = (b.commander(1, soir).await, b.commander(2, soir).await);
    let p =
        b.pv.initier_paiement(&c.commande_id, h(soir))
            .await
            .unwrap();
    let q =
        b.pv.initier_paiement(&autre.commande_id, h(soir))
            .await
            .unwrap();
    let minuit = h("2027-01-04T23:01:00.000Z");
    let t = b.ticket(&c, &p);
    for _ in 0..2 {
        let r =
            b.pv.sceller_vente_payee(&c.commande_id, &t, &acceptee(&p), minuit)
                .await;
        assert!(
            matches!(&r, Err(ErreurPosteVirtuel::ClotureDifferee { transactions, .. })
                if *transactions == [q.transaction_id.clone()]),
            "{r:?}"
        );
    }
    assert_eq!(
        b.suite().await[1..],
        [
            "PAIEMENT INITIEE",
            "PAIEMENT INITIEE",
            "PAIEMENT ACCEPTEE",
            "CLOTURE_DIFFEREE"
        ]
    );
    b.pv.sceller_echec_paiement(&autre.commande_id, &abandonnee(&q), minuit)
        .await
        .unwrap();
    b.pv.sceller_vente_payee(&c.commande_id, &t, &acceptee(&p), minuit)
        .await
        .unwrap();
    assert_eq!(
        b.suite().await[5..],
        [
            "PAIEMENT ABANDONNEE",
            "J 2027-01-04",
            "CLOTURE_EFFECTUEE",
            "TICKET"
        ]
    );
}
