// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue maître sur PostgreSQL : import en ajout seul avec JET par version, idempotence,
//! refus de réécriture, exclusions de périodes (btree_gist), publication d'un jeu authentifiée
//! par `REFERENTIEL_PUBLIE`, lecture du manifeste et des versions, vérification par le poste.
//! Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;

use commun::{base_neuve, proprietaire};
use tilo_fiscal::chaine::ContexteVerification;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::politique::RegistrePolitiques;
use tilo_fiscal::referentiel::verifier_publication;
use tilo_fiscal::signature::{
    SignataireEcdsaP384, SignataireMlDsa87, Verificateur, verificateurs_croises,
};
use tilo_fiscal::temps::Horodatage;
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::modele::{
    CiblePromotion, Contenu, ContenuPromotion, MethodeReference, PeriodePrix,
    PrixReferencePromotion, ValeurPromotion, VersionCatalogue,
};
use tilo_referentiel::{JeuCatalogue, VersionScellee};
use tilo_store_pg::{ChaineServeur, ErreurDepot};

fn serveur() -> ChaineServeur {
    ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap()
}

fn t(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

fn validateurs() -> Vec<String> {
    vec!["RESP-1".to_owned(), "RESP-2".to_owned()]
}

// TECH-CAT-04 : double validation exigée et un JET par version insérée.
#[tokio::test]
async fn import_publication_et_lecture_pg() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let srv = serveur();
    depot.enroler_serveur(&srv).await.unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let maintenant = t("2027-01-10T09:00:00.000Z");

    // Donnée fiscale sans double validation : refusée.
    let refus = depot
        .importer_catalogue(
            &srv,
            &versions,
            &auteur_test(),
            &["RESP-1".to_owned()],
            maintenant,
        )
        .await;
    assert!(matches!(refus, Err(ErreurDepot::Referentiel(_))));

    let bilan = depot
        .importer_catalogue(&srv, &versions, &auteur_test(), &validateurs(), maintenant)
        .await
        .unwrap();
    assert_eq!(bilan.inserees, versions.len());
    // Import rejoué : idempotent, aucune écriture.
    let bilan = depot
        .importer_catalogue(&srv, &versions, &auteur_test(), &validateurs(), maintenant)
        .await
        .unwrap();
    assert_eq!((bilan.inserees, bilan.deja_presentes), (0, versions.len()));
    // Un JET par version insérée dans la chaîne serveur (CAT § 8.1).
    let tete = depot.tete(srv.source_id()).await.unwrap().unwrap();
    assert_eq!(tete.dernier_seq, versions.len() as u64);

    // Réécriture d'une version existante : refusée (ajout seul).
    let mut modifiee = catalogue_test().unwrap().versions[0].clone();
    if let Contenu::Categorie(c) = &mut modifiee.contenu {
        c.code = "AUTRE".to_owned();
    }
    let modifiee = VersionScellee::nouvelle(modifiee).unwrap();
    let refus = depot
        .importer_catalogue(
            &srv,
            &[modifiee],
            &auteur_test(),
            &validateurs(),
            maintenant,
        )
        .await;
    assert!(matches!(refus, Err(ErreurDepot::Referentiel(_))));

    // Publication : JET REFERENTIEL_PUBLIE + jeu ; republier un jeu identique ne crée rien.
    let p = depot
        .publier_catalogue(&srv, "POSTE", maintenant, None, &auteur_test())
        .await
        .unwrap();
    assert!(p.nouvelle);
    let p2 = depot
        .publier_catalogue(&srv, "POSTE", maintenant, None, &auteur_test())
        .await
        .unwrap();
    assert!(!p2.nouvelle);
    assert_eq!(p2.enregistrement, p.enregistrement);

    // Lecture comme le poste : publication vérifiée, manifeste, versions, jeu reconstruit.
    let (hash, publication) = depot
        .publication_courante("E01", "POSTE")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hash, p.jeu_hash);
    assert!(
        depot
            .publication_courante("E02", "POSTE")
            .await
            .unwrap()
            .is_none()
    );
    let politiques = RegistrePolitiques::par_defaut();
    let trousseau = srv.trousseau().unwrap();
    let verifs = verificateurs_croises();
    let verifs: Vec<&dyn Verificateur> = verifs.iter().map(|v| v as &dyn Verificateur).collect();
    let ctx = ContexteVerification {
        politiques: &politiques,
        trousseau: &trousseau,
        verificateurs: &verifs,
    };
    let (_, details) = verifier_publication(&publication, "E01", "POSTE", &ctx).unwrap();
    assert_eq!(details.jeu_hash, hash);
    assert_eq!(
        details.bascules_futures_nb, 1,
        "prix du café programmé au 2027-03-01"
    );
    let manifeste = depot.manifeste_jeu("E01", &hash).await.unwrap().unwrap();
    assert!(depot.manifeste_jeu("E02", &hash).await.unwrap().is_none());
    let membres = tilo_fiscal::referentiel::decoder_manifeste(&manifeste).unwrap();
    let cles: Vec<(String, String, u32)> = membres
        .iter()
        .map(|m| (m.domaine.clone(), m.objet_id.clone(), m.version))
        .collect();
    let canons: BTreeMap<(String, String, u32), Vec<u8>> = depot
        .versions_catalogue(&cles)
        .await
        .unwrap()
        .into_iter()
        .map(|(d, i, v, c)| ((d, i, v), c))
        .collect();
    let jeu = JeuCatalogue::recu(&manifeste, &hash, &canons).unwrap();
    assert_eq!(jeu.versions().len(), p.nb_versions);

    // Mise à jour programmée : nouvelle version du prix de la bière, nouvelle publication.
    let mut biere = catalogue_test()
        .unwrap()
        .versions
        .into_iter()
        .find(|v| matches!(&v.contenu, Contenu::Prix(x) if x.article.ends_with("402")))
        .unwrap();
    biere.version = 2;
    biere.valide_depuis = "2027-01-11T00:00:00.000Z".to_owned();
    biere.effet = "2027-02-01".to_owned();
    if let Contenu::Prix(x) = &mut biere.contenu {
        x.periodes = vec![PeriodePrix {
            palier_milli: 0,
            debut: "2027-02-01T00:00:00.000Z".to_owned(),
            fin: None,
            montant: 550,
        }];
    }
    let apres = t("2027-01-11T09:00:00.000Z");
    depot
        .importer_catalogue(
            &srv,
            &[VersionScellee::nouvelle(biere).unwrap()],
            &auteur_test(),
            &validateurs(),
            apres,
        )
        .await
        .unwrap();
    let p3 = depot
        .publier_catalogue(&srv, "POSTE", apres, None, &auteur_test())
        .await
        .unwrap();
    assert!(p3.nouvelle);
    assert_ne!(p3.jeu_hash, p.jeu_hash);
    let (_, d3) = verifier_publication(&p3.enregistrement, "E01", "POSTE", &ctx).unwrap();
    assert_eq!(d3.jeu_precedent, Some(p.jeu_hash));
    assert_eq!(d3.nb_nouvelles, 1);

    // Ajout seul en base : UPDATE et DELETE refusés par trigger.
    for sql in [
        "UPDATE referentiel.prix_periode SET montant = 1",
        "DELETE FROM referentiel.jeu",
        "UPDATE referentiel.article_version SET libelle = 'x'",
    ] {
        assert!(sqlx::query(sql).execute(&proprio).await.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn exclusion_de_periodes_btree_gist_pg() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur();
    depot.enroler_serveur(&srv).await.unwrap();
    let extension: Option<String> =
        sqlx::query_scalar("SELECT extname::text FROM pg_extension WHERE extname = 'btree_gist'")
            .fetch_optional(depot.pool())
            .await
            .unwrap();
    assert_eq!(extension.as_deref(), Some("btree_gist"));
    // Prix dont deux périodes du même palier se chevauchent : refusé par la contrainte
    // d'exclusion (I-CAT-08), rien n'est écrit (ni version ni JET).
    let mut prix = catalogue_test()
        .unwrap()
        .versions
        .into_iter()
        .find(|v| matches!(v.contenu, Contenu::Prix(_)))
        .unwrap();
    prix.id = "00000000-0000-4000-8000-00000000ffff".to_owned();
    if let Contenu::Prix(x) = &mut prix.contenu {
        x.periodes.push(PeriodePrix {
            palier_milli: 0,
            debut: "2027-01-05T00:00:00.000Z".to_owned(),
            fin: Some("2027-01-06T00:00:00.000Z".to_owned()),
            montant: 100,
        });
    }
    let erreur = depot
        .importer_catalogue(
            &srv,
            &[VersionScellee::nouvelle(prix).unwrap()],
            &auteur_test(),
            &validateurs(),
            t("2027-01-10T09:00:00.000Z"),
        )
        .await
        .unwrap_err();
    assert!(
        erreur.to_string().contains("excl") || erreur.to_string().contains("conflict"),
        "{erreur}"
    );
    assert_eq!(
        depot
            .tete(srv.source_id())
            .await
            .unwrap()
            .unwrap()
            .dernier_seq,
        0
    );
}

fn serveur_de(source: &str) -> ChaineServeur {
    ChaineServeur::nouvelle(
        SourceId::nouveau(source).unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap()
}

/// Portée d'établissements des articles (D-CAT-31) : la réservation est une nouvelle version
/// (ajout seul), sa colonne dérivée `article_etablissement` est écrite dans la même
/// transaction et protégée par trigger ; le jeu publié pour un autre établissement ne contient
/// ni l'article ni ses prix, celui de l'établissement visé le contient.
#[tokio::test]
async fn portee_d_etablissements_publiee_pg() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let (e01, e02) = (serveur_de("SRV-E01"), serveur_de("SRV-E02"));
    depot.enroler_serveur(&e01).await.unwrap();
    depot.enroler_serveur(&e02).await.unwrap();
    let mut versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let maintenant = t("2027-01-10T09:00:00.000Z");
    // Café réservé à E02 par une version 2 (effet le jour même).
    let cafe = versions
        .iter()
        .find(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == "CAFE"))
        .cloned()
        .unwrap();
    let mut v2 = cafe.version.clone();
    v2.version = 2;
    v2.valide_depuis = "2027-01-10T09:00:00.000Z".to_owned();
    v2.effet = "2027-01-10".to_owned();
    if let Contenu::Article(a) = &mut v2.contenu {
        a.etablissements = vec!["E02".to_owned()];
    }
    versions.push(VersionScellee::nouvelle(v2).unwrap());
    depot
        .importer_catalogue(&e01, &versions, &auteur_test(), &validateurs(), maintenant)
        .await
        .unwrap();
    let portee: Vec<(i32, String)> = sqlx::query_as(
        "SELECT version, etablissement FROM referentiel.article_etablissement \
         WHERE article_id = $1::uuid ORDER BY version, etablissement",
    )
    .bind(&cafe.version.id)
    .fetch_all(depot.pool())
    .await
    .unwrap();
    assert_eq!(portee, [(2, "E02".to_owned())]);
    for sql in [
        "UPDATE referentiel.article_etablissement SET etablissement = 'E01'",
        "DELETE FROM referentiel.article_etablissement",
        "TRUNCATE referentiel.article_etablissement",
    ] {
        assert!(sqlx::query(sql).execute(&proprio).await.is_err(), "{sql}");
    }
    // Ligne fille hors de la transaction de sa version : refusée (I-CAT-02).
    assert!(
        sqlx::query(
            "INSERT INTO referentiel.article_etablissement (article_id, version, etablissement) \
             VALUES ($1::uuid, 2, 'E03')",
        )
        .bind(&cafe.version.id)
        .execute(&proprio)
        .await
        .is_err()
    );

    let contient_cafe = |jeu: &JeuCatalogue| {
        jeu.versions().iter().any(|v| match &v.version.contenu {
            Contenu::Article(a) => a.code == "CAFE",
            Contenu::Prix(p) => p.article == cafe.version.id,
            _ => false,
        })
    };
    for (srv, etab, attendu) in [(&e01, "E01", false), (&e02, "E02", true)] {
        let p = depot
            .publier_catalogue_etablissement(srv, etab, "POSTE", maintenant, None, &auteur_test())
            .await
            .unwrap();
        let manifeste = depot
            .manifeste_jeu(etab, &p.jeu_hash)
            .await
            .unwrap()
            .unwrap();
        let cles: Vec<(String, String, u32)> =
            tilo_fiscal::referentiel::decoder_manifeste(&manifeste)
                .unwrap()
                .into_iter()
                .map(|m| (m.domaine, m.objet_id, m.version))
                .collect();
        let canons: BTreeMap<(String, String, u32), Vec<u8>> = depot
            .versions_catalogue(&cles)
            .await
            .unwrap()
            .into_iter()
            .map(|(d, i, n, c)| ((d, i, n), c))
            .collect();
        let jeu = JeuCatalogue::recu(&manifeste, &p.jeu_hash, &canons).unwrap();
        assert_eq!(contient_cafe(&jeu), attendu, "{etab}");
        let d = tilo_fiscal::temps::DateMetier::depuis_texte("2027-01-10").unwrap();
        assert_eq!(
            jeu.article_vendable("CAFE", etab, maintenant.ms_unix(), d)
                .is_ok(),
            attendu
        );
    }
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

/// LEG-CAT-11, TECH-CAT-11 : un prix baissé entre la saisie d'une réduction annoncée et son début
/// bloque la publication, tant que la promotion garde l'ancien prix de référence. Un établissement
/// que la promotion ne vise pas publie normalement.
#[tokio::test]
async fn reference_en_baisse_refusee_a_la_publication_pg() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let (e01, e02) = (serveur_de("SRV-E01"), serveur_de("SRV-E02"));
    depot.enroler_serveur(&e01).await.unwrap();
    depot.enroler_serveur(&e02).await.unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let cafe = versions
        .iter()
        .find(|v| matches!(&v.version.contenu, Contenu::Article(a) if a.code == "CAFE"))
        .unwrap()
        .version
        .id
        .clone();
    let (jour, debut) = ("2027-01-10T09:00:00.000Z", "2027-01-20T00:00:00.000Z");
    let promotion = |numero: u32, reference: i64| {
        VersionScellee::nouvelle(VersionCatalogue {
            id: "00000000-0000-4000-8000-00000000f001".to_owned(),
            version: numero,
            valide_depuis: jour.to_owned(),
            effet: "2027-01-10".to_owned(),
            contenu: Contenu::ReglePrix(ContenuPromotion {
                code: "SOLDES".to_owned(),
                libelle: "Soldes".to_owned(),
                valeur: ValeurPromotion::RemisePourcent(5000),
                debut: debut.to_owned(),
                fin: None,
                etablissements: vec!["E01".to_owned()],
                cibles: vec![CiblePromotion::Article(cafe.clone())],
                exclusions: Vec::new(),
                quantite_min_milli: 0,
                cumulable: false,
                priorite: 0,
                actif: true,
                annonce_reduction: true,
                prix_reference: vec![PrixReferencePromotion {
                    article: cafe.clone(),
                    montant: reference,
                    methode: MethodeReference::PlusBas30j,
                    fenetre_debut: "2026-12-21T00:00:00.000Z".to_owned(),
                    fenetre_fin: debut.to_owned(),
                }],
            }),
        })
        .unwrap()
    };
    // Le café passe à 1,50 € avant le début de la promotion.
    let baisse = versions
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == cafe))
        .max_by_key(|v| v.version.version)
        .map(|v| {
            let mut v = v.version.clone();
            v.version += 1;
            v.valide_depuis = jour.to_owned();
            v.effet = "2027-01-10".to_owned();
            if let Contenu::Prix(p) = &mut v.contenu {
                p.periodes = vec![PeriodePrix {
                    palier_milli: 0,
                    debut: jour.to_owned(),
                    fin: None,
                    montant: 150,
                }];
            }
            VersionScellee::nouvelle(v).unwrap()
        })
        .unwrap();
    let importer = async |v: &[VersionScellee]| {
        depot
            .importer_catalogue(&e01, v, &auteur_test(), &validateurs(), t(jour))
            .await
            .unwrap();
    };
    importer(&versions).await;
    importer(&[promotion(1, 180)]).await;
    let apres = t("2027-01-11T09:00:00.000Z");
    let publier = async |s: &ChaineServeur| {
        depot
            .publier_catalogue(s, "POSTE", apres, None, &auteur_test())
            .await
    };
    assert!(publier(&e01).await.unwrap().nouvelle);
    importer(&[baisse]).await;
    let motif = publier(&e01).await.unwrap_err().to_string();
    for attendu in ["SOLDES", "CAFE", "1,80", "1,50", "nouvelle version"] {
        assert!(motif.contains(attendu), "{attendu} absent : {motif}");
    }
    let apercu = depot.apercu_catalogue("E01", "POSTE", apres).await.unwrap();
    assert!(apercu.coherence.is_err_and(|m| motif.contains(&m)));
    assert!(publier(&e02).await.unwrap().nouvelle);
    importer(&[promotion(2, 150)]).await;
    assert!(publier(&e01).await.unwrap().nouvelle);
}
