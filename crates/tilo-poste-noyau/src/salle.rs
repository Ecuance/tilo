// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Commandes ouvertes par table** (F-RES-01, F-RES-02, F-RES-05) : état de travail **non
//! fiscal** du service à table, conservé dans un fichier JSON par source (`salle-<source>.json`,
//! base réelle et base de formation séparées, CLAUDE.md règle 4), réécrit atomiquement.
//!
//! Une commande de table n'a ni numéro ni empreinte (TECH-RES-01) : ses lignes sont un panier
//! figé (mêmes règles que les paniers en attente, D-CAT-03 a), rejoué par `tilo-domain` à
//! l'ouverture. Seul l'encaissement produit un ticket chaîné et doublement signé ; l'abandon
//! laisse le JET `VENTE_ABANDONNEE` (LEG-INALT-03). Les transferts, fusions, envois en cuisine
//! et partages sont tracés dans un **journal de service** borné, non fiscal (D-RES-03).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_domain::restauration::{BonPreparationDto, LigneAEnvoyer};

use crate::attente::PanierAttente;
use crate::erreurs::ErreurNoyau;

/// Version du format du fichier.
const FORMAT: u32 = 1;

/// Nombre maximal de commandes de table ouvertes par mode.
pub(crate) const MAX_COMMANDES_SALLE: usize = 300;

/// Entrées conservées dans le journal de service.
pub(crate) const JOURNAL_MAX: usize = 500;

/// Bons de préparation conservés en file d'envoi (au-delà, les plus anciens sont abandonnés :
/// l'écran de cuisine n'est pas une donnée fiscale et l'impression a déjà eu lieu).
pub(crate) const FILE_BONS_MAX: usize = 2_000;

/// Commande ouverte sur une table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CommandeSalle {
    /// Identifiant (identifiant du panier : la validation reste idempotente, F-ENC-16).
    pub(crate) id: String,
    /// Table (code du plan de salle).
    pub(crate) table: String,
    /// Couverts.
    pub(crate) couverts: u16,
    /// Ouverture (RFC 3339).
    pub(crate) ouverte_le: String,
    /// Serveur (identifiant de l'opérateur qui a ouvert la table).
    pub(crate) serveur: String,
    /// Lignes figées (absent : table ouverte sans ligne).
    pub(crate) panier: Option<PanierAttente>,
    /// Dernier état envoyé en préparation, par numéro de ligne (envoi différentiel).
    #[serde(default)]
    pub(crate) envoye: BTreeMap<u32, LigneAEnvoyer>,
    /// Rang du dernier bon émis.
    #[serde(default)]
    pub(crate) rang_bons: u32,
    /// Affectation des lignes aux couverts (partage par couvert).
    #[serde(default)]
    pub(crate) couverts_lignes: BTreeMap<u32, u16>,
    /// Nombre de parts déjà scindées (identifiants des paniers de part).
    #[serde(default)]
    pub(crate) parts: u32,
    /// Part détachée, chargée dans le panier et pas encore encaissée : conservée avec la
    /// commande d'origine pour être rendue à la table après une coupure (F-RES-04).
    #[serde(default)]
    pub(crate) part_en_cours: Option<PartEnCours>,
}

/// Part en cours de partage par article.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PartEnCours {
    /// Identifiant du panier de la part.
    pub(crate) id: String,
    /// Commande avant le partage.
    avant: Box<CommandeSalle>,
}

impl CommandeSalle {
    /// Détache une part : `self` devient la commande sans elle.
    pub(crate) fn detacher_part(&mut self, id: String, mut reste: CommandeSalle) {
        reste.part_en_cours = Some(PartEnCours {
            id,
            avant: Box::new(self.clone()),
        });
        *self = reste;
    }

    /// Rend à la table les lignes de la part en cours. La table actuelle est conservée
    /// (transfert pendant le partage), et le compteur de parts ne recule pas : un identifiant de
    /// panier n'est jamais réutilisé.
    pub(crate) fn annuler_part(&mut self) {
        if let Some(p) = self.part_en_cours.take() {
            let (table, parts) = (std::mem::take(&mut self.table), self.parts);
            *self = *p.avant;
            self.table = table;
            self.parts = parts;
        }
    }
}

/// Événement du journal de service (non fiscal).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EvenementService {
    /// Instant (RFC 3339).
    pub(crate) le: String,
    /// Opérateur.
    pub(crate) operateur: String,
    /// Nature (`OUVERTURE`, `ENVOI`, `TRANSFERT`, `FUSION`, `PARTAGE`, `ENCAISSEMENT`,
    /// `ABANDON`).
    pub(crate) nature: String,
    /// Détail lisible.
    pub(crate) detail: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FichierSalle {
    format: u32,
    commandes: Vec<CommandeSalle>,
    #[serde(default)]
    bons_a_envoyer: Vec<BonPreparationDto>,
    #[serde(default)]
    journal: Vec<EvenementService>,
    #[serde(default)]
    compteur: u64,
}

/// Registre persistant des commandes de table d'une source.
#[derive(Clone, Debug)]
pub(crate) struct RegistreSalle {
    chemin: PathBuf,
    pub(crate) commandes: Vec<CommandeSalle>,
    /// Bons à transmettre au serveur (écran de cuisine) ; vide en formation.
    pub(crate) bons_a_envoyer: Vec<BonPreparationDto>,
    pub(crate) journal: Vec<EvenementService>,
    /// Compteur des identifiants de commande.
    pub(crate) compteur: u64,
}

impl RegistreSalle {
    /// Ouvre (ou crée vide) le registre de la source ; un fichier illisible est mis de côté
    /// (`.illisible`) et signalé, sans bloquer la vente.
    pub(crate) fn ouvrir(repertoire: &Path, source: &str) -> Self {
        let chemin = repertoire.join(format!("salle-{source}.json"));
        let f = match std::fs::read(&chemin) {
            Err(_) => FichierSalle::default(),
            Ok(octets) => match serde_json::from_slice::<FichierSalle>(&octets) {
                Ok(f) if f.format == FORMAT => f,
                Ok(_) | Err(_) => {
                    let cote = chemin.with_extension("json.illisible");
                    if let Err(e) = std::fs::rename(&chemin, &cote) {
                        tracing::warn!(erreur = %e, "commandes de table illisibles non déplacées");
                    }
                    tracing::warn!(fichier = %cote.display(), "commandes de table illisibles mises de côté");
                    FichierSalle::default()
                }
            },
        };
        Self {
            chemin,
            commandes: f.commandes,
            bons_a_envoyer: f.bons_a_envoyer,
            journal: f.journal,
            compteur: f.compteur,
        }
    }

    /// Réécrit le fichier de façon atomique et durable (fichier et répertoire synchronisés).
    pub(crate) fn enregistrer(&self) -> Result<(), ErreurNoyau> {
        let f = FichierSalle {
            format: FORMAT,
            commandes: self.commandes.clone(),
            bons_a_envoyer: self.bons_a_envoyer.clone(),
            journal: self.journal.clone(),
            compteur: self.compteur,
        };
        let octets = serde_json::to_vec_pretty(&f)
            .map_err(|e| ErreurNoyau::Donnee(format!("commandes de table : {e}")))?;
        tilo_store_local::ecrire_durable(&self.chemin, &octets)
            .map_err(|e| ErreurNoyau::Donnee(format!("commandes de table non enregistrées : {e}")))
    }

    /// Commande ouverte sur une table.
    pub(crate) fn commande(&self, table: &str) -> Option<&CommandeSalle> {
        self.commandes.iter().find(|c| c.table == table)
    }

    /// Commande ouverte sur une table (mutable).
    pub(crate) fn commande_mut(&mut self, table: &str) -> Option<&mut CommandeSalle> {
        self.commandes.iter_mut().find(|c| c.table == table)
    }

    /// Ajoute une entrée au journal de service (borné).
    pub(crate) fn tracer(&mut self, le: &str, operateur: &str, nature: &str, detail: String) {
        if self.journal.len() >= JOURNAL_MAX {
            self.journal.remove(0);
        }
        self.journal.push(EvenementService {
            le: le.to_owned(),
            operateur: operateur.to_owned(),
            nature: nature.to_owned(),
            detail,
        });
    }

    /// Met des bons en file d'envoi (bornée).
    pub(crate) fn mettre_bons_en_file(&mut self, bons: Vec<BonPreparationDto>) {
        self.bons_a_envoyer.extend(bons);
        let exces = self.bons_a_envoyer.len().saturating_sub(FILE_BONS_MAX);
        if exces > 0 {
            tracing::warn!(
                exces,
                "file des bons de préparation pleine : bons anciens abandonnés"
            );
            self.bons_a_envoyer.drain(..exces);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn registre_persiste_et_journal_borne() {
        let rep = tempfile::tempdir().unwrap();
        let mut r = RegistreSalle::ouvrir(rep.path(), "P-E01-P01");
        r.commandes.push(CommandeSalle {
            id: "C1".into(),
            table: "T1".into(),
            couverts: 2,
            ouverte_le: "2026-12-22T12:00:00Z".into(),
            serveur: "OP1".into(),
            panier: None,
            envoye: BTreeMap::new(),
            rang_bons: 0,
            couverts_lignes: BTreeMap::new(),
            parts: 0,
            part_en_cours: None,
        });
        for i in 0..(JOURNAL_MAX + 3) {
            r.tracer("2026-12-22T12:00:00Z", "OP1", "ENVOI", format!("{i}"));
        }
        r.enregistrer().unwrap();
        let relu = RegistreSalle::ouvrir(rep.path(), "P-E01-P01");
        assert_eq!(relu.commandes.len(), 1);
        assert_eq!(relu.commande("T1").unwrap().couverts, 2);
        assert_eq!(relu.journal.len(), JOURNAL_MAX);
        assert_eq!(relu.journal[0].detail, "3");
    }
}
