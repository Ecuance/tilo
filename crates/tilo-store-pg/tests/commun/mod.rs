// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai : base PostgreSQL neuve par test (TILO_TEST_DATABASE_URL), clés en mémoire.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::atomic::{AtomicU32, Ordering};

use sqlx::postgres::PgPool;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::{DepotPg, Enrolement};

static COMPTEUR: AtomicU32 = AtomicU32::new(0);
static VERROU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Base neuve migrée, ou None (test ignoré) si TILO_TEST_DATABASE_URL est absente.
pub async fn base_neuve() -> Option<(DepotPg, String)> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let _garde = VERROU.lock().await; // rôles de cluster : migrations en série
    let admin = PgPool::connect(&url).await.unwrap();
    let nom = format!(
        "tilo_t_{}_{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::SeqCst)
    );
    // Nom construit localement (pid + compteur) : pas d'entrée externe.
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nom}")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let (base, _) = url.rsplit_once('/').unwrap();
    let url_test = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url_test).await.unwrap();
    depot.migrer().await.unwrap();
    Some((depot, url_test))
}

pub fn ticket(n: i64) -> Vec<u8> {
    canon::encoder(&ValeurCanonique::objet([
        ("t", ValeurCanonique::chaine("TICKET")),
        ("v", ValeurCanonique::Entier(1)),
        ("numero", ValeurCanonique::Entier(n)),
        ("montant_ttc", ValeurCanonique::Entier(n * 125)),
        ("date_metier", ValeurCanonique::chaine("2027-01-15")),
        (
            "horodatage",
            ValeurCanonique::chaine("2027-01-15T10:42:07.123Z"),
        ),
    ]))
    .unwrap()
}

pub struct Poste {
    pub source: SourceId,
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
    pub politique: PolitiqueVerification,
}

impl Poste {
    pub fn nouveau(source: &str) -> Self {
        Poste {
            source: SourceId::nouveau(source).unwrap(),
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
            politique: PolitiqueVerification::pol_fr_2027_1(),
        }
    }

    pub fn enrolement(&self) -> Enrolement {
        Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: self.source.clone(),
            libelle: "Caisse 3".to_owned(),
            spki_pq: self.pq.spki_der().to_vec(),
            spki_cl: self.cl.spki_der().to_vec(),
            source_precedente: None,
        }
    }

    /// Enrôle le poste et renvoie l'état initial de sa chaîne.
    pub async fn enroler(&self, depot: &DepotPg) -> EtatChaine {
        let genese = depot.enroler(&self.enrolement()).await.unwrap();
        EtatChaine::depuis_genese(self.source.clone(), genese)
    }

    pub fn sceller(&self, etat: &mut EtatChaine, canon: Vec<u8>) -> EnregistrementScelle {
        let signataires: [&dyn Signataire; 2] = [&self.pq, &self.cl];
        let enr = etat
            .sceller(TypeEnr::TICKET, canon, &self.politique, &signataires)
            .unwrap();
        etat.avancer(&enr, &self.politique).unwrap();
        enr
    }

    /// Tickets n = de..=a.
    pub fn tickets(&self, etat: &mut EtatChaine, de: i64, a: i64) -> Vec<EnregistrementScelle> {
        (de..=a).map(|n| self.sceller(etat, ticket(n))).collect()
    }
}

pub fn politiques() -> RegistrePolitiques {
    RegistrePolitiques::par_defaut()
}
