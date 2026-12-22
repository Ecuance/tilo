// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Tableau de bord : chiffre d'affaires par journée commerciale et par taux de TVA, agrégé par
//! `tilo_fiscal::cloture::Agregats` (le moteur des clôtures), en centimes entiers.
//! Les tickets de formation sont exclus (CLAUDE.md règle 4) ; tout ticket illisible fait échouer
//! le calcul plutôt que d'être ignoré (`DepotPg::agreger_tickets`).

use serde::Serialize;
use tilo_domain::fuseau::Fuseau;
use tilo_fiscal::cloture::Agregats;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::consultation::AgregatsPeriode;

use crate::services::format;

/// Erreur de calcul du tableau de bord.
#[derive(Debug, thiserror::Error)]
pub enum ErreurTableau {
    /// Horloge du serveur hors du calendrier.
    #[error("horloge système illisible")]
    Horloge,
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
    pub nb_formation: u64,
}

/// Journée en cours à l'heure de Paris (et non en UTC : la journée commence à minuit pour le
/// commerçant).
pub fn aujourd_hui(maintenant: Horodatage) -> Result<DateMetier, ErreurTableau> {
    let jour = Fuseau::Paris
        .jour_local(maintenant.ms_unix())
        .ok_or(ErreurTableau::Horloge)?;
    DateMetier::depuis_texte(&jour.date().to_string()).map_err(|_| ErreurTableau::Horloge)
}

/// Durée de la période par défaut (30 jours).
const TRENTE_JOURS_MS: i64 = 30 * 24 * 3600 * 1000;

/// Bornes demandées, dans l'ordre ; par défaut, les 30 derniers jours.
pub fn bornes(
    du: Option<DateMetier>,
    au: Option<DateMetier>,
    maintenant: Horodatage,
) -> Result<(DateMetier, DateMetier), ErreurTableau> {
    let au = match au {
        Some(d) => d,
        None => aujourd_hui(maintenant)?,
    };
    let du = match du {
        Some(d) => d,
        None => aujourd_hui(
            Horodatage::depuis_ms_unix(maintenant.ms_unix().saturating_sub(TRENTE_JOURS_MS))
                .map_err(|_| ErreurTableau::Horloge)?,
        )?,
    };
    Ok(if du <= au { (du, au) } else { (au, du) })
}

/// Met en forme les agrégats d'une période (`DepotPg::agreger_tickets` : 366 jours au plus).
pub fn vue(agregats: &AgregatsPeriode) -> Result<VueTableau, ErreurTableau> {
    let mut periode = Agregats::vide();
    let mut jours = Vec::with_capacity(agregats.jours.len());
    for (date, a) in &agregats.jours {
        periode = periode
            .fusionner(a)
            .map_err(|e| ErreurTableau::Agregation(e.to_string()))?;
        jours.push(VueJour {
            date: date.en_texte(),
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
        nb_formation: agregats.nb_formation,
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
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn periode_vide() {
        let vue = vue(&AgregatsPeriode::default()).ok();
        assert_eq!(vue.as_ref().map(|v| v.jours.len()), Some(0));
        assert_eq!(vue.map(|v| v.ttc), Some(format::montant(0)));
    }

    /// 00 h 30 à Paris est encore la veille en UTC, l'hiver comme l'été.
    #[test]
    fn la_journee_commence_a_minuit_a_paris() {
        for (instant, jour, debut) in [
            ("2027-01-14T23:30:00.000Z", "2027-01-15", "2026-12-16"),
            ("2027-07-14T22:30:00.000Z", "2027-07-15", "2027-06-15"),
        ] {
            let h = Horodatage::depuis_rfc3339(instant).unwrap();
            let (du, au) = bornes(None, None, h).unwrap();
            assert_eq!((du.en_texte(), au.en_texte()), (debut.into(), jour.into()));
        }
    }
}
