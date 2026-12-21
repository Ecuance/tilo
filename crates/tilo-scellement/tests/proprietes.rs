// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Propriétés des totaux sur des ventes du modèle métier converties en TICKET canon
//! (CL § 17.2) : perpétuel monotone en valeur absolue cumulée et égal à la somme des Z
//! (INV-CLO-04/05), somme des taux = total (INV-04), additivité (INV-CLO-07).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod commun;

use commun::*;
use proptest::prelude::*;
use tilo_domain::vente::TicketValide;
use tilo_fiscal::cloture::{MOTEUR_V, Perpetuel, agreger};
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::ticket::{RefDocument, TicketCanonV1, TypeCorrection};
use tilo_scellement::conversion::ticket_canon;

const TAUX: [u16; 4] = [550, 1000, 2000, 0];

/// Une vente aléatoire : 1 à 4 lignes (prix, quantité en millièmes, taux), réglée en espèces
/// avec rendu de monnaie.
fn vente_aleatoire() -> impl Strategy<Value = TicketValide> {
    prop::collection::vec((1i64..5_000, 1i64..5_000, 0usize..4), 1..5).prop_map(|lignes| {
        let lignes: Vec<_> = lignes
            .into_iter()
            .enumerate()
            .map(|(i, (pu, milli, t))| article(&format!("ART{i}"), pu, milli, TAUX[t]))
            .collect();
        vente(lignes, &[reglement("ESPECES", 200_000)])
    })
}

/// Une journée : des ventes, dont certaines sont annulées le jour même.
fn journee() -> impl Strategy<Value = Vec<(TicketValide, bool)>> {
    prop::collection::vec((vente_aleatoire(), any::<bool>()), 1..5)
}

fn canons(source: &SourceId, jour: u8, ventes: &[(TicketValide, bool)]) -> Vec<TicketCanonV1> {
    let date = d(2027, 1, jour);
    let mut sortie = Vec::new();
    for (seq, (v, annuler)) in (1u64..).zip(ventes) {
        let t = ticket_canon(v, &contexte(source, date, None)).unwrap();
        if *annuler {
            let r = RefDocument {
                source_id: source.clone(),
                seq: Seq::depuis_lecture(seq).unwrap(),
                numero: format!("E01-P01-{seq:08}"),
                hash: tilo_fiscal::hachage::Empreinte512::depuis_octets([seq as u8; 64]),
            };
            let a = v.annulation(reference_domaine(&r)).unwrap();
            let ctx = contexte(
                source,
                date,
                Some(correction(TypeCorrection::AnnulationTotale, r, false)),
            );
            sortie.push(ticket_canon(&a, &ctx).unwrap());
        }
        sortie.push(t);
    }
    sortie
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn perpetuel_monotone_et_egal_a_la_somme_des_z(jours in prop::collection::vec(journee(), 1..6)) {
        let source = SourceId::nouveau("P-E01-P01").unwrap();
        let mut perpetuel = Perpetuel::initial(d(2027, 1, 1));
        let mut somme_z = 0i64;
        let mut tous = Vec::new();
        for (i, ventes) in jours.iter().enumerate() {
            let tickets = canons(&source, u8::try_from(i + 1).unwrap(), ventes);
            let z = agreger(MOTEUR_V, tickets.iter()).unwrap();
            // INV-04 : somme des taux = total, pour le Z comme pour chaque ticket.
            let par_taux: i64 = z.tva.values().map(|t| t.ttc).sum();
            prop_assert_eq!(par_taux, z.ca.ttc);
            let tva: i64 = z.tva.values().map(|t| t.tva).sum();
            prop_assert_eq!(tva, z.ca.tva);
            for t in &tickets {
                let s: i64 = t.tva.iter().map(|l| l.montants.ttc).sum();
                prop_assert_eq!(s, t.totaux.ttc);
            }
            let suivant = perpetuel.avancer(&z).unwrap();
            prop_assert!(suivant.abs_ttc >= perpetuel.abs_ttc);
            prop_assert!(suivant.nb_tickets > perpetuel.nb_tickets);
            somme_z += z.ca.ttc;
            prop_assert_eq!(suivant.ttc, somme_z);
            perpetuel = suivant;
            tous.extend(tickets);
        }
        // Additivité : agréger la période entière = cumuler les Z (INV-CLO-07).
        let global = agreger(MOTEUR_V, tous.iter()).unwrap();
        prop_assert_eq!(global.ca.ttc, perpetuel.ttc);
        prop_assert_eq!(global.abs_ttc().unwrap(), perpetuel.abs_ttc);
        prop_assert_eq!(global.ttc_nature(tilo_fiscal::ticket::NatureTicket::Vente), perpetuel.ventes_ttc);
        prop_assert_eq!(global.ttc_nature(tilo_fiscal::ticket::NatureTicket::Annulation), perpetuel.annulations_ttc);
    }

    #[test]
    fn conversion_aller_retour_canonique(v in vente_aleatoire()) {
        let source = SourceId::nouveau("P-E01-P01").unwrap();
        let t = ticket_canon(&v, &contexte(&source, d(2027, 1, 4), None)).unwrap();
        let octets = t.canoniser().unwrap();
        let relu = TicketCanonV1::depuis_canon(&octets).unwrap();
        prop_assert_eq!(&relu, &t);
        prop_assert_eq!(t.totaux.ttc, v.totaux().ttc.centimes());
    }
}
