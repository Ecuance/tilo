// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Le poste Tauri démarre **sur place** dans un dossier de poste enrôlé par `tilo-enrolement`
//! (outil MCP `poste_enroler`, simulateur) : même `tilo-poste.json`, mêmes clés
//! `cles-developpement/` (aucune régénération), même certificat mTLS et mêmes clés publiques du
//! serveur. C'est ce que permet `TILO_POSTE_REPERTOIRE` (développement) sans copier la base, une
//! copie fourcherait la chaîne fiscale (CLAUDE.md règle 8).
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use tilo_enrolement::{AutoriteEnrolement, DossierPoste, EtablissementFichier, PreparationPoste};
use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_poste::config::ConfigFichier;
use tilo_poste::service::{OptionsDemarrage, ServicePoste};

fn fichiers(dossier: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dossier)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn dossier_enrole_ouvert_sur_place() {
    let racine = tempfile::tempdir().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(racine.path()).unwrap();
    let pq_serveur = SignataireMlDsa87::generer().unwrap();
    let cl_serveur = SignataireEcdsaP384::generer().unwrap();
    let dossier = DossierPoste::nouveau(racine.path(), "P-PIZZ-P01");
    dossier
        .preparer(
            &autorite,
            &PreparationPoste {
                etab_id: "PIZZ".to_owned(),
                poste: "P01".to_owned(),
                libelle: "Caisse salle".to_owned(),
                etablissement: EtablissementFichier {
                    siren: "000000000".to_owned(),
                    siret: "00000000000000".to_owned(),
                    nom: "Pizzeria (démo)".to_owned(),
                    adresse: "1 rue du Test, 75000 Paris (adresse fictive)".to_owned(),
                },
                fuseau: "Europe/Paris".to_owned(),
                territoire: "METROPOLE".to_owned(),
                regime_defaut: "SUR_PLACE".to_owned(),
                mise_en_service: "2026-12-21".to_owned(),
                url_serveur: "https://127.0.0.1:8443".to_owned(),
                serveur_id: "SRV-PIZZ".to_owned(),
                spki_serveur_pq: pq_serveur.spki_der().to_vec(),
                spki_serveur_cl: cl_serveur.spki_der().to_vec(),
            },
        )
        .unwrap();
    let rep = dossier.repertoire.clone();

    // Même format : lu par le poste Tauri (deny_unknown_fields), et accepté comme répertoire
    // imposé de développement.
    let config = ConfigFichier::controler_repertoire_impose(&rep).unwrap();
    assert!(config.developpement);
    assert!(config.synchronisation.active);
    assert_eq!(config.synchronisation.serveur_id, "SRV-PIZZ");
    assert_eq!(config.source().unwrap().as_str(), "P-PIZZ-P01");
    assert!(!config.utilise_catalogue_developpement());

    let cles_avant = fichiers(&rep.join("cles-developpement"));
    let service = ServicePoste::demarrer(
        &rep,
        OptionsDemarrage {
            synchronisation: false,
            ..OptionsDemarrage::default()
        },
    );
    let vue = service.demarrage();
    assert!(vue.pret, "démarrage refusé : {:?}", vue.refus);
    let infos = vue.infos.unwrap();
    assert_eq!(infos.source, "P-PIZZ-P01");
    assert!(infos.developpement);
    assert!(infos.synchronisation.active);
    assert_eq!(
        infos.synchronisation.url_serveur.as_deref(),
        Some("https://127.0.0.1:8443")
    );
    assert_eq!(
        infos.synchronisation.erreur, None,
        "client mTLS construit depuis le dossier enrôlé"
    );
    service.arreter();

    // Clés de l'enrôlement réutilisées (aucune régénération), bases créées dans le dossier même.
    assert_eq!(fichiers(&rep.join("cles-developpement")), cles_avant);
    let contenu = fichiers(&rep);
    assert!(
        contenu.contains(&"fiscal-P-PIZZ-P01.db".to_owned()),
        "{contenu:?}"
    );
    assert!(
        contenu.contains(&"ecole-F-PIZZ-P01.db".to_owned()),
        "{contenu:?}"
    );
}

#[test]
fn repertoire_impose_sans_configuration_refuse() {
    let vide = tempfile::tempdir().unwrap();
    let e = ConfigFichier::controler_repertoire_impose(vide.path()).unwrap_err();
    assert_eq!(e.code(), "REPERTOIRE");
    assert!(
        !vide.path().join("tilo-poste.json").exists(),
        "aucune configuration créée à la volée"
    );
}

#[test]
fn repertoire_impose_d_exploitation_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let jour = tilo_fiscal::temps::DateMetier::nouvelle(2026, 12, 21).unwrap();
    let mut c = ConfigFichier::developpement(jour).unwrap();
    c.developpement = false;
    std::fs::write(
        dir.path().join("tilo-poste.json"),
        serde_json::to_vec_pretty(&c).unwrap(),
    )
    .unwrap();
    let e = ConfigFichier::controler_repertoire_impose(dir.path()).unwrap_err();
    assert_eq!(e.code(), "REPERTOIRE");
    assert!(e.to_string().contains("developpement = false"), "{e}");
}
