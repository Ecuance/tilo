// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
use laravel::db::Transaction;

/// Lots de propositions et trace des décisions (D-MCP-02) : `lot` regroupe les propositions
/// d'une même opération (« TVA restauration ») pour une décision unique ; la décision note si
/// elle a été prise par mandat de l'agent (politique `AGENT_MANDATE`) et la plage des JET
/// `PARAM_FISCAL_MODIFIE` inscrits. Simple index d'affichage : la preuve reste la chaîne
/// serveur (versions en ajout seul et JET doublement signés).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("propositions", |table| {
            table.string("lot").nullable();
        })
        .await?;
    tx.schema()
        .alter("decisions_propositions", |table| {
            table.boolean("mandat").nullable();
            table.string("jet_source").nullable();
            table.big_integer("jet_premier").nullable();
            table.big_integer("jet_dernier").nullable();
        })
        .await
}
