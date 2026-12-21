// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Configuration des périphériques du poste (section `peripheriques` de `tilo-poste.json`).
//! Par défaut : imprimante **simulée** (80 mm, CP858), tiroir actif sur la broche 2, pas
//! d'impression systématique après une vente (LEG-TICKET-01 : ticket remis à la demande).

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::codepage::PageCode;
use crate::escpos::Broche;
use crate::gabarit::{Gabarit, Support};
use crate::transport::{
    CaptureSimulee, DELAI_DEFAUT, Transport, TransportAucun, TransportFichier, TransportSimule,
    TransportTcp,
};

/// Transport de l'imprimante.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum ConfigTransport {
    /// Aucune imprimante : toute impression échoue (et l'échec est tracé).
    Aucun,
    /// Imprimante simulée (octets capturés en mémoire) : défaut, développement.
    #[default]
    Simule,
    /// Imprimante réseau en TCP brut.
    Tcp {
        /// `hote:port` (port 9100 par défaut).
        adresse: String,
        /// Délai de connexion et d'écriture en millisecondes (3 000 par défaut).
        #[serde(default)]
        delai_ms: Option<u64>,
    },
    /// Périphérique série ou USB exposé comme fichier (`COM3`, `/dev/usb/lp0`…), utilisé tel quel.
    Fichier {
        /// Chemin du périphérique.
        chemin: String,
    },
}

impl ConfigTransport {
    /// Ouvre le transport ; rend aussi la poignée de capture d'un transport simulé.
    #[must_use]
    pub fn ouvrir(&self) -> (Box<dyn Transport>, Option<CaptureSimulee>) {
        match self {
            ConfigTransport::Aucun => (Box::new(TransportAucun), None),
            ConfigTransport::Simule => {
                let (t, c) = TransportSimule::nouveau();
                (Box::new(t), Some(c))
            }
            ConfigTransport::Tcp { adresse, delai_ms } => (
                Box::new(TransportTcp::nouveau(
                    adresse,
                    delai_ms.map_or(DELAI_DEFAUT, Duration::from_millis),
                )),
                None,
            ),
            ConfigTransport::Fichier { chemin } => {
                (Box::new(TransportFichier::nouveau(chemin.into())), None)
            }
        }
    }
}

fn code_defaut() -> String {
    "IMPRIMANTE-1".to_owned()
}

/// Imprimante de tickets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigImprimante {
    /// Code du périphérique (recopié dans `IMPRESSION.peripherique`).
    #[serde(default = "code_defaut")]
    pub code: String,
    /// Transport.
    pub transport: ConfigTransport,
    /// Support (largeur du rouleau).
    pub support: Support,
    /// Page de code (CP858 pour l'euro).
    pub page_code: PageCode,
    /// Gabarit personnalisé (sinon gabarit livré du support).
    pub gabarit: Option<Gabarit>,
}

impl Default for ConfigImprimante {
    fn default() -> Self {
        ConfigImprimante {
            code: code_defaut(),
            transport: ConfigTransport::default(),
            support: Support::default(),
            page_code: PageCode::default(),
            gabarit: None,
        }
    }
}

impl ConfigImprimante {
    /// Gabarit utilisé : personnalisé, sinon gabarit livré du support.
    #[must_use]
    pub fn gabarit_effectif(&self) -> Gabarit {
        self.gabarit
            .clone()
            .unwrap_or_else(|| Gabarit::ticket(self.support))
    }
}

/// Tiroir-caisse piloté par l'imprimante (`ESC p`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigTiroir {
    /// Tiroir branché.
    pub actif: bool,
    /// Broche du connecteur.
    pub broche: Broche,
    /// Durée de l'impulsion en millisecondes.
    pub impulsion_ms: u16,
}

impl Default for ConfigTiroir {
    fn default() -> Self {
        ConfigTiroir {
            actif: true,
            broche: Broche::default(),
            impulsion_ms: 100,
        }
    }
}

/// Périphériques du poste.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfigPeripheriques {
    /// Imprimante de tickets.
    pub imprimante: ConfigImprimante,
    /// Tiroir-caisse.
    pub tiroir: ConfigTiroir,
    /// Imprimer l'original après chaque vente ou correction (faux par défaut : ticket remis à la
    /// demande, LEG-TICKET-01).
    pub imprimer_apres_vente: bool,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn defaut_simule_et_lecture_partielle() {
        let c: ConfigPeripheriques = serde_json::from_str("{}").unwrap();
        assert_eq!(c, ConfigPeripheriques::default());
        assert_eq!(c.imprimante.transport, ConfigTransport::Simule);
        let c: ConfigPeripheriques = serde_json::from_str(
            r#"{"imprimante": {"transport": {"type": "TCP", "adresse": "10.0.0.9"},
                "support": "ESCPOS_58", "page_code": "PC437"},
                "tiroir": {"broche": "BROCHE_5"}, "imprimer_apres_vente": true}"#,
        )
        .unwrap();
        assert_eq!(c.imprimante.support.colonnes(), 32);
        assert_eq!(c.imprimante.page_code, PageCode::Pc437);
        assert!(c.tiroir.actif && c.imprimer_apres_vente);
        assert_eq!(c.imprimante.gabarit_effectif().id, "TILO-TICKET-ESCPOS-58");
        assert!(serde_json::from_str::<ConfigPeripheriques>(r#"{"inconnu": 1}"#).is_err());
    }
}
