// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! `tilo-perimetre` : affiche la version du noyau fiscal, l'empreinte SHA-512 du périmètre fiscal
//! et la liste des fichiers qui le composent (TECH-VERS-01, exigences LNE 20 et 21).

use std::io::Write as _;

fn main() -> std::io::Result<()> {
    let mut sortie = std::io::stdout().lock();
    writeln!(
        sortie,
        "Noyau fiscal Tilo {}",
        tilo_version::version_noyau()
    )?;
    writeln!(
        sortie,
        "Empreinte du périmètre (SHA-512) : {}",
        tilo_version::EMPREINTE_PERIMETRE_FISCAL
    )?;
    writeln!(
        sortie,
        "Empreinte de référence ({}) : {}",
        tilo_version::NOYAU_FISCAL_VERSION,
        if tilo_version::EMPREINTE_REFERENCE.is_empty() {
            "non publiée"
        } else {
            tilo_version::EMPREINTE_REFERENCE
        }
    )?;
    writeln!(sortie)?;
    write!(sortie, "{}", tilo_version::FICHIERS_PERIMETRE)
}
