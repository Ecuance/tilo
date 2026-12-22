// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Planning de préparation sur PostgreSQL réel (F-RES-07, migration 0013) : prise concurrente
//! d'une tâche, tâches d'avance répétées, paramètres versionnés avec JET `PARAM_MODIFIE`
//! (TECH-JET-01), ajout seul. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use crate::commun::base_neuve;
use tilo_domain::restauration::{
    BonPreparationDto, LigneBon, NatureBon, PlanSalle, PostePreparation, SortiePreparation,
};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::{CapacitePoste, EtatTache, ParametresPreparation, TempsPreparation};
use tilo_store_pg::preparation::{ActionTache, DemandeTache, NouvelleTacheAvance, RefTache};
use tilo_store_pg::{ChaineServeur, DepotPg, ErreurDepot};

const E: &str = "E01";
const ACTEUR: &str = "KDS:test";

fn t0() -> Horodatage {
    Horodatage::depuis_rfc3339("2027-01-04T09:00:00.000Z").unwrap()
}

/// Janvier 2027 : le 4 est un lundi.
fn jour(j: u8) -> DateMetier {
    DateMetier::nouvelle(2027, 1, j).unwrap()
}

fn auteur() -> AuteurAction {
    AuteurAction::nouveau(
        "agent-ia",
        "GESTIONNAIRE",
        OrigineAction::Mcp("agent-ia".to_owned()),
        false,
    )
    .unwrap()
}

/// Base neuve, chaîne serveur enrôlée et plan de salle avec les postes FOUR et BAR.
pub(crate) async fn banc() -> Option<(DepotPg, String, ChaineServeur)> {
    let (depot, url) = base_neuve().await?;
    let serveur = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&serveur).await.unwrap();
    let poste = |code: &str, defaut| PostePreparation {
        code: code.to_owned(),
        libelle: code.to_owned(),
        categories: vec![],
        articles: vec![],
        sortie: SortiePreparation::Ecran,
        defaut,
    };
    let plan = PlanSalle {
        postes_preparation: vec![poste("FOUR", true), poste("BAR", false)],
        ..PlanSalle::default()
    };
    depot
        .definir_plan_salle(&serveur, E, &plan, &auteur(), t0())
        .await
        .unwrap();
    Some((depot, url, serveur))
}

async fn preparateur(depot: &DepotPg, serveur: &ChaineServeur, nom: &str) -> String {
    depot
        .definir_preparateur(serveur, E, None, nom, true, &auteur(), t0())
        .await
        .unwrap()
        .preparateur
        .preparateur_id
}

fn avance(libelle: &str, jours: &[u8]) -> NouvelleTacheAvance {
    NouvelleTacheAvance {
        libelle: libelle.to_owned(),
        quantite_milli: 20_000,
        poste: "FOUR".to_owned(),
        duree_s: None,
        echeance_min: 17 * 60,
        a_partir_du: jour(4),
        jours: jours.to_vec(),
    }
}

fn occurrence(id: &str, date: DateMetier) -> RefTache {
    RefTache::Avance {
        tache_avance_id: id.to_owned(),
        date,
    }
}

/// Événements `PARAM_MODIFIE` de la chaîne serveur citant `table`.
async fn jets(depot: &DepotPg, table: &str) -> Vec<EvenementJet> {
    let mut sortie = Vec::new();
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement("SRV-E01", seq).await.unwrap() {
        if let Ok(ev) = EvenementJet::depuis_canon(&enr.canon)
            && ev.code == CodeJet::ParamModifie
            && ev.details.get("table") == Some(&ValeurCanonique::chaine(table))
        {
            sortie.push(ev);
        }
        seq += 1;
    }
    sortie
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prise_concurrente_un_seul_gagnant() {
    let Some((depot, url, serveur)) = banc().await else {
        return;
    };
    let sam = preparateur(&depot, &serveur, "Sam").await;
    let lea = preparateur(&depot, &serveur, "Léa").await;
    let id = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[1, 2, 3, 4, 5, 6, 7]), ACTEUR, t0())
        .await
        .unwrap();
    // Seconde instance du service : connexions distinctes.
    let autre = DepotPg::connecter(&url).await.unwrap();
    for j in 4..24 {
        let tache = occurrence(&id, jour(j));
        let depart = tokio::sync::Barrier::new(2);
        let prendre = |d, qui| {
            let (tache, depart) = (&tache, &depart);
            async move {
                depart.wait().await;
                DepotPg::changer_tache(d, E, tache, EtatTache::EnCours, Some(qui), ACTEUR, t0())
                    .await
            }
        };
        let (a, b) = tokio::join!(prendre(&depot, &sam), prendre(&autre, &lea));
        let (gagnant, refus) = match (a, b) {
            (Ok(true), Err(e)) => ("Sam", e),
            (Err(e), Ok(true)) => ("Léa", e),
            autre => panic!("un gagnant et un refus attendus : {autre:?}"),
        };
        let ErreurDepot::TacheIndisponible {
            courant,
            demande,
            preparateur,
            ..
        } = &refus
        else {
            panic!("refus typé attendu : {refus:?}");
        };
        assert_eq!(
            (*courant, *demande),
            (EtatTache::EnCours, EtatTache::EnCours)
        );
        assert_eq!(preparateur.as_deref(), Some(gagnant));
        let lu = &depot
            .etats_taches(E, std::slice::from_ref(&tache))
            .await
            .unwrap()[&tache.code()];
        assert_eq!(lu.preparateur.as_deref(), Some(gagnant));
    }
}

/// Verrou réel : la première prise n'est pas encore validée quand la seconde arrive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prise_en_attente_d_une_autre_transaction_refusee() {
    let Some((depot, url, _)) = banc().await else {
        return;
    };
    let id = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[]), ACTEUR, t0())
        .await
        .unwrap();
    let tache = occurrence(&id, jour(4));
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO preparation.tache_etat (etablissement, tache, rang, etat, horodatage, \
         acteur) VALUES ($1, $2, 1, 'EN_COURS', now(), 'autre')",
    )
    .bind(E)
    .bind(tache.code())
    .execute(&mut *tx)
    .await
    .unwrap();
    let (issue, ()) = tokio::join!(
        depot.changer_tache(E, &tache, EtatTache::EnCours, None, ACTEUR, t0()),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            tx.commit().await.unwrap();
        }
    );
    assert!(
        matches!(
            issue,
            Err(ErreurDepot::TacheIndisponible {
                courant: EtatTache::EnCours,
                ..
            })
        ),
        "{issue:?}"
    );
}

#[tokio::test]
async fn tache_repetee_un_jour_sur_deux() {
    let Some((depot, _, _)) = banc().await else {
        return;
    };
    // Lundi, mercredi, vendredi, dimanche, à partir du lundi 4.
    let id = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[1, 3, 5, 7]), ACTEUR, t0())
        .await
        .unwrap();
    let mut jours = Vec::new();
    for j in 1..=14 {
        let du_jour = depot.taches_avance(E, jour(j)).await.unwrap();
        assert!(du_jour.len() <= 1, "une occurrence au plus par jour");
        if let Some(t) = du_jour.first() {
            assert_eq!(t.tache, occurrence(&id, jour(j)));
            assert_eq!((t.echeance_min, t.quantite_milli), (17 * 60, 20_000));
            jours.push(j);
        }
    }
    assert_eq!(jours, [4, 6, 8, 10, 11, 13], "rien avant le début");

    // Terminer lundi ne change pas mercredi.
    let lundi = occurrence(&id, jour(4));
    for etat in [EtatTache::EnCours, EtatTache::Terminee] {
        assert!(
            depot
                .changer_tache(E, &lundi, etat, None, ACTEUR, t0())
                .await
                .unwrap()
        );
    }
    let etat = async |j| depot.taches_avance(E, jour(j)).await.unwrap()[0].etat.etat;
    assert_eq!(etat(4).await, EtatTache::Terminee);
    assert_eq!(etat(6).await, EtatTache::AFaire);
    assert_eq!(etat(11).await, EtatTache::AFaire);
    // Un jour non concerné n'a pas de tâche.
    assert!(
        !depot
            .changer_tache(
                E,
                &occurrence(&id, jour(5)),
                EtatTache::EnCours,
                None,
                ACTEUR,
                t0()
            )
            .await
            .unwrap()
    );

    // Retrait à partir du 8 : le passé reste.
    assert!(
        depot
            .retirer_tache_avance(E, &id, jour(8), ACTEUR, t0())
            .await
            .unwrap()
    );
    assert_eq!(depot.taches_avance(E, jour(6)).await.unwrap().len(), 1);
    assert!(depot.taches_avance(E, jour(8)).await.unwrap().is_empty());
    assert!(
        !depot
            .retirer_tache_avance("E02", &id, jour(8), ACTEUR, t0())
            .await
            .unwrap()
    );

    // Sans répétition : le seul jour demandé.
    depot
        .ajouter_tache_avance(E, &avance("Sauce", &[]), ACTEUR, t0())
        .await
        .unwrap();
    assert_eq!(depot.taches_avance(E, jour(4)).await.unwrap().len(), 2);
    assert!(depot.taches_avance(E, jour(11)).await.unwrap().is_empty());
}

#[tokio::test]
async fn taches_d_avance_invalides_refusees() {
    let Some((depot, _, _)) = banc().await else {
        return;
    };
    let bonne = avance("Pâtons", &[]);
    for mauvaise in [
        NouvelleTacheAvance {
            libelle: "  ".to_owned(),
            ..bonne.clone()
        },
        NouvelleTacheAvance {
            quantite_milli: 0,
            ..bonne.clone()
        },
        NouvelleTacheAvance {
            poste: "INCONNU".to_owned(),
            ..bonne.clone()
        },
        NouvelleTacheAvance {
            duree_s: Some(0),
            ..bonne.clone()
        },
        NouvelleTacheAvance {
            echeance_min: 1440,
            ..bonne.clone()
        },
        NouvelleTacheAvance {
            jours: vec![0],
            ..bonne.clone()
        },
    ] {
        let r = depot.ajouter_tache_avance(E, &mauvaise, ACTEUR, t0()).await;
        assert!(
            matches!(r, Err(ErreurDepot::Preparation(_))),
            "{mauvaise:?}"
        );
    }
}

#[tokio::test]
async fn etats_en_ajout_seul_et_rangs_contigus() {
    let Some((depot, url, serveur)) = banc().await else {
        return;
    };
    let sam = preparateur(&depot, &serveur, "Sam").await;
    let bon = BonPreparationDto {
        bon_id: "E01-P01:c1:1:FOUR".to_owned(),
        commande: "c1".to_owned(),
        table: Some("T4".to_owned()),
        couverts: Some(2),
        poste_preparation: "FOUR".to_owned(),
        libelle_poste: "Four".to_owned(),
        nature: NatureBon::Envoi,
        rang: 1,
        lignes: vec![LigneBon {
            num: 3,
            code_article: "PIZZA".to_owned(),
            libelle: "Pizza".to_owned(),
            quantite_milli: 1000,
        }],
        serveur: None,
        emis_le: t0().en_rfc3339(),
    };
    depot
        .enregistrer_bons_preparation(E, "E01-P01", std::slice::from_ref(&bon), t0())
        .await
        .unwrap();
    let ligne = |num| RefTache::LigneBon {
        bon_id: bon.bon_id.clone(),
        num,
    };
    let tache = ligne(3);
    assert_eq!(RefTache::depuis_code(&tache.code()), Some(tache.clone()));

    // Ligne ou établissement inconnus : aucune tâche.
    let prendre = async |e, t: RefTache| {
        depot
            .changer_tache(e, &t, EtatTache::EnCours, None, ACTEUR, t0())
            .await
            .unwrap()
    };
    assert!(!prendre(E, ligne(1)).await);
    assert!(!prendre("E02", tache.clone()).await);

    let changer = async |etat, qui| {
        depot
            .changer_tache(E, &tache, etat, qui, ACTEUR, t0())
            .await
    };
    // Terminer sans avoir pris : refus typé.
    assert!(matches!(
        changer(EtatTache::Terminee, None).await,
        Err(ErreurDepot::TacheIndisponible {
            courant: EtatTache::AFaire,
            demande: EtatTache::Terminee,
            ..
        })
    ));
    // Prendre, rendre, reprendre, terminer.
    assert!(changer(EtatTache::EnCours, Some(&sam)).await.unwrap());
    assert!(changer(EtatTache::AFaire, None).await.unwrap());
    let lu = async || {
        depot
            .etats_taches(E, std::slice::from_ref(&tache))
            .await
            .unwrap()
            .remove(&tache.code())
            .unwrap()
    };
    assert_eq!(lu().await.etat, EtatTache::AFaire);
    assert_eq!(lu().await.preparateur, None, "tâche rendue : à personne");
    assert!(changer(EtatTache::EnCours, Some(&sam)).await.unwrap());
    assert!(changer(EtatTache::Terminee, None).await.unwrap());
    assert_eq!(lu().await.preparateur.as_deref(), Some("Sam"));
    for etat in [
        EtatTache::AFaire,
        EtatTache::EnCours,
        EtatTache::Terminee,
        EtatTache::Annulee,
    ] {
        assert!(matches!(
            changer(etat, None).await,
            Err(ErreurDepot::TacheIndisponible { .. })
        ));
    }

    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let rangs: Vec<i32> = sqlx::query_scalar(
        "SELECT rang FROM preparation.tache_etat WHERE tache = $1 ORDER BY rang",
    )
    .bind(tache.code())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rangs, [1, 2, 3, 4]);
    // La base refuse aussi un trou et une transition interdite (défense en profondeur).
    for (rang, etat) in [(2, "EN_COURS"), (1, "TERMINEE")] {
        let r = sqlx::query(
            "INSERT INTO preparation.tache_etat (etablissement, tache, rang, etat, horodatage, \
             acteur) VALUES ('E01', 'AUTRE', $1, $2, now(), 'x')",
        )
        .bind(rang)
        .bind(etat)
        .execute(&pool)
        .await;
        assert!(r.is_err(), "rang {rang} {etat}");
    }
}

#[tokio::test]
async fn ligne_de_commande_de_borne_prise_et_annulee() {
    let Some((depot, url, _)) = banc().await else {
        return;
    };
    let commande_id = "0b6a8f5e-3a53-4c1e-9f0e-1f2a3b4c5d6e".to_owned();
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO borne.borne (borne_id, etablissement, table_code, libelle, jeton_prefixe, \
         jeton_empreinte, enregistree_le, auteur, jet_seq) VALUES ('{commande_id}', 'E01', 'T4', \
         'Borne', 'p', decode(repeat('ab', 64), 'hex'), now(), 'x', 1); \
         INSERT INTO borne.commande (commande_id, etablissement, borne_id, table_code, lignes, \
         total_ttc, jeu_hash, recue_le) VALUES ('{commande_id}', 'E01', '{commande_id}', 'T4', \
         '[{{}}, {{}}]', 100, 'h', now());"
    )))
    .execute(&pool)
    .await
    .unwrap();
    let changer = async |num, etat| {
        let tache = RefTache::LigneBorne {
            commande_id: commande_id.clone(),
            num,
        };
        depot
            .changer_tache(E, &tache, etat, None, ACTEUR, t0())
            .await
            .unwrap()
    };
    assert!(!changer(0, EtatTache::EnCours).await);
    assert!(!changer(3, EtatTache::EnCours).await);
    assert!(changer(2, EtatTache::EnCours).await);
    assert!(changer(2, EtatTache::Annulee).await);
    assert!(changer(1, EtatTache::Annulee).await);
}

#[tokio::test]
async fn temps_et_capacites_versionnes_avec_jet() {
    let Some((depot, _, serveur)) = banc().await else {
        return;
    };
    let parametres = |capacite| ParametresPreparation {
        postes: BTreeMap::from([(
            "FOUR".to_owned(),
            CapacitePoste {
                capacite,
                temps: TempsPreparation {
                    fixe_s: 300,
                    par_unite_s: 0,
                },
            },
        )]),
        articles: BTreeMap::from([(
            "PIZZA".to_owned(),
            TempsPreparation {
                fixe_s: 60,
                par_unite_s: 120,
            },
        )]),
        delai_sans_promesse_s: 1200,
    };
    assert!(depot.temps_preparation(E).await.unwrap().is_none());
    let definir = async |p: ParametresPreparation| {
        depot
            .definir_temps_preparation(&serveur, E, &p, &auteur(), t0())
            .await
    };
    let v1 = definir(parametres(2)).await.unwrap();
    assert_eq!(v1.version, 1);
    // Identique : rien n'est créé.
    let bis = definir(parametres(2)).await.unwrap();
    assert_eq!((bis.version, bis.jet_seq), (1, None));
    let v2 = definir(parametres(3)).await.unwrap();
    assert_eq!(v2.version, 2);
    let lu = depot.temps_preparation(E).await.unwrap().unwrap();
    assert_eq!((lu.version, lu.parametres), (2, parametres(3)));
    // Refus : capacité nulle, poste absent du plan de salle.
    assert!(matches!(
        definir(parametres(0)).await,
        Err(ErreurDepot::Preparation(_))
    ));
    let mut inconnu = parametres(2);
    inconnu
        .postes
        .insert("GRILL".to_owned(), CapacitePoste::PAR_DEFAUT);
    assert!(matches!(
        definir(inconnu).await,
        Err(ErreurDepot::Preparation(_))
    ));

    let jets = jets(&depot, "preparation.temps").await;
    assert_eq!(jets.len(), 2, "un JET par version, aucun pour un refus");
    for (ev, (version, hash)) in jets
        .iter()
        .zip([(1, &v1.hash_contenu), (2, &v2.hash_contenu)])
    {
        assert_eq!(ev.details["version"], ValeurCanonique::Entier(version));
        assert_eq!(ev.details["hash_contenu"], ValeurCanonique::chaine(hash));
        assert_eq!(ev.details["auteur"], auteur().en_valeur());
    }
}

#[tokio::test]
async fn preparateurs_versionnes_avec_jet_sans_leur_nom() {
    let Some((depot, _, serveur)) = banc().await else {
        return;
    };
    let definir = async |id: Option<&str>, nom: &str, actif| {
        depot
            .definir_preparateur(&serveur, E, id, nom, actif, &auteur(), t0())
            .await
    };
    let sam = definir(None, " Sam ", true).await.unwrap().preparateur;
    assert_eq!(
        (sam.nom.as_deref(), sam.actif, sam.version),
        (Some("Sam"), true, 1)
    );
    let id = sam.preparateur_id.as_str();
    for (id, nom) in [
        (None, "sam"),
        (None, ""),
        (None, "x23456789012345678901234y"),
    ] {
        assert!(
            matches!(
                definir(id, nom, true).await,
                Err(ErreurDepot::Preparation(_))
            ),
            "{nom}"
        );
    }
    assert!(definir(Some("inconnu"), "Zoé", true).await.is_err());
    assert_eq!(
        definir(Some(id), "Sam", true).await.unwrap().jet_seq,
        None,
        "identique : rien n'est créé"
    );
    let inactif = definir(Some(id), "Sam", false).await.unwrap().preparateur;
    assert_eq!((inactif.actif, inactif.version), (false, 2));
    assert_eq!(depot.preparateurs(E).await.unwrap(), [inactif]);
    // Changement de nom seul : une version et un JET, sans l'ancien nom ni le nouveau.
    let renomme = definir(Some(id), "Samuel", false).await.unwrap();
    assert!(renomme.jet_seq.is_some());
    assert_eq!(renomme.preparateur.nom.as_deref(), Some("Samuel"));
    assert_eq!(renomme.preparateur.version, 3);
    assert!(depot.preparateurs("E02").await.unwrap().is_empty());

    // Un préparateur inactif ne prend plus de tâche.
    let t = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[]), ACTEUR, t0())
        .await
        .unwrap();
    let r = depot
        .changer_tache(
            E,
            &occurrence(&t, jour(4)),
            EtatTache::EnCours,
            Some(id),
            ACTEUR,
            t0(),
        )
        .await;
    assert!(matches!(r, Err(ErreurDepot::Preparation(_))), "{r:?}");

    // Le JET est inaltérable : il cite l'identifiant, jamais le prénom.
    let jets = jets(&depot, "preparation.preparateur").await;
    assert_eq!(jets.len(), 3);
    assert!(format!("{:?}", jets[2].details).contains("nom_modifie"));
    for ev in &jets {
        assert_eq!(ev.details["id"], ValeurCanonique::chaine(id));
        assert!(!format!("{:?}", ev.details).contains("Sam"));
    }
}

/// Nombre d'occurrences de `texte` dans toutes les colonnes du schéma `preparation` et dans les
/// canons de la chaîne serveur.
async fn occurrences(url: &str, texte: &str) -> i64 {
    let pool = sqlx::PgPool::connect(url).await.unwrap();
    let mut total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fiscal.enregistrement \
         WHERE strpos(convert_from(canon, 'UTF8'), $1) > 0",
    )
    .bind(texte)
    .fetch_one(&pool)
    .await
    .unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'preparation'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for t in tables {
        // Ligne entière en JSON : colonnes `auteur` et `acteur` comprises.
        total += sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM preparation.{t} x WHERE strpos(to_jsonb(x)::text, $1) > 0"
        )))
        .bind(texte)
        .fetch_one(&pool)
        .await
        .unwrap();
    }
    total
}

#[tokio::test]
async fn effacement_retire_le_prenom_partout() {
    let Some((depot, url, serveur)) = banc().await else {
        return;
    };
    let id = preparateur(&depot, &serveur, "Zéphyrin").await;
    let tache = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[]), ACTEUR, t0())
        .await
        .unwrap();
    let tache = occurrence(&tache, jour(4));
    depot
        .changer_tache(E, &tache, EtatTache::EnCours, Some(&id), ACTEUR, t0())
        .await
        .unwrap();
    depot
        .definir_preparateur(&serveur, E, Some(&id), "Zéphyrine", true, &auteur(), t0())
        .await
        .unwrap();
    // Un seul endroit avant l'effacement : la table effaçable.
    assert_eq!(occurrences(&url, "Zéphyrin").await, 1);

    let efface = depot
        .effacer_preparateur(&serveur, E, &id, &auteur(), t0())
        .await
        .unwrap();
    assert!(efface.jet_seq.is_some());
    let p = efface.preparateur;
    assert_eq!((p.nom.as_deref(), p.actif, p.version), (None, false, 3));
    assert_eq!(occurrences(&url, "Zéphyrin").await, 0);
    assert_eq!(depot.preparateurs(E).await.unwrap(), [p]);
    let jets = jets(&depot, "preparation.preparateur").await;
    assert_eq!(jets.len(), 3);
    assert!(format!("{:?}", jets[2].details).contains("EFFACEMENT"));

    // Déjà effacé : rien de plus. Il ne peut pas être renommé, ce qui relierait ses tâches à
    // quelqu'un ; inconnu ailleurs.
    let bis = depot
        .effacer_preparateur(&serveur, E, &id, &auteur(), t0())
        .await
        .unwrap();
    assert_eq!(bis.jet_seq, None);
    let r = depot
        .definir_preparateur(&serveur, E, Some(&id), "Zoé", true, &auteur(), t0())
        .await;
    assert!(matches!(r, Err(ErreurDepot::Preparation(_))), "{r:?}");
    let r = depot
        .effacer_preparateur(&serveur, "E02", &id, &auteur(), t0())
        .await;
    assert!(matches!(r, Err(ErreurDepot::Preparation(_))), "{r:?}");
    // Le prénom est de nouveau libre.
    preparateur(&depot, &serveur, "Zéphyrine").await;
}

#[tokio::test]
async fn effacement_garde_les_taches() {
    let Some((depot, _, serveur)) = banc().await else {
        return;
    };
    let id = preparateur(&depot, &serveur, "Sam").await;
    let t = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[1, 2]), ACTEUR, t0())
        .await
        .unwrap();
    let (finie, encours) = (occurrence(&t, jour(4)), occurrence(&t, jour(5)));
    for (tache, etat, qui) in [
        (&finie, EtatTache::EnCours, Some(id.as_str())),
        (&finie, EtatTache::Terminee, None),
        (&encours, EtatTache::EnCours, Some(id.as_str())),
    ] {
        depot
            .changer_tache(E, tache, etat, qui, ACTEUR, t0())
            .await
            .unwrap();
    }
    depot
        .effacer_preparateur(&serveur, E, &id, &auteur(), t0())
        .await
        .unwrap();
    for (j, etat) in [(4, EtatTache::Terminee), (5, EtatTache::EnCours)] {
        let lu = depot
            .taches_avance(E, jour(j))
            .await
            .unwrap()
            .remove(0)
            .etat;
        assert_eq!(lu.etat, etat);
        assert_eq!(lu.preparateur_id.as_deref(), Some(id.as_str()));
        assert_eq!(lu.preparateur, None);
    }
    // La tâche restée en cours se termine normalement.
    assert!(
        depot
            .changer_tache(E, &encours, EtatTache::Terminee, None, ACTEUR, t0())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn ajout_seul() {
    let Some((depot, url, serveur)) = banc().await else {
        return;
    };
    // Une ligne dans chaque table : un trigger de ligne ne se déclenche pas sur une table vide.
    let sam = preparateur(&depot, &serveur, "Sam").await;
    depot
        .definir_temps_preparation(
            &serveur,
            E,
            &ParametresPreparation::default(),
            &auteur(),
            t0(),
        )
        .await
        .unwrap();
    let id = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[]), ACTEUR, t0())
        .await
        .unwrap();
    depot
        .changer_tache(
            E,
            &occurrence(&id, jour(4)),
            EtatTache::EnCours,
            Some(&sam),
            ACTEUR,
            t0(),
        )
        .await
        .unwrap();
    depot
        .retirer_tache_avance(E, &id, jour(5), ACTEUR, t0())
        .await
        .unwrap();

    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'preparation' ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "preparateur",
            "preparateur_nom",
            "tache_avance",
            "tache_avance_retrait",
            "tache_etat",
            "temps"
        ]
    );
    for t in &tables {
        let lignes: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM preparation.{t}"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(lignes >= 1, "{t} vide");
        // Seuls les prénoms se modifient et s'effacent, ligne à ligne (RGPD).
        let effacable = t == "preparateur_nom";
        let mut interdits = vec![format!("TRUNCATE preparation.{t} CASCADE")];
        if !effacable {
            interdits.push(format!(
                "UPDATE preparation.{t} SET etablissement = etablissement"
            ));
            interdits.push(format!("DELETE FROM preparation.{t}"));
        }
        for ordre in interdits {
            let e = sqlx::query(sqlx::AssertSqlSafe(ordre.clone()))
                .execute(&pool)
                .await
                .expect_err(&ordre);
            assert!(e.to_string().contains("ajout seul"), "{ordre} : {e}");
        }
        // Droits du rôle applicatif : lecture et ajout seulement.
        for (droit, attendu) in [
            ("SELECT", true),
            ("INSERT", true),
            ("UPDATE", effacable),
            ("DELETE", effacable),
            ("TRUNCATE", false),
        ] {
            let a: bool = sqlx::query_scalar("SELECT has_table_privilege('caisse_app', $1, $2)")
                .bind(format!("preparation.{t}"))
                .bind(droit)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(a, attendu, "caisse_app {droit} {t}");
        }
    }
}

/// Demande d'un écran : valable pour l'état affiché, reconnue si elle est renvoyée.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn demande_d_ecran_renvoyee_ou_perimee() {
    let Some((depot, _, serveur)) = banc().await else {
        return;
    };
    let sam = preparateur(&depot, &serveur, "Sam").await;
    let lea = preparateur(&depot, &serveur, "Léa").await;
    let id = depot
        .ajouter_tache_avance(E, &avance("Pâtons", &[]), ACTEUR, t0())
        .await
        .unwrap();
    let tache = occurrence(&id, jour(4));
    let demande = |action, rang_vu, preparateur, acteur| DemandeTache {
        action,
        rang_vu,
        preparateur,
        acteur,
    };
    let faire = async |d: DemandeTache<'_>| depot.demander_tache(E, &tache, &d, t0()).await;
    let etat = |e| ActionTache::Etat(e);
    let prise = demande(etat(EtatTache::EnCours), 0, Some(&sam), "KDS:a");
    // Deux envois simultanés de la même demande : un seul événement, deux réussites.
    let (a, b) = tokio::join!(faire(prise), faire(prise));
    assert_eq!(a.unwrap().unwrap().rang, 1);
    assert_eq!(b.unwrap().unwrap().rang, 1);
    // Autre préparateur, ou autre écran : refus.
    for autre in [
        demande(etat(EtatTache::EnCours), 0, Some(&lea), "KDS:a"),
        demande(etat(EtatTache::EnCours), 0, Some(&sam), "KDS:b"),
    ] {
        assert!(matches!(
            faire(autre).await,
            Err(ErreurDepot::TacheIndisponible { .. })
        ));
    }
    // Réaffectation atomique, renvoyée sans effet.
    let vers_lea = demande(ActionTache::Reaffecter, 1, Some(&lea), "KDS:r");
    for _ in 0..2 {
        let lu = faire(vers_lea).await.unwrap().unwrap();
        assert_eq!((lu.rang, lu.etat), (3, EtatTache::EnCours));
        assert_eq!(lu.preparateur.as_deref(), Some("Léa"));
    }
    // L'écran de Sam affiche encore le rang 1 : il ne rend pas la tâche de Léa.
    let perimee = demande(etat(EtatTache::AFaire), 1, None, "KDS:a");
    assert!(matches!(
        faire(perimee).await,
        Err(ErreurDepot::TacheIndisponible { .. })
    ));
    // Terminée par deux écrans : le second constate le même résultat.
    for acteur in ["KDS:a", "KDS:b"] {
        let lu = faire(demande(etat(EtatTache::Terminee), 3, None, acteur))
            .await
            .unwrap()
            .unwrap();
        assert_eq!((lu.rang, lu.etat), (4, EtatTache::Terminee));
    }
}

#[tokio::test]
async fn tache_d_avance_renvoyee_sans_doublon() {
    let Some((depot, _, _)) = banc().await else {
        return;
    };
    let id = "0b6a8f5e-3a53-4c1e-9f0e-1f2a3b4c5d6e";
    let t = avance("Pâtons", &[3, 1, 3]);
    let ajouter = async |e, t: &NouvelleTacheAvance| {
        depot.enregistrer_tache_avance(e, id, t, ACTEUR, t0()).await
    };
    ajouter(E, &t).await.unwrap();
    ajouter(E, &t).await.unwrap();
    let definies = depot.taches_avance_definies(E, jour(10)).await.unwrap();
    assert_eq!(definies.len(), 1);
    assert_eq!(definies[0].tache_avance_id, id);
    assert_eq!(definies[0].definition, avance("Pâtons", &[1, 3]));
    assert!(ajouter(E, &avance("Sauce", &[1, 3])).await.is_err());
    // Retirée, ou passée et sans répétition : plus proposée.
    depot
        .retirer_tache_avance(E, id, jour(10), ACTEUR, t0())
        .await
        .unwrap();
    // Même échéance et même création que la première : l'identifiant, fixe, les départage.
    let sauce = "0b6a8f5e-3a53-4c1e-9f0e-1f2a3b4c5d6f";
    depot
        .enregistrer_tache_avance(E, sauce, &avance("Sauce", &[]), ACTEUR, t0())
        .await
        .unwrap();
    let noms = async |j| {
        depot
            .taches_avance_definies(E, jour(j))
            .await
            .unwrap()
            .into_iter()
            .map(|d| d.definition.libelle)
            .collect::<Vec<_>>()
    };
    assert_eq!(noms(4).await, ["Pâtons", "Sauce"]);
    assert!(noms(10).await.is_empty());
}
