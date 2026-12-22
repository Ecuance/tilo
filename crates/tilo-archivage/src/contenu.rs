// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contenu d'une archive d'exercice (AR § 5, § 7.1, § 8) : fichiers rendus **en mémoire**, octets
//! déterministes pour des données identiques.
//!
//! Arborescence :
//!
//! | Chemin | Contenu |
//! |---|---|
//! | `LISEZMOI.txt` | présentation en français, procédure de vérification |
//! | `NOTICE_FR.md` | notice du format (AR § 6.4) |
//! | `NOTICE_FR.html` | même notice en page HTML autoportante, précédée de l'identification de l'archive |
//! | `donnees/enregistrements.jsonl` | enregistrements canoniques, octet pour octet (LEG-ARCH-02) |
//! | `donnees/signatures.jsonl` | signatures ML-DSA-87 et ECDSA P-384 de chaque enregistrement |
//! | `donnees/pieces.jsonl`, `donnees/pieces-signatures.jsonl` | pièces de contexte d'une couverture reprise : clôtures antérieures citées par les clôtures du segment (si besoin) |
//! | `index/sources.csv`, `index/enregistrements.csv` | index lisibles (CSV `;`, CRLF, UTF-8 avec BOM) |
//! | `index/clotures.csv` | clôtures couvertes : période, numéro, CA, grand total perpétuel |
//! | `index/totaux.csv` | totaux de contrôle par source (copie lisible du manifeste) |
//! | `pki/trousseau.json` | clés publiques (`TILO-VERIFY-TROUSSEAU/1`) |
//! | `preuves/sources.json` | genèse ou état de reprise et tête attendue par source |
//! | `preuves/merkle.json` | racines de Merkle par source et de l'archive |
//! | `preuves/archive_precedente.json` | archive précédente de la série (si elle existe) |
//! | `referentiel/jeux.jsonl` | jeux de référentiel publiés (catalogue, taux) |
//! | `schemas/jet-codes-v1.json` | catalogue normatif des codes du JET |
//! | `outils/SOURCES.txt` | où obtenir et comment construire `tilo-verify` |
//! | `outils/sources/…` | sources de `tilo-verify` et `tilo-fiscal`, `Cargo.lock`, manifeste autonome (AR § 14.6) |
//! | `outils/tilo-verify-…`, `outils/SHA512SUMS` | binaires de `tilo-verify` fournis à l'archiveur, s'il y en a |
//!
//! Écarts documentés : pas d'index CSV du JET ; notice HTML au lieu du PDF/A-2u (aucune crate
//! permissive simple ne produit de PDF/A avec polices incorporées ; README) ; dépendances de
//! `tilo-verify` non vendorisées (`Cargo.lock` seulement, décision D-A09).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tilo_fiscal::archive::{ArchivePrecedente, CouvertureArchive, TotauxSource};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::ClotureCanonV1;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::export::{document_trousseau, jsonl, ligne_jeu};
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::temps::DateMetier;
use tilo_store_pg::archivage::DonneesArchive;
use tilo_verify::archive::chemins::{PIECES, PIECES_SIGNATURES};
use tilo_verify::archive::{NOTICE_HTML, NOTICE_MD, SOURCES_OUTIL, chemins};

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
/// Notice (Markdown).
pub const NOTICE: &str = NOTICE_MD;
/// Notice HTML autoportante.
pub const NOTICE_PAGE: &str = NOTICE_HTML;
/// Références de l'outil de vérification.
pub const OUTILS: &str = "outils/SOURCES.txt";
/// Empreintes des binaires fournis (format `sha512sum`).
pub const SHA512SUMS: &str = "outils/SHA512SUMS";
/// Index CSV des clôtures.
pub const INDEX_CLOTURES: &str = "index/clotures.csv";
/// Index CSV des totaux de contrôle.
pub const INDEX_TOTAUX: &str = "index/totaux.csv";

include!(concat!(env!("OUT_DIR"), "/sources_outil.rs"));

/// Sources embarquées de `tilo-verify` : chemins relatifs à `outils/sources/` et contenus
/// (manifeste de workspace autonome compris), triés par chemin.
#[must_use]
pub fn sources_outil() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = FICHIERS_SOURCES
        .iter()
        .map(|(c, o)| ((*c).to_owned(), o.to_vec()))
        .collect();
    v.push((
        "Cargo.toml".to_owned(),
        MANIFESTE_SOURCES.as_bytes().to_vec(),
    ));
    v.sort();
    v
}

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
    /// Totaux de contrôle par source (ceux du manifeste).
    pub totaux: &'a [TotauxSource],
    /// Binaires de `tilo-verify` à embarquer (`tilo-verify-<version>-<cible>[.exe]`).
    pub binaires: &'a [(String, Vec<u8>)],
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

fn echapper(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            _ => s.push(c),
        }
    }
    s
}

/// Rendu HTML du sous-ensemble Markdown de la notice : titres `#` / `##`, paragraphes, listes à
/// deux niveaux (`- ` et `  - `, lignes de continuation indentées), tableaux `|…|`, blocs de
/// code indentés de quatre espaces. Sortie déterministe.
fn markdown_html(source: &str) -> String {
    #[derive(PartialEq, Eq)]
    enum Bloc {
        Aucun,
        Paragraphe,
        Liste(u8),
        Code,
        Tableau(bool),
    }
    fn fermer(h: &mut String, b: &mut Bloc) {
        match b {
            Bloc::Paragraphe => h.push_str("</p>\n"),
            Bloc::Liste(2) => h.push_str("</li></ul></li></ul>\n"),
            Bloc::Liste(_) => h.push_str("</li></ul>\n"),
            Bloc::Code => h.push_str("</pre>\n"),
            Bloc::Tableau(_) => h.push_str("</tbody></table>\n"),
            Bloc::Aucun => {}
        }
        *b = Bloc::Aucun;
    }
    let mut h = String::new();
    let mut b = Bloc::Aucun;
    for ligne in source.lines() {
        let l = ligne.trim_end();
        if l.is_empty() {
            if b != Bloc::Code {
                fermer(&mut h, &mut b);
            } else {
                h.push('\n');
            }
            continue;
        }
        if let Some(t) = l.strip_prefix("## ") {
            fermer(&mut h, &mut b);
            h.push_str(&format!("<h2>{}</h2>\n", echapper(t)));
        } else if let Some(t) = l.strip_prefix("# ") {
            fermer(&mut h, &mut b);
            h.push_str(&format!("<h1>{}</h1>\n", echapper(t)));
        } else if l.starts_with('|') {
            let cellules: Vec<String> = l
                .trim_matches('|')
                .split('|')
                .map(|c| echapper(c.trim()))
                .collect();
            match b {
                Bloc::Tableau(false) => b = Bloc::Tableau(true),
                Bloc::Tableau(true) => h.push_str(&format!(
                    "<tr><td>{}</td></tr>\n",
                    cellules.join("</td><td>")
                )),
                _ => {
                    fermer(&mut h, &mut b);
                    h.push_str(&format!(
                        "<table>\n<thead><tr><th>{}</th></tr></thead>\n<tbody>\n",
                        cellules.join("</th><th>")
                    ));
                    b = Bloc::Tableau(false);
                }
            }
        } else if let Some(t) = l.strip_prefix("- ") {
            match b {
                Bloc::Liste(1) => h.push_str("</li>\n"),
                Bloc::Liste(_) => h.push_str("</li></ul></li>\n"),
                _ => {
                    fermer(&mut h, &mut b);
                    h.push_str("<ul>\n");
                }
            }
            h.push_str(&format!("<li>{}", echapper(t)));
            b = Bloc::Liste(1);
        } else if let (Some(t), Bloc::Liste(n)) = (l.strip_prefix("  - "), &b) {
            h.push_str(if *n == 1 { "\n<ul><li>" } else { "</li>\n<li>" });
            h.push_str(&echapper(t));
            b = Bloc::Liste(2);
        } else if matches!(b, Bloc::Liste(_)) && l.starts_with(' ') {
            h.push(' ');
            h.push_str(&echapper(l.trim_start()));
        } else if let Some(t) = l.strip_prefix("    ") {
            if b != Bloc::Code {
                fermer(&mut h, &mut b);
                h.push_str("<pre>");
                b = Bloc::Code;
            }
            h.push_str(&echapper(t));
            h.push('\n');
        } else if b == Bloc::Paragraphe {
            h.push(' ');
            h.push_str(&echapper(l));
        } else {
            fermer(&mut h, &mut b);
            h.push_str("<p>");
            h.push_str(&echapper(l));
            b = Bloc::Paragraphe;
        }
    }
    fermer(&mut h, &mut b);
    h
}

/// Notice HTML autoportante (UTF-8, sans ressource externe ni script) : identification de
/// l'archive puis texte de la notice (AR § 6.4 ; tient lieu du PDF/A-2u, écart documenté).
#[must_use]
pub fn notice_html(d: &Description<'_>) -> String {
    let mut h = String::from(
        "<!DOCTYPE html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>Notice de l'archive fiscale Tilo</title>\n<style>\n\
         body{font-family:sans-serif;max-width:60em;margin:2em auto;line-height:1.45;padding:0 1em}\n\
         table{border-collapse:collapse;margin:1em 0}th,td{border:1px solid #888;padding:.3em .5em;text-align:left;vertical-align:top}\n\
         pre{background:#f2f2f2;padding:.6em;overflow-x:auto}.ecole{border:3px solid #b00;color:#b00;font-weight:bold;padding:.5em;text-align:center}\n\
         @media print{body{margin:0;max-width:none}}\n</style>\n</head>\n<body>\n",
    );
    if d.mode == Mode::Formation {
        h.push_str("<p class=\"ecole\">FORMATION - NE PAS ENCAISSER — SIMULATION – FACTICE</p>\n");
    }
    let lignes = [
        ("Archive", d.nom.to_owned()),
        ("SIREN", format!("{} ({})", d.siren, d.raison_sociale)),
        (
            "Exercice",
            format!(
                "du {} au {}",
                d.exercice.0.en_texte(),
                d.exercice.1.en_texte()
            ),
        ),
        ("Conservation garantie jusqu'au", d.retain_until.en_texte()),
        (
            "Archive précédente",
            d.precedente.map_or_else(
                || "aucune (première archive de la série)".to_owned(),
                |p| p.nom.clone(),
            ),
        ),
        (
            "Racine de Merkle de l'archive (SHA-512)",
            d.merkle_racine.en_hex(),
        ),
    ];
    h.push_str("<h2>Identification de l'archive</h2>\n<table>\n<tbody>\n");
    for (k, v) in lignes {
        h.push_str(&format!(
            "<tr><th>{}</th><td>{}</td></tr>\n",
            echapper(k),
            echapper(&v)
        ));
    }
    h.push_str("</tbody>\n</table>\n");
    h.push_str(&markdown_html(NOTICE_TEXTE));
    h.push_str("</body>\n</html>\n");
    h
}

fn index_clotures(d: &Description<'_>) -> Result<Vec<u8>, ErreurArchivage> {
    let mut lignes = vec![
        [
            "source_id",
            "seq",
            "hash",
            "periode",
            "numero",
            "date_debut",
            "date_fin",
            "ca_ht",
            "ca_tva",
            "ca_ttc",
            "perpetuel_ttc",
            "perpetuel_ht",
            "perpetuel_abs_ttc",
        ]
        .map(str::to_owned)
        .to_vec(),
    ];
    for e in d
        .donnees
        .sources
        .iter()
        .flat_map(|s| &s.enregistrements)
        .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
    {
        let c = ClotureCanonV1::depuis_canon(&e.canon).map_err(contenu)?;
        lignes.push(vec![
            e.en_tete.source_id.as_str().to_owned(),
            e.en_tete.seq.get().to_string(),
            e.hash.en_hex(),
            c.niveau.code().to_owned(),
            c.numero_niveau.to_string(),
            c.date_debut.en_texte(),
            c.date_fin.en_texte(),
            c.agregats.ca.ht.to_string(),
            c.agregats.ca.tva.to_string(),
            c.agregats.ca.ttc.to_string(),
            c.perpetuel.ttc.to_string(),
            c.perpetuel.ht.to_string(),
            c.perpetuel.abs_ttc.to_string(),
        ]);
    }
    Ok(csv(&lignes))
}

fn index_totaux(d: &Description<'_>) -> Vec<u8> {
    let mut lignes = vec![
        [
            "source_id",
            "periode_ttc",
            "periode_ht",
            "perpetuel_debut_ttc",
            "perpetuel_fin_ttc",
            "perpetuel_fin_ht",
            "perpetuel_fin_abs_ttc",
        ]
        .map(str::to_owned)
        .to_vec(),
    ];
    for t in d.totaux {
        lignes.push(vec![
            t.source_id.as_str().to_owned(),
            t.periode_ttc.to_string(),
            t.periode_ht.to_string(),
            t.perpetuel_debut.ttc.to_string(),
            t.perpetuel_fin.ttc.to_string(),
            t.perpetuel_fin.ht.to_string(),
            t.perpetuel_fin.abs_ttc.to_string(),
        ]);
    }
    csv(&lignes)
}

const OUTILS_TEXTE: &str = "Outil de vérification : tilo-verify (licence Apache-2.0 OR MIT)\r\n\
Sources : incluses dans cette archive sous outils/sources/ (tilo-verify et tilo-fiscal, Cargo.lock,\r\n\
rust-toolchain.toml), et sur https://github.com/Ecuance/tilo (répertoire tools/tilo-verify)\r\n\
Construction : cd outils/sources puis cargo build --release -p tilo-verify (Rust de\r\n\
rust-toolchain.toml ; dépendances crates.io épinglées par Cargo.lock, non vendorisées)\r\n\
Binaires : outils/tilo-verify-<version>-<cible>, empreintes dans outils/SHA512SUMS (s'ils sont fournis)\r\n\
Série d'archives : tilo-verify dossier <répertoire> [--ancre <fichier>] [--tsa-certificat <sha512>] [--derniere-archive <rang>]\r\n\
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
    // Pièces de contexte des couvertures reprises (AR § 8.3) : clôtures antérieures citées par
    // les clôtures du segment, au format des pièces isolées de l'export de contrôle.
    let contexte: Vec<EnregistrementScelle> = d
        .donnees
        .sources
        .iter()
        .flat_map(|s| s.contexte.iter().cloned())
        .collect();
    if !contexte.is_empty() {
        let (p, ps) = jsonl(&contexte).map_err(contenu)?;
        f.insert(PIECES.to_owned(), p.into_bytes());
        f.insert(PIECES_SIGNATURES.to_owned(), ps.into_bytes());
    }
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
    f.insert(NOTICE_PAGE.to_owned(), notice_html(d).into_bytes());
    f.insert(INDEX_CLOTURES.to_owned(), index_clotures(d)?);
    f.insert(INDEX_TOTAUX.to_owned(), index_totaux(d));
    f.insert(OUTILS.to_owned(), OUTILS_TEXTE.as_bytes().to_vec());
    for (c, o) in sources_outil() {
        f.insert(format!("{SOURCES_OUTIL}{c}"), o);
    }
    if !d.binaires.is_empty() {
        let mut sommes = String::new();
        for (n, o) in d.binaires {
            let admis = n.starts_with("tilo-verify-")
                && !n.contains('/')
                && !n.ends_with(".txt")
                && !n.contains("SHA512SUMS");
            if !admis {
                return Err(contenu(format!(
                    "binaire {n:?} : nom tilo-verify-<version>-<cible> attendu"
                )));
            }
            sommes.push_str(&tilo_fiscal::sceau::ligne_sha512sum(n, &sha512(o)));
            f.insert(format!("outils/{n}"), o.clone());
        }
        f.insert(SHA512SUMS.to_owned(), sommes.into_bytes());
    }
    Ok(f)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn notice_html_rendue() {
        let h = markdown_html(NOTICE_TEXTE);
        assert!(h.starts_with("<h1>Notice de l'archive fiscale Tilo"), "{h}");
        assert_eq!(h.matches("<table>").count(), h.matches("</table>").count());
        assert_eq!(h.matches("<ul>").count(), h.matches("</ul>").count());
        assert_eq!(h.matches("<pre>").count(), 2);
        assert!(h.contains("&lt;nom&gt;.zip.ers.&lt;n&gt;"));
        assert!(!h.contains("<nom>"));
        let src = sources_outil();
        assert!(src.iter().any(|(c, _)| c == "tools/tilo-verify/src/ers.rs"));
        assert!(
            src.iter()
                .any(|(c, _)| c == "crates/tilo-fiscal/src/archive.rs")
        );
        let manifeste = src.iter().find(|(c, _)| c == "Cargo.toml").unwrap();
        let texte = String::from_utf8(manifeste.1.clone()).unwrap();
        assert!(texte.contains("members = [\"crates/tilo-fiscal\", \"tools/tilo-verify\"]"));
        assert!(!texte.contains("tilo-domain = { path"));
    }

    #[test]
    fn csv_echappe_et_crlf() {
        let t = csv(&[vec!["a;b".to_owned(), "c\"d".to_owned(), "e".to_owned()]]);
        assert_eq!(t, "\u{FEFF}\"a;b\";\"c\"\"d\";e\r\n".as_bytes());
    }
}
