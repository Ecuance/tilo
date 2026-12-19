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

use commun::{JeuEssai, SourceEssai, chemin, codes, rapport_json, tilo_verify};

#[test]
fn chaine_integre_code_0_rapport_texte_et_json() {
    let jeu = JeuEssai::simple(3);
    let dir = jeu.ecrire();
    let tete = jeu.sources[0].tete_cli();
    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", &tete]);
    assert_eq!(s.code, 0, "{}\n{}", s.stdout, s.stderr);
    assert!(
        s.stdout.contains("Source P-E01-P03 (départ : genèse)"),
        "{}",
        s.stdout
    );
    assert!(s.stdout.contains("Enregistrements examinés : 5"));
    assert!(s.stdout.contains("Résultat : INTÈGRE"));
    assert!(s.stdout.contains("RÉSULTAT GLOBAL : CHAÎNES INTÈGRES"));

    let (code, r) = rapport_json(dir.path(), &["--tete", &tete]);
    assert_eq!(code, 0);
    assert_eq!(r["verdict"], "INTEGRE");
    assert_eq!(r["nb_anomalies"], 0);
    assert_eq!(r["sources"][0]["nb_enregistrements"], 5);
    assert_eq!(r["sources"][0]["tete"]["seq"], 5);
    assert_eq!(r["sources"][0]["tete"], r["sources"][0]["tete_attendue"]);
}

#[test]
fn octet_modifie_detecte() {
    let mut jeu = JeuEssai::simple(3);
    // Ticket n° 2 (ligne 4) : montant 250 → 251 dans le canon.
    assert!(jeu.enregistrements[3].contains("\"montant_ttc\":250"));
    jeu.enregistrements[3] =
        jeu.enregistrements[3].replace("\"montant_ttc\":250", "\"montant_ttc\":251");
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

    // Sans tête attendue : la chaîne tronquée paraît intègre, avec un avertissement.
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 0, "{}", s.stdout);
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
fn exiger_tete_sans_tete_est_une_erreur_d_usage() {
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path()), "--exiger-tete"]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("--exiger-tete"), "{}", s.stderr);
    let dir = jeu.ecrire_avec(true);
    let s = tilo_verify(&["export", &chemin(dir.path()), "--exiger-tete"]);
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
    let (code, r) = rapport_json(dir.path(), &["--exiger-tete"]);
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
fn erreurs_de_lecture_code_2() {
    // Répertoire inexistant.
    let s = tilo_verify(&["export", "repertoire-inexistant-tilo"]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("erreur"), "{}", s.stderr);

    // Ligne JSON mal formée.
    let mut jeu = JeuEssai::simple(1);
    jeu.enregistrements[1] = "{pas du json".to_owned();
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("ligne 2"), "{}", s.stderr);

    // Trousseau absent.
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    std::fs::remove_file(dir.path().join("trousseau.json")).unwrap();
    let s = tilo_verify(&["export", &chemin(dir.path())]);
    assert_eq!(s.code, 2);
    assert!(s.stderr.contains("trousseau"), "{}", s.stderr);

    // Tête mal formée.
    let dir = jeu.ecrire();
    let s = tilo_verify(&["export", &chemin(dir.path()), "--tete", "P-E01-P03=x"]);
    assert_eq!(s.code, 2);

    // Argument inconnu (clap).
    let s = tilo_verify(&["export", "--option-inconnue"]);
    assert_eq!(s.code, 2);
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
    ]);
    assert_eq!(s.code, 0, "{}\n{}", s.stdout, s.stderr);
}

#[test]
fn genese_declaree_incoherente_detectee() {
    let jeu = JeuEssai::simple(1);
    let dir = jeu.ecrire();
    let sources = std::fs::read_to_string(dir.path().join("sources.json")).unwrap();
    let g = jeu.sources[0].genese.en_hex();
    let fausse = format!("{}{}", "0", &g[1..]);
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
