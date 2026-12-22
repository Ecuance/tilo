// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Émet ou renouvelle le certificat client mTLS `WEB-<site>` d'un site de vente en ligne (F-WEB-04,
//! MS § 5.1), signé par l'autorité de `<racine>/autorite/`. À lancer sur la machine qui détient
//! l'autorité ; copier ensuite `tls/site.pem` et `tls/site.cle.pem` chez le site, puis le
//! redémarrer. Ce certificat n'ouvre que les routes du site ; les clés de signature fiscale du site
//! restent sur le serveur.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use tilo_enrolement::{AutoriteEnrolement, DossierSite, ErreurPki, VALIDITE_DEFAUT_JOURS};

/// Émet ou renouvelle le certificat mTLS d'un site de vente.
#[derive(Parser)]
#[command(version, about)]
struct Arguments {
    /// Racine des dossiers (contient `autorite/`).
    #[arg(long)]
    racine: PathBuf,
    /// Code du site (ex. `SHOP1`).
    #[arg(long)]
    site: String,
    /// Durée de validité, en jours.
    #[arg(long, default_value_t = VALIDITE_DEFAUT_JOURS)]
    jours: u16,
    /// Remplace le certificat en place ; l'ancien est conservé.
    #[arg(long)]
    renouveler: bool,
}

fn executer(a: &Arguments) -> Result<String, ErreurPki> {
    let dossier = DossierSite::nouveau(&a.racine, &a.site)?;
    let autorite = AutoriteEnrolement::charger(&a.racine)?.avec_validite(a.jours)?;
    let suite = if a.renouveler {
        let archive = dossier.renouveler(&autorite)?;
        format!(" ; ancien certificat conservé dans {}", archive.display())
    } else {
        dossier.emettre(&autorite)?;
        String::new()
    };
    Ok(format!(
        "{} : certificat valable {} jours dans {}{suite}",
        dossier.source(),
        a.jours,
        dossier.certificat().display()
    ))
}

fn main() -> ExitCode {
    let a = Arguments::parse();
    match executer(&a) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{} : {e}", a.site);
            ExitCode::FAILURE
        }
    }
}
