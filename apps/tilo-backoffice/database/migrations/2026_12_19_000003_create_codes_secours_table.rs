// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Codes de secours du second facteur : repère en clair, code entier haché en Argon2id.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("codes_secours", |table| {
            table.id();
            table.foreign_id("compte_id").constrained().cascade_on_delete();
            table.string("repere").length(8);
            table.string("empreinte");
            table.boolean("utilise");
            table.timestamps();
            table.index(["compte_id", "repere"]);
        })
        .await
}
