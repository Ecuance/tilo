// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commande du site payée au retrait, de bout en bout (F-WEB-03, D-FON-03 b) : le poste la lit en
//! mTLS, la réserve auprès du serveur, l'encaisse par un ticket de **sa** chaîne, même sans réseau,
//! et le serveur la clôt en citant ce ticket. Sans réservation, aucun encaissement.
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;
use std::time::Duration;

use tilo_api_types::web::ActionRetraitDto;
use tilo_carte::{CatalogueVente, InstantVente};
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_domain::commandes_table::{LigneDemandeeDto, RefTicketDto};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::JeuSignataires as _;
use tilo_poste_noyau::{CatalogueReferentiel, ErreurNoyau, PosteNoyau, Services};
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, CommandeWeb, DefinitionSite, EtatCommandeWeb, ModePaiementWeb,
    NouvelleCommandeWeb, ReceptionCommandeWeb, RegleCreneau,
};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

use crate::commun::*;
use crate::noyau_borne_table_pg::{
    Autorite, SERVEUR, auteur_test, base_neuve, parametres, redemarrer,
};

const POSTE_2: &str = "P-E01-P02";
/// Heure du poste d'essai.
const INSTANT: &str = "2027-01-04T08:00:00.000Z";

fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

/// Commande de deux cafés à payer au retrait, calculée comme sur le site.
async fn commander(depot: &DepotPg, n: u32) -> CommandeWeb {
    let versions = FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
        .unwrap()
        .versions_scellees()
        .unwrap();
    let catalogue = CatalogueVente::nouveau(
        JeuCatalogue::construire(versions).unwrap(),
        ParametresVente {
            etablissement: "E01".to_owned(),
            territoire: TerritoireTva::Metropole,
            regime_defaut: RegimeConsommation::AEmporter,
            canal: Canal::Web,
        },
    );
    let demandes = [LigneDemandeeDto {
        code_article: "CAFE".to_owned(),
        quantite_milli: 2000,
    }];
    let instant = InstantVente {
        ms_unix: h(INSTANT).ms_unix(),
        tz_min: 60,
    };
    let panier = catalogue.calculer(&demandes, instant).unwrap();
    let creneau_debut = h("2027-01-04T11:00:00.000Z");
    let mode = ModePaiementWeb::AuRetrait;
    let r = depot
        .creer_commande_web(&NouvelleCommandeWeb {
            site: "SHOP1".to_owned(),
            cle: CleCommandeWeb::nouvelle(
                &format!("00000000-0000-4000-8000-{n:012}"),
                &demandes,
                creneau_debut,
                mode,
            )
            .unwrap(),
            mode,
            lignes: panier.lignes,
            total_ttc: panier.total_ttc,
            jeu_hash: panier.jeu_hash,
            creneau_debut,
            client: ClientWeb {
                nom: "Camille Durand".to_owned(),
                telephone: "0600000000".to_owned(),
            },
            recue_le: h(INSTANT),
            tz_min: 60,
        })
        .await
        .unwrap();
    match r {
        ReceptionCommandeWeb::Nouvelle(c) => c,
        autre => panic!("{autre:?}"),
    }
}

async fn tickets_en_ligne(depot: &DepotPg) -> bool {
    let web = SourceId::nouveau("WEB-SHOP1").unwrap();
    depot.tete(&web).await.unwrap().is_some()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn encaissement_au_retrait_scelle_par_le_poste_seulement() {
    let Some(depot) = base_neuve("_1").await else {
        return;
    };
    let b = Banc::nouveau();
    let (pq_srv, cl_srv) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let id_srv = SourceId::nouveau(SERVEUR).unwrap();
    let mut trousseau = Trousseau::new();
    for cle in [
        CleVerification::depuis_signataire(&pq_srv, Some(id_srv.clone())),
        CleVerification::depuis_signataire(&cl_srv, Some(id_srv.clone())),
    ] {
        trousseau.ajouter(cle).unwrap();
    }
    let siren = Siren::nouveau("123456789").unwrap();
    let serveur = Arc::new(
        ChaineServeur::nouvelle(
            id_srv.clone(),
            "Serveur de test",
            siren.clone(),
            pq_srv,
            cl_srv,
            version("0.1.0"),
        )
        .unwrap(),
    );
    depot.enroler_serveur(&serveur).await.unwrap();
    let publie_le = h("2027-01-04T07:00:00.000Z");
    let versions = FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
        .unwrap()
        .versions_scellees()
        .unwrap();
    let responsables = ["RESP-1".to_owned(), "RESP-2".to_owned()];
    depot
        .importer_catalogue(
            &serveur,
            &versions,
            &auteur_test(),
            &responsables,
            publie_le,
        )
        .await
        .unwrap();
    depot
        .publier_catalogue(&serveur, "POSTE", publie_le, None, &auteur_test())
        .await
        .unwrap();
    let site = DefinitionSite {
        site: "SHOP1".to_owned(),
        etablissement: "E01".to_owned(),
        libelle: "Commande en ligne".to_owned(),
        actif: true,
        creneaux: vec![RegleCreneau {
            jour_semaine: 1,
            debut_min: 0,
            fin_min: 1440,
            duree_min: 60,
            capacite: 10,
            delai_min: 0,
        }],
    };
    depot
        .definir_site(&serveur, &site, &auteur_test(), publie_le)
        .await
        .unwrap();
    let autre_pq = SignataireMlDsa87::generer().unwrap();
    let autre_cl = SignataireEcdsaP384::generer().unwrap();
    for (source, pq, cl) in [
        (
            POSTE,
            b.signataires.pq().spki_der().to_vec(),
            b.signataires.cl().spki_der().to_vec(),
        ),
        (
            POSTE_2,
            CleVerification::depuis_signataire(&autre_pq, None)
                .spki_der()
                .to_vec(),
            CleVerification::depuis_signataire(&autre_cl, None)
                .spki_der()
                .to_vec(),
        ),
    ] {
        depot
            .enroler(&Enrolement {
                siren: siren.clone(),
                source_id: SourceId::nouveau(source).unwrap(),
                libelle: source.to_owned(),
                spki_pq: pq,
                spki_cl: cl,
                source_precedente: None,
            })
            .await
            .unwrap();
    }
    let premiere = commander(&depot, 1).await;
    let seconde = commander(&depot, 2).await;

    // Serveur réel en mTLS.
    let depot = Arc::new(depot);
    let ca_serveur = Autorite::nouvelle("Tilo CA serveur (test)");
    let ca_postes = Autorite::nouvelle("Tilo CA postes (test)");
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = ecouteur.local_addr().unwrap();
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: depot.clone(),
        serveur: serveur.clone(),
        exiger_mtls: true,
    });
    let (chaine_srv, cle_srv) = ca_serveur.emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
    let config_srv =
        Arc::new(tilo_tls::config_serveur(chaine_srv, cle_srv, ca_postes.racines()).unwrap());
    let _srv = tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, config_srv, routeur, std::future::pending())
            .await
            .unwrap();
    });
    let client_vers = |cn: &str, url: &str| {
        let (chaine, cle) = ca_postes.emettre(cn, Vec::new());
        let tls = tilo_tls::config_client(ca_serveur.racines(), chaine, cle).unwrap();
        let mut config = ConfigSync::nouvelle(url, id_srv.clone(), trousseau.clone());
        config.tentatives_max = 1;
        config.delai_requete = Duration::from_secs(10);
        ClientSync::nouveau(config, tls).unwrap()
    };
    let url = format!("https://{addr}");
    let client = client_vers(POSTE, &url);
    let client_2 = client_vers(POSTE_2, &url);
    let hors_ligne = client_vers(POSTE, "https://127.0.0.1:1");

    let catalogue = Arc::new(CatalogueReferentiel::nouveau(parametres()));
    let services = Services {
        catalogue: catalogue.clone(),
        ..b.services()
    };
    let p = PosteNoyau::demarrer(b.config(), services).unwrap();
    p.synchroniser_referentiel(&client, &catalogue)
        .await
        .unwrap();
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    assert_eq!(p.commandes_retrait().unwrap().commandes.len(), 2);

    // Hors ligne, la demande reste en attente : rien ne s'encaisse sans l'accord du serveur.
    let id = premiere.commande_id.as_str();
    let interdit = |p: &PosteNoyau, id: &str| {
        let r = p.encaisser_retrait(id);
        assert!(matches!(r, Err(ErreurNoyau::Interdit(_))), "{r:?}");
    };
    interdit(&p, id);
    assert!(p.reserver_retrait(id).unwrap().commandes[0].reservation_demandee);
    p.synchroniser_commandes_table(&hors_ligne)
        .await
        .unwrap_err();
    interdit(&p, id);

    // La seconde commande est prise par l'autre poste avant que la demande n'arrive.
    p.reserver_retrait(&seconde.commande_id).unwrap();
    client_2
        .agir_sur_retrait("E01", &seconde.commande_id, &ActionRetraitDto::Reserver)
        .await
        .unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    let vue = p.commandes_retrait().unwrap();
    assert!(vue.commandes[0].reservee_ici && !vue.commandes[1].reservee_ici);
    assert_eq!(vue.commandes[1].reservee_par.as_deref(), Some(POSTE_2));
    assert!(vue.avis.unwrap().contains(POSTE_2));
    interdit(&p, &seconde.commande_id);

    // Panier de commande vidé ligne à ligne : le lien est levé, la vente suivante, sans rapport,
    // ne solde pas la commande (F-WEB-03, TECH-RES-02).
    let vide = p.encaisser_retrait(id).unwrap();
    for l in &vide.lignes {
        p.retirer_ligne(l.num, None).unwrap();
    }
    assert_eq!(p.commandes_retrait().unwrap().reprise, None);
    let autre = p.ajouter_ligne("BIERE", 1000).unwrap();
    assert_ne!(autre.commande, vide.commande, "identifiant abandonné");
    p.valider(&[cb(autre.totaux.ttc)]).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    let c = depot.commande_web("SHOP1", id).await.unwrap().unwrap();
    assert_ne!(c.etat, EtatCommandeWeb::Retiree);
    assert_eq!(c.ticket, None);

    // Encaissement : au régime « à emporter », au total annoncé, mise en attente comprise.
    let panier = p.encaisser_retrait(id).unwrap();
    assert_eq!(panier.totaux.ttc, premiere.total_ttc);
    assert_eq!(panier.regime.as_deref(), Some("A_EMPORTER"));
    let vue = p.commandes_retrait().unwrap();
    assert_eq!((vue.reprise.as_deref(), vue.ecart), (Some(id), Some(0)));
    assert!(p.liberer_retrait(id).is_err(), "reprise dans un panier");
    let attente = p.mettre_en_attente(None).unwrap()[0].id.clone();
    interdit(&p, id);
    p.reprendre_panier(&attente).unwrap();

    // Le réseau tombe : la réservation acquise suffit pour encaisser.
    let suivi = b.dir.path().join(format!("commandes-retrait-{POSTE}.json"));
    let avant = std::fs::read(&suivi).unwrap();
    let ticket = p.valider(&[cb(premiere.total_ttc)]).unwrap();
    assert_eq!(ticket.source_id, POSTE);
    p.synchroniser_commandes_table(&hors_ligne)
        .await
        .unwrap_err();
    // Coupure entre le ticket et l'écriture du suivi : l'encaissement est retrouvé en base.
    drop(p);
    std::fs::write(&suivi, avant).unwrap();
    let p = redemarrer(&b, &catalogue);
    assert_eq!(p.commandes_retrait().unwrap().en_attente_envoi, 1);
    p.synchroniser_commandes_table(&client).await.unwrap();
    let c = depot.commande_web("SHOP1", id).await.unwrap().unwrap();
    assert_eq!(c.etat, EtatCommandeWeb::Retiree);
    assert_eq!(
        c.ticket,
        Some(RefTicketDto {
            source_id: ticket.source_id.clone(),
            seq: ticket.seq,
            numero: ticket.numero.clone(),
            hash: ticket.hash.clone(),
        })
    );
    let vue = p.commandes_retrait().unwrap();
    assert_eq!((vue.commandes.len(), vue.en_attente_envoi), (1, 0));
    assert!(!tickets_en_ligne(&depot).await, "aucune chaîne en ligne");

    // Réservation rendue : aussitôt inutilisable ici, puis disponible pour l'autre poste.
    let troisieme = commander(&depot, 3).await.commande_id;
    p.synchroniser_commandes_table(&client).await.unwrap();
    p.reserver_retrait(&troisieme).unwrap();
    p.synchroniser_commandes_table(&client).await.unwrap();
    p.encaisser_retrait(&troisieme).unwrap();
    p.abandonner_panier("Client parti").unwrap();
    p.liberer_retrait(&troisieme).unwrap();
    interdit(&p, &troisieme);
    p.synchroniser_commandes_table(&client).await.unwrap();
    client_2
        .agir_sur_retrait("E01", &troisieme, &ActionRetraitDto::Reserver)
        .await
        .unwrap();
    // Mode formation : aucune commande réelle ne s'y traite.
    p.entrer_formation("RESP-1", "9999").unwrap();
    let r = p.reserver_retrait(&troisieme);
    assert!(
        matches!(&r, Err(ErreurNoyau::Interdit(m)) if m.contains("formation")),
        "{r:?}"
    );
}
