// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! TECH-JET-01 : codes JET ouverts aux outils d'administration (back-office, MCP). Les
//! connexions refusées et les déconnexions s'inscrivent ; tout code hors liste reste refusé.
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

fn t0() -> Horodatage {
    Horodatage::depuis_rfc3339("2027-01-10T09:00:00.000Z").unwrap()
}

fn source() -> SourceId {
    SourceId::nouveau("SRV-E01").unwrap()
}

async fn serveur(depot: &DepotPg) -> ChaineServeur {
    let s = ChaineServeur::nouvelle(
        source(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap(),
    )
    .unwrap();
    depot.enroler_serveur(&s).await.unwrap();
    s
}

#[tokio::test]
async fn echec_de_connexion_et_deconnexion_inscrits() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let echec = vec![
        ("methode", ValeurCanonique::chaine("MOT_DE_PASSE")),
        ("identifiant", ValeurCanonique::chaine("INCONNU")),
        ("echecs_consecutifs", ValeurCanonique::Entier(1)),
    ];
    let sortie = vec![("motif", ValeurCanonique::chaine("MANUELLE"))];
    for (code, details) in [
        (CodeJet::EchecConnexion, echec),
        (CodeJet::Deconnexion, sortie),
    ] {
        let enr = depot
            .journaliser_administration(&srv, code, None, details, t0())
            .await
            .unwrap();
        let relu = depot
            .lire_enregistrement("SRV-E01", enr.en_tete.seq.get())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(EvenementJet::depuis_canon(&relu.canon).unwrap().code, code);
    }
}

#[tokio::test]
async fn code_hors_liste_refuse() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let avant = depot.tete(&source()).await.unwrap();
    for code in [CodeJet::VersionLogiciel, CodeJet::AnomalieIntegrite] {
        let e = depot
            .journaliser_administration(&srv, code, None, vec![], t0())
            .await
            .unwrap_err();
        assert!(e.to_string().contains("non autorisé"), "{e}");
    }
    assert_eq!(
        depot.tete(&source()).await.unwrap(),
        avant,
        "rien d'inscrit"
    );
}
