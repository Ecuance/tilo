// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation en lecture seule du registre fiscal et tableau de bord.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

mod commun;

use app::models::Compte;
use laravel::testing::prelude::*;

#[laravel::test(app = commun::app)]
async fn les_listes_du_registre_s_affichent(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    for (url, composant) in [
        ("/tickets", "Tickets/Index"),
        ("/clotures", "Clotures/Index"),
        ("/journal", "Journal/Index"),
        ("/factures", "Factures/Index"),
    ] {
        app.get(url)
            .acting_as(&compte)
            .await
            .assert_ok()
            .assert_inertia()
            .component(composant)
            .has("elements")
            .has("total")
            .equals("page", 1);
    }
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn un_enregistrement_inconnu_donne_404(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/tickets/P-E99-P99/1")
        .acting_as(&compte)
        .await
        .assert_not_found();
    app.get("/tickets/P-E99-P99/pas-un-nombre")
        .acting_as(&compte)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn aucune_route_ne_modifie_ni_ne_supprime_un_ticket(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    app.delete("/tickets/P-E01-P01/1")
        .acting_as(&compte)
        .await
        .assert_status(405);
    app.put("/tickets/P-E01-P01/1")
        .acting_as(&compte)
        .await
        .assert_status(405);
    Ok(())
}

#[laravel::test(app = commun::app)]
async fn le_tableau_de_bord_agrege_la_periode_demandee(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().create().await?;
    app.get("/?du=2026-12-01&au=2026-12-18")
        .acting_as(&compte)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tableau")
        .equals("du", "2026-12-01")
        .equals("au", "2026-12-18")
        .has("tableau.jours")
        .has("tableau.taux");
    Ok(())
}

/// F-DOC-01, LEG-INALT-01 : factures en lecture seule ; facture inconnue : 404 ; aucune route de
/// modification ni de suppression.
#[laravel::test(app = commun::app)]
async fn les_factures_sont_en_lecture_seule(app: Application) -> laravel::Result<()> {
    let compte = Compte::factory().gestionnaire().create().await?;
    for url in [
        "/factures/SRV-E99-00000001",
        "/factures/SRV-E99-00000001/xml",
    ] {
        app.get(url).acting_as(&compte).await.assert_not_found();
    }
    app.delete("/factures/SRV-E01-00000001")
        .acting_as(&compte)
        .await
        .assert_status(405);
    app.put("/factures/SRV-E01-00000001")
        .acting_as(&compte)
        .await
        .assert_status(405);
    Ok(())
}
