// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Le poste Tauri démarre **sur place** dans un dossier de poste enrôlé par `tilo-enrolement`
//! (outil MCP `poste_enroler`, simulateur) : même `tilo-poste.json`, mêmes clés
//! `cles-developpement/` (aucune régénération), même certificat mTLS et mêmes clés publiques du
//! serveur. C'est ce que permet `TILO_POSTE_REPERTOIRE` (développement) sans copier la base, une
//! copie fourcherait la chaîne fiscale (CLAUDE.md règle 8).
#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::path::Path;

use tilo_enrolement::{
    AutoriteEnrolement, DernierZFichier, DossierPoste, EtablissementFichier, PreparationPoste,
    SourcePrecedenteFichier,
};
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

fn preparer(
    autorite: &AutoriteEnrolement,
    racine: &Path,
    poste: &str,
    source_precedente: Option<SourcePrecedenteFichier>,
) -> DossierPoste {
    let pq_serveur = SignataireMlDsa87::generer().unwrap();
    let cl_serveur = SignataireEcdsaP384::generer().unwrap();
    let dossier = DossierPoste::nouveau(racine, &format!("P-PIZZ-{poste}"));
    dossier
        .preparer(
            autorite,
            &PreparationPoste {
                etab_id: "PIZZ".to_owned(),
                poste: poste.to_owned(),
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
                source_precedente,
            },
        )
        .unwrap();
    dossier
}

fn precedente() -> SourcePrecedenteFichier {
    SourcePrecedenteFichier {
        source_id: "P-PIZZ-P01".to_owned(),
        seq: 3,
        hash: "ab".repeat(64),
        motif: "Disque détruit".to_owned(),
        responsable: "Mme Martin".to_owned(),
        dernier_z: Some(DernierZFichier {
            numero: 1,
            date: "2026-12-20".to_owned(),
            hash: "cd".repeat(64),
            perpetuel_ttc: 250,
            perpetuel_abs_ttc: 250,
            nb_tickets: 1,
        }),
    }
}

fn sans_reseau() -> OptionsDemarrage {
    OptionsDemarrage {
        synchronisation: false,
        ..OptionsDemarrage::default()
    }
}

fn poste(s: &ServicePoste, r: serde_json::Value) -> Result<(), String> {
    s.traiter_poste(serde_json::from_value(r).unwrap())
        .map(|_| ())
        .map_err(|e| format!("{} {}", e.code, e.message))
}

/// PST-04 : base perdue d'un poste synchronisé, dossier du successeur déposé à côté ; le poste
/// redémarre dessus avec les clés enrôlées, un client mTLS valide et ses propres réglages.
#[test]
fn successeur_enrole_installe_a_cote_de_l_ancien() {
    let racine = tempfile::tempdir().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(racine.path()).unwrap();
    let rep = preparer(&autorite, racine.path(), "P01", None).repertoire;
    ServicePoste::demarrer(&rep, sans_reseau()).arreter();
    let mut c = ConfigFichier::controler_repertoire_impose(&rep).unwrap();
    c.seuil_ecart = 777; // réglage propre à cette caisse
    c.ecrire(&rep).unwrap();
    std::fs::write(rep.join("fiscal-P-PIZZ-P01.db"), b"illisible").unwrap();
    let s = ServicePoste::demarrer(&rep, sans_reseau());
    assert!(!s.demarrage().successeur_local);
    let ouvrir = serde_json::json!({
        "type": "OUVRIR_SOURCE_SUCCESSEUR", "responsable_id": "RESP-1", "pin": "9876"
    });
    let e = poste(&s, ouvrir.clone()).unwrap_err();
    assert!(
        e.contains("INTERDIT") && e.contains("administration"),
        "{e}"
    );

    let prepare = preparer(&autorite, racine.path(), "P01B", Some(precedente())).repertoire;
    let depose = rep.join("P-PIZZ-P01B");
    std::fs::rename(&prepare, &depose).unwrap(); // chemins relatifs : dossier déplaçable
    assert!(s.demarrage().successeur_local);
    poste(&s, ouvrir).unwrap();
    let d = s.demarrage();
    assert!(d.pret, "{:?}", d.refus);
    let infos = d.infos.unwrap();
    assert_eq!(infos.source, "P-PIZZ-P01B");
    assert_eq!(infos.synchronisation.erreur, None);
    assert_eq!(infos.seuil_ecart, 777);
    s.arreter();
    for f in ["reel-P01B-ml-dsa-87.graine", "reel-P01B-ecdsa-p384.pk8"] {
        assert_eq!(
            std::fs::read(rep.join("cles-developpement").join(f)).unwrap(),
            std::fs::read(depose.join("cles-developpement").join(f)).unwrap()
        );
    }
    // Clés enrôlées perdues : refus, jamais de nouvelles clés que le serveur ne connaît pas.
    for f in ["reel-P01B-ml-dsa-87.graine", "reel-P01B-ecdsa-p384.pk8"] {
        std::fs::remove_file(rep.join("cles-developpement").join(f)).unwrap();
    }
    let s = ServicePoste::demarrer(&rep, sans_reseau());
    assert_eq!(s.demarrage().refus.unwrap().code, "CLES");
}

/// Machine neuve : le dossier du successeur s'ouvre directement ; ce qu'il remplace est inscrit
/// d'après le serveur.
#[test]
fn successeur_enrole_sur_une_machine_neuve() {
    let racine = tempfile::tempdir().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(racine.path()).unwrap();
    let rep = preparer(&autorite, racine.path(), "P01B", Some(precedente())).repertoire;
    let cles = fichiers(&rep.join("cles-developpement"));
    for _ in 0..2 {
        let s = ServicePoste::demarrer(&rep, sans_reseau());
        let d = s.demarrage();
        assert!(d.pret, "{:?}", d.refus);
        assert_eq!(d.sources_figees[0].source, "P-PIZZ-P01");
        assert_eq!(d.sources_figees[0].seq, 3);
        s.arreter();
    }
    assert_eq!(fichiers(&rep.join("cles-developpement")), cles);
}

#[test]
fn dossier_enrole_ouvert_sur_place() {
    let racine = tempfile::tempdir().unwrap();
    let autorite = AutoriteEnrolement::charger_ou_creer(racine.path()).unwrap();
    let dossier = preparer(&autorite, racine.path(), "P01", None);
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
