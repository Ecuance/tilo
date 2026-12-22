// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Journée courte de bout en bout sur PostgreSQL (base neuve) : établissement E01 et trois postes
//! enrôlés (salle, comptoir, bar) avec leurs dossiers de démonstration, catalogue de test publié
//! pour E01, serveur réel en mTLS ; la simulation vend sur place et à emporter, annule, rembourse
//! un retour, coupe le réseau du bar puis le rétablit, clôture (Z) ; les têtes du serveur
//! rejoignent celles des postes et `tilo-verify` rend le code 0 pour chaque poste. Une seconde
//! simulation reprend le lendemain (jamais de recul d'horloge). Ignoré sans
//! TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

use std::path::Path;

use tilo_enrolement::{AutoriteEnrolement, DossierPoste, EtablissementFichier, PreparationPoste};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_poste_noyau::{Horloge as _, HorlogeSysteme};
use tilo_referentiel::exemple::catalogue_test;
use tilo_simulateur::poste::PosteSimule;
use tilo_simulateur::{
    Parametres, ParametresBorne, ParametresSalle, ServeurSimule, servir, simuler, simuler_borne,
    simuler_salle,
};
use tilo_store_pg::organisation::{
    FicheEtablissement, FichePoste, ProfilPoste, ValidationOrganisation,
};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};

const SERVEUR: &str = "SRV-E01";
const SIREN: &str = "123456789";

async fn base_neuve(rang: u8) -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!("tilo_simulateur_{}_{rang}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid, rang du test) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

fn auteur() -> AuteurAction {
    AuteurAction::nouveau("ADMIN-1", "ADMIN", OrigineAction::Cli, false).unwrap()
}

fn maintenant() -> Horodatage {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(ms).unwrap()).unwrap()
}

const VALIDATEURS: [&str; 2] = ["RESP-1", "RESP-2"];

async fn enroler(serveur: &ServeurSimule, racine: &Path, code: &str, profil: ProfilPoste) {
    let validateurs: Vec<String> = VALIDATEURS.iter().map(|s| (*s).to_owned()).collect();
    let fiche = FichePoste {
        etablissement: "E01".to_owned(),
        code: code.to_owned(),
        libelle: format!("Caisse {code}"),
        profil,
    }
    .valider()
    .unwrap();
    let source = fiche.source().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(racine).unwrap();
    let (spki_pq, spki_cl) = serveur.serveur.spki_publics();
    let aujourd_hui = maintenant().en_rfc3339();
    let (pq, cl) = DossierPoste::nouveau(racine, source.as_str())
        .preparer(
            &autorite,
            &PreparationPoste {
                etab_id: "E01".to_owned(),
                poste: fiche.code.clone(),
                libelle: fiche.libelle.clone(),
                etablissement: EtablissementFichier {
                    siren: SIREN.to_owned(),
                    siret: "12345678900015".to_owned(),
                    nom: "Trattoria de test".to_owned(),
                    adresse: "1 rue du Test, 75000 Paris".to_owned(),
                },
                fuseau: "Europe/Paris".to_owned(),
                territoire: "METROPOLE".to_owned(),
                regime_defaut: profil.regime_defaut().to_owned(),
                mise_en_service: aujourd_hui[..10].to_owned(),
                url_serveur: "https://127.0.0.1:8443".to_owned(),
                serveur_id: SERVEUR.to_owned(),
                spki_serveur_pq: spki_pq,
                spki_serveur_cl: spki_cl,
            },
        )
        .unwrap();
    serveur
        .depot
        .enroler_poste(
            &serveur.serveur,
            &fiche,
            &Enrolement {
                siren: Siren::nouveau(SIREN).unwrap(),
                source_id: SourceId::nouveau(source.as_str()).unwrap(),
                libelle: fiche.libelle.clone(),
                spki_pq: pq.spki_der().to_vec(),
                spki_cl: cl.spki_der().to_vec(),
                source_precedente: None,
            },
            &auteur(),
            ValidationOrganisation::Validateurs(&validateurs),
            maintenant(),
        )
        .await
        .unwrap();
}

/// Base neuve, serveur réel, établissement E01 et ses trois caisses enrôlées, catalogue de test
/// publié pour E01.
async fn installation(rang: u8) -> Option<(ServeurSimule, tempfile::TempDir)> {
    let depot = base_neuve(rang).await?;
    let racine = tempfile::tempdir().unwrap();
    let chaine = ChaineServeur::nouvelle(
        SourceId::nouveau(SERVEUR).unwrap(),
        "Serveur de test",
        Siren::nouveau(SIREN).unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    let serveur = ServeurSimule::demarrer(depot, chaine, racine.path())
        .await
        .unwrap();
    let validateurs: Vec<String> = VALIDATEURS.iter().map(|s| (*s).to_owned()).collect();

    // Organisation : établissement E01 et ses trois caisses.
    serveur
        .depot
        .creer_etablissement(
            &serveur.serveur,
            &FicheEtablissement {
                code: "E01".to_owned(),
                enseigne: "Trattoria de test".to_owned(),
                adresse: "1 rue du Test, 75000 Paris".to_owned(),
                siret: None,
                territoire_tva: "METROPOLE".to_owned(),
                regime_conso_defaut: "SUR_PLACE".to_owned(),
                fuseau: "Europe/Paris".to_owned(),
            },
            &auteur(),
            ValidationOrganisation::Validateurs(&validateurs),
            maintenant(),
        )
        .await
        .unwrap();
    enroler(&serveur, racine.path(), "P01", ProfilPoste::Salle).await;
    enroler(&serveur, racine.path(), "P02", ProfilPoste::Comptoir).await;
    enroler(&serveur, racine.path(), "P03", ProfilPoste::Bar).await;

    // Catalogue de test importé puis publié pour E01.
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    serveur
        .depot
        .importer_catalogue(
            &serveur.serveur,
            &versions,
            &auteur(),
            &validateurs,
            maintenant(),
        )
        .await
        .unwrap();
    serveur
        .depot
        .publier_catalogue_etablissement(
            &serveur.serveur,
            "E01",
            "POSTE",
            maintenant(),
            None,
            &auteur(),
        )
        .await
        .unwrap();

    Some((serveur, racine))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn journee_courte_synchronisee_et_verifiee_pg() {
    let Some((serveur, racine)) = installation(0).await else {
        return;
    };
    let exports = racine.path().join("exports");
    let parametres = Parametres {
        racine_postes: racine.path().to_path_buf(),
        etablissement: "E01".to_owned(),
        jours: 1,
        couverts: 10,
        graine: 7,
        prefixe_categories: String::new(),
        date_debut: None,
        coupure: true,
        exports: exports.clone(),
        courte: true,
    };
    let rapport = simuler(&serveur, &parametres).await.unwrap();
    eprintln!("{}", rapport.en_texte());
    let (ventes, annulations, retours, hors_ligne) = rapport.tickets();
    assert!(ventes >= 5, "{ventes} ventes");
    assert!(annulations >= 1);
    assert_eq!(retours, 1);
    assert!(
        hors_ligne >= 1,
        "coupure réseau du bar sans ticket hors ligne"
    );
    assert_eq!(rapport.postes.len(), 3);
    assert!(rapport.postes.iter().all(|j| j.z_numero == 1));
    assert!(rapport.ca().ttc > 0);
    assert!(
        rapport.tva().len() >= 2,
        "plusieurs taux : {:?}",
        rapport.tva()
    );
    assert_eq!(rapport.tetes.len(), 3);
    assert!(rapport.tetes.iter().all(|t| t.locale == t.serveur));
    assert_eq!(rapport.controles.len(), 3);
    assert!(rapport.controles.iter().all(|c| c.code_verify == 0));

    // Reprise : la journée suivante, Z n° 2, chaînes toujours intègres.
    let suite = simuler(
        &serveur,
        &Parametres {
            coupure: false,
            graine: 8,
            ..parametres
        },
    )
    .await
    .unwrap();
    assert_ne!(suite.journees, rapport.journees);
    assert!(suite.postes.iter().all(|j| j.z_numero == 2));
    assert!(suite.controles.iter().all(|c| c.code_verify == 0));
    serveur.arreter().await;
}

/// Service à table de bout en bout : bornes de démonstration enregistrées (JET), commandes par
/// l'API HTTP réelle de la borne, reprises par la caisse P01 au même total, encaissées (ticket
/// cité par la commande), une commande en double annulée sans ticket, Z, `tilo-verify` à 0.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn service_a_table_par_la_borne_pg() {
    let Some((serveur, racine)) = installation(1).await else {
        return;
    };
    let rapport = simuler_borne(
        &serveur,
        &ParametresBorne {
            racine_postes: racine.path().to_path_buf(),
            etablissement: "E01".to_owned(),
            poste: "P01".to_owned(),
            tables: 4,
            graine: 11,
            prefixe_categories: String::new(),
            date_debut: None,
            exports: racine.path().join("exports"),
            url_borne: None,
        },
    )
    .await
    .unwrap();
    eprintln!("{}", rapport.en_texte());
    let borne = rapport.borne.as_ref().unwrap();
    assert_eq!(borne.bornes.len(), 4);
    assert!(
        borne.bornes.iter().all(|(_, jet)| *jet > 0),
        "JET PARAM_MODIFIE"
    );
    assert_eq!(
        borne.commandes.len(),
        5,
        "4 tables et une commande en double"
    );
    let encaissees = borne.encaissees();
    assert_eq!(encaissees.len(), 4);
    for c in &encaissees {
        assert_eq!(c.total_caisse, Some(c.total_borne));
        assert_eq!(
            c.etats,
            [
                "RECUE",
                "PRISE_EN_CHARGE",
                "EN_PREPARATION",
                "SERVIE",
                "ENCAISSEE"
            ]
        );
        assert!(
            c.ticket
                .as_deref()
                .is_some_and(|t| t.starts_with("E01-P01-"))
        );
    }
    let annulees = borne.annulees();
    assert_eq!(annulees.len(), 1);
    assert!(annulees[0].ticket.is_none());
    assert_eq!(borne.demandes_traitees, 5, "un appel et quatre additions");
    assert_eq!(borne.revoquees, 4);
    let total: i64 = encaissees.iter().map(|c| c.total_borne).sum();
    assert_eq!(rapport.postes.len(), 1);
    assert_eq!(
        rapport.postes[0].ca.ttc, total,
        "le Z reprend les tickets des tables"
    );
    assert_eq!(rapport.postes[0].ventes, 4);
    assert!(rapport.controles.iter().all(|c| c.code_verify == 0));
    assert!(
        serveur
            .depot
            .bornes(Some("E01"))
            .await
            .unwrap()
            .iter()
            .all(|b| !b.active())
    );
    serveur.arreter().await;
}

/// Mode `--servir` (serveur de démonstration de l'application de caisse) : serveur réel démarré
/// sur un port libre, bilan de démarrage (URL, chaîne serveur, postes connus, URL des dossiers
/// signalée si elle diffère), puis, pendant le service, une **synchronisation réelle** de la
/// caisse P01 (référentiel publié, chaîne montante acquittée, file `commandes-table`), comme
/// l'application Tauri ; arrêt propre ensuite (TECH-NUM-01, CLAUDE.md règle 8).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn servir_l_application_de_caisse_pg() {
    let Some((serveur, racine)) = installation(2).await else {
        return;
    };
    let fiche = serveur
        .depot
        .postes(Some("E01"))
        .await
        .unwrap()
        .into_iter()
        .find(|f| f.code == "P01")
        .unwrap();
    let mut annonce = String::new();
    let bilan = servir(
        &serveur,
        "E01",
        racine.path(),
        |a| annonce = a.en_texte(),
        async {
            let depart = HorlogeSysteme {
                tz_min: 60,
                coupure_min: 240,
            }
            .maintenant()
            .unwrap();
            let poste = PosteSimule::ouvrir(fiche, racine.path(), &serveur, depart)
                .await
                .unwrap();
            let etat = poste
                .attendre(
                    "chaîne acquittée",
                    std::time::Duration::from_secs(30),
                    |e| e.en_attente_sync == 0,
                )
                .await
                .unwrap();
            poste.synchroniser_commandes_table().await.unwrap();
            let tete = serveur.depot.tete(&poste.source).await.unwrap().unwrap();
            assert!(tete.dernier_seq >= 1);
            assert_eq!(tete.dernier_seq, etat.reel.tete.seq, "têtes identiques");
            poste.arreter().await.unwrap();
        },
    )
    .await
    .unwrap();
    eprintln!("{annonce}");
    assert_eq!(bilan.url, serveur.url());
    assert_eq!(bilan.source_serveur, SERVEUR);
    assert_eq!(bilan.postes.len(), 3);
    assert!(
        bilan
            .postes
            .iter()
            .all(|p| p.tete_serveur.is_some() && !p.bloquee)
    );
    assert!(bilan.postes.iter().all(|p| p.dossier.is_some()));
    // Dossiers préparés pour https://127.0.0.1:8443 : écart signalé (port libre du test).
    assert!(
        bilan
            .postes
            .iter()
            .all(|p| p.alertes.iter().any(|a| a.contains("url_serveur"))),
        "{annonce}"
    );
    assert!(annonce.contains(&serveur.url()) && annonce.contains("P-E01-P01"));
    serveur.arreter().await;
}

/// Service à table au poste de bout en bout : plan de salle défini au serveur (JET), reçu par la
/// caisse P01, tables ouvertes, bons de préparation (cuisine sur écran, bar imprimé) transmis au
/// registre, transfert et fusion tracés, additions par article (un ticket par part), parts égales
/// et par couvert (un ticket, N règlements), Z et `tilo-verify` à 0 (F-RES-01 à F-RES-05).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn service_a_table_au_poste_pg() {
    let Some((serveur, racine)) = installation(3).await else {
        return;
    };
    let rapport = simuler_salle(
        &serveur,
        &ParametresSalle {
            racine_postes: racine.path().to_path_buf(),
            etablissement: "E01".to_owned(),
            poste: "P01".to_owned(),
            graine: 3,
            prefixe_categories: String::new(),
            date_debut: None,
            exports: racine.path().join("exports"),
        },
    )
    .await
    .unwrap();
    eprintln!("{}", rapport.en_texte());
    let salle = rapport.salle.as_ref().unwrap();
    assert_eq!(salle.plan_version, 1);
    assert!(salle.plan_jet.is_some(), "JET PARAM_MODIFIE du plan");
    assert!(salle.bons_emis >= 4, "{} bons", salle.bons_emis);
    assert!(salle.bons_serveur >= 2, "bons de S1 relus au registre");
    assert!(salle.postes_preparation.contains(&"CUISINE".to_owned()));
    assert!(salle.journal.iter().any(|e| e.contains("S2 → table S3")));
    assert!(salle.journal.iter().any(|e| e.contains("fusionnée")));
    let modes: Vec<&str> = salle.tickets.iter().map(|t| t.mode.as_str()).collect();
    assert_eq!(modes, ["PAR_ARTICLE", "PARTS_EGALES", "PAR_COUVERT"]);
    assert_eq!(salle.tickets[1].reglements, 3);
    let total: i64 = salle.tickets.iter().map(|t| t.ttc).sum();
    assert_eq!(rapport.postes.len(), 1);
    assert_eq!(
        rapport.postes[0].ca.ttc, total,
        "le Z reprend les tickets des tables"
    );
    assert_eq!(rapport.postes[0].ventes, 3);
    assert!(rapport.controles.iter().all(|c| c.code_verify == 0));
    serveur.arreter().await;
}
