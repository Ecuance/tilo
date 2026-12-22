// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Falsifications **correctement chaînées et signées** (logiciel altéré ou clé détournée) : le
//! recalcul normatif de `tilo-fiscal`, partagé par le scellement, l'ingestion et `tilo-verify`,
//! doit les détecter ; un export partiel sain reste « incomplet », jamais « altéré »
//! (LEG-INALT-02, LEG-CLOT-01, LEG-CLOT-02, INV-CLO-02, INV-CLO-08, INV-04, INV-INALT-05/06).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;

use commun::*;
use tilo_domain::vente::{CumulRetours, DemandeRetour, TicketValide};
use tilo_fiscal::canon;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{
    ClotureCanonV1, ClotureScellee, Couverture, CumulsADate, Declenchement, Niveau, Perpetuel,
    agreger, sceller_cloture, verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::controle::{
    BilanControle, ChaineControlee, EntreeControle, GraviteControle, controler, controler_contenu,
};
use tilo_fiscal::cumul::RegistreCorrections;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::merkle;
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{Montants, RefDocument, TicketCanonV1, TypeCorrection};
use tilo_scellement::moteur::Reel;

type B = Banc<Reel>;

fn biere(c: i64) -> TicketValide {
    vente(vec![article("BIERE", c, 1000, 2000)], &[reglement("CB", c)])
}

fn vendre(b: &mut B, date: DateMetier, c: i64) -> EnregistrementScelle {
    let ctx = b.contexte(date, None);
    b.vendre(&biere(c), &ctx).1
}

/// Ajoute à la chaîne un enregistrement que le moteur du poste n'a pas produit.
fn forcer(b: &mut B, enr: EnregistrementScelle) -> EnregistrementScelle {
    b.etat.avancer(&enr, &b.politique).unwrap();
    b.enregistrements.push(enr.clone());
    enr
}

fn forcer_cloture(b: &mut B, c: &ClotureCanonV1) -> ClotureScellee {
    let enr = sceller_cloture(&b.etat, c, &b.politique, &b.signataires()).unwrap();
    ClotureScellee::depuis_enregistrement(&forcer(b, enr)).unwrap()
}

/// Scelle un ticket sans aucun contrôle métier (logiciel altéré).
fn forcer_ticket(b: &mut B, t: &TicketCanonV1) -> EnregistrementScelle {
    let octets = canon::encoder(&t.en_valeur()).unwrap();
    let enr = b
        .etat
        .sceller(TypeEnr::TICKET, octets, &b.politique, &b.signataires())
        .unwrap();
    forcer(b, enr)
}

/// Contrôles métier de l'export des enregistrements `debut..` (hors miroirs JET, absents du banc).
fn controle(b: &B, debut: usize, pieces: &[EnregistrementScelle]) -> BilanControle {
    let entree = EntreeControle {
        chaines: BTreeMap::from([(
            b.source.clone(),
            ChaineControlee {
                enregistrements: &b.enregistrements[debut..],
                depuis_genese: debut == 0,
            },
        )]),
        pieces,
        ..EntreeControle::default()
    };
    let mut bilan = controler(&entree);
    bilan.anomalies.retain(|a| a.code != "MIROIR_ABSENT");
    bilan
}

fn integrite(b: &BilanControle) -> Vec<&'static str> {
    b.anomalies
        .iter()
        .filter(|a| a.gravite == GraviteControle::Integrite)
        .map(|a| a.invariant)
        .collect()
}

/// Z cohérent par ailleurs, mais dont la couverture commence à l'indice `depuis`.
fn z_partiel(
    b: &mut B,
    date: DateMetier,
    depuis: usize,
    prec: Option<&ClotureScellee>,
) -> ClotureScellee {
    let ctx = b.ctx_cloture(date, Declenchement::Manuel);
    let mut c = b.moteur.preparer_z(&b.etat, date, &ctx).unwrap();
    let couverts = b.enregistrements[depuis..].to_vec();
    let tickets: Vec<_> = couverts
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .map(|e| TicketCanonV1::depuis_enregistrement(e).unwrap())
        .collect();
    c.couverture = Some(Couverture::depuis_enregistrements(&couverts).unwrap());
    let ag = agreger(c.moteur_v, &tickets).unwrap();
    c.gt_periode = ag.ca;
    c.perpetuel = prec
        .map_or_else(
            || Perpetuel::initial(c.perpetuel.mise_en_service),
            |p| p.cloture.perpetuel.clone(),
        )
        .avancer(&ag)
        .unwrap();
    c.cumuls_a_date = CumulsADate::calculer(
        Niveau::J,
        date,
        &c.exercice,
        prec.map(|p| &p.cloture),
        &ag.ca,
    )
    .unwrap();
    c.agregats = ag;
    forcer_cloture(b, &c)
}

// ------------------------------------------------------------------ INV-CLO-02

/// Une vente glissée entre deux Z et couverte par aucun est détectée.
#[test]
fn vente_hors_couverture_entre_deux_z() {
    let j1 = d(2027, 1, 4);
    let j2 = d(2027, 1, 5);
    let mut b = B::nouveau("P-E01-P01", j1);
    vendre(&mut b, j1, 500);
    let z1 = b.z(j1);
    vendre(&mut b, j2, 99_900);
    let depuis = b.enregistrements.len();
    vendre(&mut b, j2, 700);
    let z2 = z_partiel(&mut b, j2, depuis, Some(&z1));
    let ecarts = verifier_z(&z2, &b.couverts(&z2), Some(&z1));
    assert!(
        ecarts.iter().any(|e| e.invariant == "INV-CLO-02"),
        "{ecarts:?}"
    );
    assert!(integrite(&controle(&b, 0, &[])).contains(&"INV-CLO-02"));
}

/// Le premier Z d'une source commence à la position 1.
#[test]
fn premier_z_qui_oublie_la_premiere_vente() {
    let j1 = d(2027, 1, 4);
    let mut b = B::nouveau("P-E01-P01", j1);
    vendre(&mut b, j1, 99_900);
    vendre(&mut b, j1, 500);
    let z = z_partiel(&mut b, j1, 1, None);
    let ecarts = verifier_z(&z, &b.couverts(&z), None);
    assert!(
        ecarts.iter().any(|e| e.invariant == "INV-CLO-02"),
        "{ecarts:?}"
    );
}

// ------------------------------------------------------------------ INV-CLO-08

/// Deux Z de janvier, puis une M de janvier qui n'inclut que `gardes` (indices), cohérente par
/// ailleurs.
fn m_partielle(gardes: &[usize]) -> (B, Vec<ClotureScellee>, ClotureScellee) {
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    let mut zs = Vec::new();
    for (jour, c) in [(4, 99_900), (29, 700)] {
        vendre(&mut b, d(2027, 1, jour), c);
        zs.push(b.z(d(2027, 1, jour)));
    }
    let ctx = b.ctx_cloture(d(2027, 2, 1), Declenchement::Cascade);
    let mut m = b.moteur.preparer_m(&b.etat, &ctx).unwrap();
    let mut ag = tilo_fiscal::cloture::Agregats::vide();
    for i in gardes {
        ag = ag.fusionner(&zs[*i].cloture.agregats).unwrap();
    }
    let hashes: Vec<_> = gardes.iter().map(|i| zs[*i].reference.hash).collect();
    m.inclusions = Some((
        gardes.iter().map(|i| zs[*i].inclusion()).collect(),
        merkle::racine(Mode::Reel, &hashes),
    ));
    m.gt_periode = ag.ca;
    m.perpetuel = Perpetuel::initial(m.perpetuel.mise_en_service)
        .avancer(&ag)
        .unwrap();
    m.cumuls_a_date =
        CumulsADate::calculer(Niveau::M, m.date_fin, &m.exercice, None, &ag.ca).unwrap();
    m.agregats = ag;
    let m = forcer_cloture(&mut b, &m);
    (b, zs, m)
}

#[test]
fn m_qui_omet_un_z() {
    // Premier Z omis : visible dès le recalcul de la M (numéro, perpétuel).
    let (b, zs, m) = m_partielle(&[1]);
    let ecarts = verifier_cloture_superieure(&m, &zs[1..], None);
    let inv: Vec<_> = ecarts.iter().map(|e| e.invariant).collect();
    assert!(
        inv.contains(&"INV-CLO-08") && inv.contains(&"INV-CLO-04"),
        "{ecarts:?}"
    );
    assert!(integrite(&controle(&b, 0, &[])).contains(&"INV-CLO-08"));
    // Dernier Z omis : visible en rapprochant la M des clôtures de la chaîne.
    let (b, _, _) = m_partielle(&[0]);
    assert!(integrite(&controle(&b, 0, &[])).contains(&"INV-CLO-08"));
    // Même sur un segment repris (le premier Z est hors export) : l'omission reste une altération.
    assert!(integrite(&controle(&b, 2, &[])).contains(&"INV-CLO-08"));
}

/// Un Z daté d'un mois déjà clos est une altération (INV-CLO-12).
#[test]
fn z_dans_un_mois_deja_clos() {
    let (j1, j2) = (d(2027, 1, 4), d(2027, 1, 20));
    let mut b = B::nouveau("P-E01-P01", j1);
    vendre(&mut b, j1, 500);
    let z1 = b.z(j1);
    // Z du 20 préparé par un moteur qui ignore la M émise entre-temps.
    let avant = b.moteur.clone();
    b.m(d(2027, 2, 1));
    let depuis = 2;
    let ctx = b.contexte(j2, None);
    let t = tilo_scellement::conversion::ticket_canon(&biere(700), &ctx).unwrap();
    forcer_ticket(&mut b, &t);
    let couverts = b.enregistrements[depuis..].to_vec();
    let mut c = z1.cloture.clone();
    let ag = agreger(c.moteur_v, [&t]).unwrap();
    c.numero_niveau = 2;
    c.date_debut = j2;
    c.date_fin = j2;
    c.precedente = Some(z1.comme_precedente());
    c.couverture = Some(Couverture::depuis_enregistrements(&couverts).unwrap());
    c.gt_periode = ag.ca;
    c.perpetuel = z1.cloture.perpetuel.avancer(&ag).unwrap();
    c.cumuls_a_date =
        CumulsADate::calculer(Niveau::J, j2, &c.exercice, Some(&z1.cloture), &ag.ca).unwrap();
    c.agregats = ag;
    let z2 = forcer_cloture(&mut b, &c);
    assert_eq!(verifier_z(&z2, &b.couverts(&z2), Some(&z1)), vec![]);
    assert!(integrite(&controle(&b, 0, &[])).contains(&"INV-CLO-12"));
    drop(avant);
}

/// Chaîne saine de deux mois (M immédiate, mois sans activité exclu), coupée à chaque position :
/// jamais « altérée » ; avec les pièces de contexte, comme sans.
#[test]
fn segment_repris_incomplet_mais_jamais_altere() {
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    for (mois, jour) in [(1, 4), (1, 5), (1, 29), (2, 3), (2, 10)] {
        if (mois, jour) == (2, 3) {
            // M différée : journalisation avant, puis M, puis activité de février (CL § 4.4).
            b.jet(d(2027, 2, 3));
            b.m(d(2027, 2, 3));
        }
        vendre(&mut b, d(2027, mois, jour), 500);
        b.z(d(2027, mois, jour));
    }
    b.m(d(2027, 2, 28));
    b.a(d(2027, 2, 28));
    let bilan = controle(&b, 0, &[]);
    assert_eq!(bilan.anomalies, vec![]);
    assert_eq!(bilan.avertissements, Vec::<String>::new());
    for debut in 1..b.enregistrements.len() {
        let bilan = controle(&b, debut, &[]);
        assert_eq!(integrite(&bilan), Vec::<&str>::new(), "début {debut}");
        // Une seule clôture antérieure en contexte (pas forcément celle qui est citée).
        for piece in &b.enregistrements[..debut] {
            let bilan = controle(&b, debut, std::slice::from_ref(piece));
            assert_eq!(
                integrite(&bilan),
                Vec::<&str>::new(),
                "début {debut}, pièce {} : {:?}",
                piece.en_tete.seq,
                bilan.anomalies
            );
        }
        let bilan = controle(&b, debut, &b.enregistrements[..debut]);
        assert_eq!(integrite(&bilan), Vec::<&str>::new(), "début {debut}");
    }
}

// ------------------------------------------------------------------ montants (INV-04, I-VEN-*)

fn canon_biere(b: &B) -> TicketCanonV1 {
    let ctx = b.contexte(d(2027, 1, 4), None);
    tilo_scellement::conversion::ticket_canon(&biere(12_000), &ctx).unwrap()
}

#[test]
fn montants_incoherents_refuses() {
    let b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    let sain = canon_biere(&b);
    sain.valider().unwrap();
    // TVA nulle déclarée au taux de 20 %.
    let mut t = sain.clone();
    let faux = Montants {
        ht: 12_000,
        tva: 0,
        ttc: 12_000,
    };
    t.lignes[0].total = faux;
    t.lignes[0].net = faux;
    t.tva[0].montants = faux;
    t.totaux = faux;
    assert!(t.valider().unwrap_err().to_string().contains("I-VEN-01"));
    // PU sans rapport avec le brut.
    let mut t = sain.clone();
    t.lignes[0].pu = 999_900;
    assert!(t.valider().unwrap_err().to_string().contains("I-VEN-02"));
    // Quantité sans rapport avec le brut.
    let mut t = sain.clone();
    t.lignes[0].quantite_milli = 5_000;
    assert!(t.valider().is_err());
}

/// Une version future du moteur de calcul n'est pas une altération : contrôle incomplet.
#[test]
fn moteur_de_calcul_inconnu_incomplet() {
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    let mut t = canon_biere(&b);
    t.moteur_v = 2;
    assert!(t.valider().is_err());
    forcer_ticket(&mut b, &t);
    let bilan = controle(&b, 0, &[]);
    assert_eq!(integrite(&bilan), Vec::<&str>::new());
    assert_eq!(bilan.anomalies.len(), 1, "{:?}", bilan.anomalies);
}

// ------------------------------------------------------------------ corrections (INV-INALT-05/06)

/// Vente, registre qui la connaît, et canon d'une correction produite depuis `autre`.
struct Correction {
    b: B,
    registre: RegistreCorrections,
    r: RefDocument,
}

impl Correction {
    fn nouvelle(v: &TicketValide) -> Self {
        let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
        let ctx = b.contexte(d(2027, 1, 4), None);
        let (t, e) = b.vendre(v, &ctx);
        let mut registre = RegistreCorrections::nouveau();
        registre.enregistrer(&e.reference(), &t).unwrap();
        let r = RefDocument::depuis_enregistrement(&e);
        Correction { b, registre, r }
    }

    fn canon(&self, t: &TicketValide, tc: TypeCorrection) -> TicketCanonV1 {
        let ctx = self
            .b
            .contexte(d(2027, 1, 4), Some(correction(tc, self.r.clone(), false)));
        tilo_scellement::conversion::ticket_canon(t, &ctx).unwrap()
    }

    fn annulation(&self, de: &TicketValide) -> TicketCanonV1 {
        let a = de.annulation(reference_domaine(&self.r)).unwrap();
        self.canon(&a, TypeCorrection::AnnulationTotale)
    }

    fn retour(&self, de: &TicketValide, num: u32, milli: i64, c: i64) -> TicketCanonV1 {
        let t = de
            .retour(
                reference_domaine(&self.r),
                &[DemandeRetour {
                    num,
                    quantite: tilo_domain::valeurs::Quantite::depuis_milliemes(milli).unwrap(),
                }],
                &CumulRetours::nouveau(),
                &[reglement("CB", c)],
                &moyens(),
            )
            .unwrap();
        self.canon(&t, TypeCorrection::RetourPartiel)
    }
}

/// Une annulation est l'inverse exact : même TTC mais autre taux, article ou règlement = refus.
#[test]
fn annulation_qui_n_est_pas_l_inverse_exact() {
    let v = vente(
        vec![article("POMMES", 12_000, 1000, 550)],
        &[reglement("CB", 12_000)],
    );
    let c = Correction::nouvelle(&v);
    c.registre.controler(&c.annulation(&v)).unwrap();
    // Même TTC, TVA à 20 % au lieu de 5,5 % : TVA détournée.
    assert!(c.registre.controler(&c.annulation(&biere(12_000))).is_err());
    // Remboursement par un autre moyen que celui d'origine.
    let mut t = c.annulation(&v);
    t.reglements[0].moyen = "ESPECES".to_owned();
    t.valider().unwrap();
    assert!(c.registre.controler(&t).is_err());
    // Autre article, mêmes montants.
    let mut t = c.annulation(&v);
    t.lignes[0].code_article = "POIRES".to_owned();
    assert!(c.registre.controler(&t).is_err());
}

/// Un retour recopie prix et taux de l'original et rembourse au prorata.
#[test]
fn retour_au_mauvais_prix_ou_taux() {
    let v = vente(
        vec![
            article("CAFE", 250, 2000, 1000),
            article("BIERE", 5_000, 1000, 2000),
        ],
        &[reglement("CB", 5_500)],
    );
    let c = Correction::nouvelle(&v);
    c.registre.controler(&c.retour(&v, 1, 1000, -250)).unwrap();
    // Café rendu au prix de 25,00 € (le TTC reste sous celui du ticket).
    let cher = vente(
        vec![article("CAFE", 2_500, 2000, 1000)],
        &[reglement("CB", 5_000)],
    );
    assert!(
        c.registre
            .controler(&c.retour(&cher, 1, 1000, -2_500))
            .is_err()
    );
    // Bon PU recopié, mais montant remboursé gonflé.
    let mut t = c.retour(&cher, 1, 1000, -2_500);
    t.lignes[0].pu = 250;
    t.valider().unwrap();
    assert!(c.registre.controler(&t).is_err());
    // Café rendu au taux de 20 %.
    let autre = vente(
        vec![article("CAFE", 250, 2000, 2000)],
        &[reglement("CB", 500)],
    );
    assert!(
        c.registre
            .controler(&c.retour(&autre, 1, 1000, -250))
            .is_err()
    );
}

/// Retour d'une unité sur deux d'une vente remisée de 10 % puis de 100 % (MET § 4.4) : brut 505 et
/// réductions 51 + 455 = 506 ; la dernière est plafonnée à 454, le net est nul. Canon construit à la
/// main : le recalcul ne dépend pas du moteur métier.
#[test]
fn retour_aux_reductions_plafonnees() {
    use tilo_domain::vente::{
        Panier, RemiseManuelle, RemiseTicket, TypeRemiseLigne, TypeRemiseTicket,
    };
    let libelle = || tilo_domain::valeurs::Libelle::nouveau("Remise").unwrap();
    let mut p = Panier::nouveau(tilo_domain::valeurs::BasePrix::Ttc);
    let num = p.ajouter(article("BIERE", 505, 2000, 2000)).unwrap();
    p.remise_ligne(
        num,
        RemiseManuelle {
            type_remise: TypeRemiseLigne::Pourcent(1_000),
            libelle: libelle(),
            motif: None,
        },
    )
    .unwrap();
    p.ajouter_remise_ticket(RemiseTicket {
        type_remise: TypeRemiseTicket::Pourcent(10_000),
        libelle: libelle(),
        motif: None,
    })
    .unwrap();
    let v = p.valider(&[], &moyens()).unwrap();
    let c = Correction::nouvelle(&v);

    let apres_ligne = |net: i64| {
        tilo_fiscal::calcul::montants_v1(net, 2000, tilo_fiscal::ticket::BaseCalcul::Ttc).unwrap()
    };
    let retour = |remise: i64, part: i64| {
        let mut t = c.annulation(&v);
        t.nature = tilo_fiscal::ticket::NatureTicket::Retour;
        t.correction.as_mut().unwrap().type_correction = TypeCorrection::RetourPartiel;
        let l = &mut t.lignes[0];
        assert_eq!(
            (l.brut, l.remise, l.part_remise_ticket),
            (-1010, -101, -909)
        );
        l.quantite_milli = -1000;
        l.brut = -505;
        l.remises[0].montant = -remise;
        l.remise = -remise;
        l.total = apres_ligne(-(505 - remise));
        l.parts_remise_ticket = vec![-part];
        l.part_remise_ticket = -part;
        l.net = apres_ligne(-(505 - remise - part));
        let (total, net) = (l.total, l.net);
        t.remises_globales[0].montant = -part;
        t.remises_globales[0].ventilation[0].montants = Montants {
            ht: total.ht - net.ht,
            tva: total.tva - net.tva,
            ttc: total.ttc - net.ttc,
        };
        t.tva[0].montants = net;
        t.totaux = net;
        t
    };
    let (t, solde, faux) = (retour(51, 454), retour(50, 455), retour(150, 355));
    t.valider().unwrap();
    c.registre.controler(&t).unwrap();
    // Le second retour prend le solde : 50 + 455.
    let mut registre = c.registre.clone();
    let mut b = c.b;
    let e = forcer_ticket(&mut b, &t);
    registre.enregistrer(&e.reference(), &t).unwrap();
    registre.controler(&solde).unwrap();
    // Une répartition sans rapport avec la quantité rendue reste refusée.
    registre.controler(&faux).unwrap_err();
}

/// La ré-émission recopie la vente annulée, seuls les règlements changent (IN § 4.2).
#[test]
fn reemission_differente_de_l_annulation() {
    let v = biere(12_000);
    let mut c = Correction::nouvelle(&v);
    let a = c.annulation(&v);
    let ea = forcer_ticket(&mut c.b, &a);
    c.registre.enregistrer(&ea.reference(), &a).unwrap();
    c.r = RefDocument::depuis_enregistrement(&ea);
    let especes = vente(
        vec![article("BIERE", 12_000, 1000, 2000)],
        &[reglement("ESPECES", 12_000)],
    );
    c.registre
        .controler(&c.canon(&especes, TypeCorrection::Reemission))
        .unwrap();
    for autre in [
        biere(200),
        vente(
            vec![article("BIERE", 12_000, 1000, 550)],
            &[reglement("CB", 12_000)],
        ),
    ] {
        assert!(
            c.registre
                .controler(&c.canon(&autre, TypeCorrection::Reemission))
                .is_err()
        );
    }
}

// ------------------------------------------------------------------ LEG-CLOT-01

/// Des journées ou des mois écoulés sans clôture sont signalés, sans être une altération.
#[test]
fn absence_de_z_ou_de_m_signalee() {
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    for jour in [4, 5, 6] {
        let ctx = b.contexte(d(2027, 1, jour), None);
        let t = tilo_scellement::conversion::ticket_canon(&biere(500), &ctx).unwrap();
        forcer_ticket(&mut b, &t);
    }
    let bilan = controle(&b, 0, &[]);
    assert_eq!(bilan.anomalies, vec![]);
    assert_eq!(bilan.avertissements.len(), 1, "{:?}", bilan.avertissements);
    assert!(bilan.avertissements[0].contains("LEG-CLOT-01"));

    // Z de janvier, puis vente de février sans M de janvier.
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    vendre(&mut b, d(2027, 1, 4), 500);
    b.z(d(2027, 1, 4));
    let ctx = b.contexte(d(2027, 2, 2), None);
    let t = tilo_scellement::conversion::ticket_canon(&biere(500), &ctx).unwrap();
    forcer_ticket(&mut b, &t);
    let bilan = controle(&b, 0, &[]);
    assert_eq!(bilan.anomalies, vec![]);
    assert_eq!(bilan.avertissements.len(), 1, "{:?}", bilan.avertissements);
    assert!(bilan.avertissements[0].contains("mensuelle"));
}

/// `controler_contenu`, destiné à l'ingestion : accepte tout enregistrement sain, refuse un ticket
/// falsifié, et ne déclare pas altéré un type que cette version ne connaît pas.
#[test]
fn contenu_strict_par_type() {
    let mut b = B::nouveau("P-E01-P01", d(2027, 1, 4));
    let jour = d(2027, 1, 4);
    vendre(&mut b, jour, 700);
    b.z(jour);
    for e in &b.enregistrements {
        controler_contenu(e).unwrap();
    }
    let mut faux = TicketCanonV1::depuis_enregistrement(&b.enregistrements[0]).unwrap();
    faux.totaux.ttc += 100;
    let e = forcer_ticket(&mut b, &faux);
    let err = controler_contenu(&e).unwrap_err();
    assert_eq!(err.gravite, GraviteControle::Integrite, "{err:?}");

    let mut inconnu = b.enregistrements[0].clone();
    inconnu.en_tete.type_enr = TypeEnr::nouveau("TYPE_FUTUR").unwrap();
    let err = controler_contenu(&inconnu).unwrap_err();
    assert_eq!(err.code, "TYPE_INCONNU");
    assert_eq!(err.gravite, GraviteControle::Incomplet);
}
