// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Heure locale de l'établissement (journée commerciale et bascules datées, D-BOR-05, F-ACC-06) :
//! règle unique de [`tilo_domain::fuseau`].

pub use tilo_domain::fuseau::Fuseau;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tilo_fiscal::temps::Horodatage;

    fn ms(texte: &str) -> i64 {
        Horodatage::depuis_rfc3339(texte).unwrap().ms_unix()
    }

    /// Bascules de 2027 et 2028 (année bissextile), à la milliseconde.
    #[test]
    fn heure_ete_de_paris() {
        for (avant, apres) in [
            ("2027-03-28T00:59:59.999Z", "2027-03-28T01:00:00.000Z"),
            ("2028-03-26T00:59:59.999Z", "2028-03-26T01:00:00.000Z"),
        ] {
            assert_eq!(Fuseau::Paris.decalage_min(ms(avant)), 60, "{avant}");
            assert_eq!(Fuseau::Paris.decalage_min(ms(apres)), 120, "{apres}");
        }
        for (avant, apres) in [
            ("2027-10-31T00:59:59.999Z", "2027-10-31T01:00:00.000Z"),
            ("2028-10-29T00:59:59.999Z", "2028-10-29T01:00:00.000Z"),
        ] {
            assert_eq!(Fuseau::Paris.decalage_min(ms(avant)), 120, "{avant}");
            assert_eq!(Fuseau::Paris.decalage_min(ms(apres)), 60, "{apres}");
        }
        assert_eq!(
            Fuseau::Fixe(60).decalage_min(ms("2027-07-01T10:00:00.000Z")),
            60
        );
    }
}
