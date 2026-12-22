// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Comparaison d'un export à un ancrage externe `TILO-ANCRAGE/1` (F-FIS-15) : l'enregistrement
//! ancré de chaque source doit être présent, avec le même hash. Une queue de chaîne tronquée ou
//! réécrite depuis l'ancrage est une anomalie d'intégrité (code 1).

use std::collections::BTreeSet;

use tilo_fiscal::ancrage::{Ancrage, EcartAncrage};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Seq, SourceId};

use crate::archive::{Constat, controler_origine};
use crate::horodatage::verifier_jeton;
use crate::lecture::Export;
use crate::rapport::{AnomalieRapport, GRAVITE_INTEGRITE, Rapport};

fn anomalie(code: &'static str, message: String, seq: Option<u64>) -> AnomalieRapport {
    AnomalieRapport {
        code,
        invariant: "F-FIS-15",
        message,
        index: None,
        seq,
        position: None,
        type_enr: None,
        gravite: GRAVITE_INTEGRITE,
    }
}

/// Compare `export` à l'ancrage `texte` ; `jeton` : jeton RFC 3161 (`.tsr`) s'il est fourni ;
/// `tsa_reconnues` : SHA-512 des certificats de TSA obtenus hors export (`--tsa-certificat`).
/// Les écarts sont ajoutés au rapport, puis le verdict est recalculé.
pub fn controler_ancrage(
    export: &Export,
    texte: &str,
    jeton: Option<&[u8]>,
    tsa_reconnues: &BTreeSet<Empreinte512>,
    rapport: &mut Rapport,
) {
    let ancrage = match Ancrage::depuis_texte(texte) {
        Ok(a) => a,
        Err(e) => {
            rapport
                .anomalies_generales
                .push(anomalie("ANCRAGE_ILLISIBLE", e.to_string(), None));
            rapport.recalculer();
            return;
        }
    };
    match jeton {
        None => rapport
            .avertissements
            .push("ancrage sans jeton d'horodatage (.tsr) : sa date n'est pas établie".to_owned()),
        Some(j) => match verifier_jeton(j, &ancrage.empreinte(), None) {
            // Un jeton lisible n'établit une date que si la signature de la TSA est vérifiée et son
            // certificat reconnu : sinon, avertissement ou anomalie, comme pour une archive.
            Ok(v) => {
                let mut constat = Constat::default();
                constat.controles.push(format!(
                    "jeton RFC 3161 daté du {}, portant sur cet ancrage",
                    v.date
                ));
                controler_origine("jeton de l'ancrage", &v, tsa_reconnues, &mut constat);
                rapport.controles_ancrage.extend(constat.controles);
                rapport.avertissements.extend(constat.avertissements);
                rapport.anomalies_generales.extend(constat.anomalies);
            }
            Err(e) => rapport.anomalies_generales.push(anomalie(
                "ANCRAGE_JETON_INVALIDE",
                e.to_string(),
                None,
            )),
        },
    }
    let hash_de = |s: &SourceId, seq: Seq| {
        export.chaines.get(s).and_then(|c| {
            c.enregistrements
                .iter()
                .find(|e| e.en_tete.seq == seq)
                .map(|e| e.hash)
        })
    };
    for ecart in ancrage.controler(hash_de) {
        let (code, seq) = match &ecart {
            EcartAncrage::Troncature { seq_ancre, .. } => ("ANCRAGE_TRONCATURE", seq_ancre.get()),
            EcartAncrage::Divergence { seq, .. } => ("ANCRAGE_DIVERGENCE", seq.get()),
        };
        rapport
            .anomalies_generales
            .push(anomalie(code, ecart.to_string(), Some(seq)));
    }
    rapport.recalculer();
}
