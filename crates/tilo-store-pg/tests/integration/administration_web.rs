// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Administration du site de vente (F-WEB-01 à 04, migration 0016) : lectures du back-office,
//! demandes d'annulation, commandes jamais retirées.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::hachage::sha512;
use tilo_store_pg::DepotPg;
use tilo_store_pg::administration_web::{
    DemandeAnnulation, FiltreCommandes, IssueDemande, MOTIFS_CORRECTION,
};
use tilo_store_pg::retrait_web::IssueEncaissement;
use tilo_store_pg::suivi_web::{NatureAlerte, SuiteAlerte};
use tilo_store_pg::vente_en_ligne::{EtatCommandeWeb, ModePaiementWeb};

use crate::commun::base_neuve;
use crate::vente_en_ligne::{MATIN, auteur, creer, h, nombre, places, site};

const P1: &str = "P-E01-P01";

fn demande(code: &str, motif: &str) -> DemandeAnnulation {
    DemandeAnnulation {
        motif_code: code.to_owned(),
        motif: motif.to_owned(),
    }
}

fn ticket(n: u64) -> RefTicketDto {
    RefTicketDto {
        source_id: P1.to_owned(),
        seq: n,
        numero: format!("E01-P01-{n:08}"),
        hash: sha512(&n.to_be_bytes()).en_hex(),
    }
}

async fn demander(
    depot: &DepotPg,
    id: &str,
    d: &DemandeAnnulation,
) -> Result<Option<IssueDemande>, tilo_store_pg::ErreurDepot> {
    depot
        .demander_annulation_web("SHOP1", id, d, &auteur(), h(MATIN))
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn annulation_d_une_commande_a_payer_au_retrait() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let id = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    let ok = demande("ANNULATION_CLIENT", "Appel du client");
    // Motif de la liste fermée, texte obligatoire.
    for mauvais in [
        demande("AUTRE", "  "),
        demande("INVENTE", "Appel"),
        demande("AUTRE", &"x".repeat(201)),
    ] {
        assert!(demander(&depot, &id, &mauvais).await.is_err());
    }
    // Réservée par un poste : la réservation se lève d'abord.
    depot
        .reserver_retrait("E01", &id, P1, h(MATIN))
        .await
        .unwrap();
    assert!(demander(&depot, &id, &ok).await.is_err());
    assert_eq!(places(&depot).await, 4);
    depot
        .liberer_retrait("E01", &id, P1, "RESP-1", h(MATIN))
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            demander(&depot, &id, &ok).await.unwrap(),
            Some(IssueDemande::Annulee)
        );
    }
    assert_eq!(places(&depot).await, 5, "place rendue");
    assert_eq!(nombre(&depot, "annulation_demande").await, 0);
    let suivi = depot.suivi_commande_web(&id).await.unwrap();
    let dernier = suivi.etats.last().unwrap();
    assert_eq!(
        (
            dernier.etat,
            dernier.acteur.as_str(),
            dernier.motif.as_deref()
        ),
        (EtatCommandeWeb::Annulee, "RESP-1", Some("Appel du client"))
    );
    assert_eq!(suivi.reservee_par, None);
    // Déjà vendue par un poste : la correction est celle du poste, pas du site.
    let vendue = creer(&depot, 2, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    depot
        .encaisser_retrait("E01", &vendue, &ticket(4), h(MATIN))
        .await
        .unwrap();
    assert!(demander(&depot, &vendue, &ok).await.is_err());
    // En paiement : elle expire, un paiement peut encore aboutir.
    let en_paiement = creer(&depot, 3, ModePaiementWeb::EnLigne).await.commande_id;
    assert!(demander(&depot, &en_paiement, &ok).await.is_err());
    // Commande d'un autre site, ou inconnue.
    let ailleurs = depot
        .demander_annulation_web("SHOP2", &id, &ok, &auteur(), h(MATIN))
        .await
        .unwrap();
    assert_eq!(ailleurs, None);
    assert_eq!(MOTIFS_CORRECTION.len(), 7);
}

/// Sans remise avant la fin de la journée du créneau, la commande est close sans écriture fiscale ;
/// une réservation l'en protège, et un ticket scellé hors ligne reste signalé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commande_jamais_retiree_close_sans_effet_fiscal() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let oubliee = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    let reservee = creer(&depot, 2, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    let en_ligne = creer(&depot, 3, ModePaiementWeb::EnLigne).await.commande_id;
    for id in [&oubliee, &reservee] {
        depot
            .reserver_retrait("E01", id, P1, h(MATIN))
            .await
            .unwrap();
    }
    depot
        .liberer_retrait("E01", &oubliee, P1, "RESP-1", h(MATIN))
        .await
        .unwrap();
    let scelles = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM fiscal.chaine_index")
            .fetch_one(depot.pool())
            .await
            .unwrap()
    };
    let avant = scelles().await;
    let clore = |delai: u32, instant: &'static str| {
        depot.clore_retraits_oublies("SHOP1", delai, h(instant))
    };
    // Minuit à Paris : 23:00 UTC en hiver.
    assert_eq!(clore(0, "2027-01-04T22:59:59.999Z").await.unwrap(), 0);
    assert_eq!(clore(60, "2027-01-04T23:59:59.999Z").await.unwrap(), 0);
    assert_eq!(clore(0, "2027-01-04T23:00:00.000Z").await.unwrap(), 1);
    assert_eq!(clore(0, "2027-01-04T23:00:00.000Z").await.unwrap(), 0);
    assert_eq!(scelles().await, avant, "aucune écriture fiscale");
    let etat = async |id: &str| depot.commande_web("SHOP1", id).await.unwrap().unwrap().etat;
    assert_eq!(etat(&oubliee).await, EtatCommandeWeb::Annulee);
    assert_eq!(etat(&reservee).await, EtatCommandeWeb::PayeeARetirer);
    assert_eq!(etat(&en_ligne).await, EtatCommandeWeb::EnPaiement);
    let dernier = depot
        .suivi_commande_web(&oubliee)
        .await
        .unwrap()
        .etats
        .pop()
        .unwrap();
    assert_eq!(dernier.acteur, "SITE:SHOP1");
    assert!(dernier.motif.unwrap().contains("jamais retirée"));
    // Le poste, hors ligne, avait vendu : son ticket n'est pas perdu.
    let demain = h("2027-01-05T08:00:00.000Z");
    assert!(
        depot
            .encaisser_retrait("E01", &oubliee, &ticket(4), demain)
            .await
            .is_err()
    );
    let alertes = depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    assert_eq!(alertes[0].nature, NatureAlerte::TicketSansCommande);
    assert_eq!(alertes[0].reference, ticket(4).numero);
    // Celui du poste réservataire est cité normalement.
    let r = depot
        .encaisser_retrait("E01", &reservee, &ticket(5), demain)
        .await
        .unwrap();
    assert!(matches!(r, Some(IssueEncaissement::Encaissee(_))), "{r:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lectures_du_back_office() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    assert!(depot.sites_web().await.unwrap().is_empty());
    let srv = site(&depot, 5).await;
    let mut d = depot.sites_web().await.unwrap().remove(0);
    assert_eq!((d.version, d.definition.creneaux.len()), (1, 1));
    d.definition.creneaux[0].capacite = 9;
    d.definition.actif = false;
    depot
        .definir_site(&srv, &d.definition, &auteur(), h(MATIN))
        .await
        .unwrap();
    let relu = depot.sites_web().await.unwrap();
    assert_eq!(relu.len(), 1);
    assert_eq!((relu[0].version, &relu[0].definition), (2, &d.definition));
    d.definition.actif = true;
    depot
        .definir_site(&srv, &d.definition, &auteur(), h(MATIN))
        .await
        .unwrap();

    let a = creer(&depot, 1, ModePaiementWeb::AuRetrait).await;
    let b = creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    let page = async |filtre: FiltreCommandes, decalage: u32, limite: u32| {
        depot
            .commandes_web_page("SHOP1", filtre, decalage, limite)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.numero)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        page(FiltreCommandes::Toutes, 0, 10).await,
        [b.numero, a.numero]
    );
    assert_eq!(page(FiltreCommandes::Toutes, 1, 1).await, [a.numero]);
    assert_eq!(page(FiltreCommandes::EnCours, 0, 10).await.len(), 2);
    assert!(page(FiltreCommandes::Closes, 0, 10).await.is_empty());
    demander(&depot, &a.commande_id, &demande("AUTRE", "Essai"))
        .await
        .unwrap();
    assert_eq!(page(FiltreCommandes::EnCours, 0, 10).await, [b.numero]);
    assert_eq!(page(FiltreCommandes::Closes, 0, 10).await, [a.numero]);
}

/// Une alerte se marque traitée avec ce qui a été fait, jamais pendant un remboursement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn alerte_traitee_apres_son_remboursement() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let c = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    for (nature, r) in [
        (NatureAlerte::MontantDifferent, "T-1"),
        (NatureAlerte::PaiementApresExpiration, "T-2"),
    ] {
        depot
            .lever_alerte_web(nature, &c, r, 1, h(MATIN))
            .await
            .unwrap();
    }
    let ids: Vec<i64> = depot
        .alertes_web("SHOP1")
        .await
        .unwrap()
        .iter()
        .map(|a| a.alerte_id)
        .collect();
    let traiter = async |site: &str, id: i64, detail: &str| {
        depot
            .traiter_alerte_web(site, id, &auteur(), detail, h(MATIN))
            .await
    };
    assert!(traiter("SHOP1", ids[0], "Vu").await.is_err());
    assert!(traiter("SHOP1", ids[1], " ").await.is_err());
    assert!(!traiter("SHOP2", ids[1], "Vu").await.unwrap());
    assert!(traiter("SHOP1", ids[1], "Client servi").await.unwrap());
    assert_eq!(
        depot.alertes_web_a_rembourser("SHOP1").await.unwrap().len(),
        1
    );
    depot
        .suivre_alerte_web(ids[0], SuiteAlerte::Remboursee, "SITE", None, h(MATIN))
        .await
        .unwrap();
    assert!(traiter("SHOP1", ids[0], "Vu").await.unwrap());
    assert!(depot.alertes_web("SHOP1").await.unwrap().is_empty());
    let (acteur, detail): (String, String) = sqlx::query_as(
        "SELECT acteur, detail FROM web.alerte_suivi WHERE alerte_id = $1 AND suite = 'TRAITEE'",
    )
    .bind(ids[1])
    .fetch_one(depot.pool())
    .await
    .unwrap();
    assert_eq!(
        (acteur.as_str(), detail.as_str()),
        ("RESP-1", "Client servi")
    );
}
