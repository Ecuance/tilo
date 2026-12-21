// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Durée de rétention WORM d'une archive (CLAUDE.md règle 6, LEG-CONS-01 ; AR § 10.2).
//!
//! Conservation légale : **10 ans** à compter de la fin de l'exercice (loi n° 2026-534 pour les
//! délais qui expirent après le 01/01/2027). La rétention posée sur l'objet WORM ajoute une marge
//! configurable (1 an par défaut) : `retain_until = fin d'exercice + 10 ans + marge`. Une marge
//! ne peut qu'allonger la durée ; aucune configuration ne descend sous 10 ans.

use tilo_fiscal::temps::DateMetier;

use crate::ErreurArchivage;

/// Durée légale de conservation, en années.
pub const ANNEES_CONSERVATION: u16 = 10;
/// Marge par défaut ajoutée à la durée légale, en années.
pub const MARGE_DEFAUT_ANNEES: u16 = 1;
/// Marge maximale admise (garde-fou contre une saisie erronée).
pub const MARGE_MAX_ANNEES: u16 = 30;

/// Même jour `n` ans plus tard (29 février → 28 février les années non bissextiles).
pub fn ajouter_annees(date: DateMetier, n: u16) -> Result<DateMetier, ErreurArchivage> {
    let annee = date
        .annee()
        .checked_add(n)
        .ok_or_else(|| ErreurArchivage::Configuration("année hors plage".to_owned()))?;
    DateMetier::nouvelle(annee, date.mois(), date.jour())
        .or_else(|_| DateMetier::nouvelle(annee, date.mois(), date.jour().saturating_sub(1)))
        .map_err(|e| ErreurArchivage::Configuration(e.to_string()))
}

/// Fin de rétention : fin d'exercice + 10 ans + `marge_annees`.
pub fn fin_retention(
    fin_exercice: DateMetier,
    marge_annees: u16,
) -> Result<DateMetier, ErreurArchivage> {
    if marge_annees > MARGE_MAX_ANNEES {
        return Err(ErreurArchivage::Configuration(format!(
            "marge de rétention de {marge_annees} ans au-delà du maximum ({MARGE_MAX_ANNEES})"
        )));
    }
    ajouter_annees(
        fin_exercice,
        ANNEES_CONSERVATION.saturating_add(marge_annees),
    )
}

/// Valeur de l'en-tête `x-amz-object-lock-retain-until-date` : le **lendemain** de
/// `retain_until` à 00:00:00 UTC, pour que le jour `retain_until` soit entièrement protégé.
pub fn date_object_lock(retain_until: DateMetier) -> Result<String, ErreurArchivage> {
    let lendemain = retain_until
        .lendemain()
        .map_err(|e| ErreurArchivage::Configuration(e.to_string()))?;
    Ok(format!("{}T00:00:00Z", lendemain.en_texte()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn d(t: &str) -> DateMetier {
        DateMetier::depuis_texte(t).unwrap()
    }

    #[test]
    fn dix_ans_plus_marge() {
        assert_eq!(fin_retention(d("2027-12-31"), 1).unwrap(), d("2038-12-31"));
        assert_eq!(fin_retention(d("2027-12-31"), 0).unwrap(), d("2037-12-31"));
        assert_eq!(fin_retention(d("2028-02-29"), 1).unwrap(), d("2039-02-28"));
        assert!(fin_retention(d("2027-12-31"), 31).is_err());
        assert_eq!(
            date_object_lock(d("2038-12-31")).unwrap(),
            "2039-01-01T00:00:00Z"
        );
    }
}
