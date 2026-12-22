// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation et reporting fiscal en lecture seule (F-BO-01, F-BO-03, F-BO-07, F-FIS-04,
//! F-FIS-08, F-FIS-13, F-ADM-07) : JET filtrable, synchronisation des sources, archives, exports
//! de contrôle (JET compris) déclenchés depuis l'interface, accès selon les droits du référentiel
//! (REF § 9). Registre fiscal propre au processus, alimenté par la chaîne `SRV-A` (événements
//! d'archivage scellés par `tilo-store-pg`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod commun;

use std::path::PathBuf;
use std::sync::OnceLock;

use app::models::{Compte, ExportControle};
use laravel::testing::prelude::*;
use serde_json::Value;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg};

const NOM_ARCHIVE: &str = "tilo-archive-test.zip";

struct Banc {
    url: String,
    exports: PathBuf,
    cle_pq: PathBuf,
    cle_cl: PathBuf,
}

static BANC: OnceLock<Banc> = OnceLock::new();

/// Registre neuf (pid) : chaîne `SRV-A` enrôlée, demande puis échec d'archivage au JET.
fn banc() -> &'static Banc {
    BANC.get_or_init(|| {
        let admin =
            std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
        let nom = format!("tilo_backoffice_reporting_{}", std::process::id());
        let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
        let url = format!("{racine}/{nom}");
        let cible = url.clone();
        // Clés de la chaîne SRV-A, partagées avec l'application (exports attestés, F-FIS-13).
        let dossier = tempfile::tempdir().unwrap().keep();
        let cle_pq = dossier.join("mldsa87.pk8");
        let cle_cl = dossier.join("ecdsa-p384.pk8");
        tilo_tls::fichiers::creer_secret(
            &cle_pq,
            SignataireMlDsa87::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets(),
        )
        .unwrap();
        tilo_tls::fichiers::creer_secret(
            &cle_cl,
            SignataireEcdsaP384::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets(),
        )
        .unwrap();
        let (pq_lu, cl_lu) = (cle_pq.clone(), cle_cl.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
                let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                // Nom construit localement (pid) : aucune entrée externe.
                cluster.creer_base_neuve(&nom).await.unwrap();
                let depot = DepotPg::connecter(&cible).await.unwrap();
                depot.migrer().await.unwrap();
                drop(cluster);
                let srv_a = ChaineServeur::nouvelle(
                    SourceId::nouveau("SRV-A").unwrap(),
                    "Archivage",
                    Siren::nouveau("123456789").unwrap(),
                    SignataireMlDsa87::depuis_pkcs8(&std::fs::read(&pq_lu).unwrap()).unwrap(),
                    SignataireEcdsaP384::depuis_pkcs8(&std::fs::read(&cl_lu).unwrap()).unwrap(),
                    // Même version de livraison que l'application sous test (D-STO-18) :
                    // TECH-VERS-01, pas de changement de version non justifié.
                    tilo_version::version_livraison().unwrap(),
                )
                .unwrap();
                depot.enroler_serveur(&srv_a).await.unwrap();
                let t = |s: &str| Horodatage::depuis_rfc3339(s).unwrap();
                depot
                    .jet_archive(
                        &srv_a,
                        CodeJet::ArchiveDemandee,
                        t("2025-11-10T09:00:00.000Z"),
                        vec![("nom", ValeurCanonique::chaine(NOM_ARCHIVE))],
                    )
                    .await
                    .unwrap();
                depot
                    .jet_archive(
                        &srv_a,
                        CodeJet::ArchiveEchec,
                        t("2025-11-10T09:05:00.000Z"),
                        vec![
                            ("etape", ValeurCanonique::chaine("DEPOT")),
                            ("nom", ValeurCanonique::chaine(NOM_ARCHIVE)),
                            ("motif", ValeurCanonique::chaine("stockage indisponible")),
                        ],
                    )
                    .await
                    .unwrap();
            });
        })
        .join()
        .unwrap();
        Banc {
            url,
            exports: tempfile::tempdir().unwrap().keep(),
            cle_pq,
            cle_cl,
        }
    })
}

fn app_reporting() -> Application {
    let b = banc();
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", b.url.clone())
        .with_env(
            "TILO_EXPORTS_REPERTOIRE",
            b.exports.to_string_lossy().into_owned(),
        )
        .with_env("TILO_SERVEUR_SOURCE", "SRV-A".to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", b.cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
        .create()
}

/// Vérifie un répertoire d'export par `tilo-verify` (ancre externe des clés lues, têtes du
/// registre monotone exigées).
fn verifier_export(dir: &std::path::Path) -> tilo_verify::rapport::Rapport {
    use tilo_verify::lecture::Fichiers;
    let sans_ancre = Fichiers::depuis_repertoire(dir).unwrap().lire().unwrap();
    let ancre = dir.with_extension("ancre.json");
    std::fs::write(
        &ancre,
        tilo_fiscal::export::document_ancre_sources(&sans_ancre.cles()),
    )
    .unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(dir).unwrap();
    fichiers.ancre = Some(ancre);
    tilo_verify::verification::verifier_export(
        &fichiers.lire().unwrap(),
        &tilo_verify::verification::Options {
            tetes: sans_ancre.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap()
}

#[laravel::test(app = app_reporting)]
async fn le_journal_se_filtre_par_code_et_gravite(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/journal?code=ARCHIVE_ECHEC")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Journal/Index")
        .has_count("elements", 1)
        .equals("elements.0.code", "ARCHIVE_ECHEC")
        .equals("elements.0.gravite", "CRITIQUE")
        .equals("elements.0.source_id", "SRV-A")
        .equals("filtres.code", "ARCHIVE_ECHEC")
        .satisfies("codes", |c: Vec<String>| {
            c.contains(&"TROU_DETECTE".to_owned())
        });
    app.get("/journal?gravite=CRITIQUE")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("elements", |e: Vec<Value>| {
            !e.is_empty() && e.iter().all(|l| l["gravite"] == "CRITIQUE")
        });
    // Code inconnu du catalogue : liste vide, sans erreur.
    app.get("/journal?code=INCONNU")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("elements", 0)
        .equals("total", 0);
    // Sans filtre : pagination SQL, code décodé en Rust.
    app.get("/journal?source=SRV-A")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("total", |t: u64| t >= 2)
        .satisfies("elements", |e: Vec<Value>| {
            e.iter().any(|l| l["code"] == "ARCHIVE_DEMANDEE")
        });
    // Journées hors de la période des événements : rien.
    app.get("/journal?du=2026-01-01&au=2026-01-31")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("filtres.du", "2026-01-01")
        .equals("total", 0);
    Ok(())
}

#[laravel::test(app = app_reporting)]
async fn la_synchronisation_liste_les_sources_et_les_anomalies(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/synchronisation")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Synchronisation/Index")
        .equals("seuil_heures", 24)
        .has("anomalies")
        .satisfies("sources", |s: Vec<Value>| {
            s.iter().any(|l| {
                l["source_id"] == "SRV-A"
                    && l["statut"] == "SERVEUR"
                    && l["dernier_seq"].as_u64().unwrap_or(0) >= 2
            })
        });
    Ok(())
}

#[laravel::test(app = app_reporting)]
async fn les_archives_affichent_la_procedure(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/archives")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Archives/Index")
        .has_count("archives", 0)
        .has_count("evenements", 2)
        .equals("evenements.0.code", "ARCHIVE_ECHEC")
        .satisfies("evenements.0.resume_details", |d: String| {
            d.contains(NOM_ARCHIVE) && d.contains("stockage indisponible")
        });
    Ok(())
}

#[laravel::test(app = app_reporting)]
async fn les_listes_acceptent_les_filtres(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/tickets?du=2026-12-01&au=2026-12-31&source=P-E01-P01")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tickets/Index")
        .equals("filtres.du", "2026-12-01")
        .equals("filtres.source", "P-E01-P01")
        .equals("total", 0);
    app.get("/clotures?niveau=M&du=pas-une-date")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Clotures/Index")
        .equals("filtres.niveau", "M")
        .equals("filtres.du", Value::Null)
        .has("perpetuels");
    Ok(())
}

#[laravel::test(app = app_reporting)]
async fn un_lecteur_ne_peut_pas_exporter(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/exports")
        .acting_as(&compte)
        .await
        .assert_forbidden();
    app.post("/exports")
        .acting_as(&compte)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = app_reporting)]
async fn un_controleur_exporte_avec_le_jet_et_l_export_est_atteste(
    app: Application,
) -> laravel::Result<()> {
    let compte = Compte::factory().controleur().create().await?;
    // Droits partagés avec l'interface (REF § 9.2, rôle CTL).
    app.get("/")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.peut_gerer_catalogue", false)
        .satisfies("auth.droits", |d: Vec<String>| {
            d.contains(&"EXPORT_CONTROLE".to_owned()) && !d.contains(&"CATALOGUE_GERER".to_owned())
        });
    // Aucune écriture fiscale possible pour le contrôleur (F-SEC-05).
    app.post("/catalogue/publications")
        .acting_as(&compte)
        .await
        .assert_forbidden();
    app.get("/catalogue/import")
        .acting_as(&compte)
        .await
        .assert_forbidden();

    // Sans second facteur, aucun export : il écrit au registre (EXPORT et son miroir JET,
    // D-REF-06, ADR 0001 addendum 1).
    app.post("/exports")
        .acting_as(&compte)
        .await
        .assert_invalid(&["second_facteur"]);
    assert!(
        !ExportControle::query()
            .filter(ExportControle::compte_id.eq(compte.id))
            .exists()
            .await?
    );
    app.post("/exports")
        .acting_as(&compte)
        .with_session(commun::session_verifiee(&compte))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Exports/Index")
        .has_count("exports", 1)
        .equals("exports.0.finalite", "CONTROLE")
        .equals("exports.0.demandeur", compte.identifiant.as_str())
        .satisfies("exports.0.enregistrements", |n: i64| n >= 2)
        .satisfies("exports.0.fichiers", |f: Vec<String>| {
            f.contains(&"enregistrements".to_owned()) && f.contains(&"trousseau".to_owned())
        });
    let export = ExportControle::query()
        .filter(ExportControle::compte_id.eq(compte.id))
        .first()
        .await?
        .unwrap();
    let reponse = app
        .get(format!("/exports/{}/enregistrements", export.id))
        .acting_as(&compte)
        .await;
    reponse.assert_ok();
    reponse.assert_download(&format!("{}-enregistrements.jsonl", export.nom));
    // Le JET (événements d'archivage de SRV-A) figure dans l'export.
    let contenu = std::fs::read_to_string(
        banc()
            .exports
            .join(&export.nom)
            .join("donnees/enregistrements.jsonl"),
    )
    .unwrap();
    assert!(contenu.contains("SRV-A"));
    assert!(contenu.contains("ARCHIVE_ECHEC"));
    // Attestation (F-FIS-13) : enregistrement EXPORT de SRV-A, absent de l'export qu'il atteste ;
    // l'export N vérifie à 0.
    assert_eq!(export.export_source.as_deref(), Some("SRV-A"));
    let seq1 = export.export_seq.unwrap();
    assert!(!contenu.contains(r#""type_enr":"EXPORT""#));
    let dir1 = banc().exports.join(&export.nom);
    let r1 = verifier_export(&dir1);
    assert_eq!(r1.code_sortie(), 0, "{}", r1.en_texte());

    // Export N + 1, second facteur vérifié : il contient l'EXPORT de N et son miroir, avec
    // l'auteur (compte, rôle, BACKOFFICE, second facteur) ; vérification à 0.
    std::thread::sleep(std::time::Duration::from_millis(5));
    app.post("/exports")
        .acting_as(&compte)
        .with_session(commun::session_verifiee(&compte))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("exports", 2)
        .satisfies("exports.1.trace", |t: String| {
            t.starts_with("EXPORT SRV-A seq ")
        });
    let second = ExportControle::query()
        .filter(ExportControle::compte_id.eq(compte.id))
        .order_by(ExportControle::id.desc())
        .first()
        .await?
        .unwrap();
    assert!(second.export_seq.unwrap() > seq1);
    let dir2 = banc().exports.join(&second.nom);
    let contenu2 = std::fs::read_to_string(dir2.join("donnees/enregistrements.jsonl")).unwrap();
    let ligne_export = contenu2
        .lines()
        .find(|l| l.contains(r#""type_enr":"EXPORT""#))
        .unwrap();
    assert!(ligne_export.contains(&format!(r#""nom":"{}""#, export.nom)));
    assert!(ligne_export.contains(&format!(
        r#""auteur":{{"compte":"{}","origine":"BACKOFFICE","role":"CONTROLEUR","second_facteur":true}}"#,
        compte.identifiant
    )));
    assert!(contenu2.contains(r#""code":"EXPORT""#));
    let r2 = verifier_export(&dir2);
    assert_eq!(r2.code_sortie(), 0, "{}", r2.en_texte());
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let derniere = depot
        .tete(&SourceId::nouveau("SRV-A").unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        derniere.dernier_seq,
        u64::try_from(second.export_seq.unwrap()).unwrap() + 1
    );
    app.get(format!("/exports/{}/inconnu", export.id))
        .acting_as(&compte)
        .await
        .assert_not_found();
    app.get("/exports/999999/enregistrements")
        .acting_as(&compte)
        .await
        .assert_not_found();
    Ok(())
}

/// Le tableau de bord ne relit jamais dix ans de tickets : la période est refusée, et dite.
#[laravel::test(app = app_reporting)]
async fn une_periode_trop_longue_est_refusee(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/?du=2020-01-01&au=2030-01-01")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("tableau", Value::Null)
        .satisfies("refus", |r: String| r.contains("366"));
    app.get("/?du=2027-01-01&au=2027-12-31")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("refus", Value::Null)
        .has("tableau.jours");
    Ok(())
}
