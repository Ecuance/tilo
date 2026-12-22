// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Export du serveur, chaîne `WEB-<site>` comprise, vérifié par `tilo-verify`.

use std::path::Path;

use tilo_fiscal::export::document_ancre_sources;
use tilo_poste_virtuel::DemandeAnnulation;
use tilo_verify::lecture::Fichiers;
use tilo_verify::rapport::Rapport;
use tilo_verify::verification::{Options, verifier_export};

use crate::banc::*;

/// Activité complète : ventes, annulation, clôtures J et M, nouvelle version logicielle.
async fn activite(b: &Banc) {
    let (c, _) = b.vendre(2, "2027-01-04T10:00:00.000Z").await;
    for _ in 0..2 {
        b.pv.remettre_ticket(&c.commande_id, h("2027-01-04T10:05:00.000Z"))
            .await
            .unwrap();
    }
    b.vendre(1, "2027-01-31T10:00:00.000Z").await;
    let t = h("2027-02-01T10:00:00.000Z");
    let pv = b.autre_instance("cd", "2027-02-01T10:00:00.000Z").await;
    let debit = format!("{}-P1", c.commande_id);
    let remb = pv
        .initier_remboursement(&c.commande_id, &debit, &responsable(), t)
        .await
        .unwrap();
    pv.annuler_vente(
        &c.commande_id,
        &acceptee(&remb),
        &DemandeAnnulation {
            motif_code: "ERREUR_CLIENT".to_owned(),
            motif: "Client absent".to_owned(),
            auteur: responsable(),
        },
        t,
    )
    .await
    .unwrap();
    pv.cloturer_echeances(h("2027-02-02T10:00:00.000Z"))
        .await
        .unwrap();
}

fn verifier(racine: &Path, dir: &Path, ancre_de: &Path) -> Rapport {
    let origine = Fichiers::depuis_repertoire(ancre_de)
        .unwrap()
        .lire()
        .unwrap();
    let ancre = racine.join("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&origine.cles())).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(dir).unwrap();
    fichiers.ancre = Some(ancre);
    verifier_export(
        &fichiers.lire().unwrap(),
        &Options {
            tetes: origine.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_accepte_par_tilo_verify() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    activite(&b).await;
    let suite = b.suite().await;
    for attendu in [
        "VERSION_LOGICIEL",
        "J 2027-01-04",
        "J 2027-01-31",
        "M 2027-01-31",
        "CONTRE_PASSATION",
        "J 2027-02-01",
    ] {
        assert!(suite.iter().any(|s| s == attendu), "{attendu} : {suite:?}");
    }
    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let resume = b.depot.exporter_controle(&dir).await.unwrap();
    assert_eq!(resume.sources, 2);
    let rapport = verifier(racine.path(), &dir, &dir);
    let texte = rapport.en_texte();
    assert_eq!(rapport.code_sortie(), 0, "{texte}");
    for controle in ["TICKET", "CLOTURE", "PAIEMENT_TENTATIVE", "IMPRESSION"] {
        assert!(rapport.controles_par_type.contains_key(controle), "{texte}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn falsification_detectee_par_tilo_verify() {
    let Some(b) = Banc::nouveau().await else {
        return;
    };
    activite(&b).await;
    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    b.depot.exporter_controle(&dir).await.unwrap();
    let relatif = "donnees/enregistrements.jsonl";
    let origine = std::fs::read_to_string(dir.join(relatif)).unwrap();
    let lignes: Vec<&str> = origine.lines().collect();
    let position = |t: &str| {
        lignes
            .iter()
            .position(|l| l.contains(SOURCE) && l.contains(&format!(r#""type_enr":"{t}""#)))
            .unwrap()
    };
    let (ticket, z) = (position("TICKET"), position("CLOTURE"));
    let sans = |i: usize| {
        let mut l = lignes.clone();
        l.remove(i);
        l.join("\n") + "\n"
    };
    // Prix unitaire du café, modifié dans le canon du premier ticket.
    let canon = serde_json::from_str::<serde_json::Value>(lignes[ticket]).unwrap();
    assert!(canon.to_string().contains("CAFE"), "canon lisible attendu");
    let altere = lignes[ticket].replacen("180", "170", 1);
    assert_ne!(altere, lignes[ticket]);
    let mut modifie = lignes.clone();
    modifie[ticket] = &altere;
    for (nom, contenu) in [
        ("ticket modifié", modifie.join("\n") + "\n"),
        ("ticket supprimé", sans(ticket)),
        ("clôture supprimée", sans(z)),
    ] {
        std::fs::write(dir.join(relatif), &contenu).unwrap();
        let faux = racine.path().join("reference");
        if !faux.exists() {
            b.depot.exporter_controle(&faux).await.unwrap();
        }
        let r = verifier(racine.path(), &dir, &faux);
        assert_ne!(r.code_sortie(), 0, "{nom} : {}", r.en_texte());
    }
    // Contre-épreuve : le fichier d'origine rétabli est accepté.
    std::fs::write(dir.join(relatif), &origine).unwrap();
    assert_eq!(verifier(racine.path(), &dir, &dir).code_sortie(), 0);
}
