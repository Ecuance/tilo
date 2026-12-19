//! Export de contrôle du serveur sur PostgreSQL réel (archivage.md § 5, § 14 ; MS § 10.6) :
//! catalogue importé et publié par la chaîne `SRV-E01` (JET par version, `REFERENTIEL_PUBLIE`,
//! jeu publié), export par `DepotPg::exporter_controle`, vérification complète par `tilo-verify`
//! (code 0 avec l'ancre externe et la tête du registre monotone) ; un export n'écrase jamais un
//! export existant. Exigences : D-CAT-20, ADR 0002, CLAUDE.md règle 7.
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod commun;

use commun::base_neuve;
use tilo_fiscal::export::document_ancre;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::{ChaineServeur, ErreurDepot};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};

#[tokio::test]
async fn export_serveur_verifie_par_tilo_verify_pg() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&srv).await.unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let maintenant = Horodatage::depuis_rfc3339("2027-01-10T09:00:00.000Z").unwrap();
    let validateurs = vec!["RESP-1".to_owned(), "RESP-2".to_owned()];
    depot
        .importer_catalogue(&srv, &versions, "ADMIN-1", &validateurs, maintenant)
        .await
        .unwrap();
    depot
        .publier_catalogue(&srv, "POSTE", maintenant, None)
        .await
        .unwrap();

    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let resume = depot.exporter_controle(&dir).await.unwrap();
    assert_eq!(resume.sources, 1);
    assert_eq!(resume.enregistrements, versions.len() + 1);
    assert_eq!((resume.jeux, resume.cles), (1, 2));

    // Ancre externe : les key_id du trousseau, transmises hors de l'export.
    let sans_ancre = Fichiers::depuis_repertoire(&dir).unwrap().lire().unwrap();
    let ancre = racine.path().join("ancre.json");
    std::fs::write(&ancre, document_ancre(&sans_ancre.key_ids)).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(&dir).unwrap();
    fichiers.ancre = Some(ancre);
    let export = fichiers.lire().unwrap();
    let rapport = verifier_export(
        &export,
        &Options {
            tetes: Default::default(),
            exiger_tete: true,
        },
    )
    .unwrap();
    assert_eq!(rapport.code_sortie(), 0, "{}", rapport.en_texte());
    assert_eq!(rapport.nb_jeux, 1);

    // Un export existant n'est jamais écrasé.
    assert!(matches!(
        depot.exporter_controle(&dir).await,
        Err(ErreurDepot::Export(_))
    ));
}
