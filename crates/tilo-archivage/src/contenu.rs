//! Contenu d'une archive d'exercice (AR § 5, § 7.1, § 8) : fichiers rendus **en mémoire**, octets
//! déterministes pour des données identiques.
//!
//! Arborescence :
//!
//! | Chemin | Contenu |
//! |---|---|
//! | `LISEZMOI.txt` | présentation en français, procédure de vérification |
//! | `NOTICE_FR.md` | notice du format (AR § 7.4) |
//! | `donnees/enregistrements.jsonl` | enregistrements canoniques, octet pour octet (LEG-ARCH-02) |
//! | `donnees/signatures.jsonl` | signatures ML-DSA-87 et ECDSA P-384 de chaque enregistrement |
//! | `index/sources.csv`, `index/enregistrements.csv` | index lisibles (CSV `;`, CRLF, UTF-8 avec BOM) |
//! | `pki/trousseau.json` | clés publiques (`TILO-VERIFY-TROUSSEAU/1`) |
//! | `preuves/sources.json` | genèse ou état de reprise et tête attendue par source |
//! | `preuves/merkle.json` | racines de Merkle par source et de l'archive |
//! | `preuves/archive_precedente.json` | archive précédente de la série (si elle existe) |
//! | `referentiel/jeux.jsonl` | jeux de référentiel publiés (catalogue, taux) |
//! | `schemas/jet-codes-v1.json` | catalogue normatif des codes du JET |
//! | `outils/SOURCES.txt` | où obtenir et comment construire `tilo-verify` |
//!
//! Écarts documentés (MVP) : pas d'index CSV du JET ni des clôtures, pas de restitution PDF, pas
//! de binaire `tilo-verify` embarqué (seulement ses références de sources), totaux de contrôle
//! par source non calculés (`totaux_par_source` vide).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tilo_fiscal::archive::{ArchivePrecedente, CouvertureArchive};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::export::{document_trousseau, jsonl, ligne_jeu};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::DateMetier;
use tilo_store_pg::archivage::DonneesArchive;
use tilo_verify::archive::chemins;

use crate::ErreurArchivage;

/// Format du fichier des sources (lu par `tilo-verify`).
pub const FORMAT_SOURCES: &str = tilo_fiscal::export::FORMAT_SOURCES;
/// Format du fichier des racines de Merkle.
pub const FORMAT_MERKLE: &str = "FR-TILO-MERKLE/1";

/// Index CSV des sources.
pub const INDEX_SOURCES: &str = "index/sources.csv";
/// Index CSV des enregistrements.
pub const INDEX_ENREGISTREMENTS: &str = "index/enregistrements.csv";
/// Archive précédente.
pub const ARCHIVE_PRECEDENTE: &str = "preuves/archive_precedente.json";
/// Catalogue des codes du JET.
pub const SCHEMA_JET: &str = "schemas/jet-codes-v1.json";
/// Présentation.
pub const LISEZMOI: &str = "LISEZMOI.txt";
/// Notice.
pub const NOTICE: &str = "NOTICE_FR.md";
/// Références de l'outil de vérification.
pub const OUTILS: &str = "outils/SOURCES.txt";

/// Éléments de l'archive nécessaires à son contenu.
#[derive(Debug, Clone, Copy)]
pub struct Description<'a> {
    /// Données lues dans le registre.
    pub donnees: &'a DonneesArchive,
    /// Couverture par source (même ordre que `donnees.sources`).
    pub couvertures: &'a [CouvertureArchive],
    /// Mode (réel ou école).
    pub mode: Mode,
    /// Nom du fichier ZIP.
    pub nom: &'a str,
    /// SIREN.
    pub siren: &'a str,
    /// Raison sociale.
    pub raison_sociale: &'a str,
    /// Exercice.
    pub exercice: (DateMetier, DateMetier),
    /// Archive précédente.
    pub precedente: Option<&'a ArchivePrecedente>,
    /// Racine de Merkle de l'archive.
    pub merkle_racine: Empreinte512,
    /// Fin de rétention.
    pub retain_until: DateMetier,
}

fn contenu(detail: impl std::fmt::Display) -> ErreurArchivage {
    ErreurArchivage::Contenu(detail.to_string())
}

fn json_ligne(v: &Value) -> Result<Vec<u8>, ErreurArchivage> {
    let mut t = serde_json::to_vec(v).map_err(contenu)?;
    t.push(b'\n');
    Ok(t)
}

/// CSV : séparateur `;`, fins de ligne CRLF, UTF-8 avec BOM, champs entre guillemets si besoin.
#[must_use]
pub fn csv(lignes: &[Vec<String>]) -> Vec<u8> {
    let mut t = String::from("\u{FEFF}");
    for l in lignes {
        let champs: Vec<String> = l
            .iter()
            .map(|c| {
                if c.contains([';', '"', '\r', '\n']) {
                    format!("\"{}\"", c.replace('"', "\"\""))
                } else {
                    c.clone()
                }
            })
            .collect();
        t.push_str(&champs.join(";"));
        t.push_str("\r\n");
    }
    t.into_bytes()
}

fn sources_json(d: &Description<'_>) -> Result<Vec<u8>, ErreurArchivage> {
    let mut liste = Vec::new();
    for (s, c) in d.donnees.sources.iter().zip(d.couvertures) {
        let mut o = serde_json::Map::new();
        o.insert("source_id".into(), json!(s.source_id.as_str()));
        o.insert("genese".into(), json!(s.genese.en_hex()));
        if let Some(r) = &s.reprise {
            let par_type: serde_json::Map<String, Value> = r
                .par_type
                .iter()
                .map(|(t, (n, h))| {
                    (
                        t.as_str().to_owned(),
                        json!({"num_doc": n.get(), "hash": h.en_hex()}),
                    )
                })
                .collect();
            let mut rj = serde_json::Map::new();
            rj.insert("seq".into(), json!(r.seq.get()));
            rj.insert("hash".into(), json!(r.hash.en_hex()));
            rj.insert("par_type".into(), Value::Object(par_type));
            if let Some(p) = r.rang_politique {
                rj.insert("rang_politique".into(), json!(p));
            }
            o.insert("reprise".into(), Value::Object(rj));
        }
        // Tête attendue : fin de la couverture déclarée au manifeste signé (troncature détectée).
        o.insert(
            "tete_attendue".into(),
            json!({"seq": c.seq_fin.get(), "hash": c.hash_sortie.en_hex()}),
        );
        liste.push(Value::Object(o));
    }
    json_ligne(&json!({"format": FORMAT_SOURCES, "sources": liste}))
}

fn merkle_json(d: &Description<'_>) -> Result<Vec<u8>, ErreurArchivage> {
    let sources: Vec<Value> = d
        .couvertures
        .iter()
        .map(|c| {
            json!({
                "source_id": c.source_id.as_str(),
                "seq_debut": c.seq_debut.get(),
                "seq_fin": c.seq_fin.get(),
                "merkle_racine": c.merkle_racine.en_hex(),
            })
        })
        .collect();
    json_ligne(&json!({
        "format": FORMAT_MERKLE,
        "hash_alg": "SHA-512",
        "mode": if d.mode == Mode::Formation { "FORMATION" } else { "REEL" },
        "racine_archive": d.merkle_racine.en_hex(),
        "sources": sources,
    }))
}

fn schema_jet() -> Result<Vec<u8>, ErreurArchivage> {
    let codes: Vec<Value> = CodeJet::TOUS
        .iter()
        .map(|c| {
            json!({
                "code": c.nom(),
                "declencheur": c.declencheur(),
                "gravites": c.gravites_admises().iter().map(|g| format!("{g:?}")).collect::<Vec<_>>(),
                "chaines": c.chaines().iter().map(|n| format!("{n:?}")).collect::<Vec<_>>(),
                "miroir_de": c.miroir_de(),
                "details": c.schema_details(),
            })
        })
        .collect();
    json_ligne(&json!({"format": "FR-TILO-JET-CODES/1", "codes": codes}))
}

fn lisezmoi(d: &Description<'_>) -> String {
    format!(
        "ARCHIVE FISCALE TILO\r\n\
         ====================\r\n\r\n\
         Archive : {nom}\r\n\
         SIREN : {siren} ({raison})\r\n\
         Exercice : du {debut} au {fin}\r\n\
         Conservation garantie jusqu'au : {retain}\r\n\r\n\
         Cette archive est figée, doublement signée (ML-DSA-87 et ECDSA P-384) et horodatée\r\n\
         (RFC 3161). Elle se vérifie sans le logiciel de caisse, avec l'outil open source\r\n\
         tilo-verify (Apache-2.0 OR MIT) :\r\n\r\n\
             tilo-verify archive {nom} --ancre <ancre.json> --tsa-certificat <empreinte>\r\n\r\n\
         Code de sortie 0 : archive conforme. Voir NOTICE_FR.md pour le format et les contrôles.\r\n",
        nom = d.nom,
        siren = d.siren,
        raison = d.raison_sociale,
        debut = d.exercice.0.en_texte(),
        fin = d.exercice.1.en_texte(),
        retain = d.retain_until.en_texte(),
    )
}

const NOTICE_TEXTE: &str = include_str!("notice_fr.txt");

const OUTILS_TEXTE: &str = "Outil de vérification : tilo-verify (licence Apache-2.0 OR MIT)\r\n\
Sources : https://github.com/Ecuance/tilo (répertoire tools/tilo-verify)\r\n\
Construction : cargo build --release -p tilo-verify (Rust stable, voir rust-toolchain.toml)\r\n\
Usage : tilo-verify archive <archive.zip> [--ancre <fichier>] [--tsa-certificat <sha512>] [--json]\r\n\
Codes de sortie : 0 conforme, 1 atteinte à l'intégrité, 2 incomplet, 3 avertissements,\r\n\
4 format non pris en charge, 64 usage, 70 erreur interne.\r\n";

/// Rend tous les fichiers de l'archive (hors `manifeste.*`).
pub fn fichiers(d: &Description<'_>) -> Result<BTreeMap<String, Vec<u8>>, ErreurArchivage> {
    if d.donnees.sources.len() != d.couvertures.len() {
        return Err(contenu("couvertures et sources en nombre différent"));
    }
    let mut f = BTreeMap::new();
    let mut enregistrements = String::new();
    let mut signatures = String::new();
    let mut index_sources = vec![
        [
            "source_id",
            "libelle",
            "seq_debut",
            "seq_fin",
            "nb_enregistrements",
            "prev_hash_entree",
            "hash_sortie",
        ]
        .map(str::to_owned)
        .to_vec(),
    ];
    let mut index_enr = vec![
        [
            "source_id",
            "seq",
            "type_enr",
            "num_doc",
            "politique_id",
            "hash",
        ]
        .map(str::to_owned)
        .to_vec(),
    ];
    for (s, c) in d.donnees.sources.iter().zip(d.couvertures) {
        let (e, sg) = jsonl(&s.enregistrements).map_err(contenu)?;
        enregistrements.push_str(&e);
        signatures.push_str(&sg);
        index_sources.push(vec![
            s.source_id.as_str().to_owned(),
            s.libelle.clone(),
            c.seq_debut.get().to_string(),
            c.seq_fin.get().to_string(),
            c.nb_enregistrements.to_string(),
            c.prev_hash_entree.en_hex(),
            c.hash_sortie.en_hex(),
        ]);
        for r in &s.enregistrements {
            let h = &r.en_tete;
            index_enr.push(vec![
                h.source_id.as_str().to_owned(),
                h.seq.get().to_string(),
                h.type_enr.as_str().to_owned(),
                h.num_doc.get().to_string(),
                h.politique_id.as_str().to_owned(),
                r.hash.en_hex(),
            ]);
        }
    }
    f.insert(
        chemins::ENREGISTREMENTS.to_owned(),
        enregistrements.into_bytes(),
    );
    f.insert(chemins::SIGNATURES.to_owned(), signatures.into_bytes());
    f.insert(INDEX_SOURCES.to_owned(), csv(&index_sources));
    f.insert(INDEX_ENREGISTREMENTS.to_owned(), csv(&index_enr));
    f.insert(
        chemins::TROUSSEAU.to_owned(),
        document_trousseau(&d.donnees.cles).into_bytes(),
    );
    f.insert(chemins::SOURCES.to_owned(), sources_json(d)?);
    f.insert(chemins::MERKLE.to_owned(), merkle_json(d)?);
    if let Some(p) = d.precedente {
        f.insert(
            ARCHIVE_PRECEDENTE.to_owned(),
            json_ligne(&json!({
                "nom": p.nom,
                "zip_sha512": p.zip_sha512.en_hex(),
                "manifeste_sha512": p.manifeste_sha512.en_hex(),
            }))?,
        );
    }
    let mut jeux = String::new();
    for j in &d.donnees.jeux {
        jeux.push_str(&ligne_jeu(j));
        jeux.push('\n');
    }
    f.insert(chemins::JEUX.to_owned(), jeux.into_bytes());
    f.insert(SCHEMA_JET.to_owned(), schema_jet()?);
    f.insert(LISEZMOI.to_owned(), lisezmoi(d).into_bytes());
    f.insert(NOTICE.to_owned(), NOTICE_TEXTE.as_bytes().to_vec());
    f.insert(OUTILS.to_owned(), OUTILS_TEXTE.as_bytes().to_vec());
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_echappe_et_crlf() {
        let t = csv(&[vec!["a;b".to_owned(), "c\"d".to_owned(), "e".to_owned()]]);
        assert_eq!(t, "\u{FEFF}\"a;b\";\"c\"\"d\";e\r\n".as_bytes());
    }
}
