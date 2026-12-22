// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Contrôle des accès par PIN** (F-SEC-02, D-INA-06) : seul chemin de vérification d'un PIN,
//! pour une connexion comme pour l'accord d'un responsable. Chaque échec est compté par compte
//! et inscrit au JET (`ECHEC_CONNEXION`, jamais la saisie) ; au 5ᵉ échec consécutif le compte
//! est verrouillé pour une durée croissante (`COMPTE_VERROUILLE`).
//!
//! Le registre est un fichier non fiscal du poste (`acces-<établissement>-<poste>.json`) : un
//! redémarrage ne remet pas le compteur à zéro. Les échecs survenus quand la chaîne ne peut pas
//! être écrite (poste arrêté pour une restauration, horloge en recul) y attendent d'être
//! journalisés à la première occasion.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_store_local::ecrire_durable;

use crate::erreurs::ErreurNoyau;
use crate::services::{Authentificateur, Operateur};

/// Échecs consécutifs qui verrouillent un compte (D-INA-06).
pub const SEUIL_ECHECS_PIN: u32 = 5;
/// Durée du premier verrouillage ; doublée à chaque échec suivant.
const VERROUILLAGE_S: u64 = 300;
/// Durée maximale d'un verrouillage.
const VERROUILLAGE_MAX_S: u64 = 3_600;
/// Identifiant journalisé d'un compte inexistant (INA § 6.4 : jamais la saisie brute).
const INCONNU: &str = "INCONNU";
/// Échecs conservés en attente de journalisation.
const A_JOURNALISER_MAX: usize = 1_000;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Verrou {
    depuis_ms: i64,
    duree_s: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Compte {
    echecs: u32,
    verrou: Option<Verrou>,
}

/// Échec à inscrire au JET.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EchecAcces {
    pub(crate) identifiant: String,
    pub(crate) echecs: u32,
    /// Verrouillage posé par cet échec (secondes).
    pub(crate) verrouillage_s: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FichierAcces {
    comptes: BTreeMap<String, Compte>,
    a_journaliser: Vec<EchecAcces>,
}

/// Registre des accès du poste.
#[derive(Debug)]
pub(crate) struct RegistreAcces {
    chemin: PathBuf,
    f: FichierAcces,
}

impl RegistreAcces {
    /// Registre du poste de `source` (commun à la source réelle et à celle de formation).
    pub(crate) fn ouvrir(repertoire: &Path, source: &str) -> Self {
        let poste = source.split_once('-').map_or(source, |(_, p)| p);
        let chemin = repertoire.join(format!("acces-{poste}.json"));
        let f = match std::fs::read(&chemin) {
            Err(_) => FichierAcces::default(),
            Ok(o) => serde_json::from_slice(&o).unwrap_or_else(|e| {
                tracing::error!(erreur = %e, "registre des accès illisible : compteurs remis à zéro");
                FichierAcces::default()
            }),
        };
        RegistreAcces { chemin, f }
    }

    fn enregistrer(&self) {
        let r = serde_json::to_vec(&self.f)
            .map_err(std::io::Error::other)
            .and_then(|o| ecrire_durable(&self.chemin, &o));
        if let Err(e) = r {
            // Le compteur reste tenu en mémoire : la temporisation s'applique quand même.
            tracing::error!(erreur = %e, "registre des accès non enregistré");
        }
    }

    /// Vérifie un PIN. Un compte verrouillé est refusé **sans** vérification.
    pub(crate) fn authentifier(
        &mut self,
        authentificateur: &dyn Authentificateur,
        operateur_id: &str,
        pin: &str,
        maintenant_ms: i64,
    ) -> Result<Operateur, ErreurNoyau> {
        let cle = if authentificateur.connait(operateur_id) {
            operateur_id
        } else {
            INCONNU
        };
        let compte = self.f.comptes.entry(cle.to_owned()).or_default();
        if let Some(v) = &mut compte.verrou {
            if maintenant_ms < v.depuis_ms {
                // Horloge remise en arrière : la durée repart de l'heure actuelle, sinon le
                // compte resterait verrouillé jusqu'à l'ancienne heure.
                v.depuis_ms = maintenant_ms;
            }
            let ecoule = maintenant_ms.saturating_sub(v.depuis_ms) / 1000;
            let reste = v.duree_s.saturating_sub(u64::try_from(ecoule).unwrap_or(0));
            if reste > 0 {
                self.enregistrer();
                return Err(ErreurNoyau::CompteVerrouille { reste_s: reste });
            }
        }
        if let Some(o) = authentificateur.verifier(operateur_id, pin) {
            if self.f.comptes.remove(cle).is_some_and(|c| c.echecs > 0) {
                self.enregistrer();
            }
            return Ok(o);
        }
        compte.echecs = compte.echecs.saturating_add(1);
        let verrouillage_s = compte.echecs.checked_sub(SEUIL_ECHECS_PIN).map(|n| {
            VERROUILLAGE_S
                .saturating_mul(1u64.checked_shl(n).unwrap_or(u64::MAX))
                .min(VERROUILLAGE_MAX_S)
        });
        compte.verrou = verrouillage_s.map(|duree_s| Verrou {
            depuis_ms: maintenant_ms,
            duree_s,
        });
        let echec = EchecAcces {
            identifiant: cle.to_owned(),
            echecs: compte.echecs,
            verrouillage_s,
        };
        if self.f.a_journaliser.len() < A_JOURNALISER_MAX {
            self.f.a_journaliser.push(echec);
        }
        self.enregistrer();
        Err(ErreurNoyau::AuthentificationRefusee)
    }

    /// Plus ancien échec pas encore inscrit au JET.
    pub(crate) fn a_journaliser(&self) -> Option<EchecAcces> {
        self.f.a_journaliser.first().cloned()
    }

    /// Retire l'échec le plus ancien, une fois inscrit au JET.
    pub(crate) fn journalise(&mut self) {
        if !self.f.a_journaliser.is_empty() {
            self.f.a_journaliser.remove(0);
            self.enregistrer();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::services::{AuthentificateurMemoire, RoleOperateur};

    fn auth() -> AuthentificateurMemoire {
        AuthentificateurMemoire::nouveau().avec(
            Operateur {
                id: "R".into(),
                nom_affiche: "R".into(),
                role: RoleOperateur::Responsable,
            },
            "9999",
        )
    }

    #[test]
    fn verrouillage_croissant_persistant_et_horloge_reculee() {
        let d = tempfile::tempdir().unwrap();
        let a = auth();
        let mut r = RegistreAcces::ouvrir(d.path(), "P-E01-P01");
        for _ in 0..5 {
            assert!(matches!(
                r.authentifier(&a, "R", "0", 1_000_000),
                Err(ErreurNoyau::AuthentificationRefusee)
            ));
        }
        // Relu par l'autre source du même poste, après redémarrage.
        let mut r = RegistreAcces::ouvrir(d.path(), "F-E01-P01");
        assert!(matches!(
            r.authentifier(&a, "R", "9999", 1_001_000),
            Err(ErreurNoyau::CompteVerrouille { reste_s: 299 })
        ));
        // Horloge reculée : la durée repart, sans jamais s'allonger au-delà.
        assert!(matches!(
            r.authentifier(&a, "R", "9999", 10_000),
            Err(ErreurNoyau::CompteVerrouille { reste_s: 300 })
        ));
        // Sixième échec après l'expiration : durée doublée.
        assert!(r.authentifier(&a, "R", "0", 310_000).is_err());
        assert!(matches!(
            r.authentifier(&a, "R", "9999", 310_000),
            Err(ErreurNoyau::CompteVerrouille { reste_s: 600 })
        ));
        assert_eq!(r.authentifier(&a, "R", "9999", 910_000).unwrap().id, "R");
        assert_eq!(r.f.a_journaliser.len(), 6);
    }

    #[test]
    fn compte_inexistant_jamais_journalise_tel_que_saisi() {
        let d = tempfile::tempdir().unwrap();
        let mut r = RegistreAcces::ouvrir(d.path(), "P-E01-P01");
        assert!(r.authentifier(&auth(), "9999", "R", 1).is_err());
        assert_eq!(r.a_journaliser().unwrap().identifiant, INCONNU);
    }
}
