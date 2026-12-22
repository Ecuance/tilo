// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Représentation PDF lisible de la facture, avec le XML CII en pièce jointe associée
//! (`factur-x.xml`, `/AF`, `/AFRelationship /Alternative`) et les métadonnées XMP Factur-X
//! (TECH-EINV-03).
//!
//! **Limite assumée (D-FAC-03)** : le PDF est écrit à la main (aucune dépendance), polices
//! standard Helvetica non incorporées et sans profil de sortie ICC : il **n'est pas PDF/A-3**.
//! Il ne revendique donc pas la conformité PDF/A dans ses métadonnées ; le XML CII reste la
//! donnée de référence (seul format structuré exigé par la plateforme agréée). Aucune crate
//! permissive ne produit aujourd'hui de PDF/A-3 valide sans incorporer de police : l'ajout
//! d'une police libre incorporée et d'un profil sRGB est l'étape suivante.
//!
//! Sortie déterministe (aucune date système, aucun identifiant aléatoire).

use std::fmt::Write as _;

use crate::cii::{NOM_FICHIER, motif_exoneration};
use crate::facture::{FactureCanonV1, NatureFacture};
use crate::montants::{euros_fr, quantite, taux};

const LARGEUR: i32 = 595;
const HAUTEUR: i32 = 842;
const MARGE: i32 = 40;
const INTERLIGNE: i32 = 13;

/// Encode un texte en WinAnsi (CP1252) pour les polices standard ; caractère hors table : `?`.
fn winansi(t: &str) -> Vec<u8> {
    t.chars()
        .map(|c| match c {
            '€' => 0x80,
            '‚' => 0x82,
            '…' => 0x85,
            'Œ' => 0x8C,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            'œ' => 0x9C,
            'Ÿ' => 0x9F,
            '\u{202F}' => 0xA0,
            c if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) => {
                u8::try_from(c as u32).unwrap_or(b'?')
            }
            _ => b'?',
        })
        .collect()
}

/// Chaîne littérale PDF `( … )` échappée.
fn litteral(t: &str) -> Vec<u8> {
    let mut s = vec![b'('];
    for b in winansi(t) {
        if matches!(b, b'(' | b')' | b'\\') {
            s.push(b'\\');
        }
        s.push(b);
    }
    s.push(b')');
    s
}

/// Largeur approchée en millièmes d'em (Helvetica) pour l'alignement à droite des nombres.
fn largeur(t: &str, corps: i32) -> i32 {
    let unites: i32 = t
        .chars()
        .map(|c| match c {
            '0'..='9' | '€' => 556,
            ',' | '.' | ' ' | '\u{202F}' => 278,
            '-' => 333,
            '%' => 889,
            'A'..='Z' => 667,
            _ => 500,
        })
        .sum();
    unites * corps / 1000
}

struct Page {
    flux: Vec<u8>,
    y: i32,
}

struct Mise {
    pages: Vec<Page>,
}

impl Mise {
    fn new() -> Self {
        Mise {
            pages: vec![Page {
                flux: Vec::new(),
                y: HAUTEUR - MARGE,
            }],
        }
    }

    fn page(&mut self) -> &mut Page {
        if self
            .pages
            .last()
            .is_none_or(|p| p.y < MARGE + 2 * INTERLIGNE)
        {
            self.pages.push(Page {
                flux: Vec::new(),
                y: HAUTEUR - MARGE,
            });
        }
        if self.pages.is_empty() {
            self.pages.push(Page {
                flux: Vec::new(),
                y: HAUTEUR - MARGE,
            });
        }
        self.pages
            .last_mut()
            .unwrap_or_else(|| unreachable!("au moins une page"))
    }

    fn texte_a(&mut self, x: i32, gras: bool, corps: i32, t: &str) {
        let p = self.page();
        let y = p.y;
        let _ = write!(
            Ecrit(&mut p.flux),
            "BT /{} {corps} Tf {x} {y} Td ",
            if gras { "F2" } else { "F1" }
        );
        p.flux.extend(litteral(t));
        p.flux.extend_from_slice(b" Tj ET\n");
    }

    fn droite(&mut self, x_droite: i32, gras: bool, corps: i32, t: &str) {
        self.texte_a(x_droite - largeur(t, corps), gras, corps, t);
    }

    fn ligne(&mut self, gras: bool, corps: i32, t: &str) {
        self.texte_a(MARGE, gras, corps, t);
        self.saut(corps + 3);
    }

    fn saut(&mut self, h: i32) {
        let p = self.page();
        p.y -= h;
    }

    fn filet(&mut self) {
        let p = self.page();
        let y = p.y + 9;
        let _ = writeln!(
            Ecrit(&mut p.flux),
            "0.5 w {MARGE} {y} m {} {y} l S",
            LARGEUR - MARGE
        );
    }

    /// Texte long coupé en lignes d'au plus `max` caractères.
    fn paragraphe(&mut self, corps: i32, t: &str, max: usize) {
        let mut courante = String::new();
        for mot in t.split(' ') {
            if !courante.is_empty() && courante.chars().count() + 1 + mot.chars().count() > max {
                self.ligne(false, corps, &courante);
                courante.clear();
            }
            if !courante.is_empty() {
                courante.push(' ');
            }
            courante.push_str(mot);
        }
        if !courante.is_empty() {
            self.ligne(false, corps, &courante);
        }
    }
}

struct Ecrit<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Ecrit<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

fn montant(c: i64) -> String {
    format!("{} €", euros_fr(c))
}

fn mise_en_page(f: &FactureCanonV1) -> Mise {
    let avoir = f.nature == NatureFacture::Avoir;
    let mut m = Mise::new();
    m.ligne(true, 16, if avoir { "AVOIR" } else { "FACTURE" });
    m.ligne(true, 11, &format!("N° {}", f.numero));
    m.ligne(
        false,
        9,
        &format!(
            "Date d'émission : {}   Livraison / prestation : {}{}",
            f.date_emission.en_texte(),
            f.livraison_du.en_texte(),
            if f.livraison_au == f.livraison_du {
                String::new()
            } else {
                format!(" au {}", f.livraison_au.en_texte())
            }
        ),
    );
    m.saut(6);
    for (titre, p) in [("Vendeur", &f.vendeur), ("Client", &f.client)] {
        m.ligne(true, 10, titre);
        m.ligne(false, 9, &p.nom);
        m.ligne(false, 9, &p.adresse.en_ligne());
        let mut ids = format!("SIREN {}", p.siren);
        if let Some(s) = &p.siret {
            let _ = write!(ids, "   SIRET {s}");
        }
        if let Some(t) = &p.tva_intra {
            let _ = write!(ids, "   TVA {t}");
        }
        m.ligne(false, 9, &ids);
        m.saut(4);
    }
    m.ligne(
        false,
        9,
        &format!(
            "Catégorie de l'opération : {}. Cadre {} : TVA déjà collectée (tickets de caisse).",
            f.categorie.libelle(),
            f.cadre.code()
        ),
    );
    if let Some(o) = &f.origine {
        m.ligne(
            true,
            9,
            &format!(
                "Avoir sur la facture n° {} du {}",
                o.numero,
                o.date_emission.en_texte()
            ),
        );
    }
    if let Some(motif) = &f.motif {
        m.paragraphe(9, &format!("Motif : {motif}"), 100);
    }
    m.saut(6);
    // En-tête du tableau.
    let (x_qte, x_taux, x_ht, x_ttc) = (340, 400, 480, LARGEUR - MARGE);
    m.texte_a(MARGE, true, 9, "Désignation");
    m.droite(x_qte, true, 9, "Qté");
    m.droite(x_taux, true, 9, "TVA");
    m.droite(x_ht, true, 9, "HT");
    m.droite(x_ttc, true, 9, "TTC");
    m.saut(INTERLIGNE);
    m.filet();
    for l in &f.lignes {
        let libelle: String = l.libelle.chars().take(52).collect();
        m.texte_a(MARGE, false, 9, &libelle);
        m.droite(
            x_qte,
            false,
            9,
            &quantite(l.quantite_milli).replace('.', ","),
        );
        m.droite(
            x_taux,
            false,
            9,
            &format!("{} %", taux(l.taux_tva_bp).replace('.', ",")),
        );
        m.droite(x_ht, false, 9, &montant(l.montants.ht));
        m.droite(x_ttc, false, 9, &montant(l.montants.ttc));
        m.saut(INTERLIGNE);
    }
    m.filet();
    m.saut(4);
    m.ligne(true, 9, "Récapitulatif de la TVA");
    for t in &f.tva {
        m.texte_a(
            MARGE,
            false,
            9,
            &format!(
                "Taux {} % (catégorie {})",
                taux(t.taux_tva_bp).replace('.', ","),
                t.categorie_tva
            ),
        );
        m.droite(
            x_taux,
            false,
            9,
            &format!("TVA {}", montant(t.montants.tva)),
        );
        m.droite(x_ht, false, 9, &montant(t.montants.ht));
        m.droite(x_ttc, false, 9, &montant(t.montants.ttc));
        m.saut(INTERLIGNE);
        // Motif d'exonération ou autre mention de TVA du ticket (LEG-EINV-05).
        let motif = motif_exoneration(&t.categorie_tva);
        if let Some(mention) = f.mentions_tva(t).or_else(|| motif.map(str::to_owned)) {
            let code = t
                .vatex
                .as_ref()
                .map(|v| format!(" ({v})"))
                .unwrap_or_default();
            m.paragraphe(9, &format!("{mention}{code}"), 100);
        }
    }
    m.saut(4);
    for (lib, v, gras) in [
        ("Total HT", f.totaux.ht, false),
        ("Total TVA", f.totaux.tva, false),
        ("Total TTC", f.totaux.ttc, true),
        (
            if avoir {
                "Déjà remboursé"
            } else {
                "Déjà payé (en caisse)"
            },
            f.deja_paye,
            false,
        ),
        (
            "Reste à payer",
            f.totaux.ttc.saturating_sub(f.deja_paye),
            true,
        ),
    ] {
        m.droite(x_ht, gras, 10, lib);
        m.droite(x_ttc, gras, 10, &montant(v));
        m.saut(INTERLIGNE + 1);
    }
    m.saut(8);
    m.ligne(true, 9, "Tickets de caisse facturés");
    for t in &f.tickets {
        m.ligne(
            false,
            8,
            &format!(
                "{} du {} : {}",
                t.numero,
                t.date_metier.en_texte(),
                montant(t.ttc)
            ),
        );
    }
    m.saut(6);
    m.paragraphe(8, &f.conditions.penalites, 110);
    m.paragraphe(
        8,
        &format!(
            "Indemnité forfaitaire pour frais de recouvrement : {}.",
            montant(f.conditions.indemnite_forfaitaire)
        ),
        110,
    );
    m.paragraphe(8, &f.conditions.escompte, 110);
    if f.option_debits {
        m.ligne(
            false,
            8,
            "Option pour le paiement de la taxe d'après les débits.",
        );
    }
    m.ligne(
        false,
        7,
        "Données structurées EN 16931 (CII) jointes : factur-x.xml. Document scellé (SHA-512, \
         ML-DSA-87 + ECDSA P-384).",
    );
    m
}

fn xmp(f: &FactureCanonV1) -> String {
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{titre}</rdf:li></rdf:Alt></dc:title></rdf:Description>\n\
<rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"><pdf:Producer>Tilo</pdf:Producer></rdf:Description>\n\
<rdf:Description rdf:about=\"\" xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\"><fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{NOM_FICHIER}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>EN 16931</fx:ConformanceLevel></rdf:Description>\n\
</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>",
        titre = crate::cii::echapper(&format!(
            "{} {}",
            if f.nature == NatureFacture::Avoir {
                "Avoir"
            } else {
                "Facture"
            },
            f.numero
        ))
    )
}

/// Génère le PDF de la facture avec le XML CII joint.
#[must_use]
pub fn generer_pdf(f: &FactureCanonV1, xml: &str) -> Vec<u8> {
    let mise = mise_en_page(f);
    let n_pages = mise.pages.len();
    // Objets : 1 catalogue, 2 pages, 3 F1, 4 F2, 5 métadonnées, 6 fichier joint, 7 filespec,
    // 8 infos, puis (page, contenu) par page.
    let mut objets: Vec<Vec<u8>> = Vec::new();
    let premier = 9usize;
    let kids: Vec<String> = (0..n_pages)
        .map(|i| format!("{} 0 R", premier + 2 * i))
        .collect();
    objets.push(
        b"<< /Type /Catalog /Pages 2 0 R /Metadata 5 0 R /AF [7 0 R] \
           /Names << /EmbeddedFiles << /Names [(factur-x.xml) 7 0 R] >> >> \
           /PageMode /UseAttachments /Lang (fr-FR) >>"
            .to_vec(),
    );
    objets.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n_pages} >>",
            kids.join(" ")
        )
        .into_bytes(),
    );
    for base in ["Helvetica", "Helvetica-Bold"] {
        objets.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes(),
        );
    }
    let meta = xmp(f);
    let mut o5 = format!(
        "<< /Type /Metadata /Subtype /XML /Length {} >>\nstream\n",
        meta.len()
    )
    .into_bytes();
    o5.extend_from_slice(meta.as_bytes());
    o5.extend_from_slice(b"\nendstream");
    objets.push(o5);
    let date = format!("D:{}", f.date_emission.en_texte().replace('-', ""));
    let mut o6 = format!(
        "<< /Type /EmbeddedFile /Subtype /text#2Fxml /Length {} /Params << /Size {} /ModDate ({date}) >> >>\nstream\n",
        xml.len(),
        xml.len()
    )
    .into_bytes();
    o6.extend_from_slice(xml.as_bytes());
    o6.extend_from_slice(b"\nendstream");
    objets.push(o6);
    objets.push(
        format!(
            "<< /Type /Filespec /F ({NOM_FICHIER}) /UF ({NOM_FICHIER}) /EF << /F 6 0 R /UF 6 0 R >> \
             /Desc (Facture EN 16931 CII) /AFRelationship /Alternative >>"
        )
        .into_bytes(),
    );
    let mut info = b"<< /Producer (Tilo) /Title ".to_vec();
    info.extend(litteral(&format!(
        "{} {}",
        if f.nature == NatureFacture::Avoir {
            "Avoir"
        } else {
            "Facture"
        },
        f.numero
    )));
    info.extend(format!(" /CreationDate ({date}) >>").into_bytes());
    objets.push(info);
    for (i, p) in mise.pages.iter().enumerate() {
        let contenu = premier + 2 * i + 1;
        objets.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {LARGEUR} {HAUTEUR}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {contenu} 0 R >>"
            )
            .into_bytes(),
        );
        let mut c = format!("<< /Length {} >>\nstream\n", p.flux.len()).into_bytes();
        c.extend_from_slice(&p.flux);
        c.extend_from_slice(b"endstream");
        objets.push(c);
    }

    let mut pdf: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut positions = Vec::with_capacity(objets.len());
    for (i, o) in objets.iter().enumerate() {
        positions.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        pdf.extend_from_slice(o);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1);
    for p in positions {
        let _ = writeln!(table, "{p:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R /Info 8 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objets.len() + 1
    );
    pdf.extend(table.into_bytes());
    pdf
}
