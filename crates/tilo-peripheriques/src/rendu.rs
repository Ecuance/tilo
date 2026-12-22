// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rendu des justificatifs **exclusivement depuis le canon scellé** (MS § 3.4.5, INA § 8.2
//! règle 1, LEG-SECU-02) : le ticket est mis en page selon un [`Gabarit`] puis produit en
//! octets ESC/POS ou en texte (aperçu, snapshots). Mentions générées par le code, jamais par le
//! gabarit (I-REF-17) :
//! - identité de l'établissement (nom, adresse, SIRET), poste, numéro, date et heure, opérateur,
//!   nature (« ANNULATION », « RETOUR » et ticket d'origine, INA § 4.6), lignes, TVA par taux,
//!   totaux, règlements et rendu, « Émis hors ligne », empreinte (16 caractères), version
//!   logicielle, QR de vérification (MS § 8.5, LNE exig. 9, TECH-TICKET-01) ;
//! - **formation** : « FORMATION - NE PAS ENCAISSER » en double hauteur en tête et en pied,
//!   « *** SIMULATION – FACTICE *** » entre les blocs et toutes les 5 lignes d'articles, ni
//!   mention de certification ni QR (CL § 12.2, CLAUDE.md règle 4) ;
//! - **duplicata** : « DUPLICATA n° k » en double hauteur en tête et en pied, répété entre les
//!   blocs, date et auteur de la réimpression, original et identifiant d'impression (INA § 8.2
//!   règle 2, LEG-TICKET-04).

use tilo_fiscal::domaine::Mode;
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::{FormeTicket, NatureTicket, RefDocument, RoleLigne, TicketCanonV1};

use crate::ErreurPeripherique;
use crate::codepage::PageCode;
use crate::escpos::{Alignement, CorrectionQr, Coupe, Encodeur};
use crate::gabarit::{Bloc, Gabarit};

pub mod cloture;
pub mod preparation;

/// Mention imprimée en tête et en pied d'un justificatif de formation (CL § 12.2).
pub const MENTION_FORMATION: &str = "FORMATION - NE PAS ENCAISSER";

/// Mention répétée entre les blocs d'un justificatif de formation (CL § 12.2).
pub const MENTION_SIMULATION: &str = "*** SIMULATION – FACTICE ***";

/// Nombre maximal de lignes d'articles entre deux mentions de simulation (CL § 12.2).
const LIGNES_ENTRE_SIMULATIONS: usize = 5;

/// Élément mis en page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    /// Ligne de texte (déjà découpée à la largeur).
    Ligne {
        /// Texte.
        texte: String,
        /// Gras.
        gras: bool,
        /// Double largeur et double hauteur.
        double: bool,
        /// Alignement.
        alignement: Alignement,
    },
    /// Trait de séparation.
    Separateur,
    /// QR code (données ASCII).
    Qr(String),
    /// Coupe du papier.
    Coupe,
}

/// Justificatif mis en page, indépendant du support physique.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    colonnes: usize,
    elements: Vec<Element>,
}

impl Document {
    /// Colonnes en police normale.
    #[must_use]
    pub const fn colonnes(&self) -> usize {
        self.colonnes
    }

    /// Éléments, dans l'ordre.
    #[must_use]
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// Lignes de l'aperçu texte (double largeur figurée par des espaces entre les lettres).
    #[must_use]
    pub fn lignes_texte(&self) -> Vec<String> {
        let mut lignes = Vec::new();
        for e in &self.elements {
            match e {
                Element::Ligne {
                    texte,
                    double,
                    alignement,
                    ..
                } => {
                    let visible = if *double {
                        let mut s = String::new();
                        for (i, c) in texte.chars().enumerate() {
                            if i > 0 {
                                s.push(' ');
                            }
                            s.push(c);
                        }
                        s
                    } else {
                        texte.clone()
                    };
                    let largeur = visible.chars().count();
                    let marge = match alignement {
                        Alignement::Gauche => 0,
                        Alignement::Centre => self.colonnes.saturating_sub(largeur) / 2,
                        Alignement::Droite => self.colonnes.saturating_sub(largeur),
                    };
                    lignes.push(
                        format!("{}{visible}", " ".repeat(marge))
                            .trim_end()
                            .to_owned(),
                    );
                }
                Element::Separateur => lignes.push("-".repeat(self.colonnes)),
                Element::Qr(d) => lignes.push(format!("[QR {d}]")),
                Element::Coupe => lignes.push("[COUPE]".to_owned()),
            }
        }
        lignes
    }

    /// Texte à lire sur un écran : sans commande d'imprimante ni lettres espacées. Les données du
    /// QR de vérification sont écrites en clair, coupées à la largeur du document.
    #[must_use]
    pub fn en_texte_ecran(&self) -> String {
        let ligne = |texte: String, double, alignement| Element::Ligne {
            texte,
            gras: false,
            double,
            alignement,
        };
        let mut elements = Vec::with_capacity(self.elements.len());
        for e in &self.elements {
            match e {
                Element::Ligne {
                    texte, alignement, ..
                } => elements.push(ligne(texte.clone(), false, *alignement)),
                Element::Separateur => elements.push(Element::Separateur),
                Element::Qr(d) => {
                    let titre = "Données de vérification :".to_owned();
                    elements.push(ligne(titre, false, Alignement::Gauche));
                    for l in decouper(d, self.colonnes) {
                        elements.push(ligne(l, false, Alignement::Gauche));
                    }
                }
                Element::Coupe => {}
            }
        }
        Document {
            colonnes: self.colonnes,
            elements,
        }
        .en_texte()
    }

    /// Aperçu texte complet.
    #[must_use]
    pub fn en_texte(&self) -> String {
        let mut s = self.lignes_texte().join("\n");
        s.push('\n');
        s
    }

    /// Flux ESC/POS dans la page de code donnée.
    pub fn en_escpos(&self, page: PageCode) -> Result<Vec<u8>, ErreurPeripherique> {
        let mut e = Encodeur::nouveau(page);
        for el in &self.elements {
            match el {
                Element::Ligne {
                    texte,
                    gras,
                    double,
                    alignement,
                } => {
                    if *alignement != Alignement::Gauche {
                        e.alignement(*alignement);
                    }
                    if *gras {
                        e.gras(true);
                    }
                    if *double {
                        e.taille(2, 2);
                    }
                    e.ligne(texte);
                    if *double {
                        e.taille(1, 1);
                    }
                    if *gras {
                        e.gras(false);
                    }
                    if *alignement != Alignement::Gauche {
                        e.alignement(Alignement::Gauche);
                    }
                }
                Element::Separateur => {
                    e.ligne(&"-".repeat(self.colonnes));
                }
                Element::Qr(d) => {
                    e.alignement(Alignement::Centre);
                    e.qr(d, 4, CorrectionQr::M)?;
                    e.alignement(Alignement::Gauche);
                }
                Element::Coupe => {
                    e.avance(2).coupe(Coupe::Partielle);
                }
            }
        }
        Ok(e.terminer())
    }
}

/// Mentions d'un duplicata (INA § 8.2 règle 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionDuplicata {
    /// Rang `k` (contigu par document et source émettrice).
    pub rang: u32,
    /// Instant de la réimpression.
    pub horodatage: Horodatage,
    /// Décalage local en minutes.
    pub tz_min: i16,
    /// Opérateur qui a demandé la réimpression.
    pub operateur: String,
    /// Source émettrice du duplicata.
    pub poste: String,
    /// Identifiant de l'impression (`<source>-I<num_doc>`).
    pub identifiant_impression: String,
}

/// Contexte de rendu (en plus du canon).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContexteRendu {
    /// Mentions de duplicata, absentes pour un original.
    pub duplicata: Option<MentionDuplicata>,
}

/// Montant en centimes au format français (`-12,34`).
#[must_use]
pub fn montant(centimes: i64) -> String {
    let signe = if centimes < 0 { "-" } else { "" };
    let a = centimes.unsigned_abs();
    format!("{signe}{},{:02}", a / 100, a % 100)
}

/// Quantité en millièmes (`1,5`, `-2`).
#[must_use]
pub fn quantite(milliemes: i64) -> String {
    let signe = if milliemes < 0 { "-" } else { "" };
    let a = milliemes.unsigned_abs();
    let (entier, frac) = (a / 1000, a % 1000);
    if frac == 0 {
        return format!("{signe}{entier}");
    }
    let f = format!("{frac:03}");
    format!("{signe}{entier},{}", f.trim_end_matches('0'))
}

/// Taux de TVA en points de base (`5,5 %`).
#[must_use]
pub fn taux(points_de_base: u32) -> String {
    let (entier, frac) = (points_de_base / 100, points_de_base % 100);
    if frac == 0 {
        format!("{entier} %")
    } else {
        let f = format!("{frac:02}");
        format!("{entier},{} %", f.trim_end_matches('0'))
    }
}

/// Date et heure locales `JJ/MM/AAAA HH:MM`.
#[must_use]
pub fn date_heure(h: Horodatage, tz_min: i16) -> String {
    let local = h
        .ms_unix()
        .checked_add(i64::from(tz_min).saturating_mul(60_000))
        .and_then(|ms| Horodatage::depuis_ms_unix(ms).ok())
        .unwrap_or(h);
    let r = local.en_rfc3339();
    let part = |a: usize, b: usize| r.get(a..b).unwrap_or("??");
    format!(
        "{}/{}/{} {}:{}",
        part(8, 10),
        part(5, 7),
        part(0, 4),
        part(11, 13),
        part(14, 16)
    )
}

/// Découpe un texte en lignes d'au plus `largeur` caractères, aux espaces si possible.
fn decouper(texte: &str, largeur: usize) -> Vec<String> {
    // Retrait initial conservé sur chaque ligne (détail d'une ligne d'article).
    let retrait = texte.len() - texte.trim_start_matches(' ').len();
    if retrait > 0 && retrait < largeur {
        let prefixe = " ".repeat(retrait);
        return decouper(texte.trim_start_matches(' '), largeur - retrait)
            .into_iter()
            .map(|l| format!("{prefixe}{l}"))
            .collect();
    }
    let largeur = largeur.max(1);
    let mut lignes = Vec::new();
    let mut courante = String::new();
    for mot in texte.split(' ').filter(|m| !m.is_empty()) {
        let mut mot: Vec<char> = mot.chars().collect();
        loop {
            let n = courante.chars().count();
            let sep = usize::from(n > 0);
            if n + sep + mot.len() <= largeur {
                if sep == 1 {
                    courante.push(' ');
                }
                courante.extend(mot.iter());
                break;
            }
            if n > 0 {
                lignes.push(core::mem::take(&mut courante));
                continue;
            }
            // Mot plus long que la largeur : coupé.
            let reste = mot.split_off(largeur.min(mot.len()));
            lignes.push(mot.into_iter().collect());
            mot = reste;
            if mot.is_empty() {
                break;
            }
        }
    }
    if !courante.is_empty() || lignes.is_empty() {
        lignes.push(courante);
    }
    lignes
}

/// Rédaction d'un document : mise en page et mentions répétées.
struct Redacteur {
    colonnes: usize,
    elements: Vec<Element>,
    formation: bool,
    duplicata: Option<u32>,
}

impl Redacteur {
    fn pousser(&mut self, texte: String, gras: bool, double: bool, alignement: Alignement) {
        self.elements.push(Element::Ligne {
            texte,
            gras,
            double,
            alignement,
        });
    }

    fn texte(&mut self, texte: &str, gras: bool, alignement: Alignement) {
        for l in decouper(texte, self.colonnes) {
            self.pousser(l, gras, false, alignement);
        }
    }

    fn gauche(&mut self, texte: &str) {
        self.texte(texte, false, Alignement::Gauche);
    }

    fn centre(&mut self, texte: &str) {
        self.texte(texte, false, Alignement::Centre);
    }

    fn double(&mut self, texte: &str) {
        for l in decouper(texte, self.colonnes / 2) {
            self.pousser(l, true, true, Alignement::Centre);
        }
    }

    /// Libellé à gauche, valeur à droite ; le libellé trop long continue sur les lignes suivantes.
    fn deux_colonnes(&mut self, gauche: &str, droite: &str, gras: bool) {
        let ld = droite.chars().count();
        let lg = gauche.chars().count();
        if lg + 1 + ld <= self.colonnes {
            let espaces = self.colonnes - lg - ld;
            self.pousser(
                format!("{gauche}{}{droite}", " ".repeat(espaces)),
                gras,
                false,
                Alignement::Gauche,
            );
            return;
        }
        let largeur = self.colonnes.saturating_sub(ld + 1).max(1);
        let morceaux = decouper(gauche, largeur);
        for (i, m) in morceaux.iter().enumerate() {
            if i == 0 {
                let espaces = self.colonnes.saturating_sub(m.chars().count() + ld).max(1);
                self.pousser(
                    format!("{m}{}{droite}", " ".repeat(espaces)),
                    gras,
                    false,
                    Alignement::Gauche,
                );
            } else {
                self.pousser(m.clone(), gras, false, Alignement::Gauche);
            }
        }
    }

    fn separateur(&mut self) {
        self.elements.push(Element::Separateur);
    }

    /// Mentions répétées entre les blocs (formation, duplicata).
    fn filigranes(&self) -> Vec<Element> {
        let mut f = Vec::new();
        let mut mention = |texte: String| {
            f.push(Element::Ligne {
                texte,
                gras: true,
                double: false,
                alignement: Alignement::Centre,
            });
        };
        if self.formation {
            mention(MENTION_SIMULATION.to_owned());
        }
        if let Some(k) = self.duplicata {
            mention(format!("DUPLICATA n° {k}"));
        }
        f
    }

    /// Bandeaux en tête et en pied (double hauteur).
    fn bandeaux(&mut self) {
        if self.formation {
            self.double(MENTION_FORMATION);
        }
        if let Some(k) = self.duplicata {
            self.double(&format!("DUPLICATA n° {k}"));
        }
    }
}

fn en_tete(r: &mut Redacteur, t: &TicketCanonV1, document: &RefDocument) {
    let e = &t.etablissement;
    r.texte(&e.nom, true, Alignement::Centre);
    r.centre(&e.adresse);
    r.centre(&format!("SIRET {}", e.siret));
    r.centre(&format!("{} ({})", t.libelle_poste, t.poste));
    r.separateur();
    match (t.nature, &t.correction) {
        (NatureTicket::Annulation, Some(c)) => {
            r.double("ANNULATION");
            r.gauche(&format!("Annule le ticket n° {}", c.origine.numero));
        }
        (NatureTicket::Retour, Some(c)) => {
            r.double("RETOUR");
            r.gauche(&format!("Ticket d'origine n° {}", c.origine.numero));
        }
        _ => r.texte(
            match t.forme {
                FormeTicket::Ticket => "TICKET DE CAISSE",
                FormeTicket::Note => "NOTE",
            },
            true,
            Alignement::Centre,
        ),
    }
    if let Some(c) = &t.correction {
        let motif = match &c.motif {
            Some(m) => format!("Motif : {} ({m})", c.motif_code),
            None => format!("Motif : {}", c.motif_code),
        };
        r.gauche(&motif);
        if let Some(resp) = &c.responsable {
            r.gauche(&format!("Autorisé par : {}", resp.nom_affiche));
        }
    }
    r.deux_colonnes("Ticket n°", &document.numero, true);
    r.deux_colonnes("Date", &date_heure(t.horodatage, t.tz_min), false);
    if let Some(o) = &t.operateur {
        r.deux_colonnes("Opérateur", &o.nom_affiche, false);
    }
}

fn lignes(r: &mut Redacteur, t: &TicketCanonV1) {
    r.separateur();
    let mut articles = 0usize;
    for l in &t.lignes {
        if r.formation && articles > 0 && articles.is_multiple_of(LIGNES_ENTRE_SIMULATIONS) {
            r.texte(MENTION_SIMULATION, true, Alignement::Centre);
        }
        let retrait = if matches!(l.role, RoleLigne::Composant | RoleLigne::Option) {
            "  "
        } else {
            ""
        };
        r.deux_colonnes(&format!("{retrait}{}", l.libelle), &montant(l.brut), false);
        let mut detail = format!(
            "{retrait}  {} x {}",
            quantite(l.quantite_milli),
            montant(l.pu)
        );
        if let Some(bp) = l.taux_tva_bp {
            detail.push_str(&format!("  TVA {}", taux(bp)));
        }
        if let Some(n) = l.ref_num {
            detail.push_str(&format!("  (ligne {n} de l'original)"));
        }
        r.gauche(&detail);
        for rem in &l.remises {
            r.deux_colonnes(
                &format!("{retrait}  {}", rem.libelle),
                &montant(rem.montant.saturating_neg()),
                false,
            );
        }
        articles = articles.saturating_add(1);
    }
}

fn remises(r: &mut Redacteur, t: &TicketCanonV1) {
    if t.remises_globales.is_empty() {
        return;
    }
    r.separateur();
    for rem in &t.remises_globales {
        r.deux_colonnes(&rem.libelle, &montant(rem.montant.saturating_neg()), false);
    }
}

fn tva(r: &mut Redacteur, t: &TicketCanonV1) {
    r.separateur();
    let w = r.colonnes.saturating_sub(3) / 4;
    let col = |a: &str, b: &str, c: &str, d: &str| format!("{a:<w$} {b:>w$} {c:>w$} {d:>w$}");
    r.pousser(
        col("Taux", "HT", "TVA", "TTC"),
        true,
        false,
        Alignement::Gauche,
    );
    for l in &t.tva {
        let ligne = col(
            &taux(l.taux_tva_bp),
            &montant(l.montants.ht),
            &montant(l.montants.tva),
            &montant(l.montants.ttc),
        );
        r.pousser(ligne, false, false, Alignement::Gauche);
    }
}

fn totaux(r: &mut Redacteur, t: &TicketCanonV1) {
    r.separateur();
    r.deux_colonnes("Total HT", &montant(t.totaux.ht), false);
    r.deux_colonnes("Total TVA", &montant(t.totaux.tva), false);
    r.deux_colonnes("TOTAL TTC", &format!("{} €", montant(t.totaux.ttc)), true);
}

fn reglements(r: &mut Redacteur, t: &TicketCanonV1) {
    r.separateur();
    for g in &t.reglements {
        r.deux_colonnes(&g.moyen, &montant(g.montant), false);
        if g.rendu != 0 {
            r.deux_colonnes("  Rendu", &montant(g.rendu), false);
        }
    }
}

fn mentions_legales(r: &mut Redacteur, t: &TicketCanonV1, document: &RefDocument, g: &Gabarit) {
    r.separateur();
    if t.hors_ligne {
        r.centre("Émis hors ligne — non encore transmis");
    }
    let hash = document.hash.en_hex();
    r.centre(&format!("Empreinte {}", hash.get(..16).unwrap_or(&hash)));
    r.centre(&format!("Logiciel Tilo {}", t.version_logicielle.semver()));
    if !r.formation
        && let Some(m) = &g.mention_certification
    {
        r.centre(m);
    }
}

// F-FIS-16 : Mentions légales et de certification.
fn qr(r: &mut Redacteur, document: &RefDocument) {
    // Jamais de QR de vérification réel en formation (CL § 12.2).
    if r.formation {
        return;
    }
    r.elements.push(Element::Qr(format!(
        "tilo:v1:{}:{}:{}",
        document.source_id,
        document.seq.get(),
        document.hash.en_hex()
    )));
    r.centre("Vérifiable avec tilo-verify");
}

/// Met en page un ticket scellé selon un gabarit validé.
// F-PER-01 : Imprimante ticket ESC/POS.
pub fn rendre_ticket(
    ticket: &TicketCanonV1,
    document: &RefDocument,
    gabarit: &Gabarit,
    contexte: &ContexteRendu,
) -> Result<Document, ErreurPeripherique> {
    gabarit.valider()?;
    if document.source_id != ticket.poste {
        return Err(ErreurPeripherique::Donnee(
            "référence du document d'une autre source que le ticket".to_owned(),
        ));
    }
    let mut r = Redacteur {
        colonnes: gabarit.support.colonnes(),
        elements: Vec::new(),
        formation: ticket.mode == Mode::Formation,
        duplicata: contexte.duplicata.as_ref().map(|d| d.rang),
    };
    r.bandeaux();
    if let Some(d) = &contexte.duplicata {
        r.gauche(&format!(
            "Réimprimé le {} par {} — poste {}",
            date_heure(d.horodatage, d.tz_min),
            d.operateur,
            d.poste
        ));
        r.gauche(&format!(
            "Original n° {} émis le {}",
            document.numero,
            date_heure(ticket.horodatage, ticket.tz_min)
        ));
        r.gauche(&format!("Impression {}", d.identifiant_impression));
    }
    let mut contenu = false;
    for b in &gabarit.blocs {
        let debut = r.elements.len();
        match b {
            Bloc::EnTete => en_tete(&mut r, ticket, document),
            Bloc::Lignes => lignes(&mut r, ticket),
            Bloc::Remises => remises(&mut r, ticket),
            Bloc::Tva => tva(&mut r, ticket),
            Bloc::Totaux => totaux(&mut r, ticket),
            Bloc::Reglements => reglements(&mut r, ticket),
            Bloc::MentionsLegales => mentions_legales(&mut r, ticket, document, gabarit),
            Bloc::QrVerification => qr(&mut r, document),
            Bloc::TexteLibre { texte } => r.centre(texte),
        }
        // Mentions répétées entre deux blocs non vides.
        if r.elements.len() > debut {
            if contenu {
                let f = r.filigranes();
                r.elements.splice(debut..debut, f);
            }
            contenu = true;
        }
    }
    r.bandeaux();
    r.elements.push(Element::Coupe);
    Ok(Document {
        colonnes: r.colonnes,
        elements: r.elements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(montant(1524), "15,24");
        assert_eq!(montant(-5), "-0,05");
        assert_eq!(quantite(1500), "1,5");
        assert_eq!(quantite(-2000), "-2");
        assert_eq!(quantite(250), "0,25");
        assert_eq!(taux(550), "5,5 %");
        assert_eq!(taux(2000), "20 %");
        assert_eq!(taux(210), "2,1 %");
    }

    #[test]
    fn decoupage_aux_espaces() {
        assert_eq!(
            decouper("FORMATION - NE PAS ENCAISSER", 24),
            vec!["FORMATION - NE PAS", "ENCAISSER"]
        );
        assert_eq!(decouper("ABCDEFGHIJ", 4), vec!["ABCD", "EFGH", "IJ"]);
        assert_eq!(decouper("", 4), vec![""]);
    }
}
