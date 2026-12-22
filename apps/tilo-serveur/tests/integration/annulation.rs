// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Annulation d'une vente en ligne demandée au back-office et exécutée par le serveur (F-WEB-04,
//! LEG-INALT-02), et commandes jamais retirées.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use tilo_api_types::web::{CommandeCreeeDto, EtatCommandeDto, IssueSimuleeDto};
use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_serveur::web::config::{ConfigSites, Contexte};
use tilo_serveur::web::{EtatWeb, taches};
use tilo_store_pg::administration_web::{DemandeAnnulation, IssueDemande, SuiviCommandeWeb};

use crate::web::{Banc, h, transaction, version};

async fn payee(b: &Banc) -> CommandeCreeeDto {
    let c = b.commander("EN_LIGNE").await;
    b.prestataire
        .decider(transaction(&c), IssueSimuleeDto::Accepter, None);
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Payee);
    c
}

async fn demander(b: &Banc, c: &CommandeCreeeDto) -> IssueDemande {
    let auteur =
        AuteurAction::nouveau("gerante", "GESTIONNAIRE", OrigineAction::Backoffice, true).unwrap();
    b.depot
        .demander_annulation_web(
            "SHOP1",
            &c.commande.commande_id,
            &DemandeAnnulation {
                motif_code: "ANNULATION_CLIENT".to_owned(),
                motif: "Appel du client".to_owned(),
            },
            &auteur,
            b.maintenant(),
        )
        .await
        .unwrap()
        .unwrap()
}

async fn suivi(b: &Banc, c: &CommandeCreeeDto) -> SuiviCommandeWeb {
    b.depot
        .suivi_commande_web(&c.commande.commande_id)
        .await
        .unwrap()
}

async fn ticket(b: &Banc, r: &RefTicketDto) -> TicketCanonV1 {
    let source = SourceId::nouveau(&r.source_id).unwrap();
    let mut e = b.depot.ecrire_source(&source).await.unwrap();
    TicketCanonV1::depuis_enregistrement(&e.enregistrement(r.seq).await.unwrap()).unwrap()
}

/// Remboursement demandé une fois, même après une panne ; ticket d'annulation inverse exact, au
/// nom de la personne qui l'a demandé ; la vente reste.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vente_annulee_apres_remboursement_unique() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    b.enroler_poste("P-E01-P01").await;
    let c = payee(&b).await;
    let id = &c.commande.commande_id;
    for _ in 0..2 {
        assert_eq!(demander(&b, &c).await, IssueDemande::EnCours);
    }
    assert_eq!(suivi(&b, &c).await.demandes.len(), 1);
    // Pendant le remboursement, la commande ne se remet pas.
    let (s, v) = b
        .appel(
            Some("P-E01-P01"),
            Method::POST,
            &format!("/v1/etablissements/E01/commandes-retrait/{id}/actions"),
            &[],
            br#"{"action":"REMETTRE"}"#.to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    b.prestataire.panne(true);
    b.passer().await;
    b.passer().await;
    assert_eq!(b.en_base(id).await.annulation, None);
    assert_eq!(b.scelles("TICKET").await, 1);
    b.prestataire.panne(false);
    b.passer().await;
    b.passer().await;
    let lue = b.en_base(id).await;
    assert_eq!(
        b.prestataire.remboursements(),
        [(format!("{}-R1", transaction(&c)), c.commande.total_ttc)]
    );
    assert_eq!(b.scelles("TICKET").await, 2);
    // Ouverture et acceptation, pour la vente puis pour le remboursement.
    assert_eq!(b.scelles("PAIEMENT_TENTATIVE").await, 4);
    let origine = lue.ticket.clone().unwrap().numero;
    let (vente, inverse) = (
        ticket(&b, &lue.ticket.unwrap()).await,
        ticket(&b, &lue.annulation.unwrap()).await,
    );
    assert_eq!(inverse.totaux.ttc, -vente.totaux.ttc);
    assert_eq!(inverse.lignes.len(), vente.lignes.len());
    let corr = inverse.correction.unwrap();
    assert_eq!(corr.origine.numero, origine);
    assert_eq!(corr.motif_code, "ANNULATION_CLIENT");
    assert_eq!(corr.motif.as_deref(), Some("Appel du client"));
    assert_eq!(corr.responsable.unwrap().id, "gerante");
    assert_eq!(demander(&b, &c).await, IssueDemande::Annulee);
    let s = suivi(&b, &c).await;
    assert_eq!(s.etats.last().unwrap().acteur, "gerante");
}

/// Refus du prestataire : la vente reste, la demande est close, une nouvelle peut aboutir.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remboursement_refuse_ne_defait_pas_la_vente() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = payee(&b).await;
    demander(&b, &c).await;
    b.prestataire.refuser_remboursements(true);
    b.passer().await;
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Payee);
    assert_eq!(b.scelles("TICKET").await, 1);
    assert_eq!(b.scelles("PAIEMENT_TENTATIVE").await, 4);
    assert!(suivi(&b, &c).await.demandes[0].refusee);
    let ouvertes = b.depot.annulations_web_ouvertes("SHOP1").await.unwrap();
    assert_eq!(ouvertes.len(), 1);
    assert!(ouvertes[0].2, "refus montré au personnel");
    b.prestataire.refuser_remboursements(false);
    b.passer().await;
    assert!(
        b.prestataire.remboursements().is_empty(),
        "rien de lui-même"
    );
    assert_eq!(demander(&b, &c).await, IssueDemande::EnCours);
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Annulee);
    assert_eq!(
        b.prestataire.remboursements(),
        [(format!("{}-R2", transaction(&c)), c.commande.total_ttc)]
    );
    let d = suivi(&b, &c).await.demandes;
    assert_eq!((d[0].refusee, d[1].refusee), (true, false));
    let ouvertes = b.depot.annulations_web_ouvertes("SHOP1").await.unwrap();
    assert!(ouvertes.is_empty());
}

/// Panne qui dure après la coupure : la journée se clôt avec une issue INCONNUE, puis le même
/// remboursement aboutit le lendemain.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remboursement_a_cheval_sur_la_cloture() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = payee(&b).await;
    demander(&b, &c).await;
    b.prestataire.panne(true);
    b.a("2027-01-04T22:59:00.000Z");
    b.passer().await;
    b.a("2027-01-04T23:16:00.000Z");
    b.passer().await;
    assert_eq!(b.scelles("CLOTURE").await, 1);
    b.prestataire.panne(false);
    b.passer().await;
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Annulee);
    assert_eq!(b.prestataire.remboursements().len(), 1);
    let id = &c.commande.commande_id;
    let annulation = ticket(&b, &b.en_base(id).await.annulation.unwrap()).await;
    assert!(annulation.correction.unwrap().origine_periode_close);
}

/// Payée deux fois puis annulée : chaque paiement est remboursé une fois, une seule annulation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn annulation_d_une_commande_payee_deux_fois() {
    let Some(b) = Banc::avec(0).await else {
        return;
    };
    b.a("2027-01-04T22:59:00.000Z");
    let c = b.commander("EN_LIGNE").await;
    let premier = transaction(&c).to_owned();
    b.prestataire.panne(true);
    b.a("2027-01-04T23:01:00.000Z");
    b.passer().await;
    b.prestataire.panne(false);
    let (_, v) = b.avec_secret(Method::POST, &c, "/paiement").await;
    let second = v["transaction_id"].as_str().unwrap().to_owned();
    for t in [&second, &premier] {
        b.prestataire.decider(t, IssueSimuleeDto::Accepter, None);
        b.passer().await;
    }
    demander(&b, &c).await;
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Annulee);
    let mut attendus = [format!("{premier}-R1"), format!("{second}-R1")];
    attendus.sort();
    let cles: Vec<_> = b
        .prestataire
        .remboursements()
        .into_iter()
        .map(|(cle, _)| cle)
        .collect();
    assert_eq!(cles, attendus);
    assert_eq!(b.scelles("TICKET").await, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_jamais_retiree_close_par_la_passe() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let c = b.commander("AU_RETRAIT").await;
    b.a("2027-01-04T22:59:59.000Z");
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::PayeeARetirer);
    b.a("2027-01-04T23:00:00.000Z");
    b.passer().await;
    assert_eq!(b.suivre(&c).await.etat, EtatCommandeDto::Annulee);
    assert_eq!(b.scelles("TICKET").await, 0);
}

/// Délai lu dans `TILO_SITES`, pour un site sans vente en ligne (seul cas possible en production
/// tant qu'aucun prestataire réel n'est intégré).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delai_de_cloture_lu_dans_la_configuration() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    let config: ConfigSites = serde_json::from_value(serde_json::json!({"sites": [
        {"site": "SHOP1", "etablissement": "E01", "cloture_retrait_min": 60}
    ]}))
    .unwrap();
    let sites = config
        .ouvrir(&Contexte {
            depot: &b.depot,
            serveur: &b.srv,
            siren: Siren::nouveau("123456789").unwrap(),
            version: version(),
            production: true,
            maintenant: b.maintenant(),
        })
        .await
        .unwrap();
    let web = EtatWeb {
        sites: Arc::new(sites),
        ..b.web.clone()
    };
    let c = b.commander("AU_RETRAIT").await;
    for (instant, attendu) in [
        ("2027-01-04T23:59:59.000Z", EtatCommandeDto::PayeeARetirer),
        ("2027-01-05T00:00:00.000Z", EtatCommandeDto::Annulee),
    ] {
        taches::passer(&web, h(instant)).await;
        assert_eq!(b.suivre(&c).await.etat, attendu, "{instant}");
    }
}
