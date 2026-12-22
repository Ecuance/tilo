// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Tests d'intégration du binaire `tilo-verify` : chaîne intègre, puis chaque falsification
//! (octet modifié, enregistrement supprimé, signature retirée, troncature) et les erreurs de
//! lecture. Exigences : INV-INALT-01, INV-INALT-03, INV-INALT-10, LEG-SECU, CLAUDE.md règle 7.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod commun;

use commun::{JeuEssai, SourceEssai, ancre, chemin, codes, rapport_json, tilo_verify};

#[test]
fn chaine_integre_code_0_rapport_texte_et_json() {
    let jeu = JeuEssai::simple(3);
    let dir = jeu.ecrire();
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", &tete, &a, &f]);
    assert_eq!(s.code, 0, "{}\n{}", s.stdout, s.stderr);
    assert!(
        s.stdout.contains("Source P-E01-P03 (départ : genèse)"),
        "{}",
        s.stdout
    );
    assert!(s.stdout.contains("Enregistrements examinés : 5"));
    assert!(s.stdout.contains("Résultat : INTÈGRE"));
    assert!(s.stdout.contains("RÉSULTAT GLOBAL : CHAÎNES INTÈGRES"));

    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 0);
    assert_eq!(r["verdict"], "INTEGRE");
    assert_eq!(r["code_sortie"], 0);
    assert_eq!(r["controles_par_type"][commun::TYPE_ESSAI]["examines"], 3);
    assert_eq!(r["controles_par_type"]["JET"]["examines"], 2);
    assert_eq!(r["nb_anomalies"], 0);
    assert_eq!(r["sources"][0]["nb_enregistrements"], 5);
    assert_eq!(r["sources"][0]["tete"]["seq"], 5);
    assert_eq!(r["sources"][0]["tete"], r["sources"][0]["tete_attendue"]);

    // Sans ancre ni tête : intègre avec avertissements (code 3, archivage.md § 14.4).
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 3);
    assert_eq!(r["verdict"], "AVEC_AVERTISSEMENTS");
    assert_eq!(r["nb_anomalies"], 0);
}

#[test]
fn octet_modifie_detecte() {
    let mut jeu = JeuEssai::simple(3);
    // Tentative n° 2 (ligne 4) : montant 250 → 251 dans le canon.
    assert!(jeu.enregistrements[3].contains("\"montant\":250"));
    jeu.enregistrements[3] = jeu.enregistrements[3].replace("\"montant\":250", "\"montant\":251");
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 1, "{}", s.stdout);
    assert!(s.stdout.contains("ANOMALIES DÉTECTÉES"));
    assert!(s.stdout.contains("ligne 4"), "{}", s.stdout);
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"HASH_INCORRECT".to_owned()), "{c:?}");
    let a = &r["sources"][0]["anomalies"][0];
    assert_eq!(a["seq"], 4);
    assert_eq!(a["invariant"], "INV-INALT-01");
    assert_eq!(a["position"]["ligne"], 4);
}

#[test]
fn octet_modifie_dans_l_en_tete_detecte() {
    let mut jeu = JeuEssai::simple(2);
    // num_doc du ticket n° 1 : 1 → 2 (en-tête haché).
    let ligne = &jeu.enregistrements[2];
    assert!(ligne.contains("\"num_doc\":1,"));
    jeu.enregistrements[2] = ligne.replace("\"num_doc\":1,", "\"num_doc\":2,");
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"HASH_INCORRECT".to_owned()), "{c:?}");
    assert!(c.contains(&"NUM_DOC_NON_CONTIGU".to_owned()), "{c:?}");
}

#[test]
fn enregistrement_supprime_detecte() {
    let mut jeu = JeuEssai::simple(3);
    // Suppression du ticket seq 4 et de ses signatures.
    jeu.enregistrements.remove(3);
    jeu.signatures.retain(|l| !l.contains("\"seq\":4,"));
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"SEQUENCE_NON_CONTIGUE".to_owned()), "{c:?}");
    assert!(c.contains(&"CHAINAGE_ROMPU".to_owned()), "{c:?}");
    assert!(c.contains(&"NUM_DOC_NON_CONTIGU".to_owned()), "{c:?}");
}

#[test]
fn enregistrement_supprime_signatures_laissees_orphelines() {
    let mut jeu = JeuEssai::simple(3);
    jeu.enregistrements.remove(3);
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"SIGNATURE_ORPHELINE".to_owned()), "{c:?}");
    assert_eq!(r["anomalies_generales"].as_array().unwrap().len(), 2);
}

#[test]
fn signature_retiree_detectee() {
    let mut jeu = JeuEssai::simple(3);
    // Retrait de la signature ECDSA P-384 (alg_id 513) de seq 3 : double signature exigée.
    let avant = jeu.signatures.len();
    jeu.signatures
        .retain(|l| !(l.contains("\"seq\":3,") && l.contains("\"alg_id\":513,")));
    assert_eq!(jeu.signatures.len(), avant - 1);
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["SIGNATURE_MANQUANTE"]);
    assert_eq!(r["sources"][0]["anomalies"][0]["seq"], 3);
}

#[test]
fn signature_alteree_detectee() {
    let mut jeu = JeuEssai::simple(1);
    // Remplace la signature ML-DSA-87 de seq 3 par celle de seq 2 (valide, mais d'un autre hash).
    let pq = |seq: u64| {
        jeu.signatures
            .iter()
            .position(|l| l.contains(&format!("\"seq\":{seq},")) && l.contains("\"alg_id\":257,"))
            .unwrap()
    };
    let (i2, i3) = (pq(2), pq(3));
    let valeur = |l: &str| l.split("\"valeur\":").nth(1).unwrap().to_owned();
    let v2 = valeur(&jeu.signatures[i2]);
    let v3 = valeur(&jeu.signatures[i3]);
    jeu.signatures[i3] = jeu.signatures[i3].replace(&v3, &v2);
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"SIGNATURE_INVALIDE".to_owned()), "{c:?}");
    assert!(c.contains(&"SIGNATURE_MANQUANTE".to_owned()), "{c:?}");
}

#[test]
fn troncature_detectee_seulement_avec_tete_attendue() {
    let mut jeu = JeuEssai::simple(3);
    let tete = jeu.sources[0].tete_cli();
    // Suppression du dernier enregistrement (seq 5) et de ses signatures.
    jeu.enregistrements.pop();
    jeu.signatures.retain(|l| !l.contains("\"seq\":5,"));
    let dir = jeu.ecrire();

    // Sans tête attendue : la chaîne tronquée paraît intègre, avec un avertissement (code 3).
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 3, "{}", s.stdout);
    assert!(
        s.stdout
            .contains("troncature de fin de chaîne ne peut pas être détectée")
    );

    // Avec --tete : troncature détectée.
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["TETE_INATTENDUE"]);
    let a = &r["sources"][0]["anomalies"][0];
    assert_eq!(a["invariant"], "INV-INALT-10");
    assert_eq!(a["index"], 4);
    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", &tete]);
    assert!(s.stdout.contains("fin de chaîne"), "{}", s.stdout);

    // Tête déclarée dans sources.json : même résultat.
    let dir2 = jeu.ecrire();
    let complet = JeuEssai {
        sources: jeu.sources,
        enregistrements: Vec::new(),
        signatures: Vec::new(),
    };
    std::fs::write(dir2.path().join("sources.json"), complet.sources_json(true)).unwrap();
    let (code, r) = rapport_json(dir2.path(), &[]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["TETE_INATTENDUE"]);
}

#[test]
fn exiger_tete_sans_tete_est_une_entree_incomplete() {
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path()), "--exiger-tete"]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("--exiger-tete"), "{}", s.stderr);
    // La tête déclarée par l'export lui-même ne prouve pas qu'il est complet (INV-INALT-10).
    let dir = jeu.ecrire_avec(true);
    let [a, f] = ancre(dir.path());
    let export = chemin(dir.path());
    let s = tilo_verify(&["export", &export, "--exiger-tete", &a, &f]);
    assert_eq!(s.code, 2, "{}", s.stdout);
    let tete = jeu.sources[0].tete_cli();
    let s = tilo_verify(&["export", &export, "--exiger-tete", "--tete", &tete, &a, &f]);
    assert_eq!(s.code, 0, "{}", s.stdout);
}

#[test]
fn plusieurs_sources_entrelacees() {
    let jeu = JeuEssai::depuis(
        vec![
            SourceEssai::nouvelle("P-E01-P03", 2),
            SourceEssai::nouvelle("P-E01-P04", 3),
        ],
        true,
    );
    let dir = jeu.ecrire_avec(true);
    let [a, f] = ancre(dir.path());
    let (t3, t4) = (jeu.sources[0].tete_cli(), jeu.sources[1].tete_cli());
    let (code, r) = rapport_json(
        dir.path(),
        &["--exiger-tete", "--tete", &t3, "--tete", &t4, &a, &f],
    );
    assert_eq!(code, 0, "{r:#}");
    assert_eq!(r["sources"].as_array().unwrap().len(), 2);
    assert_eq!(r["sources"][1]["source_id"], "P-E01-P04");
    assert_eq!(r["sources"][1]["nb_enregistrements"], 5);
}

#[test]
fn reordonnancement_detecte() {
    let mut jeu = JeuEssai::simple(3);
    jeu.enregistrements.swap(2, 3);
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    assert!(codes(&r).contains(&"SEQUENCE_NON_CONTIGUE".to_owned()));
}

#[test]
fn cle_d_une_autre_source_refusee() {
    // Les signatures de P-E01-P04 sont présentées pour P-E01-P03 : clés restreintes à leur source.
    let a = SourceEssai::nouvelle("P-E01-P03", 1);
    let b = SourceEssai::nouvelle("P-E01-P04", 1);
    let jeu = JeuEssai::depuis(vec![a, b], false);
    // Signatures de B conservées, et réétiquetées pour A à la place des siennes.
    let sig_b: Vec<String> = jeu
        .signatures
        .iter()
        .filter(|l| l.contains("P-E01-P04"))
        .cloned()
        .collect();
    let mut signatures = sig_b.clone();
    signatures.extend(sig_b.iter().map(|l| l.replace("P-E01-P04", "P-E01-P03")));
    let jeu2 = JeuEssai {
        sources: jeu.sources,
        enregistrements: jeu.enregistrements,
        signatures,
    };
    let dir = jeu2.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    let c = codes(&r);
    assert!(c.contains(&"CLE_NON_AUTORISEE".to_owned()), "{c:?}");
}

#[test]
fn erreurs_de_lecture_codes_1_2_4_64() {
    // Répertoire inexistant.
    let s = tilo_verify(&["export", "repertoire-inexistant-tilo"]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("erreur"), "{}", s.stderr);

    // Ligne de données mal formée : corruption (code 1).
    let mut jeu = JeuEssai::simple(1);
    jeu.enregistrements[1] = "{pas du json".to_owned();
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 1);
    assert!(s.stderr.contains("ligne 2"), "{}", s.stderr);

    // Trousseau absent.
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    std::fs::remove_file(dir.path().join("trousseau.json")).unwrap();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("trousseau"), "{}", s.stderr);

    // Tête mal formée : erreur d'utilisation (code 64).
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", "P-E01-P03=x"]);
    assert_eq!(s.code, 64);

    // Argument inconnu (clap) : code 64.
    let s = tilo_verify(&["export", "--option-inconnue"]);
    assert_eq!(s.code, 64);

    // Format non pris en charge (version future) : code 4.
    let sources = std::fs::read_to_string(dir.path().join("sources.json")).unwrap();
    std::fs::write(
        dir.path().join("sources.json"),
        sources.replace("TILO-VERIFY-SOURCES/1", "TILO-VERIFY-SOURCES/2"),
    )
    .unwrap();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 4, "{}", s.stderr);

    // Source déclarée sans aucun enregistrement : incomplet (code 2).
    let deux = JeuEssai::depuis(
        vec![
            SourceEssai::nouvelle("P-E01-P03", 1),
            SourceEssai::nouvelle("P-E01-P04", 1),
        ],
        false,
    );
    let mut seule = JeuEssai::depuis(deux.sources, false);
    seule.enregistrements.retain(|l| !l.contains("P-E01-P04"));
    seule.signatures.retain(|l| !l.contains("P-E01-P04"));
    let dir = seule.ecrire();
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &[&a, &f]);
    assert_eq!(code, 2, "{r:#}");
    assert_eq!(r["verdict"], "INCOMPLET");
    assert_eq!(codes(&r), ["SOURCE_SANS_ENREGISTREMENT"]);
}

#[test]
fn fichiers_explicites_sans_repertoire() {
    let jeu = JeuEssai::simple(2);
    let dir = jeu.ecrire();
    let p = |r: &str| chemin(&dir.path().join(r));
    let s = tilo_verify(&[
        "export",
        "--enregistrements",
        &p("donnees/enregistrements.jsonl"),
        "--signatures",
        &p("donnees/signatures.jsonl"),
        "--trousseau",
        &p("trousseau.json"),
        "--sources",
        &p("sources.json"),
        "--ancre",
        &p(commun::ANCRE),
    ]);
    // Sans tête attendue : avertissement (code 3).
    assert_eq!(s.code, 3, "{}\n{}", s.stdout, s.stderr);
}

#[test]
fn genese_declaree_incoherente_detectee() {
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    let sources = std::fs::read_to_string(dir.path().join("sources.json")).unwrap();
    let g = jeu.sources[0].genese.en_hex();
    // Premier chiffre hexadécimal forcé à une autre valeur : « 0 » fixe laissait la genèse
    // intacte une fois sur 16 (genèse aléatoire commençant déjà par 0), test instable.
    let premier = if g.starts_with('0') { "1" } else { "0" };
    let fausse = format!("{premier}{}", &g[1..]);
    std::fs::write(
        dir.path().join("sources.json"),
        sources.replacen(&g, &fausse, 1),
    )
    .unwrap();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["GENESE_INCOHERENTE"]);
}

#[test]
fn politique_supplementaire_et_politique_inconnue() {
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    // Sans les politiques intégrées, POL-FR-2027-1 est inconnue : anomalie.
    std::fs::create_dir_all(dir.path().join("politiques")).unwrap();
    std::fs::write(
        dir.path().join("politiques/POL-TEST-9.json"),
        "{\"algs_acceptes\":[257,513],\"algs_obligatoires\":[257,513],\"canon_versions\":[1],\"ecole\":false,\"format\":\"TILO-VERIFY-POLITIQUE/1\",\"hash_algs\":[1],\"id\":\"POL-TEST-9\",\"rang\":2,\"tolerance_horloge_ms\":1000}\n",
    )
    .unwrap();
    let (code, r) = rapport_json(dir.path(), &["--sans-politiques-integrees"]);
    assert_eq!(code, 1);
    assert!(codes(&r).contains(&"POLITIQUE_INCONNUE".to_owned()));
    assert_eq!(r["politiques"], serde_json::json!(["POL-TEST-9"]));

    // Politique « classique seul » refusée à la lecture (ADR 0001) : code 2.
    std::fs::write(
        dir.path().join("politiques/POL-TEST-9.json"),
        "{\"algs_acceptes\":[513],\"algs_obligatoires\":[513],\"canon_versions\":[1],\"ecole\":false,\"format\":\"TILO-VERIFY-POLITIQUE/1\",\"hash_algs\":[1],\"id\":\"POL-TEST-9\",\"rang\":2,\"tolerance_horloge_ms\":1000}\n",
    )
    .unwrap();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 2, "{}", s.stderr);
}

#[test]
fn ancre_externe_refuse_une_cle_substituee() {
    // Le trousseau de l'export est cohérent avec ses signatures, mais une clé n'est pas celle
    // connue hors export : la substitution est détectée grâce à l'ancre (archivage.md § 14.1).
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire_avec(true);
    let autre = JeuEssai::simple(1);
    std::fs::write(dir.path().join("ancre-autre.json"), autre.ancre_json()).unwrap();
    let f = chemin(&dir.path().join("ancre-autre.json"));
    let (code, r) = rapport_json(dir.path(), &["--ancre", &f]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["CLE_HORS_ANCRE", "CLE_HORS_ANCRE"]);
}

/// INV-INALT-09, TECH-HORO-01 : un enregistrement (de n'importe quel type, pas seulement JET)
/// daté avant le précédent au-delà de la tolérance de la politique (120 s) est signalé
/// `HORODATAGE_RECULE` ; un recul dans la tolérance ne l'est pas.
#[test]
fn horodatage_recule_detecte_sur_tous_les_types() {
    let t = commun::T0 + 10_000;
    let jeu = JeuEssai::depuis(
        vec![SourceEssai::horodatee(
            "P-E01-P03",
            &[t, t + 60_000, t, t + 120_000, t + 120_000 - 3_600_000],
        )],
        false,
    );
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &[]);
    assert_eq!(code, 1, "{r:#}");
    let anomalies: Vec<&serde_json::Value> = r["sources"][0]["anomalies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["code"] == "HORODATAGE_RECULE")
        .collect();
    assert_eq!(anomalies.len(), 1, "{r:#}");
    assert_eq!(anomalies[0]["seq"], 7);
    assert_eq!(anomalies[0]["invariant"], "INV-INALT-09");
    assert_eq!(anomalies[0]["type_enr"], commun::TYPE_ESSAI);

    // Recul d'une minute seulement : toléré, chaîne intègre.
    let jeu = JeuEssai::depuis(
        vec![SourceEssai::horodatee("P-E01-P03", &[t, t + 60_000, t])],
        false,
    );
    let dir = jeu.ecrire();
    let (_, r) = rapport_json(dir.path(), &[]);
    assert_eq!(r["nb_anomalies"], 0, "{r:#}");
}

// TECH-STO-04 : retour arrière détecté par l'ancrage externe.
/// F-FIS-15 : une troncature de la queue de chaîne est détectée par comparaison à l'ancrage
/// externe, même sans tête attendue déclarée.
#[test]
fn troncature_detectee_par_l_ancrage_externe() {
    use tilo_fiscal::ancrage::{Ancrage, TeteAncree};
    let mut jeu = JeuEssai::simple(3);
    let d = jeu.sources[0].chaine.last().unwrap().clone();
    let ancrage = Ancrage::nouveau(
        tilo_fiscal::temps::Horodatage::depuis_ms_unix(1_798_000_000_000).unwrap(),
        vec![TeteAncree {
            source_id: d.en_tete.source_id.clone(),
            seq: d.en_tete.seq,
            hash: d.hash,
        }],
    )
    .unwrap();
    let hors = tempfile::tempdir().unwrap();
    let fichier_ancrage = hors.path().join("ancrage.txt");
    std::fs::write(&fichier_ancrage, ancrage.en_texte()).unwrap();
    let opt = ["--ancrage", &chemin(&fichier_ancrage)];

    // Chaîne intègre : l'ancrage concorde (code 3 : pas de jeton .tsr, avertissement).
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &opt);
    assert_eq!(code, 3, "{r}");
    assert!(codes(&r).is_empty());

    // Dernier enregistrement supprimé : ANCRAGE_TRONCATURE.
    jeu.enregistrements.pop();
    jeu.signatures.retain(|l| !l.contains("\"seq\":5,"));
    let dir = jeu.ecrire();
    let (code, r) = rapport_json(dir.path(), &opt);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["ANCRAGE_TRONCATURE"]);

    // Ancrage altéré : illisible (non canonique).
    std::fs::write(&fichier_ancrage, ancrage.en_texte() + " ").unwrap();
    let (code, r) = rapport_json(dir.path(), &opt);
    assert_eq!(code, 1);
    assert!(codes(&r).contains(&"ANCRAGE_ILLISIBLE".to_owned()));
}

fn avertissements(r: &serde_json::Value) -> String {
    r["avertissements"].to_string()
}

/// INV-INALT-10 : un export tronqué dont `sources.json` déclare la tête tronquée n'est jamais
/// conforme sans réserve.
#[test]
fn tete_declaree_par_l_export_tronque_signalee() {
    let mut jeu = JeuEssai::simple(3);
    let vraie_tete = jeu.sources[0].tete_cli();
    jeu.enregistrements.pop();
    jeu.signatures.retain(|l| !l.contains("\"seq\":5,"));
    jeu.sources[0].chaine.pop();
    let dir = jeu.ecrire_avec(true);
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &[&a, &f]);
    assert_eq!(code, 3, "{r:#}");
    assert!(
        avertissements(&r).contains("déclarée par l'export"),
        "{r:#}"
    );
    let (code, r) = rapport_json(dir.path(), &["--tete", &vraie_tete, &a, &f]);
    assert_eq!(code, 1);
    assert_eq!(codes(&r), ["TETE_INATTENDUE"]);
}

/// F-FIS-13 : un export du serveur sans `manifeste.json` est signalé (manifeste retiré ?).
#[test]
fn manifeste_absent_signale() {
    let jeu = JeuEssai::depuis(vec![SourceEssai::nouvelle("SRV-E01", 0)], false);
    let dir = jeu.ecrire();
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let (_, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert!(avertissements(&r).contains("manifeste.json"), "{r:#}");
    commun::ecrire_manifeste(dir.path());
    let (_, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert!(!avertissements(&r).contains("manifeste.json"), "{r:#}");
}

/// Une reprise déclarée par l'export masque le début de la chaîne : signalée.
#[test]
fn reprise_declaree_par_l_export_signalee() {
    let mut jeu = JeuEssai::simple(3);
    let chaine = &jeu.sources[0].chaine;
    let (c2, c3) = (chaine[1].clone(), chaine[2].clone());
    // Le début (seq 1 et 2) est retiré ; reprise juste après seq 2.
    jeu.enregistrements.drain(..2);
    jeu.signatures
        .retain(|l| !l.contains("\"seq\":1,") && !l.contains("\"seq\":2,"));
    let dir = jeu.ecrire();
    let sources = std::fs::read_to_string(dir.path().join("sources.json")).unwrap();
    let reprise = format!(
        ",\"reprise\":{{\"hash\":\"{}\",\"par_type\":{{}},\"rang_politique\":1,\"seq\":2}}}}]}}",
        c2.hash.en_hex()
    );
    std::fs::write(
        dir.path().join("sources.json"),
        sources.trim_end().strip_suffix("}]}").unwrap().to_owned() + &reprise,
    )
    .unwrap();
    assert_eq!(c3.en_tete.prev_hash, c2.hash);
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 3, "{r:#}");
    assert!(avertissements(&r).contains("reprise"), "{r:#}");
}

/// AR § 14.1 : la clé d'un poste présentée comme celle d'un autre est détectée par une ancre qui
/// lie chaque clé à sa source ; une ancre sans source est encore lue, avec une réserve.
#[test]
fn cle_attribuee_a_une_autre_source() {
    let vrai = JeuEssai::depuis(
        vec![
            SourceEssai::nouvelle("P-E01-P03", 1),
            SourceEssai::nouvelle("P-E01-P04", 1),
        ],
        false,
    );
    let (v2, v1) = (vrai.ancre_json(), vrai.ancre_v1_json());
    // Le détenteur des clés de P04 fabrique une chaîne P03 et les étiquette P03.
    let p04 = vrai.sources.into_iter().nth(1).unwrap();
    let jeu = JeuEssai::depuis(vec![SourceEssai::usurpee("P-E01-P03", p04)], false);
    let dir = jeu.ecrire();
    let tete = jeu.sources[0].tete_cli();
    let ancre = dir.path().join("ancre-remise.json");

    std::fs::write(&ancre, v2).unwrap();
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, "--ancre", &chemin(&ancre)]);
    assert_eq!(code, 1, "{r:#}");
    assert_eq!(
        codes(&r),
        [
            // L'ancre cite aussi P04, qui n'est pas dans cet export.
            "SOURCE_CITEE_ABSENTE",
            "CLE_SOURCE_DIVERGENTE",
            "CLE_SOURCE_DIVERGENTE"
        ]
    );

    std::fs::write(&ancre, v1).unwrap();
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, "--ancre", &chemin(&ancre)]);
    assert_eq!(code, 3, "{r:#}");
    assert!(avertissements(&r).contains("TILO-VERIFY-ANCRE/1"), "{r:#}");
}

/// Jeton RFC 3161 fabriqué sans certificat ni signature valable, pour l'empreinte donnée.
fn jeton_forge(empreinte: &[u8]) -> Vec<u8> {
    use cms::cert::IssuerAndSerialNumber;
    use cms::content_info::{CmsVersion, ContentInfo};
    use cms::signed_data::{
        EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
    };
    use der::asn1::{Int, OctetString, SetOfVec};
    use der::{Any, Encode};
    use tilo_verify::horodatage as h;
    use x509_cert::attr::Attribute;
    use x509_cert::spki::AlgorithmIdentifier;

    let alg = |oid| AlgorithmIdentifier {
        oid,
        parameters: None,
    };
    let octets = |o: &[u8]| OctetString::new(o.to_vec()).unwrap();
    // TSTInfo minimal encodé à la main (RFC 3161 § 2.4.2) : version, politique, empreinte, série,
    // date.
    let empreinte = x509_tsp::MessageImprint {
        hash_algorithm: alg(h::OID_SHA512),
        hashed_message: octets(empreinte),
    };
    let mut corps = vec![0x02, 0x01, 0x01, 0x06, 0x03, 0x2a, 0x03, 0x04];
    corps.extend(empreinte.to_der().unwrap());
    corps.extend(Int::new(&[7]).unwrap().to_der().unwrap());
    corps.extend([0x18, 15]);
    corps.extend(b"20270115104207Z");
    let mut tst = vec![0x30, u8::try_from(corps.len()).unwrap()];
    tst.extend(corps);
    let condensat = tilo_fiscal::hachage::sha512(&tst);
    let attribut = |oid, valeur: Any| Attribute {
        oid,
        values: SetOfVec::try_from(vec![valeur]).unwrap(),
    };
    let signataire = SignerInfo {
        version: CmsVersion::V1,
        sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
            issuer: Default::default(),
            serial_number: x509_cert::serial_number::SerialNumber::new(&[1]).unwrap(),
        }),
        digest_alg: alg(h::OID_SHA512),
        signed_attrs: Some(
            SetOfVec::try_from(vec![
                attribut(
                    h::OID_ATTR_CONTENT_TYPE,
                    Any::encode_from(&h::OID_CT_TSTINFO).unwrap(),
                ),
                attribut(
                    h::OID_ATTR_MESSAGE_DIGEST,
                    Any::encode_from(&octets(condensat.octets())).unwrap(),
                ),
            ])
            .unwrap(),
        ),
        signature_algorithm: alg(h::OID_ECDSA_SHA512),
        signature: octets(&[0; 64]),
        unsigned_attrs: None,
    };
    let sd = SignedData {
        version: CmsVersion::V3,
        digest_algorithms: SetOfVec::try_from(vec![alg(h::OID_SHA512)]).unwrap(),
        encap_content_info: EncapsulatedContentInfo {
            econtent_type: h::OID_CT_TSTINFO,
            econtent: Some(Any::encode_from(&octets(&tst)).unwrap()),
        },
        certificates: None,
        crls: None,
        signer_infos: SignerInfos(SetOfVec::try_from(vec![signataire]).unwrap()),
    };
    ContentInfo {
        content_type: h::OID_SIGNED_DATA,
        content: Any::encode_from(&sd).unwrap(),
    }
    .to_der()
    .unwrap()
}

/// F-FIS-15, AR § 9.4 : un jeton d'ancrage dont la signature n'est pas vérifiée n'est jamais
/// présenté comme valide ; avec des certificats de TSA reconnus, il est refusé.
#[test]
fn jeton_d_ancrage_forge_jamais_valide() {
    use tilo_fiscal::ancrage::{Ancrage, TeteAncree};
    let jeu = JeuEssai::simple(1);
    let d = jeu.sources[0].chaine.last().unwrap().clone();
    let ancrage = Ancrage::nouveau(
        tilo_fiscal::temps::Horodatage::depuis_ms_unix(1_800_100_000_000).unwrap(),
        vec![TeteAncree {
            source_id: d.en_tete.source_id.clone(),
            seq: d.en_tete.seq,
            hash: d.hash,
        }],
    )
    .unwrap();
    let hors = tempfile::tempdir().unwrap();
    let fichier = hors.path().join("ancrage.txt");
    std::fs::write(&fichier, ancrage.en_texte()).unwrap();
    std::fs::write(
        hors.path().join("ancrage.txt.tsr"),
        jeton_forge(ancrage.empreinte().octets()),
    )
    .unwrap();
    let dir = jeu.ecrire();
    let f = chemin(&fichier);
    let (code, r) = rapport_json(dir.path(), &["--ancrage", &f]);
    assert_eq!(code, 3, "{r:#}");
    let a = avertissements(&r);
    assert!(!a.contains("valide)"), "{a}");
    assert!(a.contains("signature de la TSA non vérifiée"), "{a}");
    assert!(a.contains("origine du jeton non établie"), "{a}");

    let reconnu = "ab".repeat(64);
    let (code, r) = rapport_json(dir.path(), &["--ancrage", &f, "--tsa-certificat", &reconnu]);
    // Sans certificat dans le jeton, l'origine reste non établie : jamais 0.
    assert_eq!(code, 3, "{r:#}");
    let a = avertissements(&r);
    assert!(a.contains("certificat de la TSA absent du jeton"), "{a}");
    assert!(
        !r.to_string().contains("certificat de la TSA reconnu"),
        "{r:#}"
    );
}

/// MS § 3.4 : un type d'enregistrement hors du catalogue n'est jamais déclaré intègre.
#[test]
fn type_inconnu_signale() {
    let mut s = SourceEssai::nouvelle("P-E01-P03", 1);
    s.ajouter("ESSAI", br#"{"montant":9900,"t":"ESSAI","v":1}"#.to_vec());
    let jeu = JeuEssai::depuis(vec![s], false);
    let dir = jeu.ecrire();
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 2, "{r:#}");
    assert_eq!(codes(&r), ["TYPE_INCONNU"]);
    assert_eq!(r["controles_par_type"]["ESSAI"]["anomalies"], 1);
}

/// D-FAC-01 : le contenu des factures n'est pas contrôlé, et le rapport le dit.
#[test]
fn facture_contenu_non_controle_dit() {
    let mut s = SourceEssai::nouvelle("SRV-E01", 0);
    s.ajouter("FACTURE", br#"{"t":"FACTURE","v":1}"#.to_vec());
    s.ajouter("FACTURE", br#"{"n":2,"t":"FACTURE","v":1}"#.to_vec());
    let jeu = JeuEssai::depuis(vec![s], false);
    let dir = jeu.ecrire();
    commun::ecrire_manifeste(dir.path());
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 3, "{r:#}");
    assert!(codes(&r).is_empty());
    let av = r["avertissements"].as_array().unwrap();
    assert_eq!(av.len(), 1, "{r:#}");
    assert!(avertissements(&r).contains("2 enregistrement(s) FACTURE"));
}

/// Export de `reste` seul ; `ancre` cite aussi les sources retirées.
fn sans_les_autres(reste: SourceEssai, ancre: &str) -> (tempfile::TempDir, String) {
    let jeu = JeuEssai::depuis(vec![reste], false);
    let dir = jeu.ecrire();
    std::fs::write(dir.path().join(commun::ANCRE), ancre).unwrap();
    let tete = jeu.sources[0].tete_cli();
    (dir, tete)
}

/// INV-INALT-10 : une source entière retirée de l'export, mais citée par l'ancre de confiance
/// externe, rend l'export incomplet ; un périmètre partiel **déclaré** la ramène à un avertissement.
#[test]
fn source_retiree_citee_par_l_ancre() {
    let mut jeu = JeuEssai::depuis(
        vec![
            SourceEssai::nouvelle("P-E01-P03", 1),
            SourceEssai::nouvelle("P-E01-P04", 3),
        ],
        false,
    );
    let ancre_2 = jeu.ancre_json();
    jeu.sources.pop();
    let (dir, tete) = sans_les_autres(jeu.sources.remove(0), &ancre_2);
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, "--exiger-tete", &a, &f]);
    assert_eq!(code, 2, "{r:#}");
    assert_eq!(codes(&r), ["SOURCE_CITEE_ABSENTE"]);
    assert_eq!(r["sources_absentes"][0]["source_id"], "P-E01-P04");
    assert_eq!(r["sources_absentes"][0]["constat"], "INCOMPLET");

    let (code, r) = rapport_json(
        dir.path(),
        &["--tete", &tete, "--perimetre-partiel", &a, &f],
    );
    assert_eq!(code, 3, "{r:#}");
    assert!(codes(&r).is_empty());
    assert_eq!(r["sources_absentes"][0]["constat"], "AVERTISSEMENT");
    assert!(avertissements(&r).contains("P-E01-P04"), "{r:#}");

    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", &tete, &a, &f]);
    assert!(
        s.stdout.contains("Sources citées mais absentes"),
        "{}",
        s.stdout
    );
}

/// La chaîne du serveur n'est jamais dans l'export d'un poste : information, sans constat.
#[test]
fn export_d_un_poste_sans_la_chaine_du_serveur() {
    let mut jeu = JeuEssai::depuis(
        vec![
            SourceEssai::nouvelle("P-E01-P03", 1),
            SourceEssai::nouvelle("SRV-E01", 0),
        ],
        false,
    );
    let ancre_2 = jeu.ancre_json();
    jeu.sources.pop();
    let (dir, tete) = sans_les_autres(jeu.sources.remove(0), &ancre_2);
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 0, "{r:#}");
    assert_eq!(r["sources_absentes"][0]["constat"], "INFORMATION");
}

/// INV-INALT-10 : même constat pour une source acquittée par le serveur et retirée de l'export.
#[test]
fn source_retiree_citee_par_un_accuse() {
    let poste = SourceEssai::nouvelle("P-E01-P04", 3);
    let tete_poste = poste.chaine.last().unwrap();
    let mut srv = SourceEssai::nouvelle("SRV-E01", 0);
    let accuse = tilo_fiscal::accuse::AccuseReception {
        source_id: poste.source.clone(),
        de_seq: poste.chaine[0].en_tete.seq,
        a_seq: tete_poste.en_tete.seq,
        tete_hash: tete_poste.hash,
        horodatage: tilo_fiscal::temps::Horodatage::depuis_ms_unix(commun::T0 + 9000).unwrap(),
        serveur_id: srv.source.clone(),
        idempotent: false,
        version_logicielle: commun::version("0.1.0"),
    };
    srv.ajouter(
        tilo_fiscal::accuse::TYPE_ACCUSE,
        accuse.canoniser().unwrap(),
    );
    // L'ancre, elle, ne cite que le serveur.
    let jeu = JeuEssai::depuis(vec![srv], false);
    let dir = jeu.ecrire();
    commun::ecrire_manifeste(dir.path());
    let tete = jeu.sources[0].tete_cli();
    let [a, f] = ancre(dir.path());
    let (code, r) = rapport_json(dir.path(), &["--tete", &tete, &a, &f]);
    assert_eq!(code, 2, "{r:#}");
    assert_eq!(codes(&r), ["SOURCE_CITEE_ABSENTE"]);
    assert_eq!(r["sources_absentes"][0]["seq_max"], 5);
}
