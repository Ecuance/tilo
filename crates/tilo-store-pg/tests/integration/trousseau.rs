// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Clés d'une source : celles de sa genèse, et elles seules (TECH-STO-03, menace M8 du modèle de
//! stockage), à l'écriture, à l'ingestion, dans l'export et dans l'archive.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::numerotation::Seq;
use tilo_store_pg::{ErreurDepot, ResultatLot};
use tilo_verify::lecture::Fichiers;

use crate::commun::{Poste, base_neuve, proprietaire};

/// `(alg_id, key_id, spki)` des deux clés d'un poste.
fn cles(p: &Poste) -> [(i32, Vec<u8>, Vec<u8>); 2] {
    use tilo_fiscal::signature::Signataire as _;
    [
        (
            257,
            p.pq.key_id().octets().to_vec(),
            p.pq.spki_der().to_vec(),
        ),
        (
            513,
            p.cl.key_id().octets().to_vec(),
            p.cl.spki_der().to_vec(),
        ),
    ]
}

async fn ajouter_cles(pool: &sqlx::PgPool, source: &str, p: &Poste) -> Result<(), sqlx::Error> {
    for (alg, key_id, spki) in cles(p) {
        sqlx::query(
            "INSERT INTO fiscal.cle_source (key_id, source_id, alg_id, spki_der) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(key_id)
        .bind(source)
        .bind(alg)
        .bind(spki)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Le compte applicatif, même compromis, n'ajoute pas de clé à une source enrôlée.
#[tokio::test]
async fn cle_ajoutee_apres_l_enrolement_refusee_par_la_base() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    poste.enroler(&depot).await;
    let pirate = Poste::nouveau("P-E01-P03");
    let e = ajouter_cles(depot.pool(), "P-E01-P03", &pirate)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("TECH-STO-03"), "{e}");
}

/// Clés étrangères déjà en base (avant la migration 0018, ou trigger désactivé) : leur lot est
/// refusé, le vrai poste continue, et ni l'export ni l'archive ne les emportent.
#[tokio::test]
async fn cle_etrangere_a_la_genese_ignoree() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();

    let p = proprietaire(&url).await;
    sqlx::query("ALTER TABLE fiscal.cle_source DISABLE TRIGGER t_conforme")
        .execute(&p)
        .await
        .unwrap();
    let pirate = Poste::nouveau("P-E01-P03");
    ajouter_cles(&p, "P-E01-P03", &pirate).await.unwrap();

    // Suite de la chaîne, signée des clés du pirate.
    let mut faux_etat = etat.clone();
    let faux = pirate.tickets(&mut faux_etat, 3, 3);
    let r = depot
        .ingerer_lot(&poste.source, &faux, b"faux")
        .await
        .unwrap();
    assert!(matches!(r, ResultatLot::Invalide { .. }), "{r:?}");
    let vrai = poste.tickets(&mut etat, 3, 3);
    let r = depot
        .ingerer_lot(&poste.source, &vrai, b"vrai")
        .await
        .unwrap();
    assert!(matches!(r, ResultatLot::Accepte { .. }), "{r:?}");

    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let resume = depot.exporter_controle(&dir).await.unwrap();
    assert_eq!((resume.cles, resume.cles_ecartees), (2, 2));
    let sources = std::fs::read_to_string(dir.join("sources.json")).unwrap();
    assert!(sources.contains("genese_parametres"), "{sources}");
    let lu = Fichiers::depuis_repertoire(&dir).unwrap().lire().unwrap();
    assert_eq!(lu.cles().len(), 2);

    let archive = depot
        .lire_donnees_archive(&[(
            poste.source.clone(),
            Seq::PREMIER,
            Seq::depuis_lecture(3).unwrap(),
        )])
        .await
        .unwrap();
    assert_eq!(archive.cles.len(), 2);
    assert_eq!(archive.sources[0].enregistrements, [lot, vrai].concat());
}

/// Aucune paire de clés ne reproduit la genèse : l'ingestion s'arrête, elle ne se rabat sur rien.
#[tokio::test]
async fn genese_non_reproduite_refusee() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 1);
    sqlx::raw_sql(
        "SET session_replication_role = replica; UPDATE fiscal.source SET siren = '987654321'; \
         SET session_replication_role = origin;",
    )
    .execute(&proprietaire(&url).await)
    .await
    .unwrap();
    let r = depot.ingerer_lot(&poste.source, &lot, b"{}").await;
    assert!(matches!(r, Err(ErreurDepot::Donnee(_))), "{r:?}");
}

/// Source successeur : sa genèse lie aussi la tête de la précédente, conservée à l'enrôlement, ou
/// retrouvée dans la chaîne précédente pour un enrôlement antérieur à la migration 0018.
#[tokio::test]
async fn source_successeur_reconnue_avec_ou_sans_tete_conservee() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let ancien = Poste::nouveau("P-E01-P03");
    let mut etat = ancien.enroler(&depot).await;
    let lot = ancien.tickets(&mut etat, 1, 3);
    depot
        .ingerer_lot(&ancien.source, &lot, b"{}")
        .await
        .unwrap();
    let nouveau = Poste::nouveau("P-E01-P04");
    let mut demande = nouveau.enrolement();
    demande.source_precedente = Some((ancien.source.clone(), lot[2].hash));
    let genese = depot.enroler(&demande).await.unwrap();
    let mut etat = EtatChaine::depuis_genese(nouveau.source.clone(), genese);
    // Registre antérieur au refus des lots d'une source remplacée : l'ancienne chaîne a pu avancer
    // encore, la tête liée n'est alors plus la dernière.
    let lien = async |valeur: &str| {
        let sql = format!(
            "SET session_replication_role = replica; UPDATE fiscal.source \
             SET source_precedente = {valeur} WHERE source_id = 'P-E01-P04'; \
             SET session_replication_role = origin;"
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&proprietaire(&url).await)
            .await
            .unwrap();
    };
    let mut ancien_etat =
        EtatChaine::depuis_genese(ancien.source.clone(), lot[0].en_tete.prev_hash);
    for e in &lot {
        ancien_etat.avancer(e, &ancien.politique).unwrap();
    }
    let suite = ancien.tickets(&mut ancien_etat, 4, 4);
    lien("NULL, tete_precedente = NULL").await;
    let r = depot
        .ingerer_lot(&ancien.source, &suite, b"{}")
        .await
        .unwrap();
    assert!(matches!(r, ResultatLot::Accepte { .. }), "{r:?}");
    let hash = lot[2].hash.en_hex();
    lien(&format!("'P-E01-P03', tete_precedente = '\\x{hash}'")).await;

    let ingerer = async |lot: Vec<_>| {
        let r = depot
            .ingerer_lot(&nouveau.source, &lot, b"{}")
            .await
            .unwrap();
        assert!(matches!(r, ResultatLot::Accepte { .. }), "{r:?}");
    };
    ingerer(nouveau.tickets(&mut etat, 1, 1)).await;
    sqlx::raw_sql(
        "SET session_replication_role = replica; UPDATE fiscal.source SET tete_precedente = NULL; \
         SET session_replication_role = origin;",
    )
    .execute(&proprietaire(&url).await)
    .await
    .unwrap();
    ingerer(nouveau.tickets(&mut etat, 2, 2)).await;
}
