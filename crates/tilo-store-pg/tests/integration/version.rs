// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! TECH-VERS-01, INV-INALT-14 : `VERSION_LOGICIEL` dans une chaîne serveur — empreinte du
//! périmètre fiscal, `perimetre_fiscal_modifie` calculé par comparaison avec la dernière
//! `VERSION_LOGICIEL` de la chaîne (et non plus codé en dur), version de livraison (D-STO-18).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::base_neuve;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::{ChaineServeur, DepotPg};

fn chaine(pq: &[u8], cl: &[u8], version: VersionLogicielle) -> ChaineServeur {
    ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::depuis_pkcs8(pq).unwrap(),
        SignataireEcdsaP384::depuis_pkcs8(cl).unwrap(),
        version,
    )
    .unwrap()
}

async fn param(depot: &DepotPg, srv: &ChaineServeur, n: i64) {
    depot
        .journaliser_administration(
            srv,
            CodeJet::ParamModifie,
            None,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine("parametre")),
                ("id", ValeurCanonique::chaine("essai")),
                ("version", ValeurCanonique::Entier(n)),
                ("hash_contenu", ValeurCanonique::chaine(&"ab".repeat(64))),
                ("resume_diff", ValeurCanonique::chaine("essai")),
                ("auteur", ValeurCanonique::chaine("BO:essai")),
            ],
            Horodatage::depuis_rfc3339("2027-01-10T09:00:00.000Z").unwrap(),
        )
        .await
        .unwrap();
}

async fn versions_logiciel(depot: &DepotPg) -> Vec<EvenementJet> {
    let mut sortie = Vec::new();
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement("SRV-E01", seq).await.unwrap() {
        if let Ok(ev) = EvenementJet::depuis_canon(&enr.canon)
            && ev.code == CodeJet::VersionLogiciel
        {
            sortie.push(ev);
        }
        seq += 1;
    }
    sortie
}

// LEG-VERS-01, TECH-VERS-01 : périmètre fiscal différent, version majeure ; identique, mineure.
#[tokio::test]
async fn version_logiciel_serveur_compare_le_perimetre() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let pq = SignataireMlDsa87::generer().unwrap().vers_pkcs8().unwrap();
    let cl = SignataireEcdsaP384::generer()
        .unwrap()
        .vers_pkcs8()
        .unwrap();
    let ancienne = VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap();
    let v1 = chaine(pq.octets(), cl.octets(), ancienne);
    depot.enroler_serveur(&v1).await.unwrap();
    param(&depot, &v1, 1).await;

    // Nouvelle livraison : aucune VERSION_LOGICIEL antérieure, le périmètre est réputé modifié.
    let livraison = tilo_version::version_livraison().unwrap();
    let v2 = chaine(pq.octets(), cl.octets(), livraison.clone());
    param(&depot, &v2, 2).await;
    // Deux binaires de la même livraison (D-STO-18) : aucune alternance.
    let v2bis = chaine(pq.octets(), cl.octets(), livraison);
    param(&depot, &v2bis, 3).await;
    // Binaire d'une autre version, même périmètre : périmètre non modifié.
    let autre = VersionLogicielle::nouvelle(&format!(
        "0.1.1+{}",
        tilo_version::EMPREINTE_PERIMETRE_FISCAL
    ))
    .unwrap();
    let v3 = chaine(pq.octets(), cl.octets(), autre);
    param(&depot, &v3, 4).await;

    let vl = versions_logiciel(&depot).await;
    assert_eq!(
        vl.len(),
        2,
        "une VERSION_LOGICIEL par changement de livraison"
    );
    let d = |i: usize, cle: &str| vl[i].details.get(cle).cloned().unwrap();
    assert_eq!(
        d(0, "perimetre_fiscal_modifie"),
        ValeurCanonique::Booleen(true)
    );
    assert_eq!(d(0, "majeure"), ValeurCanonique::Booleen(true));
    assert_eq!(
        d(0, "empreinte_version_majeure"),
        ValeurCanonique::chaine(tilo_version::EMPREINTE_PERIMETRE_FISCAL)
    );
    assert_eq!(
        d(0, "justification_ref"),
        ValeurCanonique::chaine(tilo_version::JUSTIFICATION_REF)
    );
    assert_eq!(
        d(1, "perimetre_fiscal_modifie"),
        ValeurCanonique::Booleen(false)
    );
    assert_eq!(d(1, "majeure"), ValeurCanonique::Booleen(false));
    assert_eq!(
        d(1, "version_noyau_fiscal"),
        ValeurCanonique::chaine(&tilo_version::version_noyau())
    );
}
