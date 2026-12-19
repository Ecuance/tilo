//! Modèles propres au back-office (schéma `backoffice`) : aucune donnée fiscale.

mod compte;
mod proposition;
mod securite;

pub use compte::{Compte, CompteFactory, MOT_DE_PASSE_TEST, Role};
pub use proposition::{DecisionProposition, Proposition};
pub use securite::{CleWebauthn, CodeSecours};
