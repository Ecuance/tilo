// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire du poste de caisse Tilo.
// Pas de console sous Windows en version de production.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    match tilo_poste::lancer() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tilo-poste : {e}");
            ExitCode::FAILURE
        }
    }
}
