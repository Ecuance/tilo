// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Canon de l'enregistrement fiscal `FACTURE` (`FactureCanonV1`, `t = "FACTURE"`, `v = 1` ; MS
//! § 3.4.3, TECH-EINV-02).
//!
//! Une facture est un **document distinct du ticket**, à numérotation chronologique continue
//! propre (`num_doc` du type `FACTURE` dans la chaîne émettrice, LEG-EINV-05) : elle référence
//! un ou plusieurs tickets **par leur empreinte** sans les modifier, recopie leurs lignes et leur
//! TVA (aucun recalcul, TECH-CAT-21), n'entre dans aucun total de clôture (CL § 3.1 : le CA vient
//! des tickets) et ne se corrige que par un **avoir** (nature `AVOIR` : montants opposés, numéro,
//! date et empreinte de la facture d'origine, motif ; LEG-EINV-06, LEG-INALT-01).
//!
//! Objet fermé (lecture stricte) : `t`, `v`, `mode`, `nature`, `numero`, `date_emission`,
//! `horodatage`, `cadre` (BT-23), `categorie` (`LB`, `PS`, `LBPS`), `devise`, `vendeur`,
//! `client`, `tickets[]`, `origine?`, `motif?`, `livraison {du, au}`, `lignes[]`, `tva[]`,
//! `totaux`, `deja_paye`, `conditions`, `option_debits`, `auteur`, `version_logicielle`.
//! Montants en centimes signés, quantités en millièmes, taux en points de base.

use std::collections::{BTreeMap, BTreeSet};

use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::{self, CANON_V, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{NatureSource, Seq, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::Signataire;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Montants, numero_document};

use crate::client::{ErreurClient, Partie};
use crate::lecture::{Ecrivain, ErreurLecture, Lecteur, erreur};
use crate::montants::plus;

/// Devise unique admise.
pub const DEVISE: &str = "EUR";

/// Longueur maximale d'un libellé, d'un motif ou d'une mention.
pub const TEXTE_MAX: usize = 200;

/// Catégories de TVA UNTDID 5305 admises (EN 16931, BT-151 / BT-118).
pub const CATEGORIES_TVA: [&str; 9] = ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

/// Indemnité forfaitaire pour frais de recouvrement due par un professionnel en retard de
/// paiement (40 €, C. com. D. 441-5), en centimes.
pub const INDEMNITE_FORFAITAIRE: i64 = 4_000;

/// Erreur de construction, de lecture, de contrôle ou de scellement d'une facture.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurFacture {
    /// Canon illisible (schéma fermé).
    #[error("FACTURE illisible : {0}")]
    Lecture(#[from] ErreurLecture),
    /// Vendeur ou client invalide.
    #[error("FACTURE : partie invalide : {0}")]
    Partie(#[from] ErreurClient),
    /// Règle violée (exigence citée).
    #[error("FACTURE : {detail} ({exigence})")]
    Regle {
        /// Exigence ou invariant.
        exigence: &'static str,
        /// Détail.
        detail: String,
    },
    /// Encodage canonique ou scellement impossible.
    #[error("FACTURE : {0}")]
    Technique(String),
}

pub(crate) fn regle(exigence: &'static str, detail: impl Into<String>) -> ErreurFacture {
    ErreurFacture::Regle {
        exigence,
        detail: detail.into(),
    }
}

fn exiger(condition: bool, exigence: &'static str, detail: &str) -> Result<(), ErreurFacture> {
    if condition {
        Ok(())
    } else {
        Err(regle(exigence, detail))
    }
}

fn texte_ok(t: &str, max: usize) -> bool {
    !t.is_empty()
        && t.chars().count() <= max
        && t.trim() == t
        && canon::normaliser_texte(t) == t
        && canon::verifier_texte(t).is_ok()
}

fn code_ok(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= 32
        && t.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

macro_rules! enumeration {
    ($(#[$doc:meta])* $nom:ident { $($(#[$vdoc:meta])* $var:ident = $code:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $nom {
            $($(#[$vdoc])* $var),+
        }

        impl $nom {
            /// Toutes les valeurs.
            pub const TOUS: &'static [$nom] = &[$($nom::$var),+];

            /// Code canonique.
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    $($nom::$var => $code),+
                }
            }

            /// Lit un code canonique.
            #[must_use]
            pub fn depuis_code(code: &str) -> Option<Self> {
                Self::TOUS.iter().copied().find(|v| v.code() == code)
            }
        }
    };
}

enumeration!(
    /// Nature de la facture.
    NatureFacture {
        /// Facture (montants positifs ; BT-3 = 380).
        Facture = "FACTURE",
        /// Facture d'avoir (montants opposés à ceux de l'originale ; BT-3 = 381).
        Avoir = "AVOIR",
    }
);

enumeration!(
    /// Catégorie de l'opération (nouvelle mention, LEG-EINV-05).
    CategorieOperation {
        /// Livraison de biens.
        Biens = "LB",
        /// Prestation de services.
        Services = "PS",
        /// Biens et services.
        Mixte = "LBPS",
    }
);

enumeration!(
    /// Cadre de facturation (BT-23). Une facture issue de tickets de caisse est émise au cadre
    /// « TVA déjà collectée » : la vente figure déjà dans l'e-reporting B2C préparé depuis les
    /// Z (LEG-EINV-10, D-FAC-07).
    CadreFacturation {
        /// Livraison de biens, TVA déjà collectée.
        TvaDejaCollecteeBiens = "B7",
        /// Prestation de services, TVA déjà collectée.
        TvaDejaCollecteeServices = "S7",
    }
);

impl CategorieOperation {
    /// Catégorie déduite des natures d'opération des lignes (`BIEN` / `SERVICE`).
    #[must_use]
    pub fn depuis_natures<'a>(natures: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let (mut biens, mut services) = (false, false);
        for n in natures {
            match n {
                "BIEN" => biens = true,
                "SERVICE" => services = true,
                _ => return None,
            }
        }
        match (biens, services) {
            (true, false) => Some(CategorieOperation::Biens),
            (false, true) => Some(CategorieOperation::Services),
            (true, true) => Some(CategorieOperation::Mixte),
            (false, false) => None,
        }
    }

    /// Cadre « TVA déjà collectée » correspondant (opération mixte : `B7`, D-FAC-07).
    #[must_use]
    pub const fn cadre(self) -> CadreFacturation {
        match self {
            CategorieOperation::Services => CadreFacturation::TvaDejaCollecteeServices,
            CategorieOperation::Biens | CategorieOperation::Mixte => {
                CadreFacturation::TvaDejaCollecteeBiens
            }
        }
    }

    /// Libellé imprimé.
    #[must_use]
    pub const fn libelle(self) -> &'static str {
        match self {
            CategorieOperation::Biens => "Livraison de biens",
            CategorieOperation::Services => "Prestation de services",
            CategorieOperation::Mixte => "Livraison de biens et prestation de services",
        }
    }
}

/// Ticket facturé : référence cryptographique, journée et total TTC recopiés.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefTicketFacture {
    /// Source du ticket (poste).
    pub source_id: SourceId,
    /// Position dans la chaîne du poste.
    pub seq: Seq,
    /// Numéro imprimé du ticket.
    pub numero: String,
    /// Empreinte du ticket (fige son contenu).
    pub hash: Empreinte512,
    /// Journée commerciale du ticket (date de la livraison ou de la prestation).
    pub date_metier: DateMetier,
    /// Total TTC du ticket.
    pub ttc: i64,
}

/// Facture d'origine d'un avoir (LEG-EINV-06 : numéro et date ; empreinte : I-INA-06).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefFactureOrigine {
    /// Source émettrice de l'originale.
    pub source_id: SourceId,
    /// Position de l'originale.
    pub seq: Seq,
    /// Numéro de l'originale.
    pub numero: String,
    /// Empreinte de l'originale.
    pub hash: Empreinte512,
    /// Date d'émission de l'originale.
    pub date_emission: DateMetier,
}

/// Ligne de facture, recopiée d'une ligne de ticket (montants nets de remise).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigneFacture {
    /// Numéro de ligne (1, 2, …, contigu).
    pub num: u32,
    /// Rang (1-basé) du ticket d'origine dans `tickets`.
    pub ticket: u32,
    /// Désignation.
    pub libelle: String,
    /// Quantité en millièmes.
    pub quantite_milli: i64,
    /// Unité (code du ticket : `PIECE`, `KG`, `LITRE`…).
    pub unite: String,
    /// Nature de l'opération (`BIEN` ou `SERVICE`).
    pub nature_operation: String,
    /// Taux de TVA en points de base.
    pub taux_tva_bp: u32,
    /// Catégorie de TVA UNTDID 5305 (`S`, `Z`, `E`…).
    pub categorie_tva: String,
    /// Code de motif d'exonération (VATEX), le cas échéant.
    pub vatex: Option<String>,
    /// Mention légale recopiée du ticket (motif d'exonération : LEG-EINV-05), le cas échéant.
    /// Champ omis du canon quand il est absent : une facture scellée avant son ajout garde les
    /// mêmes octets.
    pub mention: Option<String>,
    /// Montants nets (HT, TVA, TTC).
    pub montants: Montants,
}

/// Ventilation de la TVA par (taux, catégorie).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvaFacture {
    /// Taux en points de base.
    pub taux_tva_bp: u32,
    /// Catégorie UNTDID 5305.
    pub categorie_tva: String,
    /// Code VATEX commun aux lignes, le cas échéant.
    pub vatex: Option<String>,
    /// Base HT, TVA, TTC.
    pub montants: Montants,
}

/// Conditions de paiement et mentions B2B (C. com. L. 441-9 et L. 441-10 ; LEG-EINV-05).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conditions {
    /// Taux des pénalités de retard (mention).
    pub penalites: String,
    /// Indemnité forfaitaire pour frais de recouvrement, en centimes (40 €).
    pub indemnite_forfaitaire: i64,
    /// Conditions d'escompte (mention).
    pub escompte: String,
}

impl Default for Conditions {
    fn default() -> Self {
        Conditions {
            penalites: "En cas de retard de paiement, pénalités au taux de trois fois le taux \
                        d'intérêt légal"
                .to_owned(),
            indemnite_forfaitaire: INDEMNITE_FORFAITAIRE,
            escompte: "Pas d'escompte pour paiement anticipé".to_owned(),
        }
    }
}

/// Canon de l'enregistrement `FACTURE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactureCanonV1 {
    /// Mode de la source émettrice (`REEL` ; formation strictement isolée).
    pub mode: Mode,
    /// Nature.
    pub nature: NatureFacture,
    /// Numéro (série chronologique continue de la source émettrice).
    pub numero: String,
    /// Date d'émission.
    pub date_emission: DateMetier,
    /// Instant d'émission.
    pub horodatage: Horodatage,
    /// Cadre de facturation (BT-23).
    pub cadre: CadreFacturation,
    /// Catégorie de l'opération.
    pub categorie: CategorieOperation,
    /// Devise (`EUR`).
    pub devise: String,
    /// Vendeur (recopié des tickets : autoportance).
    pub vendeur: Partie,
    /// Client professionnel.
    pub client: Partie,
    /// Tickets facturés (ou de la facture d'origine, pour un avoir).
    pub tickets: Vec<RefTicketFacture>,
    /// Facture d'origine (avoir seulement).
    pub origine: Option<RefFactureOrigine>,
    /// Motif (avoir seulement).
    pub motif: Option<String>,
    /// Première journée de livraison ou de prestation.
    pub livraison_du: DateMetier,
    /// Dernière journée de livraison ou de prestation.
    pub livraison_au: DateMetier,
    /// Lignes.
    pub lignes: Vec<LigneFacture>,
    /// Ventilation par (taux, catégorie).
    pub tva: Vec<TvaFacture>,
    /// Totaux.
    pub totaux: Montants,
    /// Montant déjà payé (tickets encaissés en caisse : égal au TTC).
    pub deja_paye: i64,
    /// Conditions de paiement et mentions B2B.
    pub conditions: Conditions,
    /// Option pour le paiement de la TVA d'après les débits (mention).
    pub option_debits: bool,
    /// Auteur (compte, rôle, origine `BACKOFFICE` ou `MCP:<compte>`).
    pub auteur: AuteurAction,
    /// Version logicielle de l'émetteur (CLAUDE.md règle 10).
    pub version_logicielle: VersionLogicielle,
}

/// Montants et codes VATEX d'un groupe (taux, catégorie).
type Groupe = (Montants, BTreeSet<Option<String>>);

/// Ventilation recalculée depuis les lignes, par (taux, catégorie).
pub(crate) fn ventiler(lignes: &[LigneFacture]) -> Result<Vec<TvaFacture>, ErreurFacture> {
    let mut groupes: BTreeMap<(u32, String), Groupe> = BTreeMap::new();
    for l in lignes {
        let e = groupes
            .entry((l.taux_tva_bp, l.categorie_tva.clone()))
            .or_insert((Montants::ZERO, BTreeSet::new()));
        e.0 = plus(&e.0, &l.montants).ok_or_else(|| regle("INV-04", "somme hors plage"))?;
        e.1.insert(l.vatex.clone());
    }
    Ok(groupes
        .into_iter()
        .map(
            |((taux_tva_bp, categorie_tva), (montants, vatex))| TvaFacture {
                taux_tva_bp,
                categorie_tva,
                vatex: if vatex.len() == 1 {
                    vatex.into_iter().next().flatten()
                } else {
                    None
                },
                montants,
            },
        )
        .collect())
}

pub(crate) fn somme_tva(tva: &[TvaFacture]) -> Result<Montants, ErreurFacture> {
    tva.iter().try_fold(Montants::ZERO, |a, t| {
        plus(&a, &t.montants).ok_or_else(|| regle("INV-04", "somme hors plage"))
    })
}

impl FactureCanonV1 {
    /// Mentions de TVA distinctes des lignes d'un groupe de la ventilation, séparées par « ; »
    /// (`None` si aucune ligne n'en porte).
    #[must_use]
    pub fn mentions_tva(&self, groupe: &TvaFacture) -> Option<String> {
        let mentions: BTreeSet<&str> = self
            .lignes
            .iter()
            .filter(|l| {
                l.taux_tva_bp == groupe.taux_tva_bp && l.categorie_tva == groupe.categorie_tva
            })
            .filter_map(|l| l.mention.as_deref())
            .collect();
        (!mentions.is_empty()).then(|| mentions.into_iter().collect::<Vec<_>>().join(" ; "))
    }

    /// Contrôles de cohérence (avant scellement, et à la relecture).
    pub fn valider(&self) -> Result<(), ErreurFacture> {
        let avoir = self.nature == NatureFacture::Avoir;
        exiger(
            self.devise == DEVISE,
            "LEG-EINV-05",
            "devise EUR seule admise",
        )?;
        exiger(
            !self.numero.is_empty()
                && self.numero.len() <= 64
                && self.numero.bytes().all(|b| b.is_ascii_graphic()),
            "LEG-EINV-05",
            "numéro de facture invalide",
        )?;
        self.vendeur.valider()?;
        self.client.valider()?;
        exiger(
            self.vendeur.siren != self.client.siren,
            "TECH-EINV-02",
            "le client doit être distinct du vendeur",
        )?;
        self.auteur
            .valider()
            .map_err(|e| regle("LEG-INALT-02", format!("auteur : {e}")))?;

        // Tickets : au moins un, sans doublon, journées de livraison.
        exiger(
            !self.tickets.is_empty(),
            "F-DOC-01",
            "une facture référence au moins un ticket",
        )?;
        let mut vus = BTreeSet::new();
        for t in &self.tickets {
            exiger(
                vus.insert((t.source_id.as_str().to_owned(), t.seq.get())),
                "F-DOC-01",
                "ticket référencé deux fois",
            )?;
            exiger(texte_ok(&t.numero, 64), "F-DOC-01", "numéro de ticket")?;
        }
        let du = self.tickets.iter().map(|t| t.date_metier).min();
        let au = self.tickets.iter().map(|t| t.date_metier).max();
        exiger(
            du == Some(self.livraison_du) && au == Some(self.livraison_au),
            "LEG-EINV-05",
            "période de livraison différente des journées des tickets",
        )?;
        exiger(
            self.date_emission >= self.livraison_au,
            "LEG-EINV-05",
            "facture antérieure à la vente",
        )?;

        // Nature : signes, origine et motif.
        match (&self.origine, &self.motif) {
            (Some(o), Some(m)) if avoir => {
                exiger(texte_ok(m, TEXTE_MAX), "LEG-EINV-06", "motif de l'avoir")?;
                exiger(texte_ok(&o.numero, 64), "LEG-EINV-06", "numéro d'origine")?;
                exiger(
                    self.date_emission >= o.date_emission,
                    "LEG-EINV-06",
                    "avoir antérieur à sa facture d'origine",
                )?;
            }
            (None, None) if !avoir => {}
            _ => {
                return Err(regle(
                    "LEG-EINV-06",
                    "un avoir (et seulement un avoir) porte une facture d'origine et un motif",
                ));
            }
        }

        // Lignes.
        exiger(!self.lignes.is_empty(), "F-DOC-01", "facture sans ligne")?;
        let rangs =
            u32::try_from(self.tickets.len()).map_err(|_| regle("F-DOC-01", "trop de tickets"))?;
        for (i, l) in self.lignes.iter().enumerate() {
            exiger(
                usize::try_from(l.num).ok() == i.checked_add(1),
                "LEG-EINV-05",
                "numéros de ligne non contigus",
            )?;
            exiger(
                (1..=rangs).contains(&l.ticket),
                "F-DOC-01",
                "ligne rattachée à un ticket inconnu",
            )?;
            exiger(
                texte_ok(&l.libelle, TEXTE_MAX),
                "LEG-EINV-05",
                "désignation",
            )?;
            exiger(code_ok(&l.unite), "LEG-EINV-05", "unité")?;
            exiger(
                matches!(l.nature_operation.as_str(), "BIEN" | "SERVICE"),
                "LEG-EINV-05",
                "nature d'opération BIEN ou SERVICE",
            )?;
            exiger(
                CATEGORIES_TVA.contains(&l.categorie_tva.as_str()),
                "LEG-EINV-05",
                "catégorie de TVA UNTDID 5305",
            )?;
            exiger(
                l.categorie_tva != "O" || l.taux_tva_bp == 0,
                "LEG-EINV-05",
                "opération hors champ à taux nul",
            )?;
            exiger(
                l.vatex.as_deref().is_none_or(code_vatex_ok),
                "LEG-EINV-05",
                "code VATEX",
            )?;
            exiger(
                l.mention.as_deref().is_none_or(|m| texte_ok(m, TEXTE_MAX)),
                "LEG-EINV-05",
                "mention de TVA",
            )?;
            exiger(
                l.montants.ht.checked_add(l.montants.tva) == Some(l.montants.ttc),
                "INV-04",
                "ligne : TTC ≠ HT + TVA",
            )?;
            let signe_ok = if avoir {
                l.montants.ttc <= 0 && l.montants.ht <= 0 && l.quantite_milli <= 0
            } else {
                l.montants.ttc >= 0 && l.montants.ht >= 0 && l.quantite_milli >= 0
            };
            exiger(signe_ok, "CL-I-04", "signe des montants de ligne")?;
        }

        // Ventilation et totaux.
        exiger(
            ventiler(&self.lignes)? == self.tva,
            "INV-04",
            "ventilation de TVA différente de la somme des lignes",
        )?;
        exiger(
            somme_tva(&self.tva)? == self.totaux,
            "INV-04",
            "totaux différents de la ventilation",
        )?;
        let tickets_ttc = self
            .tickets
            .iter()
            .try_fold(0i64, |a, t| a.checked_add(t.ttc))
            .ok_or_else(|| regle("INV-04", "somme hors plage"))?;
        let attendu = if avoir {
            self.totaux.ttc.checked_neg()
        } else {
            Some(self.totaux.ttc)
        };
        exiger(
            attendu == Some(tickets_ttc),
            "TECH-EINV-02",
            "total TTC différent de la somme des tickets facturés",
        )?;
        exiger(
            if avoir {
                self.totaux.ttc < 0
            } else {
                self.totaux.ttc > 0
            },
            "CL-I-04",
            "signe du total",
        )?;
        exiger(
            self.deja_paye == self.totaux.ttc,
            "TECH-EINV-02",
            "facture de tickets encaissés : montant payé = TTC",
        )?;

        // Catégorie et cadre.
        let categorie = CategorieOperation::depuis_natures(
            self.lignes.iter().map(|l| l.nature_operation.as_str()),
        );
        exiger(
            categorie == Some(self.categorie),
            "LEG-EINV-05",
            "catégorie d'opération incohérente avec les lignes",
        )?;
        exiger(
            self.cadre == self.categorie.cadre(),
            "LEG-EINV-10",
            "cadre de facturation incohérent avec la catégorie",
        )?;

        // Mentions B2B.
        exiger(
            texte_ok(&self.conditions.penalites, TEXTE_MAX)
                && texte_ok(&self.conditions.escompte, TEXTE_MAX)
                && self.conditions.indemnite_forfaitaire >= 0,
            "LEG-EINV-05",
            "mentions de paiement (pénalités, indemnité, escompte)",
        )?;
        Ok(())
    }

    fn valeur_ticket(t: &RefTicketFacture) -> ValeurCanonique {
        Ecrivain::new()
            .ch("source_id", t.source_id.as_str())
            .ent("seq", i64::try_from(t.seq.get()).unwrap_or(i64::MAX))
            .ch("numero", &t.numero)
            .ch("hash", &t.hash.en_hex())
            .ch("date_metier", &t.date_metier.en_texte())
            .ent("ttc", t.ttc)
            .fin()
    }

    /// Valeur canonique.
    #[must_use]
    pub fn en_valeur(&self) -> ValeurCanonique {
        let lignes = self
            .lignes
            .iter()
            .map(|l| {
                Ecrivain::new()
                    .ent("num", i64::from(l.num))
                    .ent("ticket", i64::from(l.ticket))
                    .ch("libelle", &l.libelle)
                    .ent("quantite_milli", l.quantite_milli)
                    .ch("unite", &l.unite)
                    .ch("nature_operation", &l.nature_operation)
                    .ent("taux_tva_bp", i64::from(l.taux_tva_bp))
                    .ch("categorie_tva", &l.categorie_tva)
                    .opt_ch("vatex", l.vatex.as_deref())
                    .opt_ch("mention", l.mention.as_deref())
                    .montants(&l.montants)
                    .fin()
            })
            .collect();
        let tva = self
            .tva
            .iter()
            .map(|t| {
                Ecrivain::new()
                    .ent("taux_tva_bp", i64::from(t.taux_tva_bp))
                    .ch("categorie_tva", &t.categorie_tva)
                    .opt_ch("vatex", t.vatex.as_deref())
                    .montants(&t.montants)
                    .fin()
            })
            .collect();
        let mut e = Ecrivain::new()
            .ch("t", TypeEnr::FACTURE.as_str())
            .ent("v", i64::from(CANON_V))
            .ch("mode", self.mode.code())
            .ch("nature", self.nature.code())
            .ch("numero", &self.numero)
            .ch("date_emission", &self.date_emission.en_texte())
            .ch("horodatage", &self.horodatage.en_rfc3339())
            .ch("cadre", self.cadre.code())
            .ch("categorie", self.categorie.code())
            .ch("devise", &self.devise)
            .val("vendeur", self.vendeur.valeur())
            .val("client", self.client.valeur())
            .val(
                "tickets",
                ValeurCanonique::Tableau(self.tickets.iter().map(Self::valeur_ticket).collect()),
            )
            .val(
                "livraison",
                Ecrivain::new()
                    .ch("du", &self.livraison_du.en_texte())
                    .ch("au", &self.livraison_au.en_texte())
                    .fin(),
            )
            .val("lignes", ValeurCanonique::Tableau(lignes))
            .val("tva", ValeurCanonique::Tableau(tva))
            .val("totaux", Ecrivain::new().montants(&self.totaux).fin())
            .ent("deja_paye", self.deja_paye)
            .val(
                "conditions",
                Ecrivain::new()
                    .ch("penalites", &self.conditions.penalites)
                    .ent(
                        "indemnite_forfaitaire",
                        self.conditions.indemnite_forfaitaire,
                    )
                    .ch("escompte", &self.conditions.escompte)
                    .fin(),
            )
            .bool("option_debits", self.option_debits)
            .val("auteur", self.auteur.en_valeur())
            .ch("version_logicielle", self.version_logicielle.as_str())
            .opt_ch("motif", self.motif.as_deref());
        if let Some(o) = &self.origine {
            e = e.val(
                "origine",
                Ecrivain::new()
                    .ch("source_id", o.source_id.as_str())
                    .ent("seq", i64::try_from(o.seq.get()).unwrap_or(i64::MAX))
                    .ch("numero", &o.numero)
                    .ch("hash", &o.hash.en_hex())
                    .ch("date_emission", &o.date_emission.en_texte())
                    .fin(),
            );
        }
        e.fin()
    }

    /// Octets canoniques (valide d'abord).
    pub fn canoniser(&self) -> Result<Vec<u8>, ErreurFacture> {
        self.valider()?;
        canon::encoder(&self.en_valeur()).map_err(|e| ErreurFacture::Technique(e.to_string()))
    }

    /// Relit un canon `FACTURE` (strict : champ inconnu refusé). Ne valide pas.
    pub fn depuis_canon(octets: &[u8]) -> Result<Self, ErreurFacture> {
        let v = canon::decoder(octets).map_err(|e| ErreurFacture::Technique(e.to_string()))?;
        let mut c = Lecteur::depuis(v, "facture")?;
        if c.chaine("t")? != TypeEnr::FACTURE.as_str() {
            return Err(erreur("facture.t", "FACTURE attendu").into());
        }
        if c.entier("v")? != i64::from(CANON_V) {
            return Err(erreur("facture.v", "version de canon non prise en charge").into());
        }
        let code = |c: &mut Lecteur, cle: &str| c.chaine(cle);
        let mode_t = code(&mut c, "mode")?;
        let mode = Mode::depuis_code(&mode_t).ok_or_else(|| erreur("facture.mode", mode_t))?;
        let nature_t = code(&mut c, "nature")?;
        let nature = NatureFacture::depuis_code(&nature_t)
            .ok_or_else(|| erreur("facture.nature", nature_t))?;
        let numero = c.chaine("numero")?;
        let date_emission = c.date("date_emission")?;
        let horodatage = c.horodatage("horodatage")?;
        let cadre_t = code(&mut c, "cadre")?;
        let cadre = CadreFacturation::depuis_code(&cadre_t)
            .ok_or_else(|| erreur("facture.cadre", cadre_t))?;
        let categorie_t = code(&mut c, "categorie")?;
        let categorie = CategorieOperation::depuis_code(&categorie_t)
            .ok_or_else(|| erreur("facture.categorie", categorie_t))?;
        let devise = c.chaine("devise")?;
        let vendeur = Partie::lire(c.objet("vendeur")?)?;
        let client = Partie::lire(c.objet("client")?)?;
        let tickets = c
            .tableau("tickets")?
            .into_iter()
            .map(|v| {
                let mut t = Lecteur::depuis(v, "facture.tickets")?;
                let r = RefTicketFacture {
                    source_id: t.source("source_id")?,
                    seq: t.seq("seq")?,
                    numero: t.chaine("numero")?,
                    hash: t.empreinte("hash")?,
                    date_metier: t.date("date_metier")?,
                    ttc: t.entier("ttc")?,
                };
                t.terminer()?;
                Ok(r)
            })
            .collect::<Result<Vec<_>, ErreurLecture>>()?;
        let origine = match c.objet_opt("origine")? {
            None => None,
            Some(mut o) => {
                let r = RefFactureOrigine {
                    source_id: o.source("source_id")?,
                    seq: o.seq("seq")?,
                    numero: o.chaine("numero")?,
                    hash: o.empreinte("hash")?,
                    date_emission: o.date("date_emission")?,
                };
                o.terminer()?;
                Some(r)
            }
        };
        let motif = c.chaine_opt("motif")?;
        let mut liv = c.objet("livraison")?;
        let livraison_du = liv.date("du")?;
        let livraison_au = liv.date("au")?;
        liv.terminer()?;
        let lignes = c
            .tableau("lignes")?
            .into_iter()
            .map(|v| {
                let mut l = Lecteur::depuis(v, "facture.lignes")?;
                let r = LigneFacture {
                    num: l.naturel("num")?,
                    ticket: l.naturel("ticket")?,
                    libelle: l.chaine("libelle")?,
                    quantite_milli: l.entier("quantite_milli")?,
                    unite: l.chaine("unite")?,
                    nature_operation: l.chaine("nature_operation")?,
                    taux_tva_bp: l.naturel("taux_tva_bp")?,
                    categorie_tva: l.chaine("categorie_tva")?,
                    vatex: l.chaine_opt("vatex")?,
                    mention: l.chaine_opt("mention")?,
                    montants: l.montants()?,
                };
                l.terminer()?;
                Ok(r)
            })
            .collect::<Result<Vec<_>, ErreurLecture>>()?;
        let tva = c
            .tableau("tva")?
            .into_iter()
            .map(|v| {
                let mut l = Lecteur::depuis(v, "facture.tva")?;
                let r = TvaFacture {
                    taux_tva_bp: l.naturel("taux_tva_bp")?,
                    categorie_tva: l.chaine("categorie_tva")?,
                    vatex: l.chaine_opt("vatex")?,
                    montants: l.montants()?,
                };
                l.terminer()?;
                Ok(r)
            })
            .collect::<Result<Vec<_>, ErreurLecture>>()?;
        let mut tot = c.objet("totaux")?;
        let totaux = tot.montants()?;
        tot.terminer()?;
        let deja_paye = c.entier("deja_paye")?;
        let mut cond = c.objet("conditions")?;
        let conditions = Conditions {
            penalites: cond.chaine("penalites")?,
            indemnite_forfaitaire: cond.entier("indemnite_forfaitaire")?,
            escompte: cond.chaine("escompte")?,
        };
        cond.terminer()?;
        let option_debits = c.booleen("option_debits")?;
        let auteur = AuteurAction::depuis_valeur(&c.valeur("auteur")?)
            .map_err(|e| erreur("facture.auteur", e.to_string()))?;
        let version_logicielle = VersionLogicielle::nouvelle(&c.chaine("version_logicielle")?)
            .map_err(|e| erreur("facture.version_logicielle", e.to_string()))?;
        c.terminer()?;
        Ok(FactureCanonV1 {
            mode,
            nature,
            numero,
            date_emission,
            horodatage,
            cadre,
            categorie,
            devise,
            vendeur,
            client,
            tickets,
            origine,
            motif,
            livraison_du,
            livraison_au,
            lignes,
            tva,
            totaux,
            deja_paye,
            conditions,
            option_debits,
            auteur,
            version_logicielle,
        })
    }

    /// Relit un enregistrement scellé de type `FACTURE` (ne valide pas).
    pub fn depuis_enregistrement(e: &EnregistrementScelle) -> Result<Self, ErreurFacture> {
        if e.en_tete.type_enr != TypeEnr::FACTURE {
            return Err(regle(
                "TECH-EINV-02",
                format!("type {} au lieu de FACTURE", e.en_tete.type_enr.as_str()),
            ));
        }
        Self::depuis_canon(&e.canon)
    }

    /// Numéro de la prochaine facture de la chaîne (série continue du type `FACTURE`).
    pub fn numero_suivant(etat: &EtatChaine) -> Result<String, ErreurFacture> {
        let (num_doc, _) = etat
            .prochain_num_doc(&TypeEnr::FACTURE)
            .map_err(|e| ErreurFacture::Technique(e.to_string()))?;
        Ok(numero_document(etat.source_id(), num_doc))
    }

    /// Valide et scelle dans la chaîne de `etat` : source serveur (D-FAC-02), mode de la source,
    /// numéro égal au prochain numéro de la série `FACTURE` (pas de trou, LEG-EINV-05). Ne
    /// modifie pas l'état.
    pub fn sceller(
        &self,
        etat: &EtatChaine,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, ErreurFacture> {
        let source = etat.source_id();
        exiger(
            matches!(
                source.nature(),
                NatureSource::ServeurEtablissement | NatureSource::ServeurAssujetti
            ),
            "D-FAC-02",
            "une facture est émise par une chaîne serveur",
        )?;
        exiger(
            source.mode() == self.mode,
            "INV-CLO-13",
            "mode incohérent avec la source émettrice",
        )?;
        exiger(
            self.numero == Self::numero_suivant(etat)?,
            "LEG-EINV-05",
            "numéro différent du prochain numéro de la série",
        )?;
        let canon = self.canoniser()?;
        etat.sceller(TypeEnr::FACTURE, canon, politique, signataires)
            .map_err(|e| ErreurFacture::Technique(e.to_string()))
    }
}

/// Code VATEX (`VATEX-EU-…`, `VATEX-FR-…`) : majuscules, chiffres, tirets.
fn code_vatex_ok(t: &str) -> bool {
    t.starts_with("VATEX-")
        && t.len() <= 32
        && t.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}
