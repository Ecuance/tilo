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

mod commun;

use std::collections::BTreeMap;

use commun::base_neuve;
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
use tilo_referentiel::modele::{Contenu, PeriodePrix};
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

#[tokio::test]
async fn import_publication_et_lecture_pg() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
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
        assert!(
            sqlx::query(sql).execute(depot.pool()).await.is_err(),
            "{sql}"
        );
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
