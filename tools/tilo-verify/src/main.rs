//! Binaire `tilo-verify` : vérification d'intégrité d'un export de chaînes fiscales Tilo.
//!
//! Codes de sortie : 0 = intègre, 1 = anomalies détectées, 2 = erreur d'usage ou de lecture
//! (voir le README ; écart assumé avec archivage.md § 14.4, à réconcilier).

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use tilo_verify::lecture::{ErreurLecture, Fichiers, analyser_tete};
use tilo_verify::verification::{Options, verifier_export};

/// Outil autonome de vérification d'intégrité des chaînes fiscales Tilo (sans réseau ni base).
#[derive(Parser)]
#[command(name = "tilo-verify", version)]
struct Cli {
    #[command(subcommand)]
    commande: Commande,
}

#[derive(Subcommand)]
enum Commande {
    /// Vérifie un export JSONL d'enregistrements scellés (une ou plusieurs sources).
    Export(ArgsExport),
}

#[derive(Args)]
struct ArgsExport {
    /// Répertoire d'export : sources.json, trousseau.json, donnees/enregistrements*.jsonl,
    /// donnees/signatures*.jsonl, politiques/*.json (facultatif).
    repertoire: Option<PathBuf>,
    /// Fichier d'enregistrements JSONL (répétable ; remplace ceux du répertoire).
    #[arg(long = "enregistrements", value_name = "FICHIER")]
    enregistrements: Vec<PathBuf>,
    /// Fichier de signatures JSONL (répétable ; remplace ceux du répertoire).
    #[arg(long = "signatures", value_name = "FICHIER")]
    signatures: Vec<PathBuf>,
    /// Trousseau de clés publiques (TILO-VERIFY-TROUSSEAU/1).
    #[arg(long, value_name = "FICHIER")]
    trousseau: Option<PathBuf>,
    /// Déclaration des sources : genèse, reprise, tête attendue (TILO-VERIFY-SOURCES/1).
    #[arg(long, value_name = "FICHIER")]
    sources: Option<PathBuf>,
    /// Politique supplémentaire (TILO-VERIFY-POLITIQUE/1, répétable ; remplace politiques/).
    #[arg(long = "politique", value_name = "FICHIER")]
    politiques: Vec<PathBuf>,
    /// N'utiliser que les politiques fournies (sans POL-FR-2027-1 ni POL-FR-ECOLE-2027-1).
    #[arg(long)]
    sans_politiques_integrees: bool,
    /// Tête attendue d'une source, SOURCE=SEQ:HASH (répétable) : détecte une troncature.
    #[arg(long = "tete", value_name = "SOURCE=SEQ:HASH")]
    tetes: Vec<String>,
    /// Exiger une tête attendue pour chaque source (sinon erreur, code 2).
    #[arg(long)]
    exiger_tete: bool,
    /// Rapport au format JSON au lieu du texte français.
    #[arg(long)]
    json: bool,
}

fn executer(args: &ArgsExport) -> Result<(String, u8), ErreurLecture> {
    let mut fichiers = match &args.repertoire {
        Some(r) => Fichiers::depuis_repertoire(r)?,
        None => Fichiers {
            politiques_integrees: true,
            ..Fichiers::default()
        },
    };
    if !args.enregistrements.is_empty() {
        fichiers.enregistrements.clone_from(&args.enregistrements);
    }
    if !args.signatures.is_empty() {
        fichiers.signatures.clone_from(&args.signatures);
    }
    if args.trousseau.is_some() {
        fichiers.trousseau.clone_from(&args.trousseau);
    }
    if args.sources.is_some() {
        fichiers.sources.clone_from(&args.sources);
    }
    if !args.politiques.is_empty() {
        fichiers.politiques.clone_from(&args.politiques);
    }
    fichiers.politiques_integrees = !args.sans_politiques_integrees;

    let mut options = Options {
        exiger_tete: args.exiger_tete,
        ..Options::default()
    };
    for texte in &args.tetes {
        let (source, tete) = analyser_tete(texte)?;
        if options.tetes.insert(source.clone(), tete).is_some() {
            return Err(ErreurLecture::Usage(format!(
                "--tete donnée deux fois pour {source}"
            )));
        }
    }

    let export = fichiers.lire()?;
    let rapport = verifier_export(&export, &options)?;
    let sortie = if args.json {
        let mut json = rapport
            .en_json()
            .map_err(|e| ErreurLecture::Usage(format!("rapport JSON : {e}")))?;
        json.push('\n');
        json
    } else {
        rapport.en_texte()
    };
    Ok((sortie, rapport.code_sortie()))
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            // --help et --version : succès ; erreur d'arguments : code 2.
            return if e.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    let Commande::Export(args) = cli.commande;
    match executer(&args) {
        Ok((sortie, code)) => {
            let mut stdout = std::io::stdout().lock();
            if stdout
                .write_all(sortie.as_bytes())
                .and_then(|()| stdout.flush())
                .is_err()
            {
                return ExitCode::from(2);
            }
            ExitCode::from(code)
        }
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "tilo-verify : erreur : {e}");
            ExitCode::from(2)
        }
    }
}
