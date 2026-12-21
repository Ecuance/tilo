// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire du back-office : sert l'application, ou exécute une commande (`migrate`,
//! `compte:creer`…).

use std::process::ExitCode;

fn main() -> ExitCode {
    app::configure().run()
}
