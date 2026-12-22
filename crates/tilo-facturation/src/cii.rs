// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Message de facture **UN/CEFACT CII D16B** au profil **EN 16931** (Factur-X « EN 16931 »),
//! généré depuis le canon scellé (TECH-EINV-03, LEG-EINV-07).
//!
//! - Cadre de facturation BT-23 `B7` / `S7` (« TVA déjà collectée », LEG-EINV-10) ; BT-24
//!   `urn:cen.eu:en16931:2017`.
//! - Facture : BT-3 = `380` ; avoir : `381`, **montants positifs** (convention EN 16931) et
//!   référence à la facture d'origine (BT-25, BT-26).
//! - Facture acquittée : BT-113 (montant payé) = TTC, BT-115 (reste à payer) = 0.
//! - Prix net de ligne (BT-146) = montant HT de la ligne, quantité de base (BT-149) = quantité
//!   facturée : le produit est exact, sans arrondi.
//!
//! L'ordre des éléments suit le schéma XSD CII D16B. La validation par XSD et Schematron
//! EN 16931 officiels reste à outiller (D-FAC-04) ; [`controler_en16931`] couvre les règles
//! métier calculables (BR-CO-*, BR-S/Z/E/O-*).

use std::fmt::Write as _;

use crate::client::Partie;
use crate::facture::{FactureCanonV1, NatureFacture};
use crate::montants::{euros, quantite, taux};

/// Identifiant de spécification (BT-24).
pub const SPECIFICATION: &str = "urn:cen.eu:en16931:2017";

/// Nom normalisé de la pièce jointe XML dans le PDF Factur-X.
pub const NOM_FICHIER: &str = "factur-x.xml";

/// Avertissement de contrôle des règles EN 16931.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Avertissement {
    /// Règle (ex. `BR-CO-17`).
    pub regle: &'static str,
    /// Détail.
    pub detail: String,
}

/// Échappement XML (texte et attributs).
#[must_use]
pub fn echapper(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&apos;"),
            c => s.push(c),
        }
    }
    s
}

/// Code d'unité UN/ECE Rec. 20 depuis l'unité du ticket.
#[must_use]
pub fn code_unite(unite: &str) -> &'static str {
    match unite {
        "KG" => "KGM",
        "LITRE" => "LTR",
        "METRE" => "MTR",
        "METRE_CARRE" => "MTK",
        "HEURE" => "HUR",
        _ => "C62",
    }
}

/// Motif d'exonération par défaut (BT-120) pour les catégories qui l'exigent.
pub(crate) fn motif_exoneration(categorie: &str) -> Option<&'static str> {
    match categorie {
        "E" => Some("Exonération de TVA"),
        "AE" => Some("Autoliquidation"),
        "K" => Some("Livraison intracommunautaire exonérée"),
        "G" => Some("Exportation hors de l'Union européenne exonérée"),
        "O" => Some("Opération hors du champ de la TVA"),
        _ => None,
    }
}

fn date102(d: tilo_fiscal::temps::DateMetier) -> String {
    d.en_texte().replace('-', "")
}

struct Xml(String);

impl Xml {
    fn ouvrir(&mut self, balise: &str) {
        let _ = write!(self.0, "<{balise}>");
    }
    fn fermer(&mut self, balise: &str) {
        let _ = write!(self.0, "</{balise}>");
    }
    fn texte(&mut self, balise: &str, valeur: &str) {
        let _ = write!(self.0, "<{balise}>{}</{balise}>", echapper(valeur));
    }
    fn attr(&mut self, balise: &str, attr: &str, a: &str, valeur: &str) {
        let _ = write!(
            self.0,
            "<{balise} {attr}=\"{}\">{}</{balise}>",
            echapper(a),
            echapper(valeur)
        );
    }
    fn date(&mut self, balise: &str, prefixe: &str, d: tilo_fiscal::temps::DateMetier) {
        self.ouvrir(balise);
        self.attr(
            &format!("{prefixe}:DateTimeString"),
            "format",
            "102",
            &date102(d),
        );
        self.fermer(balise);
    }
    fn note(&mut self, contenu: &str, sujet: Option<&str>) {
        self.ouvrir("ram:IncludedNote");
        self.texte("ram:Content", contenu);
        if let Some(s) = sujet {
            self.texte("ram:SubjectCode", s);
        }
        self.fermer("ram:IncludedNote");
    }
    fn partie(&mut self, balise: &str, p: &Partie) {
        self.ouvrir(balise);
        self.texte("ram:Name", &p.nom);
        self.ouvrir("ram:SpecifiedLegalOrganization");
        self.attr("ram:ID", "schemeID", "0002", &p.siren);
        self.fermer("ram:SpecifiedLegalOrganization");
        self.ouvrir("ram:PostalTradeAddress");
        if let Some(cp) = &p.adresse.code_postal {
            self.texte("ram:PostcodeCode", cp);
        }
        self.texte("ram:LineOne", &p.adresse.ligne);
        if let Some(v) = &p.adresse.ville {
            self.texte("ram:CityName", v);
        }
        self.texte("ram:CountryID", &p.adresse.pays);
        self.fermer("ram:PostalTradeAddress");
        if let Some(tva) = &p.tva_intra {
            self.ouvrir("ram:SpecifiedTaxRegistration");
            self.attr("ram:ID", "schemeID", "VA", tva);
            self.fermer("ram:SpecifiedTaxRegistration");
        }
        self.fermer(balise);
    }
    #[allow(clippy::too_many_arguments)]
    fn taxe(
        &mut self,
        montant_tva: Option<i64>,
        base: Option<i64>,
        categorie: &str,
        vatex: Option<&str>,
        mention: Option<&str>,
        taux_bp: u32,
    ) {
        self.ouvrir("ram:ApplicableTradeTax");
        if let Some(t) = montant_tva {
            self.texte("ram:CalculatedAmount", &euros(t));
        }
        self.texte("ram:TypeCode", "VAT");
        // BT-120 : mention légale du ticket, sinon motif par défaut de la catégorie. Interdit
        // pour une catégorie taxée (BR-S-10, BR-Z-10).
        let motif = motif_exoneration(categorie).map(|defaut| mention.unwrap_or(defaut));
        if base.is_some()
            && let Some(m) = motif
        {
            self.texte("ram:ExemptionReason", m);
        }
        if let Some(b) = base {
            self.texte("ram:BasisAmount", &euros(b));
        }
        self.texte("ram:CategoryCode", categorie);
        if base.is_some()
            && let Some(v) = vatex
        {
            self.texte("ram:ExemptionReasonCode", v);
        }
        if categorie != "O" {
            self.texte("ram:RateApplicablePercent", &taux(taux_bp));
        }
        self.fermer("ram:ApplicableTradeTax");
    }
}

/// Génère le XML CII EN 16931 de la facture (ou de l'avoir).
#[must_use]
pub fn generer_cii(f: &FactureCanonV1) -> String {
    let avoir = f.nature == NatureFacture::Avoir;
    // Avoir : montants et quantités présentés en positif (BT-3 = 381).
    let a = |v: i64| if avoir { v.saturating_neg() } else { v };
    let mut x = Xml(String::with_capacity(8_192));
    x.0.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.0.push_str(
        "<rsm:CrossIndustryInvoice \
         xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
         xmlns:qdt=\"urn:un:unece:uncefact:data:standard:QualifiedDataType:100\" \
         xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
         xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">",
    );

    x.ouvrir("rsm:ExchangedDocumentContext");
    x.ouvrir("ram:BusinessProcessSpecifiedDocumentContextParameter");
    x.texte("ram:ID", f.cadre.code());
    x.fermer("ram:BusinessProcessSpecifiedDocumentContextParameter");
    x.ouvrir("ram:GuidelineSpecifiedDocumentContextParameter");
    x.texte("ram:ID", SPECIFICATION);
    x.fermer("ram:GuidelineSpecifiedDocumentContextParameter");
    x.fermer("rsm:ExchangedDocumentContext");

    x.ouvrir("rsm:ExchangedDocument");
    x.texte("ram:ID", &f.numero);
    x.texte("ram:TypeCode", if avoir { "381" } else { "380" });
    x.date("ram:IssueDateTime", "udt", f.date_emission);
    x.note(
        &format!(
            "Facture établie à partir de ticket(s) de caisse : {}. TVA déjà collectée.",
            f.tickets
                .iter()
                .map(|t| t.numero.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        None,
    );
    if let Some(m) = &f.motif {
        x.note(&format!("Motif de l'avoir : {m}"), None);
    }
    x.note(&f.conditions.penalites, Some("PMD"));
    x.note(
        &format!(
            "Indemnité forfaitaire pour frais de recouvrement en cas de retard de paiement : {} €",
            euros(f.conditions.indemnite_forfaitaire).replace('.', ",")
        ),
        Some("PMT"),
    );
    x.note(&f.conditions.escompte, Some("AAB"));
    x.note(
        &format!("Catégorie de l'opération : {}", f.categorie.libelle()),
        None,
    );
    if f.option_debits {
        x.note(
            "Option pour le paiement de la taxe d'après les débits",
            Some("TXD"),
        );
    }
    x.fermer("rsm:ExchangedDocument");

    x.ouvrir("rsm:SupplyChainTradeTransaction");
    for l in &f.lignes {
        let ht = a(l.montants.ht);
        let qte = a(l.quantite_milli);
        let unite = code_unite(&l.unite);
        x.ouvrir("ram:IncludedSupplyChainTradeLineItem");
        x.ouvrir("ram:AssociatedDocumentLineDocument");
        x.texte("ram:LineID", &l.num.to_string());
        x.fermer("ram:AssociatedDocumentLineDocument");
        x.ouvrir("ram:SpecifiedTradeProduct");
        x.texte("ram:Name", &l.libelle);
        x.fermer("ram:SpecifiedTradeProduct");
        x.ouvrir("ram:SpecifiedLineTradeAgreement");
        x.ouvrir("ram:NetPriceProductTradePrice");
        x.texte("ram:ChargeAmount", &euros(ht));
        if qte != 0 {
            x.attr("ram:BasisQuantity", "unitCode", unite, &quantite(qte));
        }
        x.fermer("ram:NetPriceProductTradePrice");
        x.fermer("ram:SpecifiedLineTradeAgreement");
        x.ouvrir("ram:SpecifiedLineTradeDelivery");
        x.attr("ram:BilledQuantity", "unitCode", unite, &quantite(qte));
        x.fermer("ram:SpecifiedLineTradeDelivery");
        x.ouvrir("ram:SpecifiedLineTradeSettlement");
        x.taxe(None, None, &l.categorie_tva, None, None, l.taux_tva_bp);
        x.ouvrir("ram:SpecifiedTradeSettlementLineMonetarySummation");
        x.texte("ram:LineTotalAmount", &euros(ht));
        x.fermer("ram:SpecifiedTradeSettlementLineMonetarySummation");
        x.fermer("ram:SpecifiedLineTradeSettlement");
        x.fermer("ram:IncludedSupplyChainTradeLineItem");
    }

    x.ouvrir("ram:ApplicableHeaderTradeAgreement");
    x.partie("ram:SellerTradeParty", &f.vendeur);
    x.partie("ram:BuyerTradeParty", &f.client);
    for t in &f.tickets {
        x.ouvrir("ram:AdditionalReferencedDocument");
        x.texte("ram:IssuerAssignedID", &t.numero);
        x.texte("ram:TypeCode", "916");
        x.texte(
            "ram:Name",
            &format!(
                "Ticket de caisse du {} (SHA-512 {})",
                t.date_metier.en_texte(),
                t.hash.en_hex()
            ),
        );
        x.fermer("ram:AdditionalReferencedDocument");
    }
    x.fermer("ram:ApplicableHeaderTradeAgreement");

    x.ouvrir("ram:ApplicableHeaderTradeDelivery");
    if f.livraison_du == f.livraison_au {
        x.ouvrir("ram:ActualDeliverySupplyChainEvent");
        x.date("ram:OccurrenceDateTime", "udt", f.livraison_du);
        x.fermer("ram:ActualDeliverySupplyChainEvent");
    }
    x.fermer("ram:ApplicableHeaderTradeDelivery");

    x.ouvrir("ram:ApplicableHeaderTradeSettlement");
    x.texte("ram:InvoiceCurrencyCode", &f.devise);
    for t in &f.tva {
        x.taxe(
            Some(a(t.montants.tva)),
            Some(a(t.montants.ht)),
            &t.categorie_tva,
            t.vatex.as_deref(),
            f.mentions_tva(t).as_deref(),
            t.taux_tva_bp,
        );
    }
    if f.livraison_du != f.livraison_au {
        x.ouvrir("ram:BillingSpecifiedPeriod");
        x.date("ram:StartDateTime", "udt", f.livraison_du);
        x.date("ram:EndDateTime", "udt", f.livraison_au);
        x.fermer("ram:BillingSpecifiedPeriod");
    }
    x.ouvrir("ram:SpecifiedTradePaymentTerms");
    x.texte(
        "ram:Description",
        if avoir {
            "Avoir : montant déjà remboursé ou à imputer"
        } else {
            "Facture acquittée : réglée en caisse"
        },
    );
    x.fermer("ram:SpecifiedTradePaymentTerms");
    x.ouvrir("ram:SpecifiedTradeSettlementHeaderMonetarySummation");
    x.texte("ram:LineTotalAmount", &euros(a(f.totaux.ht)));
    x.texte("ram:TaxBasisTotalAmount", &euros(a(f.totaux.ht)));
    x.attr(
        "ram:TaxTotalAmount",
        "currencyID",
        &f.devise,
        &euros(a(f.totaux.tva)),
    );
    x.texte("ram:GrandTotalAmount", &euros(a(f.totaux.ttc)));
    x.texte("ram:TotalPrepaidAmount", &euros(a(f.deja_paye)));
    x.texte(
        "ram:DuePayableAmount",
        &euros(a(f.totaux.ttc).saturating_sub(a(f.deja_paye))),
    );
    x.fermer("ram:SpecifiedTradeSettlementHeaderMonetarySummation");
    if let Some(o) = &f.origine {
        x.ouvrir("ram:InvoiceReferencedDocument");
        x.texte("ram:IssuerAssignedID", &o.numero);
        x.date("ram:FormattedIssueDateTime", "qdt", o.date_emission);
        x.fermer("ram:InvoiceReferencedDocument");
    }
    x.fermer("ram:ApplicableHeaderTradeSettlement");
    x.fermer("rsm:SupplyChainTradeTransaction");
    x.fermer("rsm:CrossIndustryInvoice");
    x.0.push('\n');
    x.0
}

/// TVA attendue par EN 16931 (BR-CO-17) : base × taux, arrondie au centime (demi au-dessus de
/// zéro), en entiers.
#[must_use]
pub fn tva_attendue(base: i64, taux_bp: u32) -> i64 {
    let p = i128::from(base) * i128::from(taux_bp);
    let q = p / 10_000;
    let r = p % 10_000;
    let arrondi = if r.abs() * 2 >= 10_000 {
        q + p.signum()
    } else {
        q
    };
    i64::try_from(arrondi).unwrap_or(i64::MAX)
}

/// Contrôle les règles métier EN 16931 calculables sur la facture. La facture reste émise
/// (elle recopie les montants de la caisse, TECH-CAT-21) ; les écarts sont signalés (D-FAC-09).
#[must_use]
pub fn controler_en16931(f: &FactureCanonV1) -> Vec<Avertissement> {
    let mut av = Vec::new();
    for t in &f.tva {
        let attendu = tva_attendue(t.montants.ht, t.taux_tva_bp);
        if attendu != t.montants.tva {
            av.push(Avertissement {
                regle: "BR-CO-17",
                detail: format!(
                    "taux {} % : TVA {} au lieu de {} (base × taux), écart issu du calcul \
                     ligne à ligne de la caisse",
                    taux(t.taux_tva_bp),
                    euros(t.montants.tva),
                    euros(attendu)
                ),
            });
        }
        let (regle, ok) = match t.categorie_tva.as_str() {
            "S" => ("BR-S-05", t.taux_tva_bp > 0),
            "Z" => ("BR-Z-05", t.taux_tva_bp == 0),
            "E" => ("BR-E-05", t.taux_tva_bp == 0),
            "O" => ("BR-O-05", t.taux_tva_bp == 0 && f.tva.len() == 1),
            _ => ("BR-CO-04", true),
        };
        if !ok {
            av.push(Avertissement {
                regle,
                detail: format!(
                    "catégorie {} incompatible avec le taux {} % ou mélangée",
                    t.categorie_tva,
                    taux(t.taux_tva_bp)
                ),
            });
        }
    }
    // LEG-EINV-05 : le motif générique de la catégorie E ne cite aucun texte.
    if f.lignes
        .iter()
        .any(|l| l.categorie_tva == "E" && l.vatex.is_none() && l.mention.is_none())
    {
        av.push(Avertissement {
            regle: "BR-E-10",
            detail: "ligne exonérée sans mention légale ni code VATEX sur le ticket : motif \
                     d'exonération générique"
                .to_owned(),
        });
    }
    if f.vendeur.tva_intra.is_none()
        && f.tva
            .iter()
            .any(|t| matches!(t.categorie_tva.as_str(), "S" | "Z" | "E" | "AE" | "K" | "G"))
    {
        av.push(Avertissement {
            regle: "BR-S-02",
            detail: "n° de TVA du vendeur absent".to_owned(),
        });
    }
    if f.client.tva_intra.is_none()
        && f.tva
            .iter()
            .any(|t| matches!(t.categorie_tva.as_str(), "AE" | "K"))
    {
        av.push(Avertissement {
            regle: "BR-AE-02",
            detail: "n° de TVA de l'acheteur requis (autoliquidation, intracommunautaire)"
                .to_owned(),
        });
    }
    if f.client.adresse.pays.len() != 2 || f.vendeur.adresse.pays.len() != 2 {
        av.push(Avertissement {
            regle: "BR-09",
            detail: "code pays ISO 3166-1 alpha-2 attendu".to_owned(),
        });
    }
    av
}
