// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Planning de préparation (F-RES-07) en local, sur une base neuve remplie de données fictives :
//! bons de deux tables, commande de borne, commandes du site (dont une en retard), tâche d'avance.
//!
//! ```sh
//! (cd apps/tilo-borne/ui-cuisine && bun run build)
//! TILO_TEST_DATABASE_URL=postgres://… cargo run -p tilo-borne --example planning_demo
//! ```
//!
//! Affiche les adresses à ouvrir (préparateur, responsable, écran des bons, et la borne si `ui/dist` est
//! construit). HTTP clair sur la boucle locale :
//! développement seulement. La base porte le préfixe des bases de test : `tilo-nettoyer-bases-test`
//! la supprime.

use std::sync::Arc;

use tilo_api_types::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto};
use tilo_api_types::restauration::{
    BonPreparationDto, FormeTable, LigneBon, NatureBon, PlanSalle, PostePreparation,
    SortiePreparation, TableSalle, Zone,
};
use tilo_borne::statique::Statique;
use tilo_borne::{ConfigBorne, EtatBorne, Fuseau, Horloge as _, HorlogeSysteme};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::{CapacitePoste, ParametresPreparation, TempsPreparation};
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::borne::DemandeBorne;
use tilo_store_pg::preparation::NouvelleTacheAvance;
use tilo_store_pg::restauration::{DemandeEcran, RoleEcran};
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, DefinitionSite, ModePaiementWeb, NouvelleCommandeWeb, RegleCreneau,
};
use tilo_store_pg::{ChaineServeur, DepotPg};

type Echec = Box<dyn std::error::Error>;

const E: &str = "E01";
const MINUTE: i64 = 60_000;

fn poste(code: &str, libelle: &str, articles: &[&str], defaut: bool) -> PostePreparation {
    PostePreparation {
        code: code.into(),
        libelle: libelle.into(),
        categories: vec![],
        articles: articles.iter().map(|a| (*a).to_owned()).collect(),
        sortie: SortiePreparation::Ecran,
        defaut,
    }
}

fn plan() -> PlanSalle {
    PlanSalle {
        zones: vec![Zone {
            code: "SALLE".into(),
            libelle: "Salle".into(),
            ordre: 1,
        }],
        tables: (1..=4)
            .map(|i| TableSalle {
                code: i.to_string(),
                zone: "SALLE".into(),
                couverts: 4,
                x: i * 10,
                y: 10,
                forme: FormeTable::Ronde,
            })
            .collect(),
        postes_preparation: vec![
            poste("FOUR", "Four", &["PIZZA", "LASAGNES"], false),
            poste("BAR", "Bar", &["CAFE"], false),
            poste("CUISINE", "Cuisine", &[], true),
        ],
    }
}

fn bon(
    (table, commande): (&str, &str),
    poste: &str,
    lignes: &[(&str, &str, i64)],
    emis_le: Horodatage,
) -> BonPreparationDto {
    BonPreparationDto {
        bon_id: format!("P-E01-P01:{commande}:1:{poste}"),
        commande: commande.into(),
        table: Some(table.into()),
        couverts: Some(2),
        poste_preparation: poste.into(),
        libelle_poste: poste.into(),
        nature: NatureBon::Envoi,
        rang: 1,
        lignes: (1..)
            .zip(lignes)
            .map(|(num, (code, libelle, q))| LigneBon {
                num,
                code_article: (*code).into(),
                libelle: (*libelle).into(),
                quantite_milli: q * 1000,
            })
            .collect(),
        serveur: None,
        emis_le: emis_le.en_rfc3339(),
    }
}

fn ligne(code: &str, libelle: &str, quantite: i64) -> LigneCommandeTableDto {
    LigneCommandeTableDto {
        code_article: code.into(),
        libelle: libelle.into(),
        quantite_milli: quantite * 1000,
        pu_ttc: 500,
        total_ttc: 500 * quantite,
        taux_bp: Some(1000),
    }
}

#[tokio::main]
async fn main() -> Result<(), Echec> {
    let url = std::env::var("TILO_TEST_DATABASE_URL")
        .map_err(|_| "TILO_TEST_DATABASE_URL manquante (serveur PostgreSQL de développement)")?;
    let (serveur_pg, _) = url.rsplit_once('/').ok_or("URL PostgreSQL sans base")?;
    let nom = format!("tilo_borne_api_{}", std::process::id());
    let mut cluster = tilo_essais_pg::verrou_cluster().await?;
    cluster.creer_base_neuve(&nom).await?;
    let depot = DepotPg::connecter(&format!("{serveur_pg}/{nom}")).await?;
    depot.migrer().await?;
    cluster.liberer().await?;

    let maintenant = HorlogeSysteme.ms_unix();
    let dans = |minutes: i64| Horodatage::depuis_ms_unix(maintenant + minutes * MINUTE);
    let auteur = AuteurAction::nouveau("DEMO", "RESPONSABLE", OrigineAction::Cli, false)?;
    let srv = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01")?,
        "Serveur de démonstration",
        Siren::nouveau("123456789")?,
        SignataireMlDsa87::generer()?,
        SignataireEcdsaP384::generer()?,
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "00".repeat(64)))?,
    )?;
    depot.enroler_serveur(&srv).await?;
    let hier = dans(-24 * 60)?;
    depot
        .importer_catalogue(
            &srv,
            &catalogue_test()?.versions_scellees()?,
            &auteur,
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            hier,
        )
        .await?;
    depot
        .publier_catalogue(&srv, "POSTE", hier, None, &auteur)
        .await?;
    depot
        .definir_plan_salle(&srv, E, &plan(), &auteur, hier)
        .await?;
    let temps = |capacite, fixe_s, par_unite_s| CapacitePoste {
        capacite,
        temps: TempsPreparation {
            fixe_s,
            par_unite_s,
        },
    };
    let parametres = ParametresPreparation {
        postes: [
            ("FOUR".to_owned(), temps(2, 480, 60)),
            ("BAR".to_owned(), temps(2, 0, 60)),
            ("CUISINE".to_owned(), temps(2, 300, 60)),
        ]
        .into(),
        ..ParametresPreparation::default()
    };
    depot
        .definir_temps_preparation(&srv, E, &parametres, &auteur, hier)
        .await?;
    for prenom in ["Sam", "Léa", "Nour"] {
        depot
            .definir_preparateur(&srv, E, None, prenom, true, &auteur, hier)
            .await?;
    }

    // Salle : deux tables, et une commande passée à la borne de la table 2.
    let bons = [
        bon(
            ("4", "CMD-1"),
            "FOUR",
            &[("LASAGNES", "Lasagnes", 1), ("PIZZA", "Pizza reine", 2)],
            dans(-6)?,
        ),
        bon(("4", "CMD-1"), "BAR", &[("CAFE", "Café", 2)], dans(-6)?),
        bon(
            ("1", "CMD-2"),
            "CUISINE",
            &[("SALADE", "Salade du chef", 1)],
            dans(-2)?,
        ),
    ];
    depot
        .enregistrer_bons_preparation(E, "P-E01-P01", &bons, dans(0)?)
        .await?;
    let enregistree = depot
        .enregistrer_borne(
            &srv,
            &DemandeBorne {
                etablissement: E.into(),
                table: "2".into(),
                libelle: "Salle".into(),
            },
            &auteur,
            hier,
        )
        .await?;
    let (borne, jeton_borne) = (enregistree.borne, enregistree.jeton);
    let jeu = "00".repeat(64);
    let cafes = [ligne("CAFE", "Café", 3)];
    depot
        .enregistrer_commande_table(&borne, &cafes, 1500, &jeu, dans(-1)?)
        .await?;

    // Site : une commande promise il y a quelques minutes, une autre dans une demi-heure.
    let site = DefinitionSite {
        site: "DEMO".into(),
        etablissement: E.into(),
        libelle: "Site de démonstration".into(),
        actif: true,
        creneaux: (1..=7)
            .map(|jour_semaine| RegleCreneau {
                jour_semaine,
                debut_min: 0,
                fin_min: 1440,
                duree_min: 15,
                capacite: 5,
                delai_min: 0,
            })
            .collect(),
    };
    depot.definir_site(&srv, &site, &auteur, hier).await?;
    let quart = 15 * MINUTE;
    let promis = maintenant.div_euclid(quart) * quart;
    for (n, debut, pizzas) in [(1, promis, 3), (2, promis + 2 * quart, 1)] {
        let debut = Horodatage::depuis_ms_unix(debut)?;
        let mode = ModePaiementWeb::AuRetrait;
        let lignes = vec![ligne("PIZZA", "Pizza reine", pizzas)];
        let demandes = [LigneDemandeeDto {
            code_article: "PIZZA".into(),
            quantite_milli: pizzas * 1000,
        }];
        let recue_le = dans(-60)?;
        depot
            .creer_commande_web(&NouvelleCommandeWeb {
                site: "DEMO".into(),
                cle: CleCommandeWeb::nouvelle(
                    &format!("00000000-0000-4000-8000-{n:012}"),
                    &demandes,
                    debut,
                    mode,
                )?,
                mode,
                total_ttc: 500 * pizzas,
                lignes,
                jeu_hash: jeu.clone(),
                creneau_debut: debut,
                client: ClientWeb {
                    nom: "Client fictif".into(),
                    telephone: "0000000000".into(),
                },
                recue_le,
                tz_min: Fuseau::Paris.decalage_min(recue_le.ms_unix()),
            })
            .await?;
    }

    // Mise en place : pâtons à finir dans deux heures.
    let murale = maintenant + i64::from(Fuseau::Paris.decalage_min(maintenant)) * MINUTE;
    let date = Horodatage::depuis_ms_unix(murale)?.en_rfc3339();
    let minute_du_jour = murale.rem_euclid(24 * 60 * MINUTE) / MINUTE;
    let patons = NouvelleTacheAvance {
        libelle: "Pâtons".into(),
        quantite_milli: 20_000,
        poste: "FOUR".into(),
        duree_s: Some(1800),
        echeance_min: u16::try_from((minute_du_jour + 120).min(1439))?,
        a_partir_du: DateMetier::depuis_texte(date.get(..10).ok_or("date")?)?,
        jours: vec![],
    };
    depot
        .ajouter_tache_avance(E, &patons, "DEMO", dans(0)?)
        .await?;

    let ecoute = std::env::var("TILO_BORNE_ECOUTE").unwrap_or_else(|_| "127.0.0.1:8444".to_owned());
    let ecouteur = tokio::net::TcpListener::bind(&ecoute).await?;
    if !ecouteur.local_addr()?.ip().is_loopback() {
        return Err("démonstration en HTTP clair : boucle locale seulement".into());
    }
    for (libelle, poste, role) in [
        ("Four, préparateur", Some("FOUR"), RoleEcran::Preparateur),
        ("Bar, préparateur", Some("BAR"), RoleEcran::Preparateur),
        ("Tous les postes, responsable", None, RoleEcran::Responsable),
    ] {
        let demande = DemandeEcran {
            etablissement: E.into(),
            poste_preparation: poste.map(str::to_owned),
            libelle: libelle.into(),
            role,
        };
        let jeton = depot
            .enregistrer_ecran_cuisine(&srv, &demande, &auteur, dans(0)?)
            .await?
            .jeton;
        println!("{libelle} : http://{ecoute}/cuisine/planning#jeton={jeton}");
        println!("  écran des bons : http://{ecoute}/cuisine#jeton={jeton}");
    }
    // Borne de table, si sa PWA est construite.
    let pwa = Statique::nouveau(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/dist")).ok();
    if pwa.is_some() {
        println!("Borne de table : http://{ecoute}/#jeton={jeton_borne}");
    }
    let front = Statique::nouveau(concat!(env!("CARGO_MANIFEST_DIR"), "/ui-cuisine/dist"))?;
    let etat = EtatBorne::nouveau(
        Arc::new(depot),
        ConfigBorne::default(),
        Arc::new(HorlogeSysteme),
    );
    axum::serve(
        ecouteur,
        tilo_borne::routeur_avec_planning(etat, pwa, Some(front)),
    )
    .await?;
    Ok(())
}
