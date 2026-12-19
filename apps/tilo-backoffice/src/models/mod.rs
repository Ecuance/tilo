//! Modèles propres au back-office (schéma `backoffice`) : aucune donnée fiscale.

mod compte;

pub use compte::{Compte, CompteFactory, Role};
