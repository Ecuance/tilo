// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Exploitation du site et retrait au comptoir sur une base réelle (F-WEB-01 à 04, migration
//! 0014) : réservation exclusive, encaissement unique, bornes, secrets, alertes, RGPD.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::hachage::sha512;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::retrait_web::IssueEncaissement;
use tilo_store_pg::suivi_web::{NatureAlerte, SuiteAlerte, TextesSite};
use tilo_store_pg::vente_en_ligne::{
    EtatCommandeWeb, ModePaiementWeb, PAR_TELEPHONE_MAX, ReceptionCommandeWeb,
};

use crate::commun::{base_neuve, proprietaire};
use crate::vente_en_ligne::{MATIN, MIDI, auteur, commande, creer, h, nombre, places, site};

const P1: &str = "P-E01-P01";
const P2: &str = "P-E01-P02";

fn ticket(poste: &str, n: u64) -> RefTicketDto {
    RefTicketDto {
        source_id: poste.to_owned(),
        seq: n,
        numero: format!("E01-{}-{n:08}", &poste[6..]),
        hash: sha512(&n.to_be_bytes()).en_hex(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reservation_simultanee_un_seul_poste() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let id = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    let (a, b) = tokio::join!(
        depot.reserver_retrait("E01", &id, P1, h(MATIN)),
        depot.reserver_retrait("E01", &id, P2, h(MATIN)),
    );
    assert_eq!(
        u8::from(a.is_ok()) + u8::from(b.is_ok()),
        1,
        "{a:?} / {b:?}"
    );
    let (gagnant, perdant) = if a.is_ok() { (P1, P2) } else { (P2, P1) };
    let file = depot.file_retraits("E01", h(MATIN)).await.unwrap();
    assert_eq!(file.commandes[0].reservee_par.as_deref(), Some(gagnant));
    // Renvoi du gagnant : sans seconde écriture. Le perdant ne libère rien.
    depot
        .reserver_retrait("E01", &id, gagnant, h(MATIN))
        .await
        .unwrap()
        .unwrap();
    assert!(
        !depot
            .liberer_retrait("E01", &id, perdant, perdant, h(MATIN))
            .await
            .unwrap()
    );
    assert_eq!(nombre(&depot, "retrait_reservation").await, 1);
    // En cours d'encaissement : pas d'annulation.
    let annuler = || {
        depot.changer_etat_commande_web(
            "SHOP1",
            &id,
            EtatCommandeWeb::Annulee,
            "RESP-1",
            Some("Client absent"),
            h(MATIN),
        )
    };
    assert!(annuler().await.is_err());
    assert!(
        depot
            .liberer_retrait("E01", &id, gagnant, gagnant, h(MATIN))
            .await
            .unwrap()
    );
    depot
        .reserver_retrait("E01", &id, perdant, h(MATIN))
        .await
        .unwrap()
        .unwrap();
    depot
        .liberer_retrait("E01", &id, perdant, "RESP-1", h(MATIN))
        .await
        .unwrap();
    annuler().await.unwrap().unwrap();
    // Autre établissement : la commande n'existe pas.
    assert!(
        depot
            .reserver_retrait("E02", &id, "P-E02-P01", h(MATIN))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encaissement_unique_et_second_ticket_en_alerte() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let id = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    // La remise sans ticket est refusée.
    assert!(
        depot
            .changer_etat_commande_web("SHOP1", &id, EtatCommandeWeb::Retiree, P1, None, h(MATIN))
            .await
            .is_err()
    );
    assert!(
        depot
            .remettre_retrait("E01", &id, P1, h(MATIN))
            .await
            .is_err()
    );
    for _ in 0..2 {
        let r = depot
            .encaisser_retrait("E01", &id, &ticket(P1, 4), h(MATIN))
            .await
            .unwrap();
        let Some(IssueEncaissement::Encaissee(c)) = r else {
            panic!("{r:?}")
        };
        assert_eq!(
            (c.etat, c.ticket),
            (EtatCommandeWeb::Retiree, Some(ticket(P1, 4)))
        );
    }
    assert!(depot.alertes_web("SHOP1").await.unwrap().is_empty());
    assert!(
        depot
            .reserver_retrait("E01", &id, P2, h(MATIN))
            .await
            .is_err()
    );
    // Second ticket : jamais perdu.
    for _ in 0..2 {
        let r = depot
            .encaisser_retrait("E01", &id, &ticket(P2, 9), h(MATIN))
            .await
            .unwrap();
        assert_eq!(r, Some(IssueEncaissement::DejaEncaissee(ticket(P1, 4))));
    }
    let alertes = depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    assert_eq!(alertes[0].nature, NatureAlerte::DoubleEncaissement);
    assert_eq!(alertes[0].reference, ticket(P2, 9).numero);
    assert!(
        depot
            .alertes_web_a_rembourser("SHOP1")
            .await
            .unwrap()
            .is_empty()
    );
    depot
        .suivre_alerte_web(
            alertes[0].alerte_id,
            SuiteAlerte::Traitee,
            "RESP-1",
            None,
            h(MATIN),
        )
        .await
        .unwrap();
    assert!(depot.alertes_web("SHOP1").await.unwrap().is_empty());
}

/// Un poste hors ligne scelle un ticket pour une commande annulée entre-temps : refus, mais le
/// ticket laisse une trace.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ticket_d_une_commande_close_leve_une_alerte() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let id = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    depot
        .reserver_retrait("E01", &id, P1, h(MATIN))
        .await
        .unwrap();
    assert!(
        depot
            .liberer_retrait("E01", &id, P1, "RESP-1", h(MATIN))
            .await
            .unwrap()
    );
    depot
        .changer_etat_commande_web(
            "SHOP1",
            &id,
            EtatCommandeWeb::Annulee,
            "RESP-1",
            Some("Client absent"),
            h(MATIN),
        )
        .await
        .unwrap();
    for _ in 0..2 {
        let r = depot
            .encaisser_retrait("E01", &id, &ticket(P1, 4), h(MATIN))
            .await;
        assert!(r.is_err(), "{r:?}");
    }
    let alertes = depot.alertes_web("SHOP1").await.unwrap();
    assert_eq!(alertes.len(), 1);
    assert_eq!(alertes[0].nature, NatureAlerte::TicketSansCommande);
    assert_eq!(alertes[0].reference, ticket(P1, 4).numero);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commandes_non_payees_bornees() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 100).await;
    assert_eq!(
        PAR_TELEPHONE_MAX, 3,
        "trois commandes non payées par téléphone"
    );
    let max = u32::try_from(PAR_TELEPHONE_MAX).unwrap();
    for n in 1..=max {
        creer(&depot, n, ModePaiementWeb::EnLigne).await;
    }
    let refusee = depot
        .creer_commande_web(&commande(max + 1, 1, ModePaiementWeb::AuRetrait))
        .await
        .unwrap();
    assert_eq!(refusee, ReceptionCommandeWeb::Limite);
    assert_eq!(places(&depot).await, 100 - max, "aucune place prise");
    // Autre téléphone : accepté, jusqu'à la borne du site.
    let mut acceptees = 0;
    for n in 100..160_u32 {
        let mut c = commande(n, 1, ModePaiementWeb::EnLigne);
        c.client.telephone = format!("0600000{n}");
        match depot.creer_commande_web(&c).await.unwrap() {
            ReceptionCommandeWeb::Nouvelle(_) => acceptees += 1,
            ReceptionCommandeWeb::Limite => {}
            autre => panic!("{autre:?}"),
        }
    }
    assert_eq!(
        acceptees + PAR_TELEPHONE_MAX,
        tilo_store_pg::vente_en_ligne::EN_PAIEMENT_MAX
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn secret_de_suivi_en_empreinte_seulement() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let a = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    let b = creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    let secret = depot
        .delivrer_secret_suivi(&a.commande_id, h(MATIN))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(secret.len(), 64);
    let lue = |id: String, s: String| {
        let depot = &depot;
        async move {
            depot
                .commande_web_suivie("SHOP1", &id, &s)
                .await
                .unwrap()
                .map(|c| c.commande_id)
        }
    };
    assert_eq!(
        lue(a.commande_id.clone(), secret.clone()).await,
        Some(a.commande_id.clone())
    );
    assert_eq!(lue(b.commande_id, secret.clone()).await, None);
    assert_eq!(lue(a.commande_id.clone(), "0".repeat(64)).await, None);
    assert_eq!(lue(a.commande_id.clone(), String::new()).await, None);
    assert!(
        depot
            .commande_web_suivie("SHOP2", &a.commande_id, &secret)
            .await
            .unwrap()
            .is_none()
    );
    let en_clair: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM web.commande_suivi WHERE encode(empreinte, 'hex') = $1",
    )
    .bind(&secret)
    .fetch_one(depot.pool())
    .await
    .unwrap();
    assert_eq!(en_clair, 0);
    // Un renvoi délivre un autre secret ; leur nombre est borné.
    let mut delivres = 1;
    while depot
        .delivrer_secret_suivi(&a.commande_id, h(MATIN))
        .await
        .unwrap()
        .is_some()
    {
        delivres += 1;
        assert!(delivres < 50);
    }
    assert_eq!(delivres, 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn coordonnees_effacees_trente_jours_apres() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let close = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    creer(&depot, 2, ModePaiementWeb::AuRetrait).await; // jamais retirée
    depot
        .changer_etat_commande_web(
            "SHOP1",
            &close.commande_id,
            EtatCommandeWeb::Expiree,
            "SITE",
            None,
            h(MATIN),
        )
        .await
        .unwrap();
    let effacer = |limite: &'static str| depot.effacer_clients_web_avant("SHOP1", h(limite));
    assert_eq!(effacer("2027-01-04T07:59:59.999Z").await.unwrap(), 0);
    assert_eq!(
        depot
            .effacer_clients_web_avant("SHOP2", h("2027-06-01T00:00:00.000Z"))
            .await
            .unwrap(),
        0
    );
    assert_eq!(effacer(MATIN).await.unwrap(), 1, "close");
    assert_eq!(effacer(MIDI).await.unwrap(), 0, "créneau non terminé");
    assert_eq!(effacer("2027-01-04T11:15:00.000Z").await.unwrap(), 1);
    assert_eq!(nombre(&depot, "commande").await, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn textes_versionnes_et_tables_en_ajout_seul() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let srv = site(&depot, 5).await;
    assert!(depot.textes_site("SHOP1").await.unwrap().is_none());
    let mut textes = TextesSite {
        mentions_legales: "Épicerie du Port, 2 quai du Port".to_owned(),
        conditions_vente: "Retrait en magasin".to_owned(),
        information_allergenes: " ".to_owned(),
    };
    let definir = async |t: &TextesSite, site: &str| {
        depot
            .definir_textes_site(&srv, site, t, &auteur(), h(MATIN))
            .await
    };
    assert!(matches!(
        definir(&textes, "SHOP1").await,
        Err(ErreurDepot::VenteEnLigne(_))
    ));
    textes.information_allergenes = "Gluten : pains".to_owned();
    assert!(definir(&textes, "SHOP9").await.is_err());
    assert_eq!(definir(&textes, "SHOP1").await.unwrap(), 1);
    assert_eq!(definir(&textes, "SHOP1").await.unwrap(), 2);
    assert_eq!(depot.textes_site("SHOP1").await.unwrap(), Some(textes));
    // Une ligne par table, puis toute réécriture refusée par la base elle-même.
    let c = creer(&depot, 1, ModePaiementWeb::AuRetrait).await;
    depot
        .delivrer_secret_suivi(&c.commande_id, h(MATIN))
        .await
        .unwrap();
    depot
        .reserver_retrait("E01", &c.commande_id, P1, h(MATIN))
        .await
        .unwrap();
    depot
        .lever_alerte_web(NatureAlerte::MontantDifferent, &c, "T-1", 1, h(MATIN))
        .await
        .unwrap();
    let a = depot.alertes_web_a_rembourser("SHOP1").await.unwrap();
    depot
        .suivre_alerte_web(
            a[0].alerte_id,
            SuiteAlerte::Remboursee,
            "SITE",
            None,
            h(MATIN),
        )
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO web.annulation_demande VALUES \
         ($1::uuid, 1, 'AUTRE', 'Essai', 'a', 'a', now())",
    )
    .bind(&c.commande_id)
    .execute(depot.pool())
    .await
    .unwrap();
    for (table, colonne) in [
        ("site_mentions", "auteur"),
        ("commande_suivi", "cree_le"),
        ("alerte", "reference"),
        ("alerte_suivi", "acteur"),
        ("retrait_reservation", "poste"),
        ("annulation_demande", "motif"),
    ] {
        for sql in [
            format!("UPDATE web.{table} SET {colonne} = {colonne}"),
            format!("DELETE FROM web.{table}"),
            format!("TRUNCATE web.{table} CASCADE"),
        ] {
            let e = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&proprio)
                .await
                .unwrap_err();
            assert!(e.to_string().contains("append-only"), "{sql} : {e}");
        }
    }
}
