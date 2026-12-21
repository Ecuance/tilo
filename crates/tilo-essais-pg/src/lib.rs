// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de test PostgreSQL partagés (dev-dependency seulement, jamais dans un binaire livré).
//!
//! Les tests PostgreSQL créent une base neuve par test (`CREATE DATABASE`, nom à base de pid),
//! mais les **rôles** `caisse_app` et `caisse_lecture` (migration `0001_socle`, I-INA-02) sont
//! communs au cluster. Deux processus de test simultanés (deux worktrees d'agents, ou
//! `cargo nextest` qui lance un processus par test) se heurtent alors sur le catalogue partagé
//! `pg_authid` : `tuple concurrently updated` sur `ALTER ROLE`, doublon sur `CREATE ROLE`
//! (mesuré : docs/dev/productivite.md). Des `CREATE DATABASE` simultanés échouent aussi par
//! intermittence sur la base de développement partagée. Les `tokio::sync::Mutex` statiques des
//! bancs d'essai ne sérialisent qu'à l'intérieur d'un processus.
//!
//! [`verrou_cluster`] prend un verrou consultatif (`pg_advisory_lock`) sur la base d'administration
//! désignée par `TILO_TEST_DATABASE_URL`, la même pour tous les processus : il sérialise les
//! migrations et les modifications de rôles entre processus. Le verrou est rendu quand la garde
//! est libérée ou abandonnée (fin de session, y compris si le test panique).
//!
//! Aucune donnée fiscale réelle n'est concernée : ces bases sont des bases de test jetables.

use sqlx::{Connection, PgConnection};

/// Variable d'environnement de l'URL PostgreSQL de test (rôle autorisé à créer des bases).
pub const VARIABLE_URL: &str = "TILO_TEST_DATABASE_URL";

/// Clé du verrou consultatif de cluster (« tiloRole » en ASCII).
pub const CLE_VERROU_CLUSTER: i64 = 0x7469_6c6f_526f_6c65;

/// Garde du verrou de cluster : le verrou est tenu tant que la garde vit.
#[derive(Debug)]
pub struct VerrouCluster {
    connexion: PgConnection,
    cle: i64,
}

impl VerrouCluster {
    /// Crée une base de test neuve `nom`, sous le verrou. Une base de même nom laissée par un
    /// processus mort est d'abord supprimée : les noms reposent sur le pid, que Windows réutilise
    /// vite, et les bases de test ne sont jamais supprimées en fin de test (`database … already
    /// exists` mesuré, docs/dev/productivite.md). Seul un nom de base de test
    /// ([`est_base_de_test`]) est accepté : jamais la base de développement ni une base réelle.
    ///
    /// # Errors
    /// Nom hors des préfixes de test (`sqlx::Error::Configuration`), base encore ouverte par un
    /// autre processus, ou erreur PostgreSQL.
    pub async fn creer_base_neuve(&mut self, nom: &str) -> Result<(), sqlx::Error> {
        if !est_base_de_test(nom) {
            return Err(sqlx::Error::Configuration(
                format!("{nom} n'est pas un nom de base de test").into(),
            ));
        }
        // Nom validé par est_base_de_test (préfixe connu, chiffres et « _ ») : aucune injection.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {nom}"
        )))
        .execute(&mut self.connexion)
        .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nom}")))
            .execute(&mut self.connexion)
            .await?;
        Ok(())
    }

    /// Rend le verrou explicitement et ferme la connexion.
    ///
    /// # Errors
    /// Erreur PostgreSQL au déverrouillage ou à la fermeture.
    pub async fn liberer(mut self) -> Result<(), sqlx::Error> {
        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(self.cle)
            .execute(&mut self.connexion)
            .await?;
        self.connexion.close().await
    }
}

/// Prend le verrou de cluster sur la base d'administration de `TILO_TEST_DATABASE_URL`, en
/// attendant qu'un autre processus le rende. À tenir pendant `CREATE DATABASE`,
/// `DepotPg::migrer` et toute modification de rôle (`ALTER ROLE`, `CREATE ROLE`).
///
/// # Errors
/// `TILO_TEST_DATABASE_URL` absente (`sqlx::Error::Configuration`) ou erreur PostgreSQL.
pub async fn verrou_cluster() -> Result<VerrouCluster, sqlx::Error> {
    let url = std::env::var(VARIABLE_URL)
        .map_err(|_| sqlx::Error::Configuration(format!("{VARIABLE_URL} absente").into()))?;
    verrou_cluster_sur(&url).await
}

/// Comme [`verrou_cluster`], sur une URL d'administration explicite.
///
/// # Errors
/// Erreur PostgreSQL à la connexion ou au verrouillage.
pub async fn verrou_cluster_sur(url_admin: &str) -> Result<VerrouCluster, sqlx::Error> {
    verrouiller(url_admin, CLE_VERROU_CLUSTER).await
}

async fn verrouiller(url_admin: &str, cle: i64) -> Result<VerrouCluster, sqlx::Error> {
    let mut connexion = PgConnection::connect(url_admin).await?;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(cle)
        .execute(&mut connexion)
        .await?;
    Ok(VerrouCluster { connexion, cle })
}

/// Préfixes des bases de test créées par les bancs d'essai du workspace (suivis d'un pid et,
/// parfois, d'un compteur). Toute base qui n'a pas l'un de ces préfixes est ignorée.
pub const PREFIXES_BASES_DE_TEST: &[&str] = &[
    "tilo_t_",
    "tilo_ar_",
    "tilo_poste_noyau_",
    "tilo_poste_referentiel_",
    "tilo_poste_borne_",
    "tilo_sync_",
    "tilo_srv_",
    "tilo_mcp_fiscal_",
    "tilo_backoffice_edition_",
    "tilo_backoffice_reporting_",
    "tilo_simulateur_",
    "tilo_borne_api_",
];

/// Vrai si `nom` est une base de test jetable : un préfixe connu suivi uniquement de chiffres
/// et de `_` (pid, compteur). La base de développement et les bases réelles n'y répondent pas.
#[must_use]
pub fn est_base_de_test(nom: &str) -> bool {
    PREFIXES_BASES_DE_TEST.iter().any(|p| {
        nom.strip_prefix(p).is_some_and(|reste| {
            reste.starts_with(|c: char| c.is_ascii_digit())
                && reste.chars().all(|c| c.is_ascii_digit() || c == '_')
        })
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn reconnaissance_des_bases_de_test() {
        assert!(est_base_de_test("tilo_t_1234_0"));
        assert!(est_base_de_test("tilo_mcp_fiscal_98765"));
        assert!(!est_base_de_test("tilo_dev"));
        assert!(!est_base_de_test("tilo_t_"));
        assert!(!est_base_de_test("tilo_t_abc"));
        assert!(!est_base_de_test("tilo_backoffice_fiscal_test_0123abcd"));
        assert!(!est_base_de_test("tilo_backoffice_test_1"));
        assert!(!est_base_de_test("postgres"));
    }

    #[tokio::test]
    async fn base_neuve_meme_si_orpheline() {
        let Ok(url) = std::env::var(VARIABLE_URL) else {
            eprintln!("{VARIABLE_URL} absente : test PostgreSQL ignoré");
            return;
        };
        let nom = format!("tilo_t_{}_999999", std::process::id());
        let mut garde = verrou_cluster_sur(&url).await.unwrap();
        garde.creer_base_neuve(&nom).await.unwrap();
        // Une seconde création remplace la base orpheline au lieu d'échouer.
        garde.creer_base_neuve(&nom).await.unwrap();
        assert!(garde.creer_base_neuve("tilo_dev").await.is_err());
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE {nom}")))
            .execute(&mut garde.connexion)
            .await
            .unwrap();
        garde.liberer().await.unwrap();
    }

    /// Le verrou est exclusif entre sessions (vérifie aussi que le serveur de test, pgrust en
    /// développement, implémente réellement les verrous consultatifs). Clé propre au processus :
    /// deux lancements simultanés du test (deux worktrees) ne se gênent pas.
    #[tokio::test]
    async fn verrou_exclusif_entre_sessions() {
        let Ok(url) = std::env::var(VARIABLE_URL) else {
            eprintln!("{VARIABLE_URL} absente : test PostgreSQL ignoré");
            return;
        };
        let cle = CLE_VERROU_CLUSTER ^ i64::from(std::process::id());
        let garde = verrouiller(&url, cle).await.unwrap();
        let mut autre = PgConnection::connect(&url).await.unwrap();
        let pris: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(cle)
            .fetch_one(&mut autre)
            .await
            .unwrap();
        assert!(!pris, "verrou de cluster pris deux fois");
        garde.liberer().await.unwrap();
        let pris: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(cle)
            .fetch_one(&mut autre)
            .await
            .unwrap();
        assert!(pris, "verrou de cluster non rendu");
        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(cle)
            .execute(&mut autre)
            .await
            .unwrap();
    }
}
