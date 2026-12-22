// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rendu des **bons de préparation** (cuisine, bar ; F-RES-02, MET § 2.12.3) pour une imprimante
//! ESC/POS de préparation ou celle du poste.
//!
//! Un bon de préparation **n'est pas** un justificatif remis au client : il ne porte aucun prix,
//! n'est ni numéroté fiscalement ni scellé, et porte la mention
//! [`MENTION_BON_PREPARATION`]. Un bon d'annulation (ligne supprimée après envoi) est titré
//! « ANNULATION » en double hauteur. En formation, la mention de simulation est imprimée en tête
//! et en pied (CLAUDE.md règle 4).

use tilo_fiscal::temps::Horodatage;

use super::{Document, Element, MENTION_SIMULATION, Redacteur, date_heure, quantite};
use crate::escpos::Alignement;
use crate::gabarit::Support;

/// Mention imprimée sur chaque bon (même texte que
/// `tilo_domain::restauration::MENTION_BON_PREPARATION`).
pub const MENTION_BON_PREPARATION: &str = "BON DE PRÉPARATION - NE VAUT PAS JUSTIFICATIF";

/// Ligne d'un bon : libellé et quantité (millièmes, positive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigneBonImprimable {
    /// Libellé de l'article.
    pub libelle: String,
    /// Quantité (millièmes).
    pub quantite_milli: i64,
}

/// Bon de préparation à imprimer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BonImprimable {
    /// Libellé du poste de préparation (« Cuisine », « Bar »).
    pub poste_preparation: String,
    /// Table (`T4`) ou libellé de la commande.
    pub table: Option<String>,
    /// Couverts.
    pub couverts: Option<u16>,
    /// Rang du bon dans la commande (contigu, 1, 2…).
    pub rang: u32,
    /// Bon d'annulation (lignes supprimées après envoi).
    pub annulation: bool,
    /// Instant d'émission.
    pub emis_le: Horodatage,
    /// Décalage horaire local (minutes).
    pub tz_min: i16,
    /// Serveur (nom affiché de l'opérateur).
    pub serveur: Option<String>,
    /// Lignes.
    pub lignes: Vec<LigneBonImprimable>,
    /// Mode formation.
    pub formation: bool,
}

/// Met en page un bon de préparation.
#[must_use]
pub fn rendre_bon_preparation(b: &BonImprimable, support: Support) -> Document {
    let mut r = Redacteur {
        colonnes: support.colonnes(),
        elements: Vec::new(),
        formation: b.formation,
        duplicata: None,
    };
    if b.formation {
        r.texte(MENTION_SIMULATION, true, Alignement::Centre);
    }
    r.double(&b.poste_preparation.to_uppercase());
    if b.annulation {
        r.double("ANNULATION");
    }
    if let Some(t) = &b.table {
        let couverts = b
            .couverts
            .map(|c| format!(" - {c} couvert{}", if c > 1 { "s" } else { "" }))
            .unwrap_or_default();
        r.texte(&format!("Table {t}{couverts}"), true, Alignement::Gauche);
    }
    r.deux_colonnes(
        &format!("Bon n° {}", b.rang),
        &date_heure(b.emis_le, b.tz_min),
        false,
    );
    if let Some(s) = &b.serveur {
        r.gauche(&format!("Serveur : {s}"));
    }
    r.separateur();
    for l in &b.lignes {
        let signe = if b.annulation { "-" } else { "" };
        for (i, morceau) in super::decouper(
            &format!("{signe}{} x {}", quantite(l.quantite_milli), l.libelle),
            r.colonnes / 2,
        )
        .into_iter()
        .enumerate()
        {
            r.pousser(morceau, i == 0, true, Alignement::Gauche);
        }
    }
    r.separateur();
    r.centre(MENTION_BON_PREPARATION);
    if b.formation {
        r.texte(MENTION_SIMULATION, true, Alignement::Centre);
    }
    r.elements.push(Element::Coupe);
    Document {
        colonnes: r.colonnes,
        elements: r.elements,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn bon(annulation: bool, formation: bool) -> BonImprimable {
        BonImprimable {
            poste_preparation: "Cuisine".into(),
            table: Some("T4".into()),
            couverts: Some(3),
            rang: 2,
            annulation,
            emis_le: Horodatage::depuis_rfc3339("2027-01-04T12:15:00.000Z").unwrap(),
            tz_min: 60,
            serveur: Some("Alice".into()),
            lignes: vec![
                LigneBonImprimable {
                    libelle: "Pizza Margherita".into(),
                    quantite_milli: 2000,
                },
                LigneBonImprimable {
                    libelle: "Tiramisu".into(),
                    quantite_milli: 1000,
                },
            ],
            formation,
        }
    }

    #[test]
    fn bon_sans_prix_avec_mention_et_annulation() {
        let texte = rendre_bon_preparation(&bon(false, false), Support::Escpos80).en_texte();
        assert!(texte.contains("Table T4 - 3 couverts"), "{texte}");
        assert!(texte.contains(MENTION_BON_PREPARATION), "{texte}");
        assert!(!texte.contains('€'), "aucun prix sur un bon : {texte}");
        assert!(!texte.contains("ANNULATION"));
        let annul = rendre_bon_preparation(&bon(true, false), Support::Escpos80).en_texte();
        assert!(annul.contains("A N N U L A T I O N"), "{annul}");
        let formation = rendre_bon_preparation(&bon(false, true), Support::Escpos58).en_texte();
        assert!(formation.contains(MENTION_SIMULATION), "{formation}");
        let octets = rendre_bon_preparation(&bon(false, false), Support::Escpos80)
            .en_escpos(crate::codepage::PageCode::default())
            .unwrap();
        assert!(!octets.is_empty());
    }
}
