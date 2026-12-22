// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire du site de vente en ligne : sert un site.

use std::process::ExitCode;

fn main() -> ExitCode {
    tilo_site::configure().run()
}
