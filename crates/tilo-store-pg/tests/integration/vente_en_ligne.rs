// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vente en ligne sur une base réelle (F-WEB-01 à 04, migration 0012) : réservation atomique des
//! créneaux, renvois sans doublon, états en avant seulement, ajout seul, effacement des seules
//! coordonnées.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tilo_domain::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, CommandeWeb, DefinitionSite, EtatCommandeWeb, ModePaiementWeb,
    NouvelleCommandeWeb, ReceptionCommandeWeb, RegleCreneau,
};
use tilo_store_pg::{ChaineServeur, DepotPg, ErreurDepot};

use crate::commun::{base_neuve, proprietaire};

/// Lundi 2027-01-04, 09:00 à Paris.
pub(crate) const MATIN: &str = "2027-01-04T08:00:00.000Z";
/// Créneau de 12:00 à 12:15 (Paris).
pub(crate) const MIDI: &str = "2027-01-04T11:00:00.000Z";

pub(crate) fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

fn cle(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

pub(crate) fn auteur() -> AuteurAction {
    AuteurAction::nouveau("RESP-1", "RESPONSABLE", OrigineAction::Cli, false).unwrap()
}

pub(crate) fn serveur() -> ChaineServeur {
    ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap()
}

/// Lundi de 12:00 à 13:00, créneaux de 15 minutes, `capacite` commandes, délai de 30 minutes.
pub(crate) fn definition(capacite: u16) -> DefinitionSite {
    DefinitionSite {
        site: "SHOP1".to_owned(),
        etablissement: "E01".to_owned(),
        libelle: "Commande en ligne".to_owned(),
        actif: true,
        creneaux: vec![RegleCreneau {
            jour_semaine: 1,
            debut_min: 720,
            fin_min: 780,
            duree_min: 15,
            capacite,
            delai_min: 30,
        }],
    }
}

pub(crate) async fn site(depot: &DepotPg, capacite: u16) -> ChaineServeur {
    let srv = serveur();
    depot.enroler_serveur(&srv).await.unwrap();
    depot
        .definir_site(&srv, &definition(capacite), &auteur(), h(MATIN))
        .await
        .unwrap();
    srv
}

pub(crate) fn commande(n: u32, cafes: i64, mode: ModePaiementWeb) -> NouvelleCommandeWeb {
    let demandes = [LigneDemandeeDto {
        code_article: "CAFE".to_owned(),
        quantite_milli: cafes * 1000,
    }];
    NouvelleCommandeWeb {
        site: "SHOP1".to_owned(),
        cle: CleCommandeWeb::nouvelle(&cle(n), &demandes, h(MIDI), mode).unwrap(),
        mode,
        lignes: vec![LigneCommandeTableDto {
            code_article: "CAFE".to_owned(),
            libelle: "Café".to_owned(),
            quantite_milli: cafes * 1000,
            pu_ttc: 180,
            total_ttc: cafes * 180,
            taux_bp: Some(550),
        }],
        total_ttc: cafes * 180,
        jeu_hash: sha512(b"jeu").en_hex(),
        creneau_debut: h(MIDI),
        client: ClientWeb {
            nom: " Camille ".to_owned(),
            telephone: "06 00 00 00 00".to_owned(),
        },
        recue_le: h(MATIN),
        tz_min: 60,
    }
}

pub(crate) async fn creer(depot: &DepotPg, n: u32, mode: ModePaiementWeb) -> CommandeWeb {
    match depot
        .creer_commande_web(&commande(n, 1, mode))
        .await
        .unwrap()
    {
        ReceptionCommandeWeb::Nouvelle(c) => c,
        autre => panic!("commande attendue : {autre:?}"),
    }
}

/// Places du créneau de midi.
pub(crate) async fn places(depot: &DepotPg) -> u32 {
    let jour = DateMetier::nouvelle(2027, 1, 4).unwrap();
    depot
        .creneaux_libres("SHOP1", jour, h(MATIN))
        .await
        .unwrap()
        .iter()
        .find(|c| c.creneau.debut == h(MIDI))
        .map_or(0, |c| c.places)
}

pub(crate) async fn nombre(depot: &DepotPg, table: &'static str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM web.{table}"
    )))
    .fetch_one(depot.pool())
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn creneaux_du_site_et_versions() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = site(&depot, 2).await;
    let lundi = DateMetier::nouvelle(2027, 1, 4).unwrap();
    let libres = depot
        .creneaux_libres("SHOP1", lundi, h(MATIN))
        .await
        .unwrap();
    assert_eq!(libres.len(), 4);
    assert_eq!(
        (libres[0].creneau.debut, libres[0].creneau.fin),
        (h(MIDI), h("2027-01-04T11:15:00.000Z"))
    );
    // Délai minimal : à 11:50, le créneau de 12:15 est trop proche, celui de 12:30 reste ouvert.
    let tard = depot
        .creneaux_libres("SHOP1", lundi, h("2027-01-04T10:50:00.000Z"))
        .await
        .unwrap();
    assert_eq!(tard[0].creneau.debut, h("2027-01-04T11:30:00.000Z"));
    // Mardi fermé ; heure d'été : 12:00 à Paris vaut 10:00 UTC.
    let mardi = DateMetier::nouvelle(2027, 1, 5).unwrap();
    assert!(
        depot
            .creneaux_libres("SHOP1", mardi, h(MATIN))
            .await
            .unwrap()
            .is_empty()
    );
    let ete = DateMetier::nouvelle(2027, 7, 5).unwrap();
    let ete = depot.creneaux_libres("SHOP1", ete, h(MATIN)).await.unwrap();
    assert_eq!(ete[0].creneau.debut, h("2027-07-05T10:00:00.000Z"));
    // Nouvelle version : contiguë, établissement figé, plages disjointes, site fermé sans créneau.
    let mut d = definition(2);
    d.etablissement = "E02".to_owned();
    assert!(
        depot
            .definir_site(&srv, &d, &auteur(), h(MATIN))
            .await
            .is_err()
    );
    let mut d = definition(2);
    d.creneaux.push(d.creneaux[0]);
    assert!(
        depot
            .definir_site(&srv, &d, &auteur(), h(MATIN))
            .await
            .is_err()
    );
    let mut d = definition(2);
    d.actif = false;
    let v2 = depot
        .definir_site(&srv, &d, &auteur(), h(MATIN))
        .await
        .unwrap();
    assert_eq!((v2.version, v2.jet_seq), (2, 2));
    assert!(
        depot
            .creneaux_libres("SHOP1", lundi, h(MATIN))
            .await
            .unwrap()
            .is_empty()
    );
    let refusee = depot
        .creer_commande_web(&commande(1, 1, ModePaiementWeb::EnLigne))
        .await;
    assert!(matches!(refusee, Err(ErreurDepot::VenteEnLigne(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn derniere_place_prise_une_seule_fois() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    site(&depot, 1).await;
    // Deux dépôts : deux connexions réellement distinctes.
    let autre = DepotPg::connecter(&url).await.unwrap();
    let (a, b) = (
        commande(1, 1, ModePaiementWeb::EnLigne),
        commande(2, 1, ModePaiementWeb::AuRetrait),
    );
    let (a, b) = tokio::join!(depot.creer_commande_web(&a), autre.creer_commande_web(&b));
    let issues = [a.unwrap(), b.unwrap()];
    let prises = issues
        .iter()
        .filter(|r| matches!(r, ReceptionCommandeWeb::Nouvelle(_)))
        .count();
    let refusees = issues
        .iter()
        .filter(|r| **r == ReceptionCommandeWeb::CreneauIndisponible)
        .count();
    assert_eq!((prises, refusees), (1, 1), "{issues:?}");
    assert_eq!(places(&depot).await, 0);
    // Rien ne reste de la commande refusée.
    for table in [
        "commande",
        "commande_etat",
        "creneau_reservation",
        "commande_client",
    ] {
        assert_eq!(nombre(&depot, table).await, 1, "{table}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn meme_cle_rend_la_meme_commande() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let autre = DepotPg::connecter(&url).await.unwrap();
    let demande = commande(1, 2, ModePaiementWeb::EnLigne);
    // Double clic : deux envois simultanés, puis un renvoi plus tard.
    let (a, b) = tokio::join!(
        depot.creer_commande_web(&demande),
        autre.creer_commande_web(&demande)
    );
    let c = depot.creer_commande_web(&demande).await.unwrap();
    let mut nouvelles = 0;
    let mut ids = Vec::new();
    for r in [a.unwrap(), b.unwrap(), c] {
        match r {
            ReceptionCommandeWeb::Nouvelle(c) => {
                nouvelles += 1;
                ids.push(c.commande_id);
            }
            ReceptionCommandeWeb::DejaRecue(c) => ids.push(c.commande_id),
            autre => panic!("{autre:?}"),
        }
    }
    assert_eq!(nouvelles, 1);
    assert!(ids.iter().all(|i| *i == ids[0]));
    assert_eq!(
        (nombre(&depot, "commande").await, places(&depot).await),
        (1, 4)
    );
    let lue = depot.commande_web("SHOP1", &ids[0]).await.unwrap().unwrap();
    assert_eq!(
        (lue.total_ttc, lue.etat),
        (360, EtatCommandeWeb::EnPaiement)
    );
    assert_eq!(
        lue.client.unwrap(),
        ClientWeb {
            nom: "Camille".to_owned(),
            telephone: "0600000000".to_owned()
        }
    );
    assert_eq!(
        (lue.creneau.debut, lue.recue_le, lue.tz_min),
        (h(MIDI), h(MATIN), 60)
    );
    // Un autre site ne la voit pas.
    assert_eq!(depot.commande_web("SHOP2", &ids[0]).await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn meme_cle_contenu_different_refuse() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    for autre in [
        commande(1, 2, ModePaiementWeb::EnLigne),
        commande(1, 1, ModePaiementWeb::AuRetrait),
    ] {
        let r = depot.creer_commande_web(&autre).await.unwrap();
        assert_eq!(r, ReceptionCommandeWeb::CleReutilisee);
    }
    assert_eq!(
        (nombre(&depot, "commande").await, places(&depot).await),
        (1, 4)
    );
    // Total falsifié : refusé avant toute écriture.
    let mut faux = commande(2, 1, ModePaiementWeb::EnLigne);
    faux.total_ttc = 1;
    assert!(matches!(
        depot.creer_commande_web(&faux).await,
        Err(ErreurDepot::VenteEnLigne(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn etat_en_arriere_refuse() {
    use EtatCommandeWeb as E;
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let id = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    let changer = |id: String, e: E, motif: Option<&'static str>| {
        let depot = &depot;
        async move {
            depot
                .changer_etat_commande_web("SHOP1", &id, e, "CUISINE", motif, h(MATIN))
                .await
        }
    };
    for etat in [E::EnPreparation, E::Prete] {
        let c = changer(id.clone(), etat, None).await.unwrap().unwrap();
        assert_eq!(c.etat, etat);
    }
    for etat in [
        E::EnPreparation,
        E::PayeeARetirer,
        E::EnPaiement,
        E::Expiree,
    ] {
        assert!(
            matches!(
                changer(id.clone(), etat, None).await,
                Err(ErreurDepot::VenteEnLigne(_))
            ),
            "{etat:?}"
        );
    }
    // Relance du même état : acceptée sans écriture.
    changer(id.clone(), E::Prete, None).await.unwrap();
    assert_eq!(nombre(&depot, "commande_etat").await, 3);
    // Annulation : motif exigé, puis plus rien.
    assert!(changer(id.clone(), E::Annulee, None).await.is_err());
    changer(id.clone(), E::Annulee, Some("Client absent"))
        .await
        .unwrap();
    assert!(changer(id, E::Retiree, None).await.is_err());
    // Vente en ligne : ni PAYEE ni son annulation sans ticket scellé.
    let id = creer(&depot, 2, ModePaiementWeb::EnLigne).await.commande_id;
    assert!(changer(id.clone(), E::Payee, None).await.is_err());
    assert!(
        changer(id.clone(), E::Annulee, Some("essai"))
            .await
            .is_err()
    );
    assert!(changer(id, E::EnPreparation, None).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expiration_libere_le_creneau() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 1).await;
    let c = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    assert_eq!(places(&depot).await, 0);
    // 15 minutes, à la milliseconde.
    assert!(
        depot
            .commandes_web_a_expirer(h("2027-01-04T08:14:59.999Z"))
            .await
            .unwrap()
            .is_empty()
    );
    let a_expirer = depot
        .commandes_web_a_expirer(h("2027-01-04T08:15:00.000Z"))
        .await
        .unwrap();
    assert_eq!(a_expirer, [("SHOP1".to_owned(), c.commande_id.clone())]);
    depot
        .changer_etat_commande_web(
            "SHOP1",
            &c.commande_id,
            EtatCommandeWeb::Expiree,
            "SERVEUR",
            None,
            h("2027-01-04T08:15:00.000Z"),
        )
        .await
        .unwrap();
    assert_eq!(places(&depot).await, 1);
    assert!(
        depot
            .commandes_web_a_expirer(h(MIDI))
            .await
            .unwrap()
            .is_empty()
    );
    // La place libérée est de nouveau vendable ; la réservation d'origine n'est pas supprimée.
    creer(&depot, 2, ModePaiementWeb::AuRetrait).await;
    assert_eq!(nombre(&depot, "creneau_reservation").await, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn update_delete_truncate_interdits() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    site(&depot, 5).await;
    creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    let essai = |sql: String| {
        let proprio = &proprio;
        async move { sqlx::query(sqlx::AssertSqlSafe(sql)).execute(proprio).await }
    };
    // Même le propriétaire de la base est arrêté par les triggers.
    for (table, colonne) in [
        ("site", "libelle"),
        ("creneau_regle", "capacite"),
        ("commande", "total_ttc"),
        ("commande_etat", "etat"),
        ("creneau_reservation", "debut"),
    ] {
        for sql in [
            format!("UPDATE web.{table} SET {colonne} = {colonne}"),
            format!("DELETE FROM web.{table}"),
            format!("TRUNCATE web.{table} CASCADE"),
        ] {
            let e = essai(sql.clone()).await.unwrap_err().to_string();
            assert!(e.contains("append-only"), "{sql} : {e}");
        }
    }
    // Table vide ici : TRUNCATE interdit, triggers de ligne présents.
    let e = essai("TRUNCATE web.paiement".to_owned())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("append-only"), "{e}");
    let triggers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_trigger WHERE tgrelid = 'web.paiement'::regclass AND NOT tgisinternal",
    )
    .fetch_one(depot.pool())
    .await
    .unwrap();
    assert_eq!(triggers, 2);
    // Coordonnées : ni réécriture ni vidage.
    for sql in [
        "UPDATE web.commande_client SET nom = 'X'",
        "TRUNCATE web.commande_client",
    ] {
        assert!(
            essai(sql.to_owned())
                .await
                .unwrap_err()
                .to_string()
                .contains("append-only")
        );
    }
    // Droits : l'application n'efface que les coordonnées, la lecture ne les voit pas.
    let droits: Vec<(String, bool, bool, bool)> = sqlx::query_as(
        "SELECT tablename::text, \
           has_table_privilege('caisse_app', 'web.' || tablename, 'DELETE'), \
           has_table_privilege('caisse_app', 'web.' || tablename, 'UPDATE') \
             OR has_table_privilege('caisse_app', 'web.' || tablename, 'TRUNCATE'), \
           has_table_privilege('caisse_lecture', 'web.' || tablename, 'SELECT') \
         FROM pg_tables WHERE schemaname = 'web'",
    )
    .fetch_all(depot.pool())
    .await
    .unwrap();
    assert_eq!(droits.len(), 13);
    for (table, supprime, reecrit, lecture) in droits {
        let client = table == "commande_client";
        // Empreintes des secrets de suivi : sans usage pour la lecture.
        let cachee = client || table == "commande_suivi";
        assert_eq!(
            (supprime, reecrit, lecture),
            (client, false, !cachee),
            "{table}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn effacement_client_garde_la_commande() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let c = creer(&depot, 1, ModePaiementWeb::EnLigne).await;
    creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    // Commande en cours : coordonnées gardées.
    assert!(
        depot
            .effacer_client_web("SHOP1", &c.commande_id)
            .await
            .is_err()
    );
    depot
        .changer_etat_commande_web(
            "SHOP1",
            &c.commande_id,
            EtatCommandeWeb::Expiree,
            "SERVEUR",
            None,
            h(MIDI),
        )
        .await
        .unwrap();
    assert!(
        !depot
            .effacer_client_web("SHOP2", &c.commande_id)
            .await
            .unwrap()
    );
    let avant = depot
        .commande_web("SHOP1", &c.commande_id)
        .await
        .unwrap()
        .unwrap();
    assert!(avant.client.is_some());
    assert!(
        depot
            .effacer_client_web("SHOP1", &c.commande_id)
            .await
            .unwrap()
    );
    let apres = depot
        .commande_web("SHOP1", &c.commande_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        apres,
        CommandeWeb {
            client: None,
            ..avant
        }
    );
    assert!(
        !depot
            .effacer_client_web("SHOP1", &c.commande_id)
            .await
            .unwrap()
    );
    // Les autres coordonnées ne bougent pas, et rien de personnel n'est resté ailleurs.
    assert_eq!(
        (
            nombre(&depot, "commande").await,
            nombre(&depot, "commande_client").await
        ),
        (2, 1)
    );
    let traces: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM web.commande c JOIN web.commande_etat e USING (commande_id) \
         WHERE c::text || e::text ~ 'Camille|0600000000'",
    )
    .fetch_one(depot.pool())
    .await
    .unwrap();
    assert_eq!(traces, 0);
}
