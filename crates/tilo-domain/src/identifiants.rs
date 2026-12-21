// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Identifiants typés (newtypes) : un identifiant d'article ne peut pas être confondu avec un
//! identifiant de liste. Valeur 128 bits (UUID côté stockage), affichée au format UUID.

use core::fmt;

use serde::{Serialize, Serializer};

macro_rules! identifiant {
    ($(#[$doc:meta])* $nom:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub struct $nom(u128);

        impl $nom {
            /// Construit l'identifiant depuis sa valeur 128 bits (UUID).
            pub const fn depuis_u128(v: u128) -> Self {
                Self(v)
            }

            /// Valeur 128 bits.
            pub const fn valeur(self) -> u128 {
                self.0
            }
        }

        impl fmt::Display for $nom {
            /// Format UUID `8-4-4-4-12` en hexadécimal minuscule.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let v = self.0;
                write!(
                    f,
                    "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
                    (v >> 96) as u32,
                    ((v >> 80) & 0xffff) as u16,
                    ((v >> 64) & 0xffff) as u16,
                    ((v >> 48) & 0xffff) as u16,
                    v & 0xffff_ffff_ffff
                )
            }
        }

        impl Serialize for $nom {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
    };
}

identifiant!(
    /// Identifiant d'article (unité vendable).
    ArticleId
);
identifiant!(
    /// Identifiant de catégorie d'articles.
    CategorieId
);
identifiant!(
    /// Identifiant de classe fiscale.
    ClasseFiscaleId
);
identifiant!(
    /// Identifiant de liste de prix.
    ListePrixId
);
identifiant!(
    /// Identifiant de règle de prix (promotion).
    ReglePrixId
);
identifiant!(
    /// Identifiant d'établissement.
    EtablissementId
);
identifiant!(
    /// Identifiant de salle (zone tarifaire).
    SalleId
);
identifiant!(
    /// Identifiant de préréglage de vente (sur place, à emporter…).
    PresetId
);
identifiant!(
    /// Identifiant de groupe de clients (non nominatif).
    GroupeClientId
);
