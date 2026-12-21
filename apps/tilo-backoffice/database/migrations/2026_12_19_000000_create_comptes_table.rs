// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Comptes du back-office (schéma `backoffice`, via `search_path`).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("comptes", |table| {
            table.id();
            table.string("identifiant").unique();
            table.string("nom");
            table.string("role");
            table.boolean("actif");
            table.string("password");
            table.remember_token();
            table.timestamps();
        })
        .await
}
