//! Rapport de vérification : structure sérialisable (option `--json`) et rendu texte en
//! français (archivage.md § 14.3). Chaque anomalie porte un code stable, l'invariant ou
//! l'exigence concerné (INV-INALT-*, LEG-SECU) et sa localisation (fichier, ligne, `seq`).

use std::fmt::Write as _;

use serde::Serialize;
use tilo_fiscal::chaine::NatureAnomalie;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::Seq;

use crate::lecture::Position;

/// Verdict global.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    /// Aucune anomalie (code de sortie 0).
    Integre,
    /// Au moins une anomalie (code de sortie 1).
    Anomalies,
}

/// Tête de chaîne (position et hash hexadécimal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tete {
    /// Position.
    pub seq: u64,
    /// Hash SHA-512 en hexadécimal minuscule.
    pub hash: String,
}

impl Tete {
    /// Construit depuis une position et une empreinte.
    #[must_use]
    pub fn depuis(seq: Seq, hash: &Empreinte512) -> Self {
        Tete {
            seq: seq.get(),
            hash: hash.en_hex(),
        }
    }
}

/// Une anomalie localisée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnomalieRapport {
    /// Code stable (ex. `HASH_INCORRECT`).
    pub code: &'static str,
    /// Invariant ou exigence concerné.
    pub invariant: &'static str,
    /// Description en français.
    pub message: String,
    /// Indice dans la suite des enregistrements de la source (longueur = fin de chaîne).
    pub index: Option<usize>,
    /// `seq` déclaré par l'enregistrement.
    pub seq: Option<u64>,
    /// Fichier et ligne, si l'anomalie porte sur une ligne précise.
    pub position: Option<Position>,
}

/// Rapport d'une source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RapportSource {
    /// Source.
    pub source_id: String,
    /// Départ : `"genese"` ou `"reprise"`.
    pub depart: &'static str,
    /// Position de reprise, si départ en reprise.
    pub reprise_seq: Option<u64>,
    /// Nombre d'enregistrements examinés.
    pub nb_enregistrements: usize,
    /// Tête recalculée.
    pub tete: Option<Tete>,
    /// Tête attendue fournie (détection de troncature, INV-INALT-10).
    pub tete_attendue: Option<Tete>,
    /// Anomalies, dans l'ordre de la chaîne.
    pub anomalies: Vec<AnomalieRapport>,
}

/// Rapport complet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rapport {
    /// Nom de l'outil.
    pub outil: &'static str,
    /// Version de l'outil.
    pub version: &'static str,
    /// Verdict global.
    pub verdict: Verdict,
    /// Nombre total d'anomalies.
    pub nb_anomalies: usize,
    /// Implémentations cryptographiques utilisées.
    pub implementations: &'static str,
    /// Politiques connues de l'outil.
    pub politiques: Vec<String>,
    /// Nombre de clés publiques du trousseau.
    pub nb_cles: usize,
    /// Rapports par source (triés par identifiant).
    pub sources: Vec<RapportSource>,
    /// Anomalies hors chaîne (signatures sans enregistrement…).
    pub anomalies_generales: Vec<AnomalieRapport>,
    /// Avertissements (n'affectent pas le verdict).
    pub avertissements: Vec<String>,
}

impl Rapport {
    /// Code de sortie : 0 intègre, 1 anomalies.
    #[must_use]
    pub const fn code_sortie(&self) -> u8 {
        match self.verdict {
            Verdict::Integre => 0,
            Verdict::Anomalies => 1,
        }
    }

    /// Rendu JSON (indenté).
    pub fn en_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Rendu texte en français.
    #[must_use]
    pub fn en_texte(&self) -> String {
        let mut t = String::new();
        // L'écriture dans une String ne peut pas échouer : les résultats sont ignorés.
        let _ = writeln!(
            t,
            "{} {} — vérification d'intégrité des chaînes fiscales",
            self.outil, self.version
        );
        let _ = writeln!(t, "Signatures vérifiées par : {}", self.implementations);
        let _ = writeln!(t, "Politiques connues : {}", self.politiques.join(", "));
        let _ = writeln!(t, "Clés publiques du trousseau : {}", self.nb_cles);
        for s in &self.sources {
            let _ = writeln!(t);
            let depart = match s.reprise_seq {
                Some(seq) => format!("reprise après seq {seq}"),
                None => "genèse".to_owned(),
            };
            let _ = writeln!(t, "Source {} (départ : {depart})", s.source_id);
            let _ = writeln!(t, "  Enregistrements examinés : {}", s.nb_enregistrements);
            match &s.tete {
                Some(tete) => {
                    let _ = writeln!(
                        t,
                        "  Tête recalculée : seq {}, hash {}",
                        tete.seq, tete.hash
                    );
                }
                None => {
                    let _ = writeln!(t, "  Tête recalculée : aucune (chaîne vide)");
                }
            }
            match &s.tete_attendue {
                Some(a) => {
                    let _ = writeln!(t, "  Tête attendue : seq {}, hash {}", a.seq, a.hash);
                }
                None => {
                    let _ = writeln!(
                        t,
                        "  Tête attendue : non fournie (troncature de fin non détectable)"
                    );
                }
            }
            if s.anomalies.is_empty() {
                let _ = writeln!(t, "  Résultat : INTÈGRE");
            } else {
                let _ = writeln!(t, "  Résultat : {} ANOMALIE(S)", s.anomalies.len());
                for a in &s.anomalies {
                    let _ = writeln!(t, "    - {}", ligne_anomalie(a, s.nb_enregistrements));
                }
            }
        }
        if !self.anomalies_generales.is_empty() {
            let _ = writeln!(t);
            let _ = writeln!(
                t,
                "Anomalies hors chaîne : {}",
                self.anomalies_generales.len()
            );
            for a in &self.anomalies_generales {
                let _ = writeln!(t, "  - {}", ligne_anomalie(a, usize::MAX));
            }
        }
        if !self.avertissements.is_empty() {
            let _ = writeln!(t);
            let _ = writeln!(t, "Avertissements :");
            for a in &self.avertissements {
                let _ = writeln!(t, "  - {a}");
            }
        }
        let _ = writeln!(t);
        match self.verdict {
            Verdict::Integre => {
                let _ = writeln!(t, "RÉSULTAT GLOBAL : CHAÎNES INTÈGRES (aucune anomalie)");
            }
            Verdict::Anomalies => {
                let _ = writeln!(
                    t,
                    "RÉSULTAT GLOBAL : ANOMALIES DÉTECTÉES ({})",
                    self.nb_anomalies
                );
            }
        }
        t
    }
}

fn ligne_anomalie(a: &AnomalieRapport, longueur: usize) -> String {
    let lieu = match (&a.position, a.seq, a.index) {
        (Some(p), Some(seq), _) => format!("seq {seq} ({}, ligne {})", p.fichier, p.ligne),
        (Some(p), None, _) => format!("{}, ligne {}", p.fichier, p.ligne),
        (None, _, Some(i)) if i >= longueur => "fin de chaîne".to_owned(),
        (None, Some(seq), _) => format!("seq {seq}"),
        (None, None, _) => "source".to_owned(),
    };
    format!("{lieu} [{}] {} : {}", a.invariant, a.code, a.message)
}

/// Code stable d'une nature d'anomalie de `tilo-fiscal`.
#[must_use]
pub const fn code_nature(nature: &NatureAnomalie) -> &'static str {
    match nature {
        NatureAnomalie::SourceIncorrecte { .. } => "SOURCE_INCORRECTE",
        NatureAnomalie::SequenceNonContigue { .. } => "SEQUENCE_NON_CONTIGUE",
        NatureAnomalie::ChainageRompu => "CHAINAGE_ROMPU",
        NatureAnomalie::HashIncorrect => "HASH_INCORRECT",
        NatureAnomalie::HashAlgNonAdmis { .. } => "HASH_ALG_NON_ADMIS",
        NatureAnomalie::CanonVNonAdmise { .. } => "CANON_V_NON_ADMISE",
        NatureAnomalie::CanonInvalide { .. } => "CANON_INVALIDE",
        NatureAnomalie::NumDocNonContigu { .. } => "NUM_DOC_NON_CONTIGU",
        NatureAnomalie::PrevTypeHashIncorrect { .. } => "PREV_TYPE_HASH_INCORRECT",
        NatureAnomalie::PolitiqueInconnue { .. } => "POLITIQUE_INCONNUE",
        NatureAnomalie::PolitiqueRetrogradee { .. } => "POLITIQUE_RETROGRADEE",
        NatureAnomalie::PolitiqueModeIncoherent { .. } => "POLITIQUE_MODE_INCOHERENT",
        NatureAnomalie::SignatureManquante { .. } => "SIGNATURE_MANQUANTE",
        NatureAnomalie::SignatureInvalide { .. } => "SIGNATURE_INVALIDE",
        NatureAnomalie::AlgorithmeNonAccepte { .. } => "ALGORITHME_NON_ACCEPTE",
        NatureAnomalie::CleInconnue { .. } => "CLE_INCONNUE",
        NatureAnomalie::CleNonAutorisee { .. } => "CLE_NON_AUTORISEE",
        NatureAnomalie::VerificateurAbsent { .. } => "VERIFICATEUR_ABSENT",
        NatureAnomalie::JetNonConforme { .. } => "JET_NON_CONFORME",
        NatureAnomalie::VersionNonJustifiee { .. } => "VERSION_NON_JUSTIFIEE",
        NatureAnomalie::HorodatageRecule { .. } => "HORODATAGE_RECULE",
        NatureAnomalie::TeteInattendue { .. } => "TETE_INATTENDUE",
    }
}
