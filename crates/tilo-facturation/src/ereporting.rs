// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Préparation des données d'**e-reporting B2C** (transactions et paiements) depuis les
//! clôtures journalières scellées (F-INT-03, LEG-EINV-08, LEG-EINV-09, TECH-EINV-04).
//!
//! Règles :
//! - **Autorité : la clôture Z journalière** (`J`, périmètre `SOURCE`, mode réel) de chaque poste.
//!   Les tickets de la journée ne servent qu'à **ventiler** la base HT et la TVA de chaque taux
//!   entre les catégories d'opération ; la ventilation doit **retomber exactement** sur la
//!   ventilation de TVA du Z (sinon : erreur, aucun lot n'est produit).
//! - Catégories DGFiP (fiche « données de transaction ») : `TLB1` livraisons de biens,
//!   `TPS1` prestations de services, `TNT1` opérations non taxables en France (catégorie `O`) ;
//!   `TMA1` (régime de la marge) n'est pas géré par la caisse.
//! - Agrégation par **journée**, catégorie et taux, tous postes confondus ; montants signés
//!   (annulations et retours se retranchent le jour où ils sont enregistrés).
//! - Données de paiement : prestations de services (TVA exigible à l'encaissement), montant
//!   TTC par journée d'encaissement (la vente en caisse est payée comptant) et par taux.
//! - Une journée encore sans Z est **exclue** et signalée (elle ira dans le lot suivant).
//!
//! Sortie : **format pivot** JSON canonique (JCS, entiers en centimes), avec empreinte SHA-512,
//! que le connecteur de la plateforme agréée (PA) traduira dans le flux 10 de la spécification
//! externe (D-FAC-05 : aucune connexion réelle à une PA à ce stade).

use std::collections::{BTreeMap, BTreeSet};

use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::cloture::{ClotureCanonV1, Niveau, Perimetre};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{RoleLigne, TicketCanonV1};

use crate::lecture::Ecrivain;

/// Identifiant du format pivot.
pub const FORMAT: &str = "TILO-EREPORTING-B2C/1";

/// Catégorie de transaction (fiche DGFiP « données de transaction »).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CategorieTransaction {
    /// Livraisons de biens soumises à la TVA.
    Tlb1,
    /// Prestations de services soumises à la TVA.
    Tps1,
    /// Opérations non taxables en France.
    Tnt1,
}

impl CategorieTransaction {
    /// Code DGFiP.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            CategorieTransaction::Tlb1 => "TLB1",
            CategorieTransaction::Tps1 => "TPS1",
            CategorieTransaction::Tnt1 => "TNT1",
        }
    }
}

/// Erreur de préparation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurEreporting {
    /// Période invalide.
    #[error("période invalide : du {du} au {au}")]
    Periode {
        /// Début.
        du: String,
        /// Fin.
        au: String,
    },
    /// Ventilation des tickets différente du Z (TECH-EINV-04).
    #[error(
        "{source_id} du {date}, taux {taux_bp} pb : tickets {tickets_ht}/{tickets_tva} \
         ≠ clôture {z_ht}/{z_tva} (HT/TVA, centimes)"
    )]
    Rapprochement {
        /// Poste.
        source_id: String,
        /// Journée.
        date: String,
        /// Taux.
        taux_bp: u32,
        /// HT des tickets.
        tickets_ht: i64,
        /// TVA des tickets.
        tickets_tva: i64,
        /// HT du Z.
        z_ht: i64,
        /// TVA du Z.
        z_tva: i64,
    },
    /// Deux Z journaliers pour le même poste et la même journée.
    #[error("{source_id} du {date} : plusieurs clôtures journalières")]
    ZEnDouble {
        /// Poste.
        source_id: String,
        /// Journée.
        date: String,
    },
    /// Ligne inexploitable.
    #[error("ticket du {date} sur {source_id} : {detail}")]
    Ligne {
        /// Poste.
        source_id: String,
        /// Journée.
        date: String,
        /// Détail.
        detail: String,
    },
    /// Somme hors plage ou encodage impossible.
    #[error("e-reporting : {0}")]
    Technique(String),
}

/// Demande de préparation d'un lot.
#[derive(Clone, Debug)]
pub struct DemandeEreporting {
    /// SIREN de l'assujetti.
    pub siren: String,
    /// Première journée.
    pub du: DateMetier,
    /// Dernière journée.
    pub au: DateMetier,
    /// Clôtures scellées (relues et vérifiées) ; seules les `J` / `SOURCE` / réel servent.
    pub clotures: Vec<ClotureCanonV1>,
    /// Tickets scellés de la période (relus et vérifiés).
    pub tickets: Vec<TicketCanonV1>,
    /// Instant de préparation.
    pub horodatage: Horodatage,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
}

/// Agrégat de transactions (journée, catégorie, taux).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgregatTransaction {
    /// Journée.
    pub date: DateMetier,
    /// Catégorie.
    pub categorie: CategorieTransaction,
    /// Taux en points de base.
    pub taux_tva_bp: u32,
    /// Base HT.
    pub base_ht: i64,
    /// TVA.
    pub tva: i64,
}

/// Agrégat de paiements (journée d'encaissement, taux).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgregatPaiement {
    /// Journée d'encaissement.
    pub date: DateMetier,
    /// Taux en points de base.
    pub taux_tva_bp: u32,
    /// Montant encaissé TTC.
    pub montant: i64,
}

/// Lot préparé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LotEreporting {
    /// SIREN.
    pub siren: String,
    /// Première journée.
    pub du: DateMetier,
    /// Dernière journée.
    pub au: DateMetier,
    /// Transactions agrégées (triées).
    pub transactions: Vec<AgregatTransaction>,
    /// Paiements agrégés (triés).
    pub paiements: Vec<AgregatPaiement>,
    /// (poste, journée) couverts par un Z.
    pub couverts: Vec<(SourceId, DateMetier)>,
    /// (poste, journée) ayant des tickets mais pas encore de Z (exclus).
    pub sans_cloture: Vec<(SourceId, DateMetier)>,
    /// Instant de préparation.
    pub horodatage: Horodatage,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
}

fn categorie_ligne(
    nature_operation: &str,
    categorie_tva: Option<&str>,
) -> Option<CategorieTransaction> {
    if categorie_tva == Some("O") {
        return Some(CategorieTransaction::Tnt1);
    }
    match nature_operation {
        "BIEN" => Some(CategorieTransaction::Tlb1),
        "SERVICE" => Some(CategorieTransaction::Tps1),
        _ => None,
    }
}

fn ajouter(a: &mut i64, b: i64) -> Result<(), ErreurEreporting> {
    *a = a
        .checked_add(b)
        .ok_or_else(|| ErreurEreporting::Technique("somme hors plage".to_owned()))?;
    Ok(())
}

type Cle = (String, DateMetier);

/// Prépare le lot d'e-reporting B2C de la période.
pub fn preparer_ereporting(d: &DemandeEreporting) -> Result<LotEreporting, ErreurEreporting> {
    if d.du > d.au {
        return Err(ErreurEreporting::Periode {
            du: d.du.en_texte(),
            au: d.au.en_texte(),
        });
    }
    let dans = |date: DateMetier| date >= d.du && date <= d.au;

    // Z journaliers par (poste, journée).
    let mut z: BTreeMap<Cle, (SourceId, &ClotureCanonV1)> = BTreeMap::new();
    for c in &d.clotures {
        let Some(source) = c.cible.source_id.as_ref() else {
            continue;
        };
        if c.mode != Mode::Reel
            || c.niveau != Niveau::J
            || c.perimetre != Perimetre::Source
            || c.cible.siren.as_str() != d.siren
            || !dans(c.date_debut)
        {
            continue;
        }
        let cle = (source.as_str().to_owned(), c.date_debut);
        if z.insert(cle, (source.clone(), c)).is_some() {
            return Err(ErreurEreporting::ZEnDouble {
                source_id: source.as_str().to_owned(),
                date: c.date_debut.en_texte(),
            });
        }
    }

    // Ventilation des tickets par (poste, journée) → (catégorie, taux) → (HT, TVA).
    type Ventil = BTreeMap<(CategorieTransaction, u32), (i64, i64)>;
    let mut ventil: BTreeMap<Cle, Ventil> = BTreeMap::new();
    let mut paiements: BTreeMap<(DateMetier, u32), i64> = BTreeMap::new();
    let mut sans: BTreeSet<Cle> = BTreeSet::new();
    let mut sources_sans: BTreeMap<Cle, SourceId> = BTreeMap::new();
    for t in &d.tickets {
        if t.mode != Mode::Reel || t.etablissement.siren.as_str() != d.siren || !dans(t.date_metier)
        {
            continue;
        }
        let cle = (t.poste.as_str().to_owned(), t.date_metier);
        if !z.contains_key(&cle) {
            sources_sans.insert(cle.clone(), t.poste.clone());
            sans.insert(cle);
            continue;
        }
        let v = ventil.entry(cle).or_default();
        for l in &t.lignes {
            if l.role == RoleLigne::Composition {
                continue;
            }
            let erreur = |detail: &str| ErreurEreporting::Ligne {
                source_id: t.poste.as_str().to_owned(),
                date: t.date_metier.en_texte(),
                detail: detail.to_owned(),
            };
            let taux = l.taux_tva_bp.ok_or_else(|| erreur("ligne sans taux"))?;
            let cat = categorie_ligne(
                &l.nature_operation,
                l.taux.as_ref().map(|x| x.categorie_tva.as_str()),
            )
            .ok_or_else(|| erreur("nature d'opération inconnue"))?;
            let e = v.entry((cat, taux)).or_insert((0, 0));
            ajouter(&mut e.0, l.net.ht)?;
            ajouter(&mut e.1, l.net.tva)?;
            if cat == CategorieTransaction::Tps1 {
                ajouter(
                    paiements.entry((t.date_metier, taux)).or_insert(0),
                    l.net.ttc,
                )?;
            }
        }
    }

    // Rapprochement exact avec la ventilation de TVA de chaque Z.
    let mut transactions: BTreeMap<(DateMetier, CategorieTransaction, u32), (i64, i64)> =
        BTreeMap::new();
    for (cle, (_, c)) in &z {
        let vide = Ventil::new();
        let v = ventil.get(cle).unwrap_or(&vide);
        let mut par_taux: BTreeMap<u32, (i64, i64)> = BTreeMap::new();
        for ((_, taux), (ht, tva)) in v {
            let e = par_taux.entry(*taux).or_insert((0, 0));
            ajouter(&mut e.0, *ht)?;
            ajouter(&mut e.1, *tva)?;
        }
        let taux: BTreeSet<u32> = par_taux
            .keys()
            .chain(c.agregats.tva.keys())
            .copied()
            .collect();
        for t in taux {
            let (tickets_ht, tickets_tva) = par_taux.get(&t).copied().unwrap_or((0, 0));
            let (z_ht, z_tva) = c
                .agregats
                .tva
                .get(&t)
                .map_or((0, 0), |x| (x.base_ht, x.tva));
            if (tickets_ht, tickets_tva) != (z_ht, z_tva) {
                return Err(ErreurEreporting::Rapprochement {
                    source_id: cle.0.clone(),
                    date: cle.1.en_texte(),
                    taux_bp: t,
                    tickets_ht,
                    tickets_tva,
                    z_ht,
                    z_tva,
                });
            }
        }
        for ((cat, taux), (ht, tva)) in v {
            let e = transactions.entry((cle.1, *cat, *taux)).or_insert((0, 0));
            ajouter(&mut e.0, *ht)?;
            ajouter(&mut e.1, *tva)?;
        }
    }

    Ok(LotEreporting {
        siren: d.siren.clone(),
        du: d.du,
        au: d.au,
        transactions: transactions
            .into_iter()
            .map(
                |((date, categorie, taux_tva_bp), (base_ht, tva))| AgregatTransaction {
                    date,
                    categorie,
                    taux_tva_bp,
                    base_ht,
                    tva,
                },
            )
            .collect(),
        paiements: paiements
            .into_iter()
            .map(|((date, taux_tva_bp), montant)| AgregatPaiement {
                date,
                taux_tva_bp,
                montant,
            })
            .collect(),
        couverts: z.into_values().map(|(s, c)| (s, c.date_debut)).collect(),
        sans_cloture: sans
            .into_iter()
            .filter_map(|cle| sources_sans.get(&cle).map(|s| (s.clone(), cle.1)))
            .collect(),
        horodatage: d.horodatage,
        version_logicielle: d.version_logicielle.clone(),
    })
}

impl LotEreporting {
    /// Valeur canonique du format pivot.
    #[must_use]
    pub fn en_valeur(&self) -> ValeurCanonique {
        let jours = |v: &[(SourceId, DateMetier)]| {
            ValeurCanonique::Tableau(
                v.iter()
                    .map(|(s, d)| {
                        Ecrivain::new()
                            .ch("source_id", s.as_str())
                            .ch("date", &d.en_texte())
                            .fin()
                    })
                    .collect(),
            )
        };
        Ecrivain::new()
            .ch("format", FORMAT)
            .ch("siren", &self.siren)
            .ch("devise", "EUR")
            .ch("unite_montant", "CENTIME")
            .val(
                "periode",
                Ecrivain::new()
                    .ch("du", &self.du.en_texte())
                    .ch("au", &self.au.en_texte())
                    .fin(),
            )
            .val(
                "transactions",
                ValeurCanonique::Tableau(
                    self.transactions
                        .iter()
                        .map(|t| {
                            Ecrivain::new()
                                .ch("date", &t.date.en_texte())
                                .ch("categorie", t.categorie.code())
                                .ent("taux_tva_bp", i64::from(t.taux_tva_bp))
                                .ent("base_ht", t.base_ht)
                                .ent("tva", t.tva)
                                .fin()
                        })
                        .collect(),
                ),
            )
            .val(
                "paiements",
                ValeurCanonique::Tableau(
                    self.paiements
                        .iter()
                        .map(|p| {
                            Ecrivain::new()
                                .ch("date", &p.date.en_texte())
                                .ent("taux_tva_bp", i64::from(p.taux_tva_bp))
                                .ent("montant", p.montant)
                                .fin()
                        })
                        .collect(),
                ),
            )
            .val("journees_couvertes", jours(&self.couverts))
            .val("journees_sans_cloture", jours(&self.sans_cloture))
            .ch("horodatage", &self.horodatage.en_rfc3339())
            .ch("version_logicielle", self.version_logicielle.as_str())
            .fin()
    }

    /// JSON canonique (JCS).
    pub fn en_json(&self) -> Result<Vec<u8>, ErreurEreporting> {
        canon::encoder(&self.en_valeur()).map_err(|e| ErreurEreporting::Technique(e.to_string()))
    }

    /// Empreinte SHA-512 du JSON canonique (preuve de ce qui a été transmis à la PA).
    pub fn empreinte(&self) -> Result<Empreinte512, ErreurEreporting> {
        Ok(sha512(&self.en_json()?))
    }

    /// Total de la base HT et de la TVA du lot.
    #[must_use]
    pub fn totaux(&self) -> (i64, i64) {
        self.transactions.iter().fold((0i64, 0i64), |(h, t), a| {
            (h.saturating_add(a.base_ht), t.saturating_add(a.tva))
        })
    }
}
