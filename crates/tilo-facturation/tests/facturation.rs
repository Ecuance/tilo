// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Facture sur demande liée aux tickets, avoir total, XML CII EN 16931, PDF et e-reporting B2C.
//! Exigences : F-DOC-01, F-DOC-02, F-DOC-03, F-INT-03, LEG-EINV-05, LEG-EINV-06, LEG-EINV-08,
//! LEG-EINV-10, TECH-EINV-02, TECH-EINV-03, TECH-EINV-04, INV-04, CL-I-04.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use quick_xml::Reader;
use quick_xml::events::Event;
use tilo_facturation::cii::{controler_en16931, generer_cii, tva_attendue};
use tilo_facturation::construction::{
    DemandeAvoir, DemandeFacture, TicketAFacturer, construire_avoir, construire_facture,
};
use tilo_facturation::ereporting::{DemandeEreporting, ErreurEreporting, preparer_ereporting};
use tilo_facturation::pdf::generer_pdf;
use tilo_facturation::{
    Adresse, CadreFacturation, CategorieOperation, ErreurFacture, FactureCanonV1, NatureFacture,
    Partie,
};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::cloture::{
    Agregats, Cible, ClotureCanonV1, CumulsADate, Declenchement, Exercice, Niveau, Perimetre,
    Perpetuel, TvaCloture,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Seq, Siren, SourceId};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::*;

const SIREN_VENDEUR: &str = "732829320";

fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

fn etablissement() -> Etablissement {
    Etablissement {
        siren: Siren::nouveau(SIREN_VENDEUR).unwrap(),
        siret: "73282932000074".to_owned(),
        nom: "Café de la Gare".to_owned(),
        adresse: "1 place de la Gare, 69000 Lyon".to_owned(),
    }
}

fn client() -> Partie {
    Partie {
        nom: "Société Cliente".to_owned(),
        siren: "552100554".to_owned(),
        siret: None,
        tva_intra: None,
        adresse: Adresse {
            ligne: "10 rue des Lilas".to_owned(),
            code_postal: Some("75011".to_owned()),
            ville: Some("Paris".to_owned()),
            pays: "FR".to_owned(),
        },
    }
}

fn auteur() -> AuteurAction {
    AuteurAction::nouveau(
        "agent-ia",
        "GESTIONNAIRE",
        OrigineAction::Mcp("agent-ia".to_owned()),
        false,
    )
    .unwrap()
}

fn montants(ttc: i64, taux: u32) -> Montants {
    let t = i128::from(taux);
    let num = i128::from(ttc.abs()) * 10_000;
    let den = 10_000 + t;
    let ht_abs = i64::try_from((2 * num + den) / (2 * den)).unwrap();
    let ht = if ttc < 0 { -ht_abs } else { ht_abs };
    Montants {
        ht,
        tva: ttc - ht,
        ttc,
    }
}

fn ligne(num: u32, libelle: &str, taux: u32, pu: i64, qte: i64, nature: &str) -> LigneTicket {
    let brut = pu * qte;
    let m = montants(brut, taux);
    LigneTicket {
        num,
        parent_num: None,
        ref_num: None,
        role: RoleLigne::Article,
        article_ref: ArticleRef {
            id: format!("00000000-0000-0000-0000-{num:012x}"),
            version: 1,
        },
        code_article: format!("ART{num}"),
        libelle: libelle.to_owned(),
        categorie: "DIVERS".to_owned(),
        unite: "PIECE".to_owned(),
        nature_operation: nature.to_owned(),
        quantite_milli: qte * 1000,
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
        taux: Some(ExplicationTaux {
            code_taux: "NORMAL".to_owned(),
            categorie_tva: "S".to_owned(),
            vatex: None,
            mention: None,
            classe_fiscale: "STANDARD".to_owned(),
            regime_conso: "A_EMPORTER".to_owned(),
            version_regle: 1,
            version_taux: 1,
        }),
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

fn ticket(poste: &str, jour: u8, nature: NatureTicket, lignes: Vec<LigneTicket>) -> TicketCanonV1 {
    let mut tva: BTreeMap<u32, Montants> = BTreeMap::new();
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
    let poste = SourceId::nouveau(poste).unwrap();
    TicketCanonV1 {
        mode: poste.mode(),
        nature,
        correction: None,
        forme: FormeTicket::Ticket,
        lien: None,
        etablissement: etablissement(),
        poste,
        libelle_poste: "Caisse 1".to_owned(),
        operateur: None,
        session: None,
        horodatage: Horodatage::depuis_rfc3339("2027-03-15T10:42:07.123Z").unwrap(),
        tz_min: 60,
        date_metier: DateMetier::nouvelle(2027, 3, jour).unwrap(),
        base_calcul: BaseCalcul::Ttc,
        moteur_v: 1,
        lignes,
        remises_globales: vec![],
        tva,
        totaux,
        reglements: vec![Reglement {
            num: 1,
            moyen: "CB".to_owned(),
            montant: totaux.ttc,
            rendu: 0,
            ref_externe: None,
        }],
        client_ref: None,
        version_logicielle: version(),
        hors_ligne: false,
    }
}

fn a_facturer(t: TicketCanonV1, seq: u64) -> TicketAFacturer {
    TicketAFacturer {
        source_id: t.poste.clone(),
        seq: Seq::depuis_lecture(seq).unwrap(),
        numero: format!("E01-P01-{seq:08}"),
        hash: Empreinte512::depuis_octets([u8::try_from(seq % 250).unwrap(); 64]),
        ticket: t,
    }
}

fn demande(tickets: Vec<TicketAFacturer>) -> DemandeFacture {
    DemandeFacture {
        mode: Mode::Reel,
        numero: "SRV-E01-00000001".to_owned(),
        date_emission: DateMetier::nouvelle(2027, 3, 20).unwrap(),
        horodatage: Horodatage::depuis_rfc3339("2027-03-20T09:00:00.000Z").unwrap(),
        client: client(),
        tickets,
        conditions: None,
        option_debits: false,
        auteur: auteur(),
        version_logicielle: version(),
    }
}

fn facture_exemple() -> FactureCanonV1 {
    let t1 = ticket(
        "P-E01-P01",
        15,
        NatureTicket::Vente,
        vec![
            ligne(1, "Café crème", 1000, 250, 2, "BIEN"),
            ligne(2, "Réparation & réglage", 2000, 4500, 1, "SERVICE"),
        ],
    );
    let t2 = ticket(
        "P-E01-P01",
        16,
        NatureTicket::Vente,
        vec![ligne(1, "Livre", 550, 1990, 1, "BIEN")],
    );
    construire_facture(demande(vec![a_facturer(t1, 3), a_facturer(t2, 9)])).unwrap()
}

#[test]
fn facture_depuis_tickets_et_aller_retour() {
    let f = facture_exemple();
    assert_eq!(f.nature, NatureFacture::Facture);
    assert_eq!(f.categorie, CategorieOperation::Mixte);
    assert_eq!(f.cadre, CadreFacturation::TvaDejaCollecteeBiens);
    assert_eq!(f.lignes.len(), 3);
    assert_eq!(f.tickets.len(), 2);
    assert_eq!(f.totaux.ttc, 500 + 4500 + 1990);
    assert_eq!(f.deja_paye, f.totaux.ttc);
    assert_eq!(f.tva.len(), 3);
    assert_eq!(f.livraison_du, DateMetier::nouvelle(2027, 3, 15).unwrap());
    assert_eq!(f.livraison_au, DateMetier::nouvelle(2027, 3, 16).unwrap());
    // Le vendeur est recopié du ticket, le n° de TVA dérivé du SIREN.
    assert_eq!(f.vendeur.tva_intra.as_deref(), Some("FR44732829320"));
    let octets = f.canoniser().unwrap();
    assert_eq!(FactureCanonV1::depuis_canon(&octets).unwrap(), f);
    // Schéma fermé : champ inconnu refusé.
    let texte = String::from_utf8(octets).unwrap();
    let altere = texte.replacen("{\"auteur\"", "{\"aaa\":1,\"auteur\"", 1);
    assert!(FactureCanonV1::depuis_canon(altere.as_bytes()).is_err());
}

#[test]
fn services_seuls_cadre_s7() {
    let t = ticket(
        "P-E01-P01",
        15,
        NatureTicket::Vente,
        vec![ligne(1, "Coupe", 2000, 3000, 1, "SERVICE")],
    );
    let f = construire_facture(demande(vec![a_facturer(t, 1)])).unwrap();
    assert_eq!(f.categorie, CategorieOperation::Services);
    assert_eq!(f.cadre, CadreFacturation::TvaDejaCollecteeServices);
}

#[test]
fn refus_metier() {
    let vente = || {
        ticket(
            "P-E01-P01",
            15,
            NatureTicket::Vente,
            vec![ligne(1, "Café", 1000, 250, 1, "BIEN")],
        )
    };
    // Aucun ticket.
    assert!(construire_facture(demande(vec![])).is_err());
    // Un retour n'est pas facturable.
    let mut r = vente();
    r.nature = NatureTicket::Retour;
    assert!(construire_facture(demande(vec![a_facturer(r, 1)])).is_err());
    // Ticket de formation sur une chaîne réelle.
    let f = ticket(
        "F-E01-P01",
        15,
        NatureTicket::Vente,
        vec![ligne(1, "Café", 1000, 250, 1, "BIEN")],
    );
    assert!(matches!(
        construire_facture(demande(vec![a_facturer(f, 1)])),
        Err(ErreurFacture::Regle {
            exigence: "INV-CLO-13",
            ..
        })
    ));
    // Même ticket deux fois.
    assert!(
        construire_facture(demande(vec![
            a_facturer(vente(), 1),
            a_facturer(vente(), 1)
        ]))
        .is_err()
    );
    // Client invalide (SIREN faux) ou identique au vendeur.
    let mut d = demande(vec![a_facturer(vente(), 1)]);
    d.client.siren = "552100555".to_owned();
    assert!(construire_facture(d).is_err());
    let mut d = demande(vec![a_facturer(vente(), 1)]);
    d.client.siren = SIREN_VENDEUR.to_owned();
    assert!(construire_facture(d).is_err());
    // Facture antérieure à la vente.
    let mut d = demande(vec![a_facturer(vente(), 1)]);
    d.date_emission = DateMetier::nouvelle(2027, 3, 14).unwrap();
    assert!(construire_facture(d).is_err());
    // Altération d'un total après construction : refusée à la validation (INV-04).
    let mut f = facture_exemple();
    f.totaux.ttc += 1;
    assert!(f.canoniser().is_err());
    let mut f = facture_exemple();
    f.lignes[0].montants.ht += 1;
    f.lignes[0].montants.ttc += 1;
    assert!(f.valider().is_err());
}

#[test]
fn avoir_total() {
    let f = facture_exemple();
    let a = construire_avoir(DemandeAvoir {
        origine: f.clone(),
        origine_source_id: SourceId::nouveau("SRV-E01").unwrap(),
        origine_seq: Seq::depuis_lecture(4).unwrap(),
        origine_hash: Empreinte512::depuis_octets([7; 64]),
        numero: "SRV-E01-00000002".to_owned(),
        date_emission: DateMetier::nouvelle(2027, 3, 21).unwrap(),
        horodatage: Horodatage::depuis_rfc3339("2027-03-21T09:00:00.000Z").unwrap(),
        motif: "Erreur de raison sociale".to_owned(),
        auteur: auteur(),
        version_logicielle: version(),
    })
    .unwrap();
    assert_eq!(a.nature, NatureFacture::Avoir);
    assert_eq!(a.totaux.ttc, -f.totaux.ttc);
    assert_eq!(a.totaux.tva, -f.totaux.tva);
    assert_eq!(a.origine.as_ref().unwrap().numero, f.numero);
    assert!(a.lignes.iter().all(|l| l.quantite_milli < 0));
    let octets = a.canoniser().unwrap();
    assert_eq!(FactureCanonV1::depuis_canon(&octets).unwrap(), a);
    // Pas d'avoir sur un avoir ; pas de motif vide.
    let mut d = DemandeAvoir {
        origine: a.clone(),
        origine_source_id: SourceId::nouveau("SRV-E01").unwrap(),
        origine_seq: Seq::depuis_lecture(5).unwrap(),
        origine_hash: Empreinte512::depuis_octets([8; 64]),
        numero: "SRV-E01-00000003".to_owned(),
        date_emission: DateMetier::nouvelle(2027, 3, 21).unwrap(),
        horodatage: Horodatage::depuis_rfc3339("2027-03-21T09:00:00.000Z").unwrap(),
        motif: "x".to_owned(),
        auteur: auteur(),
        version_logicielle: version(),
    };
    assert!(construire_avoir(d.clone()).is_err());
    d.origine = f;
    d.motif = String::new();
    assert!(construire_avoir(d).is_err());

    // XML : 381, montants positifs, référence à l'originale.
    let xml = generer_cii(&a);
    assert!(xml.contains("<ram:TypeCode>381</ram:TypeCode>"));
    assert!(xml.contains("<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>SRV-E01-00000001"));
    assert!(!xml.contains(">-"));
}

/// Texte des éléments du XML, par nom local (chemin simplifié).
fn elements(xml: &str) -> Vec<(String, String)> {
    let mut r = Reader::from_str(xml);
    let mut pile: Vec<String> = Vec::new();
    let mut sortie = Vec::new();
    loop {
        match r.read_event().unwrap() {
            Event::Start(e) => {
                pile.push(e.name().as_ref().to_owned());
            }
            Event::End(_) => {
                pile.pop();
            }
            Event::Text(t) => {
                let v = t.xml10_content().into_owned();
                if let Some(nom) = pile.last() {
                    sortie.push((nom.clone(), v));
                }
            }
            Event::GeneralRef(g) => {
                if let Some(nom) = pile.last() {
                    sortie.push((nom.clone(), format!("&{};", g.as_ref() as &str)));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert!(pile.is_empty(), "XML mal fermé");
    sortie
}

#[test]
fn xml_cii_en16931() {
    let f = facture_exemple();
    let xml = generer_cii(&f);
    let el = elements(&xml);
    let valeur = |nom: &str| -> Vec<String> {
        el.iter()
            .filter(|(n, _)| n == nom)
            .map(|(_, v)| v.clone())
            .collect()
    };
    assert_eq!(valeur("ram:ID")[0], "B7");
    assert_eq!(valeur("ram:ID")[1], "urn:cen.eu:en16931:2017");
    assert_eq!(valeur("ram:TypeCode")[0], "380");
    assert_eq!(valeur("ram:GrandTotalAmount"), vec!["69.90"]);
    assert_eq!(valeur("ram:TotalPrepaidAmount"), vec!["69.90"]);
    assert_eq!(valeur("ram:DuePayableAmount"), vec!["0.00"]);
    assert_eq!(valeur("ram:LineID"), vec!["1", "2", "3"]);
    // SIREN du vendeur et de l'acheteur (schéma 0002), TVA du vendeur (VA).
    assert!(xml.contains("<ram:ID schemeID=\"0002\">732829320</ram:ID>"));
    assert!(xml.contains("<ram:ID schemeID=\"0002\">552100554</ram:ID>"));
    assert!(xml.contains("<ram:ID schemeID=\"VA\">FR44732829320</ram:ID>"));
    // Période de livraison (deux journées) et mentions obligatoires.
    assert!(xml.contains("<ram:BillingSpecifiedPeriod>"));
    for code in ["PMD", "PMT", "AAB"] {
        assert!(valeur("ram:SubjectCode").contains(&code.to_owned()));
    }
    // Échappement du « & ».
    assert!(xml.contains("Réparation &amp; réglage"));
    // Somme des lignes = total HT (BR-CO-10).
    let lignes: i64 = valeur("ram:LineTotalAmount")
        .iter()
        .take(3)
        .map(|v| v.replace('.', "").parse::<i64>().unwrap())
        .sum();
    assert_eq!(lignes, f.totaux.ht);
}

#[test]
fn controle_br_co_17() {
    assert_eq!(tva_attendue(1000, 2000), 200);
    assert_eq!(tva_attendue(-1000, 2000), -200);
    assert_eq!(tva_attendue(1025, 1000), 103);
    let f = facture_exemple();
    let av = controler_en16931(&f);
    // Le client n'a pas de TVA intra : aucune règle bloquante attendue ici.
    assert!(av.iter().all(|a| a.regle == "BR-CO-17"), "{av:?}");
}

/// Facture d'une prestation exonérée (catégorie `E`, taux nul).
fn facture_exoneree(vatex: Option<&str>, mention: Option<&str>) -> FactureCanonV1 {
    let mut l = ligne(1, "Prestation", 0, 5000, 1, "SERVICE");
    let x = l.taux.as_mut().unwrap();
    x.categorie_tva = "E".to_owned();
    x.vatex = vatex.map(str::to_owned);
    x.mention = mention.map(str::to_owned);
    let t = ticket("P-E01-P01", 15, NatureTicket::Vente, vec![l]);
    construire_facture(demande(vec![a_facturer(t, 3)])).unwrap()
}

/// LEG-EINV-05 : le motif d'exonération du ticket figure dans le canon, le XML et le PDF, et se
/// conserve dans l'avoir.
#[test]
fn mention_exoneration_reprise() {
    const MENTION: &str = "TVA non applicable, art. 293 B du CGI";
    let f = facture_exoneree(Some("VATEX-FR-FRANCHISE"), Some(MENTION));
    let canon = f.canoniser().unwrap();
    assert!(String::from_utf8_lossy(&canon).contains(MENTION));
    assert_eq!(FactureCanonV1::depuis_canon(&canon).unwrap(), f);
    let xml = generer_cii(&f);
    assert!(
        xml.contains(&format!(
            "<ram:ExemptionReason>{MENTION}</ram:ExemptionReason>"
        )),
        "{xml}"
    );
    let pdf = String::from_utf8_lossy(&generer_pdf(&f, &xml)).replace(&xml, "");
    assert!(pdf.contains(MENTION));
    assert!(pdf.contains("VATEX-FR-FRANCHISE"));
    assert!(controler_en16931(&f).is_empty());

    let avoir = construire_avoir(DemandeAvoir {
        origine: f.clone(),
        origine_source_id: SourceId::nouveau("SRV-E01").unwrap(),
        origine_seq: Seq::depuis_lecture(4).unwrap(),
        origine_hash: Empreinte512::depuis_octets([7; 64]),
        numero: "SRV-E01-00000002".to_owned(),
        date_emission: f.date_emission,
        horodatage: f.horodatage,
        motif: "Erreur".to_owned(),
        auteur: auteur(),
        version_logicielle: version(),
    })
    .unwrap();
    assert!(generer_cii(&avoir).contains(MENTION));
}

/// Une facture scellée avant l'ajout de la mention (champ absent) se relit et se ré-encode à
/// l'identique ; l'absence de motif est signalée, jamais bloquante (le ticket est déjà scellé).
#[test]
fn facture_sans_mention_canon_inchange() {
    let f = facture_exoneree(None, None);
    let canon = f.canoniser().unwrap();
    assert!(!String::from_utf8_lossy(&canon).contains("\"mention\""));
    let relue = FactureCanonV1::depuis_canon(&canon).unwrap();
    relue.valider().unwrap();
    assert_eq!(relue.canoniser().unwrap(), canon);
    let av = controler_en16931(&f);
    assert!(av.iter().any(|a| a.regle == "BR-E-10"), "{av:?}");
}

#[test]
fn pdf_lisible_avec_xml_joint() {
    let f = facture_exemple();
    let xml = generer_cii(&f);
    let pdf = generer_pdf(&f, &xml);
    assert!(pdf.starts_with(b"%PDF-1.7"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    let texte = String::from_utf8_lossy(&pdf);
    assert!(texte.contains("/AFRelationship /Alternative"));
    assert!(texte.contains("(factur-x.xml)"));
    assert!(texte.contains("fx:ConformanceLevel>EN 16931"));
    assert!(texte.contains(&xml));
    assert!(texte.contains("SRV-E01-00000001"));
    // Pas de revendication PDF/A (D-FAC-03).
    assert!(!texte.contains("pdfaid"));
    // Table xref : chaque position pointe sur « n 0 obj ».
    let debut = texte.rfind("startxref\n").unwrap() + 10;
    let xref: usize = texte[debut..].lines().next().unwrap().parse().unwrap();
    assert!(pdf[xref..].starts_with(b"xref"));
    for (i, l) in texte[xref..]
        .lines()
        .skip(3)
        .take_while(|l| l.ends_with(" n "))
        .enumerate()
    {
        let pos: usize = l[..10].parse().unwrap();
        assert!(pdf[pos..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
    }
    // Déterministe.
    assert_eq!(pdf, generer_pdf(&f, &xml));
}

fn z(poste: &str, jour: u8, tva: &[(u32, i64, i64)]) -> ClotureCanonV1 {
    let mut agregats = Agregats::default();
    for (taux, ht, t) in tva {
        agregats.tva.insert(
            *taux,
            TvaCloture {
                base_ht: *ht,
                tva: *t,
                ttc: ht + t,
                nb_lignes: 1,
            },
        );
    }
    let date = DateMetier::nouvelle(2027, 3, jour).unwrap();
    ClotureCanonV1 {
        mode: Mode::Reel,
        niveau: Niveau::J,
        perimetre: Perimetre::Source,
        cible: Cible {
            siren: Siren::nouveau(SIREN_VENDEUR).unwrap(),
            siret: None,
            source_id: Some(SourceId::nouveau(poste).unwrap()),
        },
        etablissement: etablissement(),
        numero_niveau: u64::from(jour),
        date_debut: date,
        date_fin: date,
        exercice: Exercice {
            id: "2027".to_owned(),
            debut: DateMetier::nouvelle(2027, 1, 1).unwrap(),
            fin: DateMetier::nouvelle(2027, 12, 31).unwrap(),
        },
        parametres: None,
        declenchement: Declenchement::Manuel,
        operateur: None,
        horodatage: Horodatage::depuis_rfc3339("2027-03-15T23:00:00.000Z").unwrap(),
        tz_min: 60,
        moteur_v: 1,
        couverture: None,
        inclusions: None,
        agregats,
        especes: None,
        sessions: None,
        gt_periode: Montants::ZERO,
        cumuls_a_date: CumulsADate {
            mois: None,
            exercice: None,
        },
        perpetuel: Perpetuel {
            ttc: 0,
            ht: 0,
            tva: 0,
            abs_ttc: 0,
            ventes_ttc: 0,
            annulations_ttc: 0,
            retours_ttc: 0,
            nb_tickets: 0,
            mise_en_service: DateMetier::nouvelle(2027, 1, 1).unwrap(),
        },
        precedente: None,
        referentiel_hash: None,
        version_logicielle: version(),
    }
}

// LEG-EINV-02, TECH-EINV-01 : agrégats journaliers par taux. TECH-CAT-21 : depuis les seuls tickets
// scellés.
#[test]
fn ereporting_rapproche_les_z() {
    let t1 = ticket(
        "P-E01-P01",
        15,
        NatureTicket::Vente,
        vec![
            ligne(1, "Café", 1000, 250, 2, "BIEN"),
            ligne(2, "Coupe", 2000, 3000, 1, "SERVICE"),
            ligne(3, "Gâteau", 2000, 600, 1, "BIEN"),
        ],
    );
    let t2 = ticket(
        "P-E01-P02",
        15,
        NatureTicket::Vente,
        vec![ligne(1, "Coupe", 2000, 3000, 1, "SERVICE")],
    );
    // Journée 16 : pas encore de Z.
    let t3 = ticket(
        "P-E01-P01",
        16,
        NatureTicket::Vente,
        vec![ligne(1, "Café", 1000, 250, 1, "BIEN")],
    );
    let somme = |t: &TicketCanonV1, taux: u32| -> (u32, i64, i64) {
        let m = t
            .tva
            .iter()
            .find(|v| v.taux_tva_bp == taux)
            .unwrap()
            .montants;
        (taux, m.ht, m.tva)
    };
    let zs = vec![
        z("P-E01-P01", 15, &[somme(&t1, 1000), somme(&t1, 2000)]),
        z("P-E01-P02", 15, &[somme(&t2, 2000)]),
    ];
    let demande = DemandeEreporting {
        siren: SIREN_VENDEUR.to_owned(),
        du: DateMetier::nouvelle(2027, 3, 1).unwrap(),
        au: DateMetier::nouvelle(2027, 3, 31).unwrap(),
        clotures: zs.clone(),
        tickets: vec![t1.clone(), t2.clone(), t3],
        horodatage: Horodatage::depuis_rfc3339("2027-04-01T06:00:00.000Z").unwrap(),
        version_logicielle: version(),
    };
    let lot = preparer_ereporting(&demande).unwrap();
    let codes: Vec<(&str, u32)> = lot
        .transactions
        .iter()
        .map(|t| (t.categorie.code(), t.taux_tva_bp))
        .collect();
    assert_eq!(codes, vec![("TLB1", 1000), ("TLB1", 2000), ("TPS1", 2000)]);
    let tps = &lot.transactions[2];
    assert_eq!(tps.base_ht + tps.tva, 6000);
    assert_eq!(lot.paiements.len(), 1);
    assert_eq!(lot.paiements[0].montant, 6000);
    assert_eq!(lot.couverts.len(), 2);
    assert_eq!(lot.sans_cloture.len(), 1);
    let (ht, tva) = lot.totaux();
    assert_eq!(ht + tva, t1.totaux.ttc + t2.totaux.ttc);
    let json = String::from_utf8(lot.en_json().unwrap()).unwrap();
    assert!(json.contains("\"format\":\"TILO-EREPORTING-B2C/1\""));
    assert_eq!(lot.empreinte().unwrap(), lot.empreinte().unwrap());

    // Écart d'un centime entre tickets et Z : refus (TECH-EINV-04).
    let mut d2 = demande.clone();
    d2.clotures[1].agregats.tva.get_mut(&2000).unwrap().tva += 1;
    assert!(matches!(
        preparer_ereporting(&d2),
        Err(ErreurEreporting::Rapprochement { .. })
    ));
    // Z en double.
    let mut d3 = demande.clone();
    d3.clotures.push(zs[0].clone());
    assert!(matches!(
        preparer_ereporting(&d3),
        Err(ErreurEreporting::ZEnDouble { .. })
    ));
    // Période inversée.
    let mut d4 = demande;
    d4.du = DateMetier::nouvelle(2027, 4, 1).unwrap();
    assert!(preparer_ereporting(&d4).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Toute facture construite depuis des ventes valides : totaux = somme des tickets,
    /// aller-retour canonique exact, avoir exactement opposé, XML bien formé (INV-04,
    /// TECH-EINV-02, LEG-EINV-06).
    #[test]
    fn facture_et_avoir_coherents(
        lignes in prop::collection::vec(
            (prop::sample::select(vec![0u32, 550, 1000, 2000]), 1i64..50_000, 1i64..5, any::<bool>()),
            1..12,
        ),
        decoupe in 1usize..4,
    ) {
        let mut tickets = Vec::new();
        for (i, morceau) in lignes.chunks(decoupe).enumerate() {
            let ls = morceau
                .iter()
                .enumerate()
                .map(|(j, (taux, pu, qte, service))| {
                    ligne(
                        u32::try_from(j + 1).unwrap(),
                        "Article",
                        *taux,
                        *pu,
                        *qte,
                        if *service { "SERVICE" } else { "BIEN" },
                    )
                })
                .collect();
            let t = ticket("P-E01-P01", 15, NatureTicket::Vente, ls);
            tickets.push(a_facturer(t, u64::try_from(i + 1).unwrap()));
        }
        let attendu: i64 = tickets.iter().map(|t| t.ticket.totaux.ttc).sum();
        let f = construire_facture(demande(tickets)).unwrap();
        prop_assert_eq!(f.totaux.ttc, attendu);
        let octets = f.canoniser().unwrap();
        prop_assert_eq!(&FactureCanonV1::depuis_canon(&octets).unwrap(), &f);
        let a = construire_avoir(DemandeAvoir {
            origine: f.clone(),
            origine_source_id: SourceId::nouveau("SRV-E01").unwrap(),
            origine_seq: Seq::depuis_lecture(2).unwrap(),
            origine_hash: Empreinte512::depuis_octets([1; 64]),
            numero: "SRV-E01-00000002".to_owned(),
            date_emission: DateMetier::nouvelle(2027, 3, 20).unwrap(),
            horodatage: Horodatage::depuis_rfc3339("2027-03-20T10:00:00.000Z").unwrap(),
            motif: "Annulation de la facture".to_owned(),
            auteur: auteur(),
            version_logicielle: version(),
        })
        .unwrap();
        prop_assert_eq!(a.totaux.ttc, -f.totaux.ttc);
        prop_assert_eq!(a.totaux.ht, -f.totaux.ht);
        let el = elements(&generer_cii(&f));
        prop_assert!(!el.is_empty());
        let _ = elements(&generer_cii(&a));
    }
}
