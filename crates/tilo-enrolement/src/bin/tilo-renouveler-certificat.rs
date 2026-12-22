// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Renouvelle le certificat client mTLS d'un poste enrôlé (MS § 5.1) : nouvelle clé TLS, signée
//! par l'autorité de `<racine>/autorite/`. L'ancien couple est conservé ; les clés de signature
//! fiscale ne changent pas. À lancer sur la machine qui détient l'autorité ; redémarrer ensuite le
//! poste avec les fichiers `tls/poste.pem` et `tls/poste.cle.pem` renouvelés.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use tilo_enrolement::{AutoriteEnrolement, DossierPoste, ErreurPki, VALIDITE_DEFAUT_JOURS};

/// Renouvelle le certificat mTLS d'un poste.
#[derive(Parser)]
#[command(version, about)]
struct Arguments {
    /// Racine des dossiers de poste (contient `autorite/` et `<source>/`).
    #[arg(long)]
    racine: PathBuf,
    /// Source du poste (ex. `P-E01-P03`).
    #[arg(long)]
    source: String,
    /// Durée de validité, en jours.
    #[arg(long, default_value_t = VALIDITE_DEFAUT_JOURS)]
    jours: u16,
}

fn renouveler(a: &Arguments) -> Result<PathBuf, ErreurPki> {
    let source = tilo_fiscal::numerotation::SourceId::nouveau(&a.source)
        .map_err(|e| ErreurPki::Dossier(e.to_string()))?;
    let autorite = AutoriteEnrolement::charger(&a.racine)?.avec_validite(a.jours)?;
    DossierPoste::nouveau(&a.racine, source.as_str())
        .renouveler_certificat(&autorite, source.as_str())
}

fn main() -> ExitCode {
    let a = Arguments::parse();
    match renouveler(&a) {
        Ok(archive) => {
            println!(
                "{} : certificat renouvelé pour {} jours ; ancien certificat conservé dans {}",
                a.source,
                a.jours,
                archive.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{} : {e}", a.source);
            ExitCode::FAILURE
        }
    }
}
