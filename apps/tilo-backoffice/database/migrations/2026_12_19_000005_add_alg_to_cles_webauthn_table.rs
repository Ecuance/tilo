// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Algorithme COSE de chaque clé WebAuthn (D-REF-06 tranchée le 2026-12-19) : `-35` (ES384,
/// préféré) ou `-7` (ES256, toléré pour l'ouverture de session). Les clés enrôlées avant cette
/// migration étaient toutes ES384.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("cles_webauthn", |table| {
            table.integer("alg").default(-35);
        })
        .await
}
