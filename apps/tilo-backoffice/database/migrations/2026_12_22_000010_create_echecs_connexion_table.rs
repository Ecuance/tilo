// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Séries d'échecs d'authentification en cours (D-INA-09) : compteur technique qui décide quels
/// échecs sont inscrits au JET, pour qu'un attaquant ne puisse pas gonfler une chaîne jamais
/// purgée. `cle` : `compte:<id>`, ou `INCONNU` pour tous les identifiants inconnus ; jamais la
/// saisie. Aucune donnée fiscale : la preuve est le JET.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("echecs_connexion", |table| {
            table.string("cle").length(64);
            table.primary(["cle"]);
            table.big_integer("consecutifs");
            table.boolean("verrouille");
            table.timestamp_tz("dernier_le");
        })
        .await
}
