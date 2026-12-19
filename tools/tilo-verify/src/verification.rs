//! Orchestration de la vérification d'un export, source par source.
//!
//! Pour chaque source déclarée : [`verifier_chaine`] depuis la genèse (ou la reprise), avec la
//! tête attendue si elle est fournie (INV-INALT-10, troncature), puis [`verifier_journal`] sur
//! les événements JET (INV-INALT-09, INV-INALT-14). Aucune correction automatique : tout écart est
//! rapporté (CLAUDE.md règle 1).

use std::collections::BTreeMap;

use tilo_fiscal::chaine::{ContexteVerification, TeteAttendue, verifier_chaine};
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::signature::{Verificateur, verificateurs_croises};

use crate::lecture::{ChaineLue, ErreurLecture, Export};
use crate::rapport::{AnomalieRapport, Rapport, RapportSource, Tete, Verdict, code_nature};

/// Options de vérification.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Têtes attendues données en ligne de commande (prioritaires sur `sources.json`).
    pub tetes: BTreeMap<SourceId, TeteAttendue>,
    /// Exiger une tête attendue pour chaque source (sinon : erreur d'usage).
    pub exiger_tete: bool,
}

/// Implémentations utilisées, pour le rapport.
pub const IMPLEMENTATIONS: &str =
    "aws-lc-rs ET RustCrypto (accord des deux exigé) ; ML-DSA-87 (0x0101) et ECDSA P-384 (0x0201)";

/// Vérifie un export lu. Erreur seulement pour une entrée incomplète (tête exigée absente, tête
/// donnée pour une source inconnue).
pub fn verifier_export(export: &Export, options: &Options) -> Result<Rapport, ErreurLecture> {
    if let Some(inconnue) = options
        .tetes
        .keys()
        .find(|s| !export.sources.contains_key(*s))
    {
        return Err(ErreurLecture::Usage(format!(
            "--tete : source {inconnue} non déclarée dans sources.json"
        )));
    }
    let croises = verificateurs_croises();
    let verificateurs: Vec<&dyn Verificateur> =
        croises.iter().map(|v| v as &dyn Verificateur).collect();
    let contexte = ContexteVerification {
        politiques: &export.politiques,
        trousseau: &export.trousseau,
        verificateurs: &verificateurs,
    };
    let vide = ChaineLue::default();
    let mut sources = Vec::new();
    let mut avertissements = Vec::new();

    for (source_id, declaree) in &export.sources {
        let tete_attendue = options
            .tetes
            .get(source_id)
            .copied()
            .or(declaree.tete_attendue);
        if tete_attendue.is_none() {
            if options.exiger_tete {
                return Err(ErreurLecture::Usage(format!(
                    "--exiger-tete : aucune tête attendue pour la source {source_id} (sources.json ou --tete)"
                )));
            }
            avertissements.push(format!(
                "source {source_id} : tête attendue non fournie, une troncature de fin de chaîne ne peut pas être détectée"
            ));
        }
        let chaine = export.chaines.get(source_id).unwrap_or(&vide);
        if chaine.enregistrements.is_empty() {
            avertissements.push(format!(
                "source {source_id} : déclarée mais aucun enregistrement lu"
            ));
        }

        let mut anomalies = Vec::new();
        if let Some((declaree_h, recalculee)) = &declaree.genese_incoherente {
            anomalies.push(AnomalieRapport {
                code: "GENESE_INCOHERENTE",
                invariant: "INV-INALT-03",
                message: format!(
                    "genèse déclarée {} différente de la genèse recalculée {} (la seconde est retenue)",
                    declaree_h.en_hex(),
                    recalculee.en_hex()
                ),
                index: None,
                seq: None,
                position: None,
            });
        }

        let rapport = verifier_chaine(
            &declaree.depart,
            &chaine.enregistrements,
            &contexte,
            tete_attendue.as_ref(),
        );
        // Tolérance d'horloge : la plus stricte des politiques connues citées par la source.
        let tolerance = chaine
            .enregistrements
            .iter()
            .filter_map(|e| export.politiques.obtenir(&e.en_tete.politique_id))
            .map(|p| p.tolerance_horloge_ms())
            .min();
        let mut brutes = rapport.anomalies;
        if let Some(tolerance) = tolerance {
            brutes.extend(verifier_journal(&chaine.enregistrements, tolerance));
        }
        brutes.sort_by_key(|a| a.index);
        anomalies.extend(brutes.into_iter().map(|a| AnomalieRapport {
            code: code_nature(&a.nature),
            invariant: a.nature.invariant(),
            message: a.nature.to_string(),
            index: Some(a.index),
            seq: a.seq,
            position: chaine.positions.get(a.index).cloned(),
        }));

        sources.push(RapportSource {
            source_id: source_id.as_str().to_owned(),
            depart: if declaree.reprise_seq.is_some() {
                "reprise"
            } else {
                "genese"
            },
            reprise_seq: declaree.reprise_seq,
            nb_enregistrements: rapport.nb_enregistrements,
            tete: rapport.tete.map(|(s, h)| Tete::depuis(s, &h)),
            tete_attendue: tete_attendue.map(|t| Tete::depuis(t.seq, &t.hash)),
            anomalies,
        });
    }

    let anomalies_generales: Vec<AnomalieRapport> = export
        .signatures_orphelines
        .iter()
        .map(|o| AnomalieRapport {
            code: "SIGNATURE_ORPHELINE",
            invariant: "INV-INALT-03",
            message: format!(
                "signature n° {} de {} seq {} sans enregistrement correspondant (enregistrement supprimé ?)",
                o.idx, o.source_id, o.seq
            ),
            index: None,
            seq: Some(o.seq),
            position: Some(o.position.clone()),
        })
        .collect();

    let nb_anomalies = sources
        .iter()
        .map(|s| s.anomalies.len())
        .sum::<usize>()
        .saturating_add(anomalies_generales.len());
    avertissements.push(
        "origine des clés non établie : le trousseau fourni n'est pas rattaché à une racine de confiance externe (PKI non vérifiée par cette version)"
            .to_owned(),
    );
    Ok(Rapport {
        outil: env!("CARGO_PKG_NAME"),
        version: env!("CARGO_PKG_VERSION"),
        verdict: if nb_anomalies == 0 {
            Verdict::Integre
        } else {
            Verdict::Anomalies
        },
        nb_anomalies,
        implementations: IMPLEMENTATIONS,
        politiques: export.ids_politiques.clone(),
        nb_cles: export.nb_cles,
        sources,
        anomalies_generales,
        avertissements,
    })
}
