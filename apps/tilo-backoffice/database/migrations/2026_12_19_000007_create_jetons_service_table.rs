// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Jetons de service (serveur MCP d'administration, D-MCP-01) : chaque jeton est lié à un compte
/// back-office et porte un rôle plafond. Seule l'empreinte Argon2id du secret est stockée ; le
/// préfixe public sert à retrouver le jeton sans balayer les empreintes. Révocation par date
/// (aucune donnée fiscale dans cette table).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("jetons_service", |table| {
            table.id();
            table.foreign_id("compte_id").constrained();
            table.string("prefixe").unique();
            table.string("libelle");
            table.string("role");
            table.text("empreinte");
            table.string("cree_par");
            table.timestamp("expire_le").nullable();
            table.timestamp("revoque_le").nullable();
            table.timestamps();
        })
        .await
}
