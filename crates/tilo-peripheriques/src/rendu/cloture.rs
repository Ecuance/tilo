// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rendu des **clôtures** (Z journalier, M mensuelle, A d'exercice) exclusivement depuis leur
//! canon scellé, et du **rapport X** (non fiscal), avec la même mise en page (CL § 10.1, § 10.3 ;
//! LEG-CLOT-01 à 03, TECH-CLOT-02, LNE exig. 9).
//!
//! - Z / M / A : en-tête « TICKET Z — CLÔTURE JOURNALIÈRE N° k » (ou mensuelle, d'exercice),
//!   identifiant `<etab>-<poste>-Z<k>`, identité de l'établissement, période, déclenchement,
//!   couverture (plage de séquences, de tickets), CA HT / TVA / TTC, ventilation par taux, natures,
//!   moyens de paiement, espèces, compteurs, grand total de la période, cumuls à date, **grand
//!   total perpétuel**, clôture précédente, version logicielle, empreinte, QR de vérification et
//!   mentions de conformité ; « DUPLICATA n° k » et mentions de réimpression (INA § 8.2) ;
//! - X : titre « RAPPORT X — NON FISCAL — NE VAUT PAS CLÔTURE », heure du calcul, tête de chaîne
//!   couverte ; agrégats calculés par le **même moteur** que le Z (`tilo_fiscal::cloture::agreger`,
//!   contre-preuve INV-CLO-16) ;
//! - formation : bandeaux « FORMATION - NE PAS ENCAISSER », ni QR ni mention de certification
//!   (CL § 12.2, CLAUDE.md règle 4).
//!
//! Le gabarit des clôtures est versionné ([`GabaritCloture`]) : son identité `{id, version, hash}`
//! est scellée dans chaque enregistrement `IMPRESSION` d'une clôture (D-MET-14).

use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::cloture::{Agregats, ClotureCanonV1, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::impression::GabaritRef;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{NatureSource, SourceId, TypeEnr};
use tilo_fiscal::session::Especes;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Etablissement, NatureTicket, RefDocument, numero_document};

use super::{ContexteRendu, Document, Element, Redacteur, date_heure, montant, taux};
use crate::ErreurPeripherique;
use crate::escpos::Alignement;
use crate::gabarit::{MOTEUR_RENDU_V, Support};

/// Titre imprimé d'un rapport X (CL § 10.3).
pub const TITRE_RAPPORT_X: &str = "RAPPORT X — NON FISCAL — NE VAUT PAS CLÔTURE";

/// Mention de conformité imprimée sur chaque clôture réelle (CGI art. 286 I 3° bis ;
/// LEG-INALT-01, LEG-CLOT-05).
pub const MENTION_INALTERABILITE: &str =
    "Clôture scellée (SHA-512, ML-DSA-87 + ECDSA P-384), non modifiable";

/// Mention de conservation (loi n° 2026-534, CLAUDE.md règle 6).
pub const MENTION_CONSERVATION: &str = "Conservée 10 ans au moins (LEG-CONS-01)";

/// Rubriques d'une clôture imprimée, dans l'ordre (contenu canonique du gabarit).
const RUBRIQUES: [&str; 11] = [
    "EN_TETE",
    "PERIODE",
    "COUVERTURE",
    "CA_TVA",
    "NATURES",
    "MOYENS",
    "ESPECES",
    "COMPTEURS",
    "GRANDS_TOTAUX",
    "PRECEDENTE",
    "MENTIONS_LEGALES",
];

/// Gabarit versionné des clôtures et du rapport X (déclaratif : seules la largeur et la mention
/// de certification varient ; les rubriques sont générées par le code, I-REF-17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GabaritCloture {
    /// Identifiant stable.
    pub id: String,
    /// Version (≥ 1) : toute modification crée une nouvelle version.
    pub version: u32,
    /// Support.
    pub support: Support,
    /// Mention de certification (LNE exig. 9), absente tant que le logiciel n'est pas certifié ;
    /// jamais imprimée en formation.
    pub mention_certification: Option<String>,
}

impl GabaritCloture {
    /// Gabarit de clôture livré pour un support (version 1).
    #[must_use]
    pub fn livre(support: Support) -> Self {
        let id = match support {
            Support::Escpos80 => "TILO-CLOTURE-ESCPOS-80",
            Support::Escpos58 => "TILO-CLOTURE-ESCPOS-58",
        };
        GabaritCloture {
            id: id.to_owned(),
            version: 1,
            support,
            mention_certification: None,
        }
    }

    /// Contrôles : identité, mention de certification imprimable.
    pub fn valider(&self) -> Result<(), ErreurPeripherique> {
        if self.id.is_empty() || self.id.chars().count() > 64 || self.version == 0 {
            return Err(ErreurPeripherique::Gabarit(
                "identifiant (1 à 64 caractères) et version ≥ 1 exigés".to_owned(),
            ));
        }
        if let Some(m) = &self.mention_certification
            && (m.is_empty() || m.chars().count() > 200 || m.chars().any(char::is_control))
        {
            return Err(ErreurPeripherique::Gabarit(
                "mention de certification vide, trop longue ou avec caractère de contrôle"
                    .to_owned(),
            ));
        }
        Ok(())
    }

    /// Contenu canonique (base de l'empreinte).
    #[must_use]
    pub fn valeur(&self) -> ValeurCanonique {
        let mut paires = vec![
            ("id", ValeurCanonique::chaine(&self.id)),
            ("version", ValeurCanonique::Entier(i64::from(self.version))),
            ("document", ValeurCanonique::chaine("CLOTURE")),
            ("support", ValeurCanonique::chaine(self.support.code())),
            (
                "moteur_rendu_v",
                ValeurCanonique::Entier(i64::from(MOTEUR_RENDU_V)),
            ),
            (
                "rubriques",
                ValeurCanonique::Tableau(
                    RUBRIQUES
                        .iter()
                        .map(|r| ValeurCanonique::chaine(r))
                        .collect(),
                ),
            ),
        ];
        if let Some(m) = &self.mention_certification {
            paires.push(("mention_certification", ValeurCanonique::chaine(m)));
        }
        ValeurCanonique::objet(paires)
    }

    /// Identité scellée `{id, version, hash}` (D-MET-14), après validation.
    pub fn reference(&self) -> Result<GabaritRef, ErreurPeripherique> {
        self.valider()?;
        let octets = canon::encoder(&self.valeur())
            .map_err(|e| ErreurPeripherique::Gabarit(e.to_string()))?;
        Ok(GabaritRef {
            id: self.id.clone(),
            version: self.version,
            hash: sha512(&octets),
        })
    }
}

/// Date `JJ/MM/AAAA` d'une journée commerciale.
fn date(d: DateMetier) -> String {
    let t = d.en_texte();
    let part = |a: usize, b: usize| t.get(a..b).unwrap_or("??");
    format!("{}/{}/{}", part(8, 10), part(5, 7), part(0, 4))
}

/// Seize premiers caractères d'une empreinte hexadécimale.
fn court(hash: &str) -> &str {
    hash.get(..16).unwrap_or(hash)
}

/// Lettre d'un niveau de clôture dans son identifiant.
const fn lettre(n: Niveau) -> char {
    match n {
        Niveau::J => 'Z',
        Niveau::M => 'M',
        Niveau::A => 'A',
    }
}

/// Identifiant imprimé d'une clôture : `<etab>-<poste>-Z<k>` (`M…`, `A…` ; formation
/// `F-<etab>-<poste>-Z<k>`), format proposé D-INA-10 (INA § 5.3).
#[must_use]
pub fn identifiant_cloture(source: &SourceId, niveau: Niveau, numero_niveau: u64) -> String {
    let s = source.as_str();
    let base = match source.nature() {
        NatureSource::Poste => s.strip_prefix("P-").unwrap_or(s),
        _ => s,
    };
    format!("{base}-{}{numero_niveau:08}", lettre(niveau))
}

/// Titre d'une clôture (CL § 10.1, point 1).
fn titre(n: Niveau, numero: u64) -> String {
    match n {
        Niveau::J => format!("TICKET Z — CLÔTURE JOURNALIÈRE N° {numero}"),
        Niveau::M => format!("CLÔTURE MENSUELLE N° {numero}"),
        Niveau::A => format!("CLÔTURE D'EXERCICE N° {numero}"),
    }
}

fn libelle_declenchement(code: &str) -> &'static str {
    match code {
        "MANUEL" => "Clôture manuelle",
        "AUTO_HEURE_FIXE" => "Clôture automatique",
        "SECOURS" => "Clôture de secours (journée non clôturée)",
        "CASCADE" => "Clôture en cascade",
        "SERVEUR" => "Clôture du serveur",
        _ => "Clôture groupée",
    }
}

fn libelle_nature(n: NatureTicket) -> &'static str {
    match n {
        NatureTicket::Vente => "Ventes",
        NatureTicket::Annulation => "Annulations",
        NatureTicket::Retour => "Retours",
    }
}

fn redacteur(colonnes: usize, formation: bool, duplicata: Option<u32>) -> Redacteur {
    Redacteur {
        colonnes,
        elements: Vec::new(),
        formation,
        duplicata,
    }
}

/// Insère les filigranes (formation, duplicata) entre les rubriques non vides.
fn rubrique(r: &mut Redacteur, contenu: &mut bool, f: impl FnOnce(&mut Redacteur)) {
    let debut = r.elements.len();
    f(r);
    if r.elements.len() > debut {
        if *contenu {
            let fil = r.filigranes();
            r.elements.splice(debut..debut, fil);
        }
        *contenu = true;
    }
}

fn identite(r: &mut Redacteur, e: &Etablissement, libelle_poste: &str, poste: &SourceId) {
    r.texte(&e.nom, true, Alignement::Centre);
    r.centre(&e.adresse);
    r.centre(&format!("SIRET {}", e.siret));
    r.centre(&format!("{libelle_poste} ({poste})"));
}

/// CA, TVA par taux, natures et remises (même mise en page pour le Z et le X, INV-CLO-16).
fn bloc_ca(r: &mut Redacteur, a: &Agregats) {
    r.separateur();
    r.texte("CHIFFRE D'AFFAIRES", true, Alignement::Gauche);
    r.deux_colonnes("Total HT", &montant(a.ca.ht), false);
    r.deux_colonnes("Total TVA", &montant(a.ca.tva), false);
    r.deux_colonnes("TOTAL TTC", &format!("{} €", montant(a.ca.ttc)), true);
    let w = r.colonnes.saturating_sub(3) / 4;
    let col = |a: &str, b: &str, c: &str, d: &str| format!("{a:<w$} {b:>w$} {c:>w$} {d:>w$}");
    r.pousser(
        col("Taux", "Base HT", "TVA", "TTC"),
        true,
        false,
        Alignement::Gauche,
    );
    for (bp, t) in &a.tva {
        let ligne = col(
            &taux(*bp),
            &montant(t.base_ht),
            &montant(t.tva),
            &montant(t.ttc),
        );
        r.pousser(ligne, false, false, Alignement::Gauche);
    }
}

fn bloc_natures(r: &mut Redacteur, a: &Agregats) {
    r.separateur();
    for (n, t) in &a.natures {
        r.deux_colonnes(
            &format!("{} ({})", libelle_nature(*n), t.nb),
            &montant(t.montants.ttc),
            false,
        );
    }
    r.deux_colonnes("Remises de ligne", &montant(a.remises.lignes), false);
    r.deux_colonnes("Remises de ticket", &montant(a.remises.globales_ttc), false);
}

fn bloc_moyens(r: &mut Redacteur, a: &Agregats) {
    r.separateur();
    r.texte("MOYENS DE PAIEMENT", true, Alignement::Gauche);
    if a.reglements.is_empty() {
        r.gauche("Aucun règlement");
    }
    let mut net_total = 0i64;
    for (moyen, t) in &a.reglements {
        r.deux_colonnes(&format!("{moyen} ({})", t.nb), &montant(t.net), true);
        r.deux_colonnes("  Encaissé", &montant(t.encaisse), false);
        if t.rendu != 0 {
            r.deux_colonnes("  Rendu", &montant(t.rendu), false);
        }
        net_total = net_total.saturating_add(t.net);
    }
    r.deux_colonnes("Total encaissé net", &montant(net_total), true);
}

fn bloc_especes(r: &mut Redacteur, e: Option<&Especes>, sessions: Option<(i64, i64)>) {
    r.separateur();
    r.texte("ESPÈCES", true, Alignement::Gauche);
    let Some(e) = e else {
        r.gauche("Aucune session de caisse");
        return;
    };
    if let Some((nb, forcees)) = sessions {
        r.deux_colonnes(
            "Sessions (dont fermées d'office)",
            &format!("{nb} ({forcees})"),
            false,
        );
    }
    r.deux_colonnes("Fond de caisse", &montant(e.fond_ouverture), false);
    r.deux_colonnes("Encaissé net", &montant(e.encaisse_net), false);
    r.deux_colonnes("Apports", &montant(e.apports), false);
    r.deux_colonnes("Prélèvements", &montant(e.prelevements), false);
    r.deux_colonnes("Dépenses", &montant(e.depenses), false);
    if e.transferts != 0 {
        r.deux_colonnes("Transferts", &montant(e.transferts), false);
    }
    r.deux_colonnes("Attendu", &montant(e.attendu), true);
    match (e.compte, e.ecart) {
        (Some(c), Some(ec)) => {
            r.deux_colonnes("Compté", &montant(c), false);
            r.deux_colonnes("Écart", &montant(ec), true);
        }
        _ => r.gauche("Comptage non effectué"),
    }
}

fn bloc_compteurs(r: &mut Redacteur, a: &Agregats) {
    r.separateur();
    r.texte("COMPTEURS", true, Alignement::Gauche);
    let c = &a.compteurs;
    for (n, nb) in &c.tickets {
        r.deux_colonnes(&format!("Tickets {}", n.code()), &nb.to_string(), false);
    }
    r.deux_colonnes("Notes", &c.notes.to_string(), false);
    r.deux_colonnes(
        "Tickets émis hors ligne",
        &c.tickets_hors_ligne.to_string(),
        false,
    );
    r.deux_colonnes(
        "Corrections de périodes antérieures",
        &c.corrections_periodes_anterieures.to_string(),
        false,
    );
}

fn qr(r: &mut Redacteur, source: &str, seq: u64, hash: &str) {
    if r.formation {
        return;
    }
    r.elements
        .push(Element::Qr(format!("tilo:v1:{source}:{seq}:{hash}")));
    r.centre("Vérifiable avec tilo-verify");
}

fn terminer(mut r: Redacteur) -> Document {
    r.bandeaux();
    r.elements.push(Element::Coupe);
    Document {
        colonnes: r.colonnes,
        elements: r.elements,
    }
}

/// Met en page une clôture scellée (Z, M, A) selon le gabarit des clôtures. `document` est la
/// référence de l'enregistrement `CLOTURE` (source, seq, hash).
pub fn rendre_cloture(
    cloture: &ClotureCanonV1,
    document: &RefDocument,
    gabarit: &GabaritCloture,
    contexte: &ContexteRendu,
) -> Result<Document, ErreurPeripherique> {
    gabarit.valider()?;
    if let Some(s) = &cloture.cible.source_id
        && *s != document.source_id
    {
        return Err(ErreurPeripherique::Donnee(
            "référence du document d'une autre source que la clôture".to_owned(),
        ));
    }
    let c = cloture;
    let mut r = redacteur(
        gabarit.support.colonnes(),
        c.mode == Mode::Formation,
        contexte.duplicata.as_ref().map(|d| d.rang),
    );
    let identifiant = identifiant_cloture(&document.source_id, c.niveau, c.numero_niveau);
    r.bandeaux();
    if let Some(d) = &contexte.duplicata {
        r.gauche(&format!(
            "Réimprimé le {} par {} — poste {}",
            date_heure(d.horodatage, d.tz_min),
            d.operateur,
            d.poste
        ));
        r.gauche(&format!(
            "Original n° {identifiant} émis le {}",
            date_heure(c.horodatage, c.tz_min)
        ));
        r.gauche(&format!("Impression {}", d.identifiant_impression));
    }
    let mut contenu = false;
    rubrique(&mut r, &mut contenu, |r| {
        r.double(&titre(c.niveau, c.numero_niveau));
        r.centre(&identifiant);
        r.separateur();
        identite(r, &c.etablissement, "Poste", &document.source_id);
    });
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        if c.date_debut == c.date_fin {
            r.deux_colonnes("Journée commerciale", &date(c.date_debut), false);
        } else {
            r.deux_colonnes(
                "Période",
                &format!("{} au {}", date(c.date_debut), date(c.date_fin)),
                false,
            );
        }
        r.deux_colonnes("Exercice", &c.exercice.id, false);
        r.deux_colonnes("Émise le", &date_heure(c.horodatage, c.tz_min), false);
        let mut decl = libelle_declenchement(c.declenchement.code()).to_owned();
        if let Some(o) = &c.operateur {
            decl.push_str(&format!(" par {}", o.nom_affiche));
        }
        r.gauche(&decl);
        if let Some(sessions) = &c.sessions {
            let forcees = sessions.iter().filter(|s| s.forcee).count();
            r.deux_colonnes(
                "Sessions couvertes (fermées d'office)",
                &format!("{} ({forcees})", sessions.len()),
                false,
            );
        }
    });
    rubrique(&mut r, &mut contenu, |r| {
        if let Some(cv) = &c.couverture {
            r.separateur();
            r.deux_colonnes(
                "Séquences",
                &format!("{} à {}", cv.seq_debut.get(), cv.seq_fin.get()),
                false,
            );
            r.deux_colonnes("Enregistrements", &cv.nb_enregistrements.to_string(), false);
            if let Some(p) = cv.plages.iter().find(|p| p.type_enr == TypeEnr::TICKET) {
                r.gauche(&format!(
                    "Tickets n° {} à {}",
                    numero_document(&document.source_id, p.de),
                    numero_document(&document.source_id, p.a)
                ));
            }
        }
        if let Some((inclusions, _)) = &c.inclusions {
            r.separateur();
            r.deux_colonnes("Clôtures incluses", &inclusions.len().to_string(), false);
        }
    });
    rubrique(&mut r, &mut contenu, |r| bloc_ca(r, &c.agregats));
    rubrique(&mut r, &mut contenu, |r| bloc_natures(r, &c.agregats));
    rubrique(&mut r, &mut contenu, |r| bloc_moyens(r, &c.agregats));
    rubrique(&mut r, &mut contenu, |r| {
        bloc_especes(
            r,
            c.especes.as_ref().map(|e| &e.especes),
            c.especes
                .as_ref()
                .map(|e| (e.nb_sessions, e.nb_sessions_forcees)),
        );
    });
    rubrique(&mut r, &mut contenu, |r| bloc_compteurs(r, &c.agregats));
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        r.texte("GRANDS TOTAUX", true, Alignement::Gauche);
        r.deux_colonnes("GT de la période TTC", &montant(c.gt_periode.ttc), true);
        if let Some(m) = c.cumuls_a_date.mois {
            r.deux_colonnes("Cumul mois à date TTC", &montant(m.ttc), false);
        }
        if let Some(e) = c.cumuls_a_date.exercice {
            r.deux_colonnes("Cumul exercice à date TTC", &montant(e.ttc), false);
        }
        let p = &c.perpetuel;
        r.deux_colonnes("GT perpétuel TTC", &montant(p.ttc), true);
        r.deux_colonnes("GT perpétuel HT", &montant(p.ht), false);
        r.deux_colonnes("GT perpétuel absolu TTC", &montant(p.abs_ttc), false);
        r.deux_colonnes("Mise en service", &date(p.mise_en_service), false);
    });
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        match &c.precedente {
            Some(p) => {
                let h = p.hash.en_hex();
                r.deux_colonnes(
                    &format!("{} précédente n° {}", lettre(c.niveau), p.numero_niveau),
                    court(&h),
                    false,
                );
            }
            None => r.gauche("Première clôture de ce niveau"),
        }
    });
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        let h = document.hash.en_hex();
        r.centre(&format!("Empreinte {}", court(&h)));
        r.centre(&format!("Logiciel Tilo {}", c.version_logicielle.semver()));
        if !r.formation {
            r.centre(MENTION_INALTERABILITE);
            r.centre(MENTION_CONSERVATION);
            if let Some(m) = &gabarit.mention_certification {
                r.centre(m);
            }
        }
        qr(r, document.source_id.as_str(), document.seq.get(), &h);
    });
    Ok(terminer(r))
}

/// Données d'un rapport X calculé sur l'intervalle ouvert de la chaîne (CL § 10.3).
#[derive(Clone, Debug)]
pub struct DonneesRapportX<'a> {
    /// Mode de la chaîne.
    pub mode: Mode,
    /// Établissement.
    pub etablissement: &'a Etablissement,
    /// Source.
    pub poste: &'a SourceId,
    /// Libellé du poste.
    pub libelle_poste: &'a str,
    /// Heure du calcul.
    pub horodatage: Horodatage,
    /// Décalage local en minutes.
    pub tz_min: i16,
    /// Journée commerciale courante.
    pub date_metier: DateMetier,
    /// Opérateur qui a demandé le rapport.
    pub operateur: Option<&'a str>,
    /// Première position couverte (absente : aucune activité depuis le dernier Z).
    pub seq_debut: Option<u64>,
    /// Tête de chaîne couverte.
    pub seq_fin_couvert: u64,
    /// Nombre d'enregistrements couverts.
    pub nb_enregistrements: u64,
    /// Agrégats (moteur unique `agreger`).
    pub agregats: &'a Agregats,
    /// Espèces de la session ouverte, le cas échéant.
    pub especes: Option<&'a Especes>,
    /// Dernier Z : numéro et empreinte (hex).
    pub dernier_z: Option<(u64, String)>,
    /// Version logicielle.
    pub version_logicielle: &'a VersionLogicielle,
}

/// Met en page un rapport X (non fiscal) avec la même présentation que le Z.
pub fn rendre_rapport_x(
    x: &DonneesRapportX<'_>,
    gabarit: &GabaritCloture,
) -> Result<Document, ErreurPeripherique> {
    gabarit.valider()?;
    let mut r = redacteur(gabarit.support.colonnes(), x.mode == Mode::Formation, None);
    r.bandeaux();
    let mut contenu = false;
    rubrique(&mut r, &mut contenu, |r| {
        r.double("RAPPORT X");
        r.texte(TITRE_RAPPORT_X, true, Alignement::Centre);
        r.separateur();
        identite(r, x.etablissement, x.libelle_poste, x.poste);
    });
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        r.deux_colonnes("Journée commerciale", &date(x.date_metier), false);
        r.deux_colonnes("Calculé le", &date_heure(x.horodatage, x.tz_min), false);
        if let Some(o) = x.operateur {
            r.deux_colonnes("Demandé par", o, false);
        }
        match x.seq_debut {
            Some(d) => r.deux_colonnes("Séquences", &format!("{d} à {}", x.seq_fin_couvert), false),
            None => r.gauche("Aucune activité depuis la dernière clôture"),
        }
        r.deux_colonnes("Tête couverte", &x.seq_fin_couvert.to_string(), false);
        r.deux_colonnes("Enregistrements", &x.nb_enregistrements.to_string(), false);
        match &x.dernier_z {
            Some((n, h)) => r.deux_colonnes(&format!("Depuis le Z n° {n}"), court(h), false),
            None => r.gauche("Depuis la mise en service"),
        }
    });
    rubrique(&mut r, &mut contenu, |r| bloc_ca(r, x.agregats));
    rubrique(&mut r, &mut contenu, |r| bloc_natures(r, x.agregats));
    rubrique(&mut r, &mut contenu, |r| bloc_moyens(r, x.agregats));
    rubrique(&mut r, &mut contenu, |r| bloc_especes(r, x.especes, None));
    rubrique(&mut r, &mut contenu, |r| bloc_compteurs(r, x.agregats));
    rubrique(&mut r, &mut contenu, |r| {
        r.separateur();
        r.texte(TITRE_RAPPORT_X, true, Alignement::Centre);
        r.centre(&format!("Logiciel Tilo {}", x.version_logicielle.semver()));
    });
    Ok(terminer(r))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn gabarit_cloture_versionne() {
        let a = GabaritCloture::livre(Support::Escpos80)
            .reference()
            .unwrap();
        let b = GabaritCloture::livre(Support::Escpos58)
            .reference()
            .unwrap();
        assert_ne!(a.hash, b.hash);
        let mut g = GabaritCloture::livre(Support::Escpos80);
        g.mention_certification = Some("Système de caisse certifié".to_owned());
        assert_ne!(g.reference().unwrap().hash, a.hash);
        g.version = 0;
        assert!(g.reference().is_err());
    }

    #[test]
    fn identifiants_et_dates() {
        let p = SourceId::nouveau("P-E01-P01").unwrap();
        assert_eq!(identifiant_cloture(&p, Niveau::J, 73), "E01-P01-Z00000073");
        let f = SourceId::nouveau("F-E01-P01").unwrap();
        assert_eq!(identifiant_cloture(&f, Niveau::M, 2), "F-E01-P01-M00000002");
        assert_eq!(
            date(DateMetier::nouvelle(2027, 1, 4).unwrap()),
            "04/01/2027"
        );
    }

    #[test]
    fn rapport_x_non_fiscal() {
        let e = Etablissement {
            siren: tilo_fiscal::numerotation::Siren::nouveau("123456789").unwrap(),
            siret: "12345678900017".to_owned(),
            nom: "Boutique".to_owned(),
            adresse: "1 rue de l'Exemple".to_owned(),
        };
        let p = SourceId::nouveau("P-E01-P01").unwrap();
        let a = Agregats::vide();
        let v = VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap();
        let x = DonneesRapportX {
            mode: Mode::Reel,
            etablissement: &e,
            poste: &p,
            libelle_poste: "Caisse 1",
            horodatage: Horodatage::depuis_ms_unix(1_799_029_800_000).unwrap(),
            tz_min: 60,
            date_metier: DateMetier::nouvelle(2027, 1, 3).unwrap(),
            operateur: Some("Camille"),
            seq_debut: None,
            seq_fin_couvert: 12,
            nb_enregistrements: 0,
            agregats: &a,
            especes: None,
            dernier_z: None,
            version_logicielle: &v,
        };
        let doc = rendre_rapport_x(&x, &GabaritCloture::livre(Support::Escpos80)).unwrap();
        let texte = doc.en_texte();
        assert!(texte.contains(TITRE_RAPPORT_X));
        assert!(!texte.contains("[QR"), "jamais de QR sur un rapport X");
        assert!(!texte.contains(MENTION_INALTERABILITE));
        let formation = DonneesRapportX {
            mode: Mode::Formation,
            ..x
        };
        let t = rendre_rapport_x(&formation, &GabaritCloture::livre(Support::Escpos58))
            .unwrap()
            .en_texte();
        // Mention en double largeur (caractères espacés dans l'aperçu texte).
        let compact: String = t.split_whitespace().collect();
        assert!(compact.contains("FORMATION-NEPASENCAISSER"), "{t}");
    }
}
