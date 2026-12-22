// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Source successeur d'un poste enrôlée par l'administration (ADR 0002, D-INA-10, TECH-NUM-01,
//! MS § 5.5, § 7.5). Ignorés sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun::{Poste, base_neuve};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::canon::{ValeurCanonique, encoder};
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{EvenementJet, Gravite, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::organisation::{
    FicheEtablissement, FichePoste, PerteConstatee, PosteEnregistre, ProfilPoste, Remplacement,
    ValidationOrganisation,
};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement, ErreurDepot, ResultatLot};

fn auteur() -> AuteurAction {
    AuteurAction::nouveau("ADMIN-1", "ADMIN", OrigineAction::Cli, false).unwrap()
}

fn h() -> Horodatage {
    Horodatage::depuis_rfc3339("2027-01-05T10:00:00.000Z").unwrap()
}

fn validateurs() -> Vec<String> {
    vec!["RESP-1".to_owned(), "RESP-2".to_owned()]
}

fn fiche(code: &str) -> FichePoste {
    FichePoste {
        etablissement: "E01".to_owned(),
        code: code.to_owned(),
        libelle: "Caisse 1".to_owned(),
        profil: ProfilPoste::Salle,
    }
}

async fn serveur(depot: &DepotPg) -> ChaineServeur {
    let s = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur de test",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&s).await.unwrap();
    depot
        .creer_etablissement(
            &s,
            &FicheEtablissement {
                code: "E01".to_owned(),
                enseigne: "Essai".to_owned(),
                adresse: "1 rue du Test".to_owned(),
                siret: None,
                territoire_tva: "METROPOLE".to_owned(),
                regime_conso_defaut: "SUR_PLACE".to_owned(),
                fuseau: "Europe/Paris".to_owned(),
            },
            &auteur(),
            ValidationOrganisation::Validateurs(&validateurs()),
            h(),
        )
        .await
        .unwrap();
    s
}

fn demande(p: &Poste, precedente: Option<(&str, Empreinte512)>) -> Enrolement {
    Enrolement {
        source_precedente: precedente.map(|(s, t)| (SourceId::nouveau(s).unwrap(), t)),
        ..p.enrolement()
    }
}

fn remplacement(perte: Option<Option<u64>>) -> Remplacement {
    Remplacement {
        motif: "Sauvegarde ancienne restaurée".to_owned(),
        responsable: "Mme Martin".to_owned(),
        perte: perte.map(|jusqu_a_seq| PerteConstatee {
            jusqu_a_seq,
            estimations: "Z imprimé n° 12, relevé TPE".to_owned(),
        }),
    }
}

async fn remplacer(
    depot: &DepotPg,
    s: &ChaineServeur,
    code: &str,
    d: &Enrolement,
    r: &Remplacement,
) -> Result<PosteEnregistre, ErreurDepot> {
    let v = validateurs();
    let v = ValidationOrganisation::Validateurs(&v);
    depot
        .remplacer_poste(s, &fiche(code), d, r, &auteur(), v, h())
        .await
}

/// Codes et détails (JSON canonique) des JET de la chaîne serveur.
async fn jets(depot: &DepotPg) -> Vec<(String, String, Gravite)> {
    let canons: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT canon FROM fiscal.enregistrement WHERE source_id = 'SRV-E01' ORDER BY seq",
    )
    .fetch_all(depot.pool())
    .await
    .unwrap();
    canons
        .iter()
        .map(|c| {
            let e = EvenementJet::depuis_canon(c).unwrap();
            let d = encoder(&ValeurCanonique::Objet(e.details.clone())).unwrap();
            (
                e.code.nom().to_owned(),
                String::from_utf8(d).unwrap(),
                e.gravite,
            )
        })
        .collect()
}

#[tokio::test]
async fn poste_remplace_trace_et_ancienne_source_close() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let ancien = Poste::nouveau("P-E01-P01");
    let v = validateurs();
    let v = ValidationOrganisation::Validateurs(&v);
    depot
        .enroler_poste(
            &srv,
            &fiche("P01"),
            &demande(&ancien, None),
            &auteur(),
            v,
            h(),
        )
        .await
        .unwrap();
    let genese = depot.tete(&ancien.source).await.unwrap().unwrap();
    let mut etat = EtatChaine::depuis_genese(ancien.source.clone(), genese.dernier_hash);
    let lot = ancien.tickets(&mut etat, 1, 3);
    depot
        .ingerer_lot(&ancien.source, &lot, b"{}")
        .await
        .unwrap();
    let avant = jets(&depot).await;

    let nouveau = Poste::nouveau("P-E01-P01B");
    let bonne = demande(&nouveau, Some(("P-E01-P01", lot[2].hash)));
    // Refus sans rien écrire : tête périmée, perte déjà reçue, sans prédécesseur, autre poste, ou
    // remplacement par l'enrôlement simple (aucun JET de remplacement).
    let perimee = demande(&nouveau, Some(("P-E01-P01", lot[1].hash)));
    let r = remplacement(None);
    assert!(remplacer(&depot, &srv, "P01B", &perimee, &r).await.is_err());
    let deja = remplacement(Some(Some(3)));
    assert!(
        remplacer(&depot, &srv, "P01B", &bonne, &deja)
            .await
            .is_err()
    );
    let sans = demande(&nouveau, None);
    assert!(remplacer(&depot, &srv, "P01B", &sans, &r).await.is_err());
    assert!(remplacer(&depot, &srv, "P02B", &bonne, &r).await.is_err());
    let simple = depot
        .enroler_poste(&srv, &fiche("P01B"), &bonne, &auteur(), v, h())
        .await;
    assert!(simple.is_err());
    assert_eq!(jets(&depot).await, avant);
    assert!(depot.tete(&nouveau.source).await.unwrap().is_none());

    // Remplacement avec une perte constatée : une seule transaction, trois JET de plus que la fiche.
    assert_eq!(depot.code_successeur("E01", "P01").await.unwrap(), "P01B");
    let perte = remplacement(Some(Some(7)));
    let p = remplacer(&depot, &srv, "P01B", &bonne, &perte)
        .await
        .unwrap();
    assert_eq!(p.source, "P-E01-P01B");
    let apres = jets(&depot).await;
    let neufs = &apres[avant.len()..];
    let codes: Vec<&str> = neufs.iter().map(|(c, _, _)| c.as_str()).collect();
    assert_eq!(
        codes,
        [
            "CLE_ENROLEMENT",
            "PARAM_FISCAL_MODIFIE",
            "SOURCE_REMPLACEE",
            "PERTE_DONNEES"
        ]
    );
    let hash = lot[2].hash.en_hex();
    assert_eq!(
        neufs[2].1,
        format!(
            r#"{{"ancienne":"P-E01-P01","motif":"Sauvegarde ancienne restaurée","nouvelle":"P-E01-P01B","tete_ancienne":{{"hash":"{hash}","seq":3}}}}"#
        )
    );
    assert_eq!(neufs[3].2, Gravite::Critique);
    assert_eq!(
        neufs[3].1,
        r#"{"dernier_seq_connu":3,"estimations":"Z imprimé n° 12, relevé TPE","intervalle_perdu":{"a":7,"de":4},"responsable":"Mme Martin","source":"P-E01-P01"}"#
    );
    let postes = depot.postes(Some("E01")).await.unwrap();
    assert_eq!(postes[0].remplace_par.as_deref(), Some("P-E01-P01B"));
    assert_eq!(postes[1].remplace_par, None);

    // L'ancienne source n'accepte plus rien de nouveau ; un renvoi reste acquitté.
    let suite = ancien.tickets(&mut etat, 4, 4);
    let r = depot
        .ingerer_lot(&ancien.source, &suite, b"{}")
        .await
        .unwrap();
    assert_eq!(r, ResultatLot::SourceBloquee);
    let r = depot
        .ingerer_lot(&ancien.source, &lot, b"{}")
        .await
        .unwrap();
    assert!(matches!(
        r,
        ResultatLot::Accepte {
            idempotent: true,
            ..
        }
    ));
    // Un seul successeur par source ; la génération suivante remplace le successeur.
    let autre = demande(
        &Poste::nouveau("P-E01-P01C"),
        Some(("P-E01-P01", lot[2].hash)),
    );
    let r = remplacement(Some(None));
    assert!(remplacer(&depot, &srv, "P01C", &autre, &r).await.is_err());
    let tete = depot.tete(&nouveau.source).await.unwrap().unwrap();
    assert_eq!(depot.code_successeur("E01", "P01B").await.unwrap(), "P01C");
    let suivant = demande(
        &Poste::nouveau("P-E01-P01C"),
        Some(("P-E01-P01B", tete.dernier_hash)),
    );
    remplacer(&depot, &srv, "P01C", &suivant, &r).await.unwrap();
    let dernier = jets(&depot).await.pop().unwrap();
    assert!(
        dernier
            .1
            .contains(r#""intervalle_perdu":{"a":"INCONNU","de":1}"#),
        "{}",
        dernier.1
    );
}

/// Un lot de l'ancienne source et le remplacement en même temps : la tête engagée est toujours la
/// dernière de l'ancienne chaîne, quel que soit l'ordre.
#[tokio::test]
async fn remplacement_et_lot_simultanes() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let ancien = Poste::nouveau("P-E01-P01");
    let mut etat = ancien.enroler(&depot).await;
    let lot = ancien.tickets(&mut etat, 1, 1);
    depot
        .ingerer_lot(&ancien.source, &lot, b"{}")
        .await
        .unwrap();
    let suite = ancien.tickets(&mut etat, 2, 2);
    let nouveau = Poste::nouveau("P-E01-P01B");
    let d = demande(&nouveau, Some(("P-E01-P01", lot[0].hash)));
    let r = remplacement(None);
    let (remplace, ingere) = tokio::join!(
        remplacer(&depot, &srv, "P01B", &d, &r),
        depot.ingerer_lot(&ancien.source, &suite, b"{}")
    );
    let tete = depot.tete(&ancien.source).await.unwrap().unwrap();
    match ingere.unwrap() {
        ResultatLot::SourceBloquee => {
            remplace.unwrap();
            assert_eq!(tete.dernier_hash, lot[0].hash);
        }
        ResultatLot::Accepte { .. } => assert!(remplace.is_err()),
        autre => panic!("{autre:?}"),
    }
}
