// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ce que la session chiffrée retient : l'achat en cours et les commandes du visiteur. Le nom et
//! le téléphone n'y entrent jamais.

use laravel::session::Session;
use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::{LIGNES_MAX_COMMANDE, LigneDemandeeDto};
use tilo_api_types::web::{CreneauDto, ModePaiementDto};

const ACHAT: &str = "achat";
const COMMANDES: &str = "commandes";
/// Commandes retenues : les plus récentes.
const COMMANDES_MAX: usize = 10;
/// Une pièce, en millièmes.
const PIECE: i64 = 1000;
/// Pièces au plus par article (limite du serveur).
const PIECES_MAX: i64 = 99;

/// Envoi resté sans réponse : la commande a pu être enregistrée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvoiIncertain {
    /// Lignes envoyées.
    pub lignes: Vec<LigneDemandeeDto>,
    /// Créneau envoyé.
    pub creneau_debut: String,
    /// Mode envoyé.
    pub mode: ModePaiementDto,
}

/// Achat en cours.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Achat {
    /// Articles et quantités.
    pub lignes: Vec<LigneDemandeeDto>,
    /// Créneau choisi.
    pub creneau: Option<CreneauDto>,
    /// Clé d'envoi de la commande à venir : la même pour tous les renvois.
    pub cle: Option<String>,
    /// Dernier envoi resté sans réponse avec cette clé.
    pub incertain: Option<EnvoiIncertain>,
    /// Total affiché (centimes) d'un envoi refusé parce que le prix a changé.
    #[serde(default)]
    pub total_refuse: Option<i64>,
}

impl Achat {
    /// Achat de la session.
    #[must_use]
    pub fn lire(session: &Session) -> Self {
        session.get(ACHAT).unwrap_or_default()
    }

    /// Range l'achat dans la session.
    pub fn garder(&self, session: &Session) {
        session.put(ACHAT, self);
    }

    /// Quantité d'un article, en millièmes.
    #[must_use]
    pub fn quantite(&self, code: &str) -> i64 {
        self.lignes
            .iter()
            .find(|l| l.code_article == code)
            .map_or(0, |l| l.quantite_milli)
    }

    /// Ajoute (`pieces` > 0) ou retire des pièces ; une ligne à zéro disparaît. Rend `false` si une
    /// limite du serveur serait dépassée.
    pub fn ajouter(&mut self, code: &str, pieces: i64) -> bool {
        let nombre = self.lignes.len();
        match self.lignes.iter_mut().find(|l| l.code_article == code) {
            Some(l) => {
                let q = l
                    .quantite_milli
                    .saturating_add(pieces.saturating_mul(PIECE));
                if q > PIECES_MAX * PIECE {
                    return false;
                }
                l.quantite_milli = q.max(0);
            }
            None if pieces <= 0 => {}
            None if nombre >= LIGNES_MAX_COMMANDE => return false,
            None => self.lignes.push(LigneDemandeeDto {
                code_article: code.to_owned(),
                quantite_milli: pieces.min(PIECES_MAX) * PIECE,
            }),
        }
        self.lignes.retain(|l| l.quantite_milli > 0);
        true
    }

    /// Retire un article.
    pub fn retirer(&mut self, code: &str) {
        self.lignes.retain(|l| l.code_article != code);
    }

    /// Clé d'envoi, tirée au premier besoin.
    pub fn cle(&mut self) -> String {
        self.cle
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone()
    }

    /// Nouvelle clé : l'envoi précédent est réglé.
    pub fn renouveler_cle(&mut self) {
        self.cle = None;
        self.incertain = None;
    }
}

/// Commande du visiteur et secret qui l'ouvre.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandeOuverte {
    /// Identifiant.
    pub id: String,
    /// Secret de suivi.
    pub secret: String,
    /// Clé d'envoi, si elle a été passée dans cette session.
    pub cle: Option<String>,
    /// Paiement simulé en cours.
    pub transaction: Option<String>,
}

impl std::fmt::Debug for CommandeOuverte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandeOuverte")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Commandes du visiteur, la plus récente en dernier.
#[must_use]
pub fn commandes(session: &Session) -> Vec<CommandeOuverte> {
    session.get(COMMANDES).unwrap_or_default()
}

/// Commande `id` du visiteur.
#[must_use]
pub fn commande(session: &Session, id: &str) -> Option<CommandeOuverte> {
    commandes(session).into_iter().find(|c| c.id == id)
}

/// Retient une commande, en remplaçant celle du même identifiant.
pub fn retenir(session: &Session, commande: CommandeOuverte) {
    let mut toutes = commandes(session);
    toutes.retain(|c| c.id != commande.id);
    toutes.push(commande);
    let trop = toutes.len().saturating_sub(COMMANDES_MAX);
    toutes.drain(..trop);
    session.put(COMMANDES, toutes);
}

/// Oublie une commande.
pub fn oublier(session: &Session, id: &str) {
    let mut toutes = commandes(session);
    toutes.retain(|c| c.id != id);
    session.put(COMMANDES, toutes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limites_du_serveur_respectees() {
        let mut a = Achat::default();
        assert!(a.ajouter("CAFE", 1) && a.ajouter("CAFE", 98));
        assert!(!a.ajouter("CAFE", 1), "99 pièces au plus");
        assert_eq!(a.quantite("CAFE"), 99_000);
        assert!(a.ajouter("CAFE", -99));
        assert!(a.lignes.is_empty());
        for i in 0..LIGNES_MAX_COMMANDE {
            assert!(a.ajouter(&format!("A{i}"), 1));
        }
        assert!(!a.ajouter("DE_TROP", 1));
    }

    #[test]
    fn cle_gardee_jusqu_au_renouvellement() {
        let mut a = Achat::default();
        let cle = a.cle();
        assert_eq!(a.cle(), cle);
        a.renouveler_cle();
        assert_ne!(a.cle(), cle);
    }
}
