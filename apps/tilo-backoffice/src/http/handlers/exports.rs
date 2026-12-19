//! Exports de contrôle déclenchés depuis l'interface (F-FIS-13, F-SEC-05) : droit
//! `EXPORT_CONTROLE` exigé (REF § 9.1). L'export relit le registre **sans l'écrire** (instantané
//! `REPEATABLE READ`, `READ ONLY`) et contient toutes les chaînes, JET compris ; il est
//! vérifiable par `tilo-verify base --pg-export`.

use laravel::http::File;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit, ExportControle};
use crate::services::exports::{self, Exports};
use crate::services::registre::Registre;

/// Export affiché.
#[derive(Clone, Debug, Serialize)]
pub struct VueExport {
    /// Clé.
    pub id: u64,
    /// Répertoire.
    pub nom: String,
    /// Demandeur.
    pub demandeur: String,
    /// Finalité.
    pub finalite: String,
    /// Date de l'export.
    pub cree_le: String,
    /// Sources exportées.
    pub sources: i64,
    /// Enregistrements exportés (JET compris).
    pub enregistrements: i64,
    /// Jeux de référentiel.
    pub jeux: i64,
    /// Clés du trousseau.
    pub cles: i64,
    /// Fichiers téléchargeables.
    pub fichiers: Vec<&'static str>,
}

/// Liste des exports.
pub async fn index(
    service: Inject<Exports>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::ExportControle)?;
    let liste = ExportControle::query()
        .order_by(ExportControle::id.desc())
        .limit(100)
        .get()
        .await?;
    let exports: Vec<VueExport> = liste
        .iter()
        .map(|e| VueExport {
            id: e.id,
            nom: e.nom.clone(),
            demandeur: e.demandeur.clone(),
            finalite: e.finalite.clone(),
            cree_le: e.created_at.to_string(),
            sources: e.sources,
            enregistrements: e.enregistrements,
            jeux: e.jeux,
            cles: e.cles,
            fichiers: service.presents(e),
        })
        .collect();
    Ok(inertia::render("Exports/Index", props! { exports }))
}

/// Déclenche un export de contrôle complet.
pub async fn store(
    registre: Inject<Registre>,
    service: Inject<Exports>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::ExportControle)?;
    match exports::exporter(&service, registre.depot(), &compte).await? {
        Ok(e) => inertia::flash(
            "succes",
            format!(
                "Export de contrôle écrit : {} ({} enregistrement(s), JET compris).",
                e.nom, e.enregistrements
            ),
        )?,
        Err(motif) => inertia::flash("erreur", format!("Export refusé : {motif}"))?,
    }
    Ok(Redirect::to("/exports"))
}

/// Télécharge un fichier d'un export.
pub async fn telecharger(
    service: Inject<Exports>,
    Authenticated(compte): Authenticated<Compte>,
    Params((id, fichier)): Params<(u64, String)>,
) -> laravel::Result<File> {
    exiger_droit(&compte, Droit::ExportControle)?;
    let Some(export) = ExportControle::find(id).await? else {
        return Err(laravel::abort(404));
    };
    let Some((chemin, nom)) = service.fichier(&export, &fichier) else {
        return Err(laravel::abort(404));
    };
    tracing::info!(demandeur = %compte.identifiant, export = %export.nom, fichier = nom, "téléchargement d'un export de contrôle");
    Ok(File::download(chemin).name(format!("{}-{nom}", export.nom)))
}
