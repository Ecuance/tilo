// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rendu des tickets depuis le canon scellé : snapshots texte et octets ESC/POS (insta), mentions
//! obligatoires, « FORMATION - NE PAS ENCAISSER », « DUPLICATA n° k », pages de code, transport
//! TCP vers un faux serveur local. Exigences : LEG-TICKET-04, TECH-TICKET-01, CLAUDE.md règle 4,
//! D-MET-14.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Read as _;
use std::net::TcpListener;
use std::time::Duration;

use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::{NumDoc, Seq, Siren, SourceId};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::*;
use tilo_peripheriques::codepage::PageCode;
use tilo_peripheriques::escpos::{Broche, Encodeur, lisible};
use tilo_peripheriques::gabarit::{Gabarit, Support};
use tilo_peripheriques::rendu::{ContexteRendu, MentionDuplicata, rendre_ticket};
use tilo_peripheriques::transport::{Transport, TransportTcp};

fn ligne(num: u32, libelle: &str, taux: u32, pu: i64, qte_milli: i64) -> LigneTicket {
    let brut = pu * qte_milli / 1000;
    let ht = brut * 10_000 / (10_000 + i64::from(taux));
    let m = Montants {
        ht,
        tva: brut - ht,
        ttc: brut,
    };
    LigneTicket {
        num,
        parent_num: None,
        ref_num: (qte_milli < 0).then_some(num),
        role: RoleLigne::Article,
        article_ref: ArticleRef {
            id: format!("00000000-0000-0000-0000-{num:012x}"),
            version: 1,
        },
        code_article: format!("A{num}"),
        libelle: libelle.to_owned(),
        categorie: "DIVERS".to_owned(),
        unite: "PIECE".to_owned(),
        nature_operation: "BIEN".to_owned(),
        quantite_milli: qte_milli,
        pu,
        origine_prix: OriginePrix {
            type_origine: "LISTE".to_owned(),
            liste: Some("BASE".to_owned()),
            version_prix: Some(1),
            palier_milli: Some(0),
            menu: None,
            methode: None,
        },
        pu_affiche: None,
        prix_reference: None,
        motif_prix: None,
        prix_barre: None,
        taux_tva_bp: Some(taux),
        taux: None,
        brut,
        remises: vec![],
        remise: 0,
        total: m,
        parts_remise_ticket: vec![],
        part_remise_ticket: 0,
        net: m,
        regime: RegimeLigne::Ca,
    }
}

fn ticket(source: &str, lignes: Vec<LigneTicket>) -> TicketCanonV1 {
    let mut tva: std::collections::BTreeMap<u32, Montants> = Default::default();
    for l in &lignes {
        let e = tva.entry(l.taux_tva_bp.unwrap()).or_default();
        *e = e.plus(&l.net).unwrap();
    }
    let tva: Vec<LigneTva> = tva
        .into_iter()
        .map(|(taux_tva_bp, montants)| LigneTva {
            taux_tva_bp,
            montants,
        })
        .collect();
    let totaux = tva
        .iter()
        .fold(Montants::ZERO, |a, v| a.plus(&v.montants).unwrap());
    let poste = SourceId::nouveau(source).unwrap();
    TicketCanonV1 {
        mode: poste.mode(),
        nature: NatureTicket::Vente,
        correction: None,
        forme: FormeTicket::Ticket,
        lien: None,
        etablissement: Etablissement {
            siren: Siren::nouveau("123456789").unwrap(),
            siret: "12345678900017".to_owned(),
            nom: "Café de la Gare".to_owned(),
            adresse: "1 place de la Gare, 69000 Lyon".to_owned(),
        },
        poste,
        libelle_poste: "Caisse 1".to_owned(),
        operateur: Some(RefOperateur {
            id: "OP-7".to_owned(),
            nom_affiche: "Élodie".to_owned(),
        }),
        session: None,
        horodatage: Horodatage::depuis_rfc3339("2027-03-15T10:42:07.123Z").unwrap(),
        tz_min: 60,
        date_metier: DateMetier::nouvelle(2027, 3, 15).unwrap(),
        base_calcul: BaseCalcul::Ttc,
        moteur_v: 1,
        lignes,
        remises_globales: vec![],
        tva,
        totaux,
        reglements: vec![Reglement {
            num: 1,
            moyen: "ESPECES".to_owned(),
            montant: totaux.ttc + 476,
            rendu: 476,
            ref_externe: None,
        }],
        client_ref: None,
        version_logicielle: VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64)))
            .unwrap(),
        hors_ligne: true,
    }
}

fn vente() -> TicketCanonV1 {
    ticket(
        "P-E01-P01",
        vec![
            ligne(1, "Café crème", 1000, 250, 2000),
            ligne(
                2,
                "Bière pression « maison » très longue désignation",
                2000,
                500,
                1000,
            ),
            ligne(3, "Pommes (kg)", 550, 349, 1500),
        ],
    )
}

fn reference(t: &TicketCanonV1, n: u64) -> RefDocument {
    RefDocument {
        source_id: t.poste.clone(),
        seq: Seq::depuis_lecture(n + 3).unwrap(),
        numero: numero_document(&t.poste, NumDoc::depuis_lecture(n).unwrap()),
        hash: Empreinte512::depuis_octets([0x5a; 64]),
    }
}

fn rendu_texte(t: &TicketCanonV1, support: Support, ctx: &ContexteRendu) -> String {
    let g = Gabarit::ticket(support);
    rendre_ticket(t, &reference(t, 1), &g, ctx)
        .unwrap()
        .en_texte()
}

#[test]
fn ticket_80mm_texte() {
    insta::assert_snapshot!(rendu_texte(
        &vente(),
        Support::Escpos80,
        &ContexteRendu::default()
    ));
}

#[test]
fn ticket_58mm_texte() {
    insta::assert_snapshot!(rendu_texte(
        &vente(),
        Support::Escpos58,
        &ContexteRendu::default()
    ));
}

#[test]
fn ticket_80mm_octets_cp858() {
    let t = vente();
    let doc = rendre_ticket(
        &t,
        &reference(&t, 1),
        &Gabarit::ticket(Support::Escpos80),
        &ContexteRendu::default(),
    )
    .unwrap();
    let octets = doc.en_escpos(PageCode::Cp858).unwrap();
    assert!(octets.starts_with(&[0x1B, b'@', 0x1B, b't', 19]));
    assert!(
        octets.windows(2).any(|w| w == [b' ', 0xD5]),
        "euro en CP858"
    );
    insta::assert_snapshot!(lisible(&octets));
}

#[test]
fn ticket_pc437_sans_euro() {
    let t = vente();
    let doc = rendre_ticket(
        &t,
        &reference(&t, 1),
        &Gabarit::ticket(Support::Escpos80),
        &ContexteRendu::default(),
    )
    .unwrap();
    let octets = doc.en_escpos(PageCode::Pc437).unwrap();
    assert!(!octets.contains(&0xD5));
    assert!(
        octets.windows(9).any(|w| w == b"15,23 EUR"),
        "{}",
        lisible(&octets)
    );
    // « é » de « Café » en 0x82 dans les deux pages.
    assert!(octets.windows(4).any(|w| w == [b'C', b'a', b'f', 0x82]));
}

// TECH-ECOLE-01, LEG-SECU-04 : mentions « FORMATION » et « SIMULATION – FACTICE » sur le ticket.
#[test]
fn formation_mentions_et_simulation() {
    let lignes = (1..=7)
        .map(|n| ligne(n, &format!("Article {n}"), 2000, 100, 1000))
        .collect();
    let t = ticket("F-E01-P01", lignes);
    let texte = rendu_texte(&t, Support::Escpos80, &ContexteRendu::default());
    // En tête et en pied, en double hauteur (lettres espacées dans l'aperçu).
    assert_eq!(texte.matches("F O R M A T I O N").count(), 2, "{texte}");
    // Entre les blocs et après 5 lignes d'articles.
    assert_eq!(texte.matches("SIMULATION – FACTICE").count(), 7, "{texte}");
    assert!(!texte.contains("[QR"), "pas de QR réel en formation");
    insta::assert_snapshot!(texte);
}

#[test]
fn duplicata_mentions() {
    let ctx = ContexteRendu {
        duplicata: Some(MentionDuplicata {
            rang: 2,
            horodatage: Horodatage::depuis_rfc3339("2027-03-16T08:05:00.000Z").unwrap(),
            tz_min: 60,
            operateur: "Dominique".to_owned(),
            poste: "P-E01-P01".to_owned(),
            identifiant_impression: "P-E01-P01-I00000004".to_owned(),
        }),
    };
    let texte = rendu_texte(&vente(), Support::Escpos80, &ctx);
    assert_eq!(
        texte.matches("D U P L I C A T A   n °   2").count(),
        2,
        "{texte}"
    );
    assert!(texte.contains("Original n° E01-P01-00000001"));
    assert!(texte.contains("15/03/2027 11:42"));
    assert!(texte.contains("Réimprimé le 16/03/2027 09:05 par Dominique"));
    insta::assert_snapshot!(texte);
}

#[test]
fn annulation_mentions() {
    let mut t = ticket("P-E01-P01", vec![ligne(1, "Café crème", 1000, 250, -2000)]);
    t.nature = NatureTicket::Annulation;
    t.reglements[0].montant = t.totaux.ttc;
    t.reglements[0].rendu = 0;
    t.correction = Some(Correction {
        type_correction: TypeCorrection::AnnulationTotale,
        origine: reference(&vente(), 1),
        motif_code: "ERREUR_SAISIE".to_owned(),
        motif: None,
        responsable: None,
        origine_periode_close: false,
    });
    let texte = rendu_texte(&t, Support::Escpos80, &ContexteRendu::default());
    assert!(texte.contains("A N N U L A T I O N"));
    assert!(texte.contains("Annule le ticket n° E01-P01-00000001"));
    insta::assert_snapshot!(texte);
}

#[test]
fn mention_certification_jamais_en_formation() {
    let mut g = Gabarit::ticket(Support::Escpos80);
    g.mention_certification = Some("Système de caisse certifié".to_owned());
    let reel = vente();
    let f = ticket("F-E01-P01", vec![ligne(1, "Café", 1000, 250, 1000)]);
    let ctx = ContexteRendu::default();
    let t1 = rendre_ticket(&reel, &reference(&reel, 1), &g, &ctx)
        .unwrap()
        .en_texte();
    let t2 = rendre_ticket(&f, &reference(&f, 1), &g, &ctx)
        .unwrap()
        .en_texte();
    assert!(t1.contains("certifié") && !t2.contains("certifié"));
}

#[test]
fn transport_tcp_vers_faux_serveur() {
    let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
    let adresse = ecoute.local_addr().unwrap().to_string();
    let serveur = std::thread::spawn(move || {
        let mut recu = Vec::new();
        for _ in 0..2 {
            let (mut flux, _) = ecoute.accept().unwrap();
            let mut tampon = Vec::new();
            flux.read_to_end(&mut tampon).unwrap();
            recu.push(tampon);
        }
        recu
    });
    let t = vente();
    let octets = rendre_ticket(
        &t,
        &reference(&t, 1),
        &Gabarit::ticket(Support::Escpos80),
        &ContexteRendu::default(),
    )
    .unwrap()
    .en_escpos(PageCode::Cp858)
    .unwrap();
    let mut tr = TransportTcp::nouveau(&adresse, Duration::from_secs(2));
    tr.envoyer(&octets).unwrap();
    let mut tiroir = Encodeur::nouveau(PageCode::Cp858);
    tiroir.tiroir(Broche::Broche2, 100);
    tr.envoyer(tiroir.octets()).unwrap();
    let recu = serveur.join().unwrap();
    assert_eq!(recu[0], octets);
    assert!(recu[1].ends_with(&[0x1B, b'p', 0, 50, 250]));
}

#[test]
fn transport_tcp_injoignable() {
    // Port fermé : écoute liée puis libérée.
    let adresse = {
        let e = TcpListener::bind("127.0.0.1:0").unwrap();
        e.local_addr().unwrap().to_string()
    };
    let mut tr = TransportTcp::nouveau(&adresse, Duration::from_millis(500));
    assert!(tr.envoyer(b"x").is_err());
}
