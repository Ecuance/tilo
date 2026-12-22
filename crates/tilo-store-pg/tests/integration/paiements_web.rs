// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paiements en ligne à relire et expirations (LEG-CHAMP-04, F-WEB-03, F-WEB-04) : un client
//! débité n'est jamais oublié, et sa commande n'expire pas.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_store_pg::DepotPg;
use tilo_store_pg::suivi_web::NatureAlerte;
use tilo_store_pg::vente_en_ligne::{EtatCommandeWeb, ModePaiementWeb};

use crate::commun::{Poste, base_neuve};
use crate::vente_en_ligne::{MATIN, creer, h, places, site};

/// Huit jours après l'ouverture des paiements.
const PLUS_TARD: &str = "2027-01-12T08:00:00.000Z";
const LIMITE: &str = "2027-01-05T08:00:00.000Z";

/// Inscrit une phase de paiement. Elle doit citer un enregistrement scellé : le premier venu.
async fn phase(depot: &DepotPg, commande: &str, transaction: &str, phase: &str) {
    sqlx::query(
        "INSERT INTO web.paiement SELECT $1, $2, 'DEBIT', $3::uuid, 180, source_id, seq, \
         $4::timestamptz FROM fiscal.chaine_index LIMIT 1",
    )
    .bind(transaction)
    .bind(phase)
    .bind(commande)
    .bind(MATIN)
    .execute(depot.pool())
    .await
    .unwrap();
}

async fn banc() -> Option<DepotPg> {
    let (depot, _) = base_neuve().await?;
    site(&depot, 20).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 1);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    Some(depot)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paiement_accepte_sans_vente_relu_sans_limite_d_age() {
    let Some(depot) = banc().await else {
        return;
    };
    let relire = async |depuis| {
        depot
            .paiements_web_a_relire("SHOP1", h(depuis))
            .await
            .unwrap()
    };
    let c = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    for p in ["INITIEE", "INCONNUE", "ACCEPTEE"] {
        phase(&depot, &c.commande_id, "T-1", p).await;
    }
    let inconnue = creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    for p in ["INITIEE", "INCONNUE"] {
        phase(&depot, &inconnue.commande_id, "A-2", p).await;
    }
    let refusee = creer(&depot, 3, ModePaiementWeb::EnLigne).await;
    for p in ["INITIEE", "INCONNUE", "REFUSEE"] {
        phase(&depot, &refusee.commande_id, "T-3", p).await;
    }
    // L'acceptation d'abord ; l'issue inconnue reste relue tant que personne n'est prévenu.
    assert_eq!(relire(MATIN).await, ["T-1", "A-2"]);
    assert_eq!(relire(LIMITE).await, ["T-1", "A-2"]);

    let signaler = async || {
        depot
            .signaler_paiements_sans_issue("SHOP1", h(LIMITE), h(PLUS_TARD))
            .await
            .unwrap()
    };
    assert_eq!((signaler().await, signaler().await), (1, 0));
    let alertes = depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    assert_eq!(alertes[0].nature, NatureAlerte::PaiementSansIssue);
    assert_eq!(alertes[0].reference, "A-2");
    assert_eq!(
        (alertes[0].montant_attendu, alertes[0].montant_recu),
        (180, 0)
    );
    assert!(
        depot
            .alertes_web_a_rembourser("SHOP1")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        relire(LIMITE).await,
        ["T-1"],
        "alerte levée : relecture arrêtée"
    );
    // Acceptation apprise ensuite : de nouveau à conclure.
    phase(&depot, &inconnue.commande_id, "A-2", "ACCEPTEE").await;
    assert_eq!(relire(LIMITE).await, ["A-2", "T-1"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_debitee_n_expire_pas() {
    let Some(depot) = banc().await else {
        return;
    };
    let payee = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    phase(&depot, &payee.commande_id, "T-1", "INITIEE").await;
    let abandonnee = creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    let a_expirer = async || depot.commandes_web_a_expirer(h(PLUS_TARD)).await.unwrap();
    assert_eq!(a_expirer().await.len(), 2);
    phase(&depot, &payee.commande_id, "T-1", "ACCEPTEE").await;
    assert_eq!(
        a_expirer().await,
        [("SHOP1".to_owned(), abandonnee.commande_id.clone())]
    );
    // Acceptation scellée entre la lecture et l'écriture : refusée sous le verrou.
    let avant = places(&depot).await;
    let expirer = async |id: &str| {
        depot
            .changer_etat_commande_web(
                "SHOP1",
                id,
                EtatCommandeWeb::Expiree,
                "SITE:SHOP1",
                None,
                h(PLUS_TARD),
            )
            .await
    };
    assert!(expirer(&payee.commande_id).await.is_err());
    assert_eq!(places(&depot).await, avant, "la place reste prise");
    assert!(expirer(&abandonnee.commande_id).await.is_ok());
    assert_eq!(places(&depot).await, avant + 1);
    assert!(a_expirer().await.is_empty());
}
