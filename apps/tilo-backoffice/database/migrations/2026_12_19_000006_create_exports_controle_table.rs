// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Journal technique des exports de contrôle déclenchés depuis le back-office (F-FIS-13).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("exports_controle", |table| {
            table.id();
            table.foreign_id("compte_id").constrained();
            table.string("demandeur");
            table.string("nom").unique();
            table.string("finalite");
            table.big_integer("sources");
            table.big_integer("enregistrements");
            table.big_integer("jeux");
            table.big_integer("cles");
            table.timestamps();
        })
        .await
}
