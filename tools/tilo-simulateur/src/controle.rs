// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle de fin de simulation : export de contrôle de chaque poste (`tilo-store-local`, avec
//! les clés du serveur, les publications citées et les jeux de référentiel appliqués), ancre de
//! confiance remise hors export (empreintes des clés du poste et du serveur), puis vérification
//! complète par `tilo-verify` avec la tête attendue (INV-INALT-10). Code 0 exigé (règle 7).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tilo_api_types::EnregistrementDto;
use tilo_fiscal::chaine::{EnregistrementScelle, TeteAttendue};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::export::{JeuExporte, document_ancre_sources};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::Seq;
use tilo_fiscal::trousseau::CleVerification;
use tilo_poste_noyau::JeuSignataires as _;
use tilo_store_local::{
    CacheReferentiel, ComplementsExport, OptionsOuverture, StoreLocal, nom_fichier,
};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};

use crate::ErreurSimulation;
use crate::poste::PosteArrete;

/// Résultat du contrôle d'un poste.
#[derive(Clone, Debug, Serialize)]
pub struct ControlePoste {
    /// Source.
    pub source: String,
    /// Répertoire de l'export.
    pub export: String,
    /// Ancre de confiance (hors export).
    pub ancre: String,
    /// Enregistrements de la chaîne.
    pub enregistrements: usize,
    /// Tête (position).
    pub tete_seq: u64,
    /// Code de sortie de `tilo-verify` (0 : chaîne intègre).
    pub code_verify: u8,
    /// Anomalies relevées.
    pub anomalies: usize,
}

fn ctl(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Controle(e.to_string())
}

/// Exporte puis vérifie un poste arrêté ; `vers` ne doit pas exister.
pub fn exporter_et_verifier(
    poste: &PosteArrete,
    vers: &Path,
) -> Result<(ControlePoste, String), ErreurSimulation> {
    let source = &poste.source;
    let store = StoreLocal::ouvrir(
        &poste.dossier.repertoire.join(nom_fichier(source)),
        Mode::Reel,
        OptionsOuverture::default(),
    )
    .map_err(ctl)?;
    let debut = Seq::depuis_lecture(1).map_err(ctl)?;
    let chaine = store.lire_chaine(source, debut, usize::MAX).map_err(ctl)?;
    let tete = chaine
        .last()
        .ok_or_else(|| ctl(format!("{source} : chaîne vide")))?
        .clone();

    let cache = CacheReferentiel::ouvrir(
        &poste
            .dossier
            .repertoire
            .join(CacheReferentiel::nom_fichier(source)),
    )
    .map_err(ctl)?;
    let mut complements = ComplementsExport {
        cles: poste.cles_serveur.clone(),
        ..ComplementsExport::default()
    };
    for a in cache.applications().map_err(ctl)? {
        let Some(j) = cache.charger(&a.jeu_hash).map_err(ctl)? else {
            return Err(ctl(format!("{source} : jeu appliqué absent du cache")));
        };
        let dto: EnregistrementDto = serde_json::from_slice(&j.publication).map_err(ctl)?;
        complements
            .pieces
            .push(EnregistrementScelle::try_from(&dto).map_err(ctl)?);
        complements.jeux.push(JeuExporte {
            jeu_hash: Empreinte512::depuis_tranche(&j.jeu_hash).map_err(ctl)?,
            manifeste: j.manifeste,
            versions: j.canons,
        });
    }
    store.exporter_controle(vers, &complements).map_err(ctl)?;
    drop(store);

    let mut cles = vec![
        CleVerification::depuis_signataire(poste.signataires.pq(), Some(source.clone())),
        CleVerification::depuis_signataire(poste.signataires.cl(), Some(source.clone())),
    ];
    cles.extend(poste.cles_serveur.iter().cloned());
    let ancre: PathBuf = vers.with_extension("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&cles)).map_err(ctl)?;

    let mut f = Fichiers::depuis_repertoire(vers).map_err(ctl)?;
    f.ancre = Some(ancre.clone());
    let export = f.lire().map_err(ctl)?;
    let rapport = verifier_export(
        &export,
        &Options {
            tetes: BTreeMap::from([(
                source.clone(),
                TeteAttendue {
                    seq: tete.en_tete.seq,
                    hash: tete.hash,
                },
            )]),
            exiger_tete: true,
        },
    )
    .map_err(ctl)?;
    Ok((
        ControlePoste {
            source: source.as_str().to_owned(),
            export: vers.display().to_string(),
            ancre: ancre.display().to_string(),
            enregistrements: chaine.len(),
            tete_seq: tete.en_tete.seq.get(),
            code_verify: rapport.code_sortie(),
            anomalies: rapport.nb_anomalies,
        },
        rapport.en_texte(),
    ))
}
