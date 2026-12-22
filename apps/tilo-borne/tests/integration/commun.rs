// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Base neuve des tests de la borne, sous les droits réels du service.

use tilo_store_pg::DepotPg;

/// Base migrée, ou `None` (test ignoré) si aucune base n'est disponible ni exigée. Le dépôt
/// travaille sous `caisse_app` (I-INA-02) ; l'URL rendue est celle du propriétaire.
pub async fn base_neuve(suffixe: &str) -> Option<(DepotPg, String)> {
    let url = tilo_essais_pg::url_de_test()?;
    // Nom construit localement (pid, rang du test) : pas d'entrée externe.
    let nom = format!("tilo_borne_api_{}_{suffixe}", std::process::id());
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url).await.unwrap();
    depot.migrer().await.unwrap();
    depot.pool().close().await;
    let service = DepotPg::connecter(&format!("{url}?options[role]=caisse_app"))
        .await
        .unwrap();
    Some((service, url))
}
