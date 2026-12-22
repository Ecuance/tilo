// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Retrait daté d'une clé de sécurité perdue ou volée (D-REF-06) : la ligne n'est jamais effacée.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("cles_webauthn", |table| {
            table.timestamp("revoquee_le").nullable();
        })
        .await
}
