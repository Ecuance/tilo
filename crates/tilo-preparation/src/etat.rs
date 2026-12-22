// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! États d'une tâche de préparation et transitions permises.

use serde::{Deserialize, Serialize};

/// État d'une tâche (suite d'événements en ajout seul côté serveur).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EtatTache {
    /// À faire (aucun événement, ou tâche rendue).
    #[default]
    AFaire,
    /// Prise par un préparateur.
    EnCours,
    /// Terminée (définitif).
    Terminee,
    /// Annulée (définitif).
    Annulee,
}

impl EtatTache {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            EtatTache::AFaire => "A_FAIRE",
            EtatTache::EnCours => "EN_COURS",
            EtatTache::Terminee => "TERMINEE",
            EtatTache::Annulee => "ANNULEE",
        }
    }

    /// État lu depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code {
            "A_FAIRE" => Some(EtatTache::AFaire),
            "EN_COURS" => Some(EtatTache::EnCours),
            "TERMINEE" => Some(EtatTache::Terminee),
            "ANNULEE" => Some(EtatTache::Annulee),
            _ => None,
        }
    }

    /// Transition permise : prendre, terminer, rendre (`EN_COURS → A_FAIRE`), annuler.
    #[must_use]
    pub const fn peut_passer_a(self, suivant: Self) -> bool {
        matches!(
            (self, suivant),
            (EtatTache::AFaire, EtatTache::EnCours | EtatTache::Annulee)
                | (
                    EtatTache::EnCours,
                    EtatTache::AFaire | EtatTache::Terminee | EtatTache::Annulee
                )
        )
    }
}
