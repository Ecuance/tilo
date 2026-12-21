// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Propositions de modification des paramètres fiscaux (double validation, REF § 1.5) et leurs
/// décisions. Données de flux de travail du back-office : la donnée fiscale n'est écrite qu'à la
/// validation, par `tilo-store-pg` (versions en ajout seul + JET `PARAM_FISCAL_MODIFIE`).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("propositions", |table| {
            table.id();
            table.foreign_id("compte_id").constrained();
            table.string("auteur");
            table.string("nature");
            table.text("resume");
            table.long_text("versions");
            table.string("empreinte").length(128);
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("decisions_propositions", |table| {
            table.id();
            table.foreign_id("proposition_id").constrained();
            table.unique(["proposition_id"]);
            table.foreign_id("compte_id").constrained();
            table.string("validateur");
            table.string("decision");
            table.text("motif").nullable();
            table.timestamps();
        })
        .await
}
