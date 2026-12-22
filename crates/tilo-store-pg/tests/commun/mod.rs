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

use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::{DepotPg, Enrolement};

pub mod ticket_reel;
pub use ticket_reel::ticket;

static COMPTEUR: AtomicU32 = AtomicU32::new(0);
static VERROU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Base neuve migrée, ou None (test ignoré) si aucune base n'est disponible ni exigée.
///
/// Le dépôt rendu travaille sous les droits réels du service, `caisse_app` (I-INA-02) ; l'URL
/// rendue est celle du propriétaire, pour ce que le service ne peut pas faire ([`proprietaire`]).
pub async fn base_neuve() -> Option<(DepotPg, String)> {
    let url = tilo_essais_pg::url_de_test()?;
    let _garde = VERROU.lock().await; // rôles de cluster : migrations en série
    let nom = format!(
        "tilo_t_{}_{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::SeqCst)
    );
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid + compteur) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url_test = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url_test).await.unwrap();
    depot.migrer().await.unwrap();
    depot.pool().close().await;
    let depot = DepotPg::connecter(&url_sous_role(&url_test, "caisse_app"))
        .await
        .unwrap();
    Some((depot, url_test))
}

/// URL dont chaque connexion prend le rôle `role` dès l'ouverture, sans mot de passe à créer.
pub fn url_sous_role(url: &str, role: &str) -> String {
    let separateur = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separateur}options[role]={role}")
}

/// Connexion du propriétaire de la base : falsifications et lectures que le service ne peut pas
/// faire.
pub async fn proprietaire(url: &str) -> sqlx::PgPool {
    sqlx::PgPool::connect(url).await.unwrap()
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
            politique: if source.starts_with("F-") {
                PolitiqueVerification::pol_fr_ecole_2027_1()
            } else {
                PolitiqueVerification::pol_fr_2027_1()
            },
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
        (de..=a)
            .map(|n| self.sceller(etat, ticket(&self.source, n)))
            .collect()
    }
}

pub fn politiques() -> RegistrePolitiques {
    RegistrePolitiques::par_defaut()
}
