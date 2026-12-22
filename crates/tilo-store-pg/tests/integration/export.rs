// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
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

use crate::commun;

use commun::base_neuve;
use tilo_fiscal::export::document_ancre_sources;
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
        .importer_catalogue(&srv, &versions, &auteur_test(), &validateurs, maintenant)
        .await
        .unwrap();
    depot
        .publier_catalogue(&srv, "POSTE", maintenant, None, &auteur_test())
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
    std::fs::write(&ancre, document_ancre_sources(&sans_ancre.cles())).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(&dir).unwrap();
    fichiers.ancre = Some(ancre);
    let export = fichiers.lire().unwrap();
    let rapport = verifier_export(
        &export,
        &Options {
            tetes: sans_ancre.tetes_declarees(),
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

/// Vérifie un répertoire d'export par `tilo-verify`, avec l'ancre externe des clés lues.
fn verifier_repertoire(
    racine: &std::path::Path,
    dir: &std::path::Path,
) -> tilo_verify::rapport::Rapport {
    let sans_ancre = Fichiers::depuis_repertoire(dir).unwrap().lire().unwrap();
    let ancre = racine.join(format!(
        "ancre-{}.json",
        dir.file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&ancre, document_ancre_sources(&sans_ancre.cles())).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(dir).unwrap();
    fichiers.ancre = Some(ancre);
    verifier_export(
        &fichiers.lire().unwrap(),
        &Options {
            tetes: sans_ancre.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap()
}

// LEG-DATA-04, TECH-ACCES-01 : export de contrôle du serveur, attesté et vérifiable.
/// F-FIS-13, INA § 6.4.11 : chaque export est attesté par un enregistrement `EXPORT` et son miroir
/// JET (même transaction), avec l'auteur ; l'export N ne contient pas sa propre trace et vérifie
/// à 0 ; l'export N + 1 la contient et vérifie à 0 ; une altération de l'`EXPORT` est détectée.
/// La publication porte son auteur (`REFERENTIEL_PUBLIE`).
#[tokio::test]
async fn export_atteste_par_un_enregistrement_export_pg() {
    use tilo_fiscal::attestation_export::ExportCanonV1;
    use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
    use tilo_fiscal::jet::{CodeJet, EvenementJet};
    use tilo_fiscal::numerotation::TypeEnr;
    use tilo_fiscal::referentiel::PublicationJeu;
    use tilo_store_pg::export::DemandeExport;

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
    let t0 = Horodatage::depuis_rfc3339("2027-01-10T09:00:00.000Z").unwrap();
    let bo =
        AuteurAction::nouveau("gestion", "GESTIONNAIRE", OrigineAction::Backoffice, true).unwrap();
    let mcp =
        AuteurAction::nouveau("agent", "ADMIN", OrigineAction::Mcp("agent".into()), false).unwrap();
    depot
        .importer_catalogue(
            &srv,
            &versions,
            &bo,
            &["RESP-1".to_owned(), "RESP-2".to_owned()],
            t0,
        )
        .await
        .unwrap();
    let publication = depot
        .publier_catalogue(&srv, "POSTE", t0, None, &mcp)
        .await
        .unwrap();
    let ev = EvenementJet::depuis_canon(&publication.enregistrement.canon).unwrap();
    assert_eq!(
        PublicationJeu::depuis_evenement(&ev).unwrap().auteur,
        Some(mcp.clone())
    );
    assert_eq!(ev.operateur.as_ref().unwrap().nom_affiche, "MCP:agent");

    let racine = tempfile::tempdir().unwrap();
    let horloge = || Ok(Horodatage::depuis_rfc3339("2027-01-10T10:00:00.000Z").unwrap());
    // Export N (back-office).
    let dir1 = racine.path().join("export-1");
    let n1 = depot
        .exporter_et_attester(
            &srv,
            &dir1,
            &DemandeExport {
                nom: "export-1".to_owned(),
                finalite: "CONTROLE".to_owned(),
                auteur: bo.clone(),
            },
            horloge,
        )
        .await
        .unwrap();
    assert_eq!(n1.enregistrement.en_tete.type_enr, TypeEnr::EXPORT);
    let canon1 = ExportCanonV1::depuis_enregistrement(&n1.enregistrement).unwrap();
    assert_eq!(canon1.auteur, bo);
    assert_eq!(canon1.nb_enregistrements, versions.len() as u64 + 1);
    let manifeste1 = std::fs::read(dir1.join("manifeste.json")).unwrap();
    assert_eq!(
        canon1.manifeste_sha512,
        tilo_fiscal::hachage::sha512(&manifeste1)
    );
    let miroir = EvenementJet::depuis_canon(&n1.miroir.canon).unwrap();
    assert_eq!(miroir.code, CodeJet::Export);
    assert_eq!(miroir.details.get("auteur"), Some(&bo.en_valeur()));
    assert_eq!(
        n1.miroir.en_tete.seq.get(),
        n1.enregistrement.en_tete.seq.get() + 1
    );
    // L'export N ne contient pas sa propre trace et vérifie à 0.
    let contenu1 = std::fs::read_to_string(dir1.join("donnees/enregistrements.jsonl")).unwrap();
    assert!(!contenu1.contains(r#""type_enr":"EXPORT""#));
    let r1 = verifier_repertoire(racine.path(), &dir1);
    assert_eq!(r1.code_sortie(), 0, "{}", r1.en_texte());
    assert!(r1.manifeste_export.is_some());

    // Export N + 1 (MCP) : contient la trace de N, vérifie à 0.
    let dir2 = racine.path().join("export-2");
    let n2 = depot
        .exporter_et_attester(
            &srv,
            &dir2,
            &DemandeExport {
                nom: "export-2".to_owned(),
                finalite: "CONTROLE".to_owned(),
                auteur: mcp.clone(),
            },
            horloge,
        )
        .await
        .unwrap();
    assert_eq!(
        ExportCanonV1::depuis_enregistrement(&n2.enregistrement)
            .unwrap()
            .auteur,
        mcp
    );
    let contenu2 = std::fs::read_to_string(dir2.join("donnees/enregistrements.jsonl")).unwrap();
    assert!(contenu2.contains(r#""type_enr":"EXPORT""#));
    assert!(contenu2.contains(r#""nom":"export-1""#));
    let r2 = verifier_repertoire(racine.path(), &dir2);
    assert_eq!(r2.code_sortie(), 0, "{}", r2.en_texte());
    assert!(r2.controles_par_type.contains_key("EXPORT"));

    // Altération de l'enregistrement EXPORT dans une copie de l'export N + 1 : détectée.
    let dir3 = racine.path().join("export-3");
    std::fs::create_dir_all(dir3.join("donnees")).unwrap();
    for f in ["donnees/signatures.jsonl", "sources.json", "trousseau.json"] {
        std::fs::copy(dir2.join(f), dir3.join(f)).unwrap();
    }
    if dir2.join("referentiel").is_dir() {
        std::fs::create_dir_all(dir3.join("referentiel")).unwrap();
        std::fs::copy(
            dir2.join("referentiel/jeux.jsonl"),
            dir3.join("referentiel/jeux.jsonl"),
        )
        .unwrap();
    }
    let altere = contenu2.replace(r#""nom":"export-1""#, r#""nom":"export-X""#);
    assert_ne!(altere, contenu2);
    std::fs::write(dir3.join("donnees/enregistrements.jsonl"), altere).unwrap();
    let r3 = verifier_repertoire(racine.path(), &dir3);
    assert_eq!(r3.code_sortie(), 1, "{}", r3.en_texte());
    assert!(r3.en_texte().contains("EXPORT"), "{}", r3.en_texte());

    // Un fichier ajouté après coup, non couvert par le manifeste de l'export : détecté.
    std::fs::write(dir1.join("donnees/pieces-ajout.jsonl"), b"").unwrap();
    let r4 = verifier_repertoire(racine.path(), &dir1);
    assert_eq!(r4.code_sortie(), 1, "{}", r4.en_texte());
    assert!(r4.en_texte().contains("MANIFESTE_EXPORT_DIVERGENT"));
}

/// Auteur des écritures de test (LEG-INALT-02).
fn auteur_test() -> tilo_fiscal::auteur::AuteurAction {
    tilo_fiscal::auteur::AuteurAction::nouveau(
        "ADMIN-1",
        "ADMIN",
        tilo_fiscal::auteur::OrigineAction::Cli,
        false,
    )
    .unwrap()
}
