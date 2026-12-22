// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Middleware de l'application.

mod entetes;
mod handle_inertia_requests;

pub use entetes::entetes_securite;
pub use handle_inertia_requests::HandleInertiaRequests;
