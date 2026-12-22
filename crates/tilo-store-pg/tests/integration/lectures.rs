// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Lectures bornées, complètes ou explicitement tronquées : file des retraits (F-WEB-03), JET par
//! code et dernières clôtures (F-BO-03, F-BO-07, F-FIS-08, LEG-CLOT-04), agrégats par journée,
//! remises d'un ticket, export en flux (archivage.md § 14).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::Agregats;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::export::{SourceExportee, chemins, document_sources, document_trousseau, jsonl};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::impression::{CanalImpression, GabaritRef, ImpressionCanonV1, NatureImpression};
use tilo_fiscal::jet::{CodeJet, EvenementJet, RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::{Seq, TypeEnr};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{RefDocument, TicketCanonV1};
use tilo_fiscal::trousseau::CleVerification;
use tilo_scellement::moteur::Reel;
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, Selection};
use tilo_store_pg::vente_en_ligne::ModePaiementWeb;
use tilo_store_pg::{Enrolement, ErreurDepot};

use crate::commun::{Poste, base_neuve, proprietaire};
use crate::durcissement::banc::{Banc, d};
use crate::durcissement::{enroler_banc, journee, serveur};
use crate::vente_en_ligne::{MATIN, MIDI, creer, h, site};

/// Au-delà de 24 heures, une commande jamais remise quitte la file du jour sans disparaître.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_du_jour_et_retraits_anciens() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    site(&depot, 5).await;
    let c = creer(&depot, 1, ModePaiementWeb::AuRetrait)
        .await
        .commande_id;
    creer(&depot, 2, ModePaiementWeb::EnLigne).await;
    let ids = |f: tilo_store_pg::retrait_web::FileRetraits| -> Vec<String> {
        assert!(!f.tronquee);
        f.commandes
            .into_iter()
            .map(|r| r.commande.commande_id)
            .collect()
    };
    let lendemain = h("2027-01-05T11:00:00.000Z");
    let file = async |t| ids(depot.file_retraits("E01", t).await.unwrap());
    let anciens = async |t| ids(depot.retraits_anciens("E01", t).await.unwrap());
    assert_eq!(file(h(MATIN)).await, std::slice::from_ref(&c));
    assert_eq!(
        file(h("2027-01-05T10:59:59.999Z")).await,
        std::slice::from_ref(&c)
    );
    assert!(anciens(h(MIDI)).await.is_empty());
    assert!(file(lendemain).await.is_empty());
    assert_eq!(
        anciens(lendemain).await,
        std::slice::from_ref(&c),
        "la commande impayée d'une page n'y est pas"
    );

    // 501 commandes payées et jamais remises n'effacent pas celle du jour ; la coupe est dite.
    sqlx::raw_sql(
        "INSERT INTO web.commande (commande_id, site, site_version, etablissement, mode_paiement, \
           lignes, total_ttc, jeu_hash, recue_le, tz_min, cle_client, contenu_hash) \
         SELECT md5(g::text)::uuid, 'SHOP1', 1, 'E01', 'EN_LIGNE', '[]', 100, repeat('a', 128), \
           timestamptz '2026-06-01Z' + g * interval '1 min', 60, md5('k' || g)::uuid, \
           sha512(g::text::bytea) FROM generate_series(1, 501) g; \
         INSERT INTO web.commande_etat SELECT commande_id, 1, 'PAYEE', recue_le, 'x', NULL, \
           '{\"numero\":\"1\",\"source_id\":\"WEB-SHOP1\",\"seq\":1,\"hash\":\"00\"}' FROM web.commande WHERE total_ttc = 100; \
         INSERT INTO web.creneau_reservation SELECT commande_id, 'E01', recue_le, \
           recue_le + interval '15 min' FROM web.commande WHERE total_ttc = 100;",
    )
    .execute(&proprietaire(&url).await)
    .await
    .unwrap();
    assert_eq!(file(h(MATIN)).await, [c]);
    let vieux = depot.retraits_anciens("E01", h(MATIN)).await.unwrap();
    assert!(vieux.tronquee);
    assert_eq!(vieux.commandes.len(), 500);
    assert!(
        vieux.commandes[0].commande.creneau.debut > vieux.commandes[499].commande.creneau.debut,
        "les plus récentes d'abord"
    );
}

/// Les anomalies et la dernière clôture se lisent directement, quel que soit ce qui a suivi.
#[tokio::test]
async fn jets_par_code_et_dernieres_clotures() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    let recu = h("2028-06-01T12:00:00.000Z");
    // Trou, donc JET TROU_DETECTE dans SRV-E01.
    depot
        .ingerer_lot_contresigne(&poste.source, &lot[1..], b"trou", &srv, recu)
        .await
        .unwrap();
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    enroler_banc(&depot, &b).await;
    journee(&mut b, d(2027, 1, 4), 1);
    journee(&mut b, d(2027, 1, 5), 2);
    depot
        .ingerer_lot_contresigne(&b.source, &b.enregistrements, b"b", &srv, recu)
        .await
        .unwrap();

    let toutes = Selection::default();
    let codes = [CodeJet::TrouDetecte, CodeJet::ForkDetecte];
    let trous = depot
        .lister_jets_par_code(&codes, &toutes, LIMITE_BALAYAGE, 0)
        .await
        .unwrap();
    assert_eq!(trous.len(), 1);
    assert_eq!(
        EvenementJet::depuis_canon(&trous[0].canon).unwrap().code,
        CodeJet::TrouDetecte
    );
    assert_eq!(
        depot.compter_jets_par_code(&codes, &toutes).await.unwrap(),
        1
    );
    let ailleurs = Selection {
        source: Some("P-E01-P01"),
        ..Selection::default()
    };
    assert_eq!(
        depot
            .compter_jets_par_code(&codes, &ailleurs)
            .await
            .unwrap(),
        0
    );
    assert_eq!(depot.compter_jets_par_code(&[], &toutes).await.unwrap(), 0);
    // L'index sert : la base le choisit dès que le parcours complet lui est interdit.
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN SELECT 1 FROM fiscal.enregistrement \
         WHERE type_enr = 'JET' AND fiscal.code_jet(canon) = ANY(ARRAY['TROU_DETECTE'])",
    )
    .fetch_all(&{
        let sep = format!("{url}?options[enable_seqscan]=off");
        proprietaire(&sep).await
    })
    .await
    .unwrap();
    assert!(plan.join("\n").contains("code_jet"), "{plan:?}");

    let derniere = b
        .enregistrements
        .iter()
        .rfind(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        .unwrap();
    let clotures = depot.dernieres_clotures(None).await.unwrap();
    assert_eq!(clotures.len(), 1, "une source sans clôture n'y est pas");
    assert_eq!(clotures[0].canon, derniere.canon);
    assert_eq!(clotures[0].resume.seq, derniere.en_tete.seq.get());
    assert!(
        depot
            .dernieres_clotures(Some("P-E01-P03"))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Agrégats lus par pages : mêmes montants que le calcul sur tous les canons.
#[tokio::test]
async fn agregats_par_page_identiques_au_calcul_en_memoire() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let jour = DateMetier::nouvelle(2027, 1, 15).unwrap();
    // Plus d'une page (200) dans la journée, et une fin de page exacte entre deux sources.
    for (source, n) in [("P-E01-P03", 200), ("P-E01-P04", 5), ("F-E01-P01", 2)] {
        let poste = Poste::nouveau(source);
        let mut etat = poste.enroler(&depot).await;
        let lot = poste.tickets(&mut etat, 1, n);
        depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    }
    let mut attendu: BTreeMap<DateMetier, Agregats> = BTreeMap::new();
    let mut formation = 0;
    for canon in depot.canons_tickets(jour, jour).await.unwrap() {
        let t = TicketCanonV1::depuis_canon(&canon).unwrap();
        if t.mode == Mode::Formation {
            formation += 1;
        } else {
            attendu
                .entry(t.date_metier)
                .or_default()
                .ajouter_ticket(&t)
                .unwrap();
        }
    }
    let du = DateMetier::nouvelle(2027, 1, 1).unwrap();
    let r = depot.agreger_tickets(du, jour).await.unwrap();
    assert_eq!(r.jours, attendu);
    assert_eq!(r.jours[&jour].nb_tickets().unwrap(), 205);
    assert_eq!((r.nb_formation, formation), (2, 2));

    // Bornes : une année au plus, dans l'ordre.
    let an = |a, m, j| DateMetier::nouvelle(a, m, j).unwrap();
    assert!(
        depot
            .agreger_tickets(an(2028, 1, 1), an(2028, 12, 31))
            .await
            .is_ok()
    );
    for (du, au) in [
        (an(2028, 1, 1), an(2029, 1, 1)),
        (an(2027, 2, 1), an(2027, 1, 1)),
    ] {
        let r = depot.agreger_tickets(du, au).await;
        assert!(matches!(r, Err(ErreurDepot::PeriodeRefusee(_))), "{r:?}");
    }

    // Un ticket illisible (falsifié en base) fait échouer le calcul : jamais ignoré en silence.
    let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
        .await
        .unwrap();
    sqlx::raw_sql(
        "SET session_replication_role = replica; \
         UPDATE fiscal.enregistrement SET canon = 'illisible'::bytea \
           WHERE source_id = 'P-E01-P04' AND type_enr = 'TICKET' \
             AND seq = (SELECT max(seq) FROM fiscal.enregistrement \
                        WHERE source_id = 'P-E01-P04' AND type_enr = 'TICKET'); \
         SET session_replication_role = origin;",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let r = depot.agreger_tickets(du, jour).await;
    assert!(
        matches!(&r, Err(e) if e.to_string().contains("illisible")),
        "{r:?}"
    );
}

/// Remises comptées sans le verrou de tête, pour le bon ticket et réussies seulement.
#[tokio::test]
async fn remises_comptees_sans_verrou_de_tete() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let mut lot = poste.tickets(&mut etat, 1, 12);
    let modele = TicketCanonV1::depuis_canon(&lot[0].canon).unwrap();
    let mut remettre = |ticket: usize, nature, erreur: Option<&str>| {
        let i = ImpressionCanonV1 {
            mode: Mode::Reel,
            etablissement: modele.etablissement.clone(),
            poste: poste.source.clone(),
            libelle_poste: "Caisse 3".to_owned(),
            operateur: RefOperateur {
                id: "OP-1".to_owned(),
                nom_affiche: "Sam".to_owned(),
            },
            responsable: None,
            horodatage: modele.horodatage,
            tz_min: 60,
            date_metier: modele.date_metier,
            document: RefDocument::depuis_enregistrement(&lot[ticket - 1]),
            type_document: "TICKET".to_owned(),
            nature,
            rang_duplicata: (nature == NatureImpression::Duplicata).then_some(1),
            canal: CanalImpression::Qr,
            peripherique: None,
            motif_code: (nature == NatureImpression::Duplicata)
                .then(|| "DEMANDE_CLIENT".to_owned()),
            motif: None,
            erreur: erreur.map(str::to_owned),
            gabarit: GabaritRef {
                id: "TICKET".to_owned(),
                version: 1,
                hash: sha512(b"gabarit"),
            },
            version_logicielle: VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64)))
                .unwrap(),
        };
        let e = i
            .sceller(&etat, &poste.politique, &[&poste.pq, &poste.cl])
            .unwrap();
        etat.avancer(&e, &poste.politique).unwrap();
        lot.push(e);
    };
    remettre(1, NatureImpression::EnvoiElectronique, None);
    remettre(1, NatureImpression::Duplicata, None);
    // `"seq":12` contient `"seq":1` : la présélection SQL ne suffit pas.
    remettre(12, NatureImpression::EnvoiElectronique, None);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();

    let mut tete = proprietaire(&url).await.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM fiscal.tete_chaine FOR UPDATE")
        .fetch_all(&mut *tete)
        .await
        .unwrap();
    for (seq, attendu) in [(1, 2), (12, 1), (2, 0)] {
        let n = depot.nombre_remises_ticket("P-E01-P03", seq).await.unwrap();
        assert_eq!(n, attendu, "ticket {seq}");
    }
}

/// Export en flux : octet pour octet celui que donnerait la chaîne lue en entier.
#[tokio::test]
async fn export_en_flux_identique_au_calcul_en_memoire() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let mut postes = Vec::new();
    // Page incomplète, page exacte (200), plusieurs pages, chaîne vide.
    for (source, n) in [
        ("P-E01-P01", 3),
        ("P-E01-P02", 200),
        ("P-E01-P03", 401),
        ("P-E01-P04", 0),
    ] {
        let poste = Poste::nouveau(source);
        let mut etat = poste.enroler(&depot).await;
        let lot = poste.tickets(&mut etat, 1, n);
        for partie in lot.chunks(250) {
            depot
                .ingerer_lot(&poste.source, partie, b"{}")
                .await
                .unwrap();
        }
        postes.push((poste, lot));
    }
    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let resume = depot.exporter_controle(&dir).await.unwrap();
    assert_eq!((resume.enregistrements, resume.fichiers), (604, 4));

    let tous: Vec<EnregistrementScelle> = postes.iter().flat_map(|(_, l)| l.clone()).collect();
    let (enregistrements, signatures) = jsonl(&tous).unwrap();
    let mut sources = Vec::new();
    let mut cles = Vec::new();
    for (p, lot) in &postes {
        let demande: Enrolement = p.enrolement();
        let parametres = tilo_fiscal::chaine::ParametresGenese {
            siren: demande.siren,
            source_id: p.source.clone(),
            key_id_pq: tilo_fiscal::signature::Signataire::key_id(&p.pq),
            key_id_cl: tilo_fiscal::signature::Signataire::key_id(&p.cl),
            tete_source_precedente: None,
        };
        for (alg, spki) in [
            (tilo_fiscal::signature::AlgId::ML_DSA_87, demande.spki_pq),
            (
                tilo_fiscal::signature::AlgId::ECDSA_P384_SHA384,
                demande.spki_cl,
            ),
        ] {
            cles.push(CleVerification::nouvelle(alg, spki, Some(p.source.clone())));
        }
        sources.push(SourceExportee {
            source_id: p.source.clone(),
            genese: tilo_fiscal::chaine::genese(&parametres).unwrap(),
            parametres: Some(parametres),
            tete_attendue: lot
                .last()
                .map(|e| (Seq::depuis_lecture(e.en_tete.seq.get()).unwrap(), e.hash)),
        });
    }
    let lire = |f: &str| std::fs::read(dir.join(f)).unwrap();
    assert!(lire(chemins::ENREGISTREMENTS) == enregistrements.as_bytes());
    assert!(lire(chemins::SIGNATURES) == signatures.as_bytes());
    assert!(lire(chemins::SOURCES) == document_sources(&sources).as_bytes());
    assert!(lire(chemins::TROUSSEAU) == document_trousseau(&cles).as_bytes());
    assert!(!dir.join(chemins::JEUX).exists());
    assert_eq!(resume.manifeste_sha512, sha512(&lire(chemins::MANIFESTE)));
    let manifeste = String::from_utf8(lire(chemins::MANIFESTE)).unwrap();
    for contenu in [enregistrements, signatures] {
        assert!(manifeste.contains(&sha512(contenu.as_bytes()).en_hex()));
    }
}

/// Un export qui échoue ne laisse que ce qui existait avant lui.
#[tokio::test]
async fn export_en_echec_sans_reste() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let poste = Poste::nouveau("P-E01-P01");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 1);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    let racine = tempfile::tempdir().unwrap();
    let ancien = racine.path().join(chemins::SOURCES);
    std::fs::write(&ancien, b"ancien").unwrap();
    let r = depot.exporter_controle(racine.path()).await;
    assert!(matches!(r, Err(ErreurDepot::Export(_))), "{r:?}");
    let restes: Vec<_> = std::fs::read_dir(racine.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(restes, [ancien.file_name().unwrap()]);
    assert_eq!(std::fs::read(ancien).unwrap(), b"ancien");
}
