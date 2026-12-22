// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Exports de contrôle déclenchés depuis l'interface (F-FIS-13, F-SEC-05) : droit
//! `EXPORT_CONTROLE` exigé (REF § 9.1). L'export relit le registre dans un instantané
//! (`REPEATABLE READ`, `READ ONLY`) et contient toutes les chaînes, JET compris ; il est
//! vérifiable par `tilo-verify base --pg-export`. Il est ensuite attesté par un enregistrement
//! fiscal `EXPORT` et son miroir JET (auteur : compte, rôle, `BACKOFFICE`, second facteur) : le
//! second facteur est donc exigé (D-REF-06, ADR 0001 addendum 1).

use laravel::http::File;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::handlers::exiger_droit;
use crate::models::{Compte, Droit, ExportControle};
use crate::services::exports::{self, Exports};
use crate::services::registre::Registre;
use crate::services::second_facteur::{self, SecondFacteur};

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
    /// Enregistrement fiscal `EXPORT` qui atteste l'export (`<source> seq <n>`), absent pour un
    /// export antérieur à l'attestation.
    pub trace: Option<String>,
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
            trace: e
                .export_source
                .as_ref()
                .zip(e.export_seq)
                .map(|(s, n)| format!("EXPORT {s} seq {n}")),
            fichiers: service.presents(e),
        })
        .collect();
    Ok(inertia::render("Exports/Index", props! { exports }))
}

/// Déclenche un export de contrôle complet.
pub async fn store(
    registre: Inject<Registre>,
    service: Inject<Exports>,
    facteur: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::ExportControle)?;
    // L'export est attesté par un enregistrement fiscal : c'est une écriture (D-REF-06).
    facteur.exiger(&session, &compte)?;
    let verifie = second_facteur::est_verifie(&session, &compte);
    match exports::exporter(&service, &registre, &compte, verifie).await? {
        Ok(e) => inertia::flash(
            "succes",
            format!(
                "Export de contrôle écrit et attesté : {} ({} enregistrement(s), JET compris ; \
                 enregistrement EXPORT {} seq {}).",
                e.nom,
                e.enregistrements,
                e.export_source.as_deref().unwrap_or("?"),
                e.export_seq.unwrap_or_default()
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
