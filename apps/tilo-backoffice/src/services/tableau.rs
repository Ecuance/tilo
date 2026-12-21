// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tableau de bord : chiffre d'affaires par journée commerciale et par taux de TVA, agrégé par
//! `tilo_fiscal::cloture::Agregats` (le moteur des clôtures), en centimes entiers.
//! Les tickets de formation sont exclus (CLAUDE.md règle 4) ; tout ticket illisible fait échouer
//! le calcul plutôt que d'être ignoré.

use std::collections::BTreeMap;

use serde::Serialize;
use tilo_fiscal::cloture::Agregats;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::ticket::TicketCanonV1;

use crate::services::format;

/// Erreur de calcul du tableau de bord.
#[derive(Debug, thiserror::Error)]
pub enum ErreurTableau {
    /// Canon de ticket illisible (intégrité à vérifier).
    #[error("ticket illisible : {0}")]
    Ticket(String),
    /// Dépassement de capacité lors d'une somme.
    #[error("agrégation impossible : {0}")]
    Agregation(String),
}

/// Ventilation d'un taux, formatée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueTaux {
    /// Taux (points de base).
    pub taux_bp: u32,
    /// Taux affiché.
    pub taux: String,
    /// Base HT.
    pub base_ht: String,
    /// TVA.
    pub tva: String,
    /// TTC.
    pub ttc: String,
}

/// Une journée commerciale.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueJour {
    /// Journée (`AAAA-MM-JJ`).
    pub date: String,
    /// Nombre de tickets (toutes natures).
    pub nb_tickets: i64,
    /// CA HT.
    pub ht: String,
    /// TVA.
    pub tva: String,
    /// CA TTC.
    pub ttc: String,
    /// CA TTC en centimes (tri et graphique, jamais recalculé côté client).
    pub ttc_centimes: i64,
    /// Ventilation par taux.
    pub taux: Vec<VueTaux>,
}

/// Tableau de bord d'une période.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueTableau {
    /// Journées (ordre chronologique), seulement celles qui ont des tickets.
    pub jours: Vec<VueJour>,
    /// Ventilation de la période par taux.
    pub taux: Vec<VueTaux>,
    /// Total HT.
    pub ht: String,
    /// Total TVA.
    pub tva: String,
    /// Total TTC.
    pub ttc: String,
    /// Nombre de tickets.
    pub nb_tickets: i64,
    /// Tickets de formation ignorés.
    pub nb_formation: usize,
}

/// Agrège des canons de tickets par journée commerciale.
pub fn calculer(canons: &[Vec<u8>]) -> Result<VueTableau, ErreurTableau> {
    let mut par_jour: BTreeMap<String, Agregats> = BTreeMap::new();
    let mut nb_formation = 0usize;
    for canon in canons {
        let ticket =
            TicketCanonV1::depuis_canon(canon).map_err(|e| ErreurTableau::Ticket(e.to_string()))?;
        if ticket.mode == Mode::Formation {
            nb_formation = nb_formation.saturating_add(1);
            continue;
        }
        par_jour
            .entry(ticket.date_metier.en_texte())
            .or_insert_with(Agregats::vide)
            .ajouter_ticket(&ticket)
            .map_err(|e| ErreurTableau::Agregation(e.to_string()))?;
    }
    let mut periode = Agregats::vide();
    let mut jours = Vec::with_capacity(par_jour.len());
    for (date, a) in &par_jour {
        periode = periode
            .fusionner(a)
            .map_err(|e| ErreurTableau::Agregation(e.to_string()))?;
        jours.push(VueJour {
            date: date.clone(),
            nb_tickets: a
                .nb_tickets()
                .map_err(|e| ErreurTableau::Agregation(e.to_string()))?,
            ht: format::montant(a.ca.ht),
            tva: format::montant(a.ca.tva),
            ttc: format::montant(a.ca.ttc),
            ttc_centimes: a.ca.ttc,
            taux: vues_taux(a),
        });
    }
    Ok(VueTableau {
        taux: vues_taux(&periode),
        ht: format::montant(periode.ca.ht),
        tva: format::montant(periode.ca.tva),
        ttc: format::montant(periode.ca.ttc),
        nb_tickets: periode
            .nb_tickets()
            .map_err(|e| ErreurTableau::Agregation(e.to_string()))?,
        jours,
        nb_formation,
    })
}

fn vues_taux(a: &Agregats) -> Vec<VueTaux> {
    a.tva
        .iter()
        .map(|(bp, t)| VueTaux {
            taux_bp: *bp,
            taux: format::taux(*bp),
            base_ht: format::montant(t.base_ht),
            tva: format::montant(t.tva),
            ttc: format::montant(t.ttc),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periode_vide() {
        let vue = calculer(&[]).ok();
        assert_eq!(vue.as_ref().map(|v| v.jours.len()), Some(0));
        assert_eq!(vue.map(|v| v.ttc), Some(format::montant(0)));
    }

    #[test]
    fn ticket_illisible_refuse() {
        assert!(matches!(
            calculer(&[b"pas un canon".to_vec()]),
            Err(ErreurTableau::Ticket(_))
        ));
    }
}
