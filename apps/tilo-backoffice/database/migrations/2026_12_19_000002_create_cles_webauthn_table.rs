// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Clés WebAuthn ES384 des comptes back-office (second facteur, D-REF-06).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("cles_webauthn", |table| {
            table.id();
            table.foreign_id("compte_id").constrained().cascade_on_delete();
            table.binary("poignee");
            table.binary("identifiant").unique();
            table.binary("cle_publique");
            table.binary("aaguid");
            table.string("nom");
            table.big_integer("compteur");
            table.boolean("uv");
            table.timestamps();
        })
        .await
}
