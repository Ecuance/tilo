// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc signé : registre fiscal neuf, propre au processus, et chaîne `SRV-E01` dont les clés sont
//! lues dans des fichiers PKCS#8.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use laravel::Application;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::DepotPg;

pub const SERVEUR: &str = "SRV-E01";

pub struct Banc {
    pub url: String,
    pub cle_pq: PathBuf,
    pub cle_cl: PathBuf,
}

static BANC: OnceLock<Banc> = OnceLock::new();

/// Registre neuf (pid) et clés de la chaîne serveur en PKCS#8.
pub fn banc() -> &'static Banc {
    BANC.get_or_init(|| {
        let admin =
            std::env::var("TILO_TEST_DATABASE_URL").expect("TILO_TEST_DATABASE_URL requise");
        let nom = format!("tilo_backoffice_reporting_{}_1", std::process::id());
        let (racine, _) = admin.rsplit_once('/').expect("URL PostgreSQL");
        let url = format!("{racine}/{nom}");
        let cible = url.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
                cluster.creer_base_neuve(&nom).await.unwrap();
                let depot = DepotPg::connecter(&cible).await.unwrap();
                depot.migrer().await.unwrap();
            });
        })
        .join()
        .unwrap();
        let dossier = tempfile::tempdir().unwrap().keep();
        let cle_pq = dossier.join("mldsa87.pk8");
        let cle_cl = dossier.join("ecdsa-p384.pk8");
        let pq = SignataireMlDsa87::generer().unwrap().vers_pkcs8().unwrap();
        let cl = SignataireEcdsaP384::generer()
            .unwrap()
            .vers_pkcs8()
            .unwrap();
        tilo_tls::fichiers::creer_secret(&cle_pq, pq.octets()).unwrap();
        tilo_tls::fichiers::creer_secret(&cle_cl, cl.octets()).unwrap();
        Banc {
            url,
            cle_pq,
            cle_cl,
        }
    })
}

pub fn configuration(cle_pq: &std::path::Path) -> laravel::foundation::ApplicationBuilder {
    let b = banc();
    app::testing::configure()
        .with_env("TILO_DATABASE_URL", b.url.clone())
        .with_env("TILO_SERVEUR_SOURCE", SERVEUR.to_owned())
        .with_env("TILO_SIREN", "123456789".to_owned())
        .with_env("TILO_CLE_MLDSA87", cle_pq.to_string_lossy().into_owned())
        .with_env(
            "TILO_CLE_ECDSA_P384",
            b.cle_cl.to_string_lossy().into_owned(),
        )
}

pub fn app_signee() -> Application {
    configuration(&banc().cle_pq).create()
}

pub async fn evenements(code: CodeJet) -> Vec<EvenementJet> {
    let depot = DepotPg::connecter(&banc().url).await.unwrap();
    let mut sortie = Vec::new();
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement(SERVEUR, seq).await.unwrap() {
        if let Ok(e) = EvenementJet::depuis_canon(&enr.canon)
            && e.code == code
        {
            sortie.push(e);
        }
        seq += 1;
    }
    sortie
}
