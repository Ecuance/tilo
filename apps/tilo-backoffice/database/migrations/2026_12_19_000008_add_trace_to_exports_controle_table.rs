// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Référence de l'enregistrement fiscal `EXPORT` qui atteste chaque export (F-FIS-13, INA
/// § 6.4.11) : source et position dans la chaîne serveur. Simple index d'affichage : la preuve
/// est l'enregistrement chaîné et doublement signé, pas cette table. Vides pour les exports
/// antérieurs à l'attestation.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("exports_controle", |table| {
            table.string("export_source").nullable();
            table.big_integer("export_seq").nullable();
        })
        .await
}
