// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul, à la compilation, de l'empreinte SHA-512 du périmètre fiscal (TECH-VERS-01, exigences
//! LNE 20 et 21) et lecture de la version du noyau fiscal dans `CHANGELOG-FISCAL.md`.
//!
//! Empreinte reproductible : fichiers triés par chemin relatif (séparateur `/`), fins de ligne
//! normalisées (CRLF → LF) pour que Windows et Linux donnent la même valeur, puis entrées de
//! `Cargo.lock` des crates du périmètre et de leurs dépendances transitives, triées.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha512};

include!("src/perimetre.rs");

type Resultat<T> = Result<T, Box<dyn Error>>;

fn main() -> Resultat<()> {
    let manifeste = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let racine = manifeste
        .parent()
        .and_then(Path::parent)
        .ok_or("racine du dépôt introuvable")?
        .to_path_buf();
    let sortie = PathBuf::from(std::env::var("OUT_DIR")?);

    // Fichiers du périmètre, triés par chemin relatif.
    let mut fichiers: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for krate in CRATES_PERIMETRE {
        let dossier = racine.join(krate);
        if !dossier.is_dir() {
            return Err(format!("crate du périmètre absente : {krate}").into());
        }
        for nom in FICHIERS_CRATE {
            ajouter_fichier(&racine, &dossier.join(nom), &mut fichiers)?;
        }
        for sous in SOUS_REPERTOIRES {
            let d = dossier.join(sous);
            // Seulement les chemins qui existent : cargo tient un chemin absent pour toujours
            // modifié et relancerait ce script (et recompilerait ses dépendants) à chaque
            // commande. Un nouveau sous-répertoire est rattrapé au premier changement de src/.
            if d.is_dir() {
                println!("cargo:rerun-if-changed={}", d.display());
                parcourir(&racine, &d, &mut fichiers)?;
            }
        }
        for nom in FICHIERS_CRATE {
            let f = dossier.join(nom);
            if f.is_file() {
                println!("cargo:rerun-if-changed={}", f.display());
            }
        }
    }
    for nom in FICHIERS_RACINE {
        let f = racine.join(nom);
        println!("cargo:rerun-if-changed={}", f.display());
        ajouter_fichier(&racine, &f, &mut fichiers)?;
    }

    // Entrées de Cargo.lock : crates du périmètre et dépendances transitives.
    let verrou = racine.join("Cargo.lock");
    println!("cargo:rerun-if-changed={}", verrou.display());
    let entrees = entrees_verrou(&normaliser(&fs::read(&verrou)?))?;

    let mut h = Sha512::new();
    let mut liste = String::new();
    for (chemin, contenu) in &fichiers {
        h.update(b"F\0");
        h.update(chemin.as_bytes());
        h.update(b"\0");
        h.update((contenu.len() as u64).to_be_bytes());
        h.update(contenu);
        writeln!(liste, "{}  {chemin}", hexa(&Sha512::digest(contenu)))?;
    }
    for entree in &entrees {
        h.update(b"L\0");
        h.update((entree.len() as u64).to_be_bytes());
        h.update(entree.as_bytes());
    }
    let empreinte = hexa(&h.finalize());
    writeln!(
        liste,
        "{}  Cargo.lock ({} entrées : crates du périmètre et dépendances transitives)",
        hexa(&Sha512::digest(entrees.join("\n").as_bytes())),
        entrees.len()
    )?;
    fs::write(sortie.join("perimetre.txt"), liste)?;

    // Version du noyau fiscal : première entrée de CHANGELOG-FISCAL.md.
    let journal = racine.join("CHANGELOG-FISCAL.md");
    println!("cargo:rerun-if-changed={}", journal.display());
    let (version, reference) = match fs::read(&journal) {
        Ok(octets) => lire_journal(&String::from_utf8(normaliser(&octets))?),
        Err(_) => ("0.0.0".to_owned(), String::new()),
    };

    println!("cargo:rustc-env=TILO_EMPREINTE_PERIMETRE={empreinte}");
    println!("cargo:rustc-env=TILO_NOYAU_VERSION={version}");
    println!("cargo:rustc-env=TILO_NOYAU_EMPREINTE_REFERENCE={reference}");
    println!("cargo:rerun-if-env-changed=TILO_JUSTIFICATION_REF");
    Ok(())
}

/// CRLF → LF (même empreinte sous Windows avec `core.autocrlf` et sous Linux).
fn normaliser(octets: &[u8]) -> Vec<u8> {
    let mut sortie = Vec::with_capacity(octets.len());
    let mut iter = octets.iter().peekable();
    while let Some(&o) = iter.next() {
        if o == b'\r' && iter.peek() == Some(&&b'\n') {
            continue;
        }
        sortie.push(o);
    }
    sortie
}

fn relatif(racine: &Path, chemin: &Path) -> Resultat<String> {
    let rel = chemin.strip_prefix(racine)?;
    let parties: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Ok(parties.join("/"))
}

fn ajouter_fichier(
    racine: &Path,
    chemin: &Path,
    fichiers: &mut BTreeMap<String, Vec<u8>>,
) -> Resultat<()> {
    if chemin.is_file() {
        fichiers.insert(relatif(racine, chemin)?, normaliser(&fs::read(chemin)?));
    }
    Ok(())
}

fn parcourir(
    racine: &Path,
    dossier: &Path,
    fichiers: &mut BTreeMap<String, Vec<u8>>,
) -> Resultat<()> {
    let mut entrees: Vec<PathBuf> = fs::read_dir(dossier)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    entrees.sort();
    for e in entrees {
        if e.is_dir() {
            parcourir(racine, &e, fichiers)?;
        } else {
            ajouter_fichier(racine, &e, fichiers)?;
        }
    }
    Ok(())
}

fn hexa(octets: &[u8]) -> String {
    let mut s = String::with_capacity(octets.len() * 2);
    for o in octets {
        let _ = write!(s, "{o:02x}");
    }
    s
}

/// Paquet de `Cargo.lock` : nom, version, dépendances et texte de l'entrée.
struct Paquet {
    nom: String,
    version: String,
    dependances: Vec<String>,
    texte: String,
}

fn valeur(ligne: &str, cle: &str) -> Option<String> {
    let reste = ligne
        .strip_prefix(cle)?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    Some(reste.trim_matches('"').to_owned())
}

fn paquets(verrou: &str) -> Vec<Paquet> {
    let mut sortie = Vec::new();
    for bloc in verrou.split("[[package]]").skip(1) {
        let texte = bloc.trim().to_owned();
        let mut nom = String::new();
        let mut version = String::new();
        let mut dependances = Vec::new();
        let mut dans_deps = false;
        for ligne in texte.lines() {
            let l = ligne.trim();
            if dans_deps {
                if l.starts_with(']') {
                    dans_deps = false;
                } else {
                    dependances.push(l.trim_end_matches(',').trim_matches('"').to_owned());
                }
            } else if let Some(v) = valeur(l, "name") {
                nom = v;
            } else if let Some(v) = valeur(l, "version") {
                version = v;
            } else if l.starts_with("dependencies") {
                dans_deps = !l.ends_with(']');
            }
        }
        sortie.push(Paquet {
            nom,
            version,
            dependances,
            texte,
        });
    }
    sortie
}

fn entrees_verrou(verrou: &[u8]) -> Resultat<Vec<String>> {
    let verrou = String::from_utf8(verrou.to_vec())?;
    let tous = paquets(&verrou);
    let mut par_nom: BTreeMap<&str, Vec<&Paquet>> = BTreeMap::new();
    for p in &tous {
        par_nom.entry(p.nom.as_str()).or_default().push(p);
    }
    let mut vus: BTreeSet<(String, String)> = BTreeSet::new();
    let mut file: VecDeque<String> = CRATES_PERIMETRE
        .iter()
        .filter_map(|c| c.rsplit('/').next())
        .map(str::to_owned)
        .collect();
    let mut entrees: BTreeMap<(String, String), String> = BTreeMap::new();
    while let Some(dep) = file.pop_front() {
        let mut parties = dep.split_whitespace();
        let nom = parties.next().unwrap_or_default();
        let version = parties.next();
        let candidats = par_nom.get(nom).map(Vec::as_slice).unwrap_or_default();
        for p in candidats {
            if version.is_some_and(|v| v != p.version) {
                continue;
            }
            let cle = (p.nom.clone(), p.version.clone());
            if vus.insert(cle.clone()) {
                entrees.insert(cle, p.texte.clone());
                file.extend(p.dependances.iter().cloned());
            }
        }
    }
    Ok(entrees.into_values().collect())
}

/// Première entrée `## <version>` du journal et son empreinte de référence (128 hex entre
/// accents graves sur une ligne contenant « Empreinte »).
fn lire_journal(texte: &str) -> (String, String) {
    let mut version = None;
    for ligne in texte.lines() {
        if let Some(titre) = ligne.strip_prefix("## ") {
            if version.is_some() {
                break;
            }
            let v = titre
                .trim_start_matches('[')
                .split(|c: char| c == ']' || c.is_whitespace())
                .next()
                .unwrap_or_default();
            version = Some(v.to_owned());
        } else if version.is_some() && ligne.contains("Empreinte") {
            for morceau in ligne.split('`') {
                if morceau.len() == 128 && morceau.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return (version.unwrap_or_default(), morceau.to_ascii_lowercase());
                }
            }
        }
    }
    (version.unwrap_or_else(|| "0.0.0".to_owned()), String::new())
}
