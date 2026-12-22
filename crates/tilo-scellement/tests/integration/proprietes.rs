// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Propriétés des totaux sur des ventes du modèle métier converties en TICKET canon
//! (CL § 17.2) : perpétuel monotone en valeur absolue cumulée et égal à la somme des Z
//! (INV-CLO-04/05), somme des taux = total (INV-04), additivité (INV-CLO-07).
//!
//! Contrôle croisé des formules figées de `tilo-fiscal` (`calcul`, `cumul`) avec le moteur de
//! `tilo-domain` : tout ticket métier, annulation et suite de retours est admis (I-VEN-01, 02, 03,
//! 05, 12 ; INV-INALT-05/06).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use commun::*;
use proptest::prelude::*;
use tilo_domain::catalogue::{CompositionResolue, LigneResolue, RoleLigne};
use tilo_domain::valeurs::{BasePrix, Libelle, Quantite};
use tilo_domain::vente::{
    CumulRetours, DemandeRetour, Panier, RemiseManuelle, RemiseTicket, TicketValide,
    TypeRemiseLigne, TypeRemiseTicket,
};
use tilo_fiscal::chaine::RefEnregistrement;
use tilo_fiscal::cloture::{MOTEUR_V, Perpetuel, agreger};
use tilo_fiscal::cumul::RegistreCorrections;
use tilo_fiscal::hachage::Empreinte512;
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

/// Ligne tirée au hasard : prix, quantité en millièmes, taux, genre (article, option de la ligne
/// précédente, menu à deux composants), remise de ligne en points de base.
type Tirage = (i64, i64, usize, u8, u16);

fn ligne_tiree(
    i: usize,
    pu: i64,
    milli: i64,
    t: usize,
    base: BasePrix,
    role: RoleLigne,
) -> LigneResolue {
    let mut l = article(&format!("ART{i}"), pu, milli, TAUX[t]);
    l.prix.base = base;
    l.role = role;
    l
}

/// Panier quelconque : bases TTC et HT, options, menus, remises de ligne et de ticket.
fn panier(base: BasePrix, tirages: &[Tirage], remises: &[(bool, i64)]) -> Option<TicketValide> {
    let mut p = Panier::nouveau(base);
    let mut derniere = None;
    for (i, (pu, milli, t, genre, remise)) in tirages.iter().enumerate() {
        let num = match (genre, derniere) {
            (0, Some(parent)) => {
                let l = ligne_tiree(i, *pu, *milli, *t, base, RoleLigne::Option);
                let Ok(n) = p.ajouter_option(parent, l) else {
                    continue;
                };
                n
            }
            (1, _) => {
                let mut menu = ligne_tiree(i, 0, 1000, *t, base, RoleLigne::Composition);
                menu.taux = None;
                let composants = vec![
                    ligne_tiree(i, *pu, 1000, *t, base, RoleLigne::Composant),
                    ligne_tiree(i + 100, 777, 1000, (*t + 1) % 4, base, RoleLigne::Composant),
                ];
                p.ajouter_composition(CompositionResolue { menu, composants })
                    .unwrap();
                derniere = None;
                continue;
            }
            _ => p
                .ajouter(ligne_tiree(i, *pu, *milli, *t, base, RoleLigne::Article))
                .unwrap(),
        };
        derniere = Some(num);
        if *remise > 0 {
            let r = RemiseManuelle {
                type_remise: TypeRemiseLigne::Pourcent(*remise),
                libelle: Libelle::nouveau("Remise").unwrap(),
                motif: None,
            };
            p.remise_ligne(num, r).unwrap();
        }
    }
    for (pourcent, valeur) in remises {
        // Une remise supérieure au restant est refusée par le panier : ignorée.
        let _ = p.ajouter_remise_ticket(RemiseTicket {
            type_remise: if *pourcent {
                TypeRemiseTicket::Pourcent(u16::try_from(*valeur).unwrap())
            } else {
                TypeRemiseTicket::Montant(m(*valeur))
            },
            libelle: Libelle::nouveau("Geste").unwrap(),
            motif: None,
        });
    }
    let ttc = p.totaux().unwrap().ttc.centimes();
    // Règlement mixte avec rendu en espèces.
    p.valider(
        &[
            reglement("CB", ttc / 3),
            reglement("ESPECES", ttc - ttc / 3 + 130),
        ],
        &moyens(),
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn tout_ticket_metier_passe_les_controles_fiscaux(
        ht in any::<bool>(),
        tirages in prop::collection::vec((0i64..5_000, 1i64..9_000, 0usize..4, 0u8..4, 0u16..6_000), 1..6),
        remises in prop::collection::vec((any::<bool>(), 0i64..3_000), 0..3),
        retours in prop::collection::vec((0usize..6, 1i64..9_000, any::<bool>()), 0..12),
    ) {
        let base = if ht { BasePrix::Ht } else { BasePrix::Ttc };
        let Some(v) = panier(base, &tirages, &remises) else { return Ok(()); };
        let source = SourceId::nouveau("P-E01-P01").unwrap();
        let date = d(2027, 1, 4);
        let reference = |seq: u64| RefEnregistrement {
            source_id: source.clone(),
            seq: Seq::depuis_lecture(seq).unwrap(),
            hash: Empreinte512::depuis_octets([u8::try_from(seq).unwrap(); 64]),
        };
        let r = RefDocument {
            source_id: source.clone(),
            seq: reference(1).seq,
            numero: "E01-P01-00000001".to_owned(),
            hash: reference(1).hash,
        };
        let ctx = |tc| contexte(&source, date, Some(correction(tc, r.clone(), false)));
        // `ticket_canon` appelle `valider` : formules figées contre moteur métier.
        let t = ticket_canon(&v, &contexte(&source, date, None)).unwrap();
        let mut vierge = RegistreCorrections::nouveau();
        vierge.enregistrer(&reference(1), &t).unwrap();

        let a = v.annulation(reference_domaine(&r)).unwrap();
        let a = ticket_canon(&a, &ctx(TypeCorrection::AnnulationTotale)).unwrap();
        prop_assert_eq!(vierge.controler(&a), Ok(()));

        let racines: Vec<_> = v.lignes().iter().filter(|l| l.parent_num.is_none()).collect();
        let mut cumul = CumulRetours::nouveau();
        let mut registre = vierge.clone();
        let mut faits = 0u64;
        for (i, milli, tout) in retours {
            let l = racines[i % racines.len()];
            let restant = l.quantite.milliemes() - cumul.ligne(l.num).quantite.milliemes();
            let q = if tout { restant } else { milli.min(restant) };
            if q <= 0 { continue; }
            let demande = [DemandeRetour { num: l.num, quantite: Quantite::depuis_milliemes(q).unwrap() }];
            let Ok(montants) = v.montants_retour(&demande, &cumul) else { continue };
            let Ok(retour) = v.retour(
                reference_domaine(&r), &demande, &cumul,
                &[reglement("CB", montants.ttc.centimes())], &moyens(),
            ) else { continue };
            let c = ticket_canon(&retour, &ctx(TypeCorrection::RetourPartiel)).unwrap();
            // Registre complet, puis registre qui ignore les retours des autres postes.
            prop_assert_eq!(registre.enregistrer(&reference(faits + 2), &c), Ok(()));
            if faits < 5 {
                prop_assert_eq!(vierge.controler(&c), Ok(()));
            }
            cumul.enregistrer(&retour).unwrap();
            faits += 1;
        }
    }
}
