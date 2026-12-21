// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ticket validé immuable, assemblage des montants et vérification des invariants I-VEN.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::calcul::{self, MontantsLigne};
use crate::catalogue::{
    ArticleRef, NatureOperation, OriginePrix, RegimeLigne, RemiseAppliquee, RoleLigne, TauxResolu,
    Unite,
};
use crate::erreurs::{ErreurCalcul, ErreurInvariant, ErreurVente};
use crate::reglement::Reglement;
use crate::valeurs::{BasePrix, Code, Devise, Libelle, Montant, Quantite, TauxTva};

/// Nature du ticket (IN § 4.2 ; hypothèse D-CLO-05 : pas de nature dédiée à la correction de
/// moyen de paiement ; hypothèse D-INA-04 : pas de retour sans ticket d'origine).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NatureTicket {
    /// Vente.
    Vente,
    /// Annulation totale : inverse exact de l'original (I-VEN-12).
    Annulation,
    /// Retour (total ou partiel) lié ligne à ligne à l'original.
    Retour,
}

/// Référence du document d'origine d'une correction (numéro fiscal attribué par `tilo-fiscal`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(transparent)]
pub struct ReferenceDocument(pub String);

/// Valeurs descriptives d'une ligne, **recopiées** dans le ticket (catalogue § 7.7, I-CAT-24) :
/// le ticket est autoportant, aucune vérification ne relit le catalogue.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DescriptionLigne {
    /// Rôle (D-MET-03).
    pub role: RoleLigne,
    /// Article cité (traçabilité).
    pub article: ArticleRef,
    /// Code de l'article.
    pub code_article: Code,
    /// Libellé.
    pub libelle: Libelle,
    /// Code de la catégorie.
    pub categorie: Code,
    /// Unité.
    pub unite: Unite,
    /// Nature d'opération (D-CAT-01).
    pub nature_operation: NatureOperation,
    /// Prix unitaire (base du ticket), toujours ≥ 0.
    pub pu: Montant,
    /// Base de calcul (D-MET-05 b).
    pub base_calcul: BasePrix,
    /// Origine du prix (code de liste, étiquette, prix libre, ventilation).
    pub origine_prix: OriginePrix,
    /// Prix affiché du menu (ligne `COMPOSITION`).
    pub pu_affiche: Option<Montant>,
    /// Prix du référentiel si le prix a été modifié à la volée.
    pub prix_reference: Option<Montant>,
    /// Motif de la modification de prix.
    pub motif_prix: Option<Code>,
    /// Prix de référence annoncé (prix barré, D-CAT-06).
    pub prix_barre: Option<Montant>,
    /// Taux et son explication (`None` pour une ligne `COMPOSITION`).
    pub taux: Option<TauxResolu>,
    /// Régime CA (hypothèse D-CLO-04 a). // I-VEN-08
    pub regime: RegimeLigne,
}

/// Ligne de ticket validé.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LigneTicket {
    /// Numéro de ligne (croissant).
    pub num: u32,
    /// Ligne parent (menu, option).
    pub parent_num: Option<u32>,
    /// Ligne de l'original (corrections).
    pub ref_num: Option<u32>,
    /// Valeurs recopiées.
    #[serde(flatten)]
    pub description: DescriptionLigne,
    /// Quantité (négative sur une correction).
    pub quantite: Quantite,
    /// Brut `arrondir(pu × q / 1000)`.
    pub brut: Montant,
    /// Remises de ligne (promotions, manuelles).
    pub remises: Vec<RemiseAppliquee>,
    /// Somme des remises de ligne.
    pub remise_totale: Montant,
    /// Montants de la ligne **avant** remise de ticket (`lignes[].total_*` du canon).
    pub montants: MontantsLigne,
    /// Part de chaque remise de ticket (dans l'ordre des remises), recopiée (hypothèse D-MET-09 a).
    pub parts_remise_ticket: Vec<Montant>,
    /// Somme des parts de remise de ticket.
    pub part_remise_ticket: Montant,
    /// Montants **après** remise de ticket (base de la ventilation par taux).
    pub montants_nets: MontantsLigne,
}

/// Remise de ticket et sa ventilation par taux (`remises_globales[]`, MS § 3.4.1).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RemiseTicketVentilee {
    /// Libellé.
    pub libelle: Libelle,
    /// Motif.
    pub motif: Option<Code>,
    /// Montant (base du ticket) = Σ des parts (I-VEN-11).
    pub montant: Montant,
    /// Ventilation par taux (différence avant / après la part, exacte par construction).
    pub ventilation: Vec<VentilationTaux>,
}

/// Montants agrégés pour un taux (`tva[]`, une seule entrée par taux : I-VEN-05).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct VentilationTaux {
    /// Taux.
    pub taux: TauxTva,
    /// Montants.
    #[serde(flatten)]
    pub montants: MontantsLigne,
}

/// Événement métier produit par la vente, à journaliser au JET par `tilo-fiscal`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EvenementVente {
    /// Prix modifié à la volée (JET `PRIX_MODIFIE`).
    PrixModifie {
        /// Ligne.
        num: u32,
        /// Prix du référentiel.
        prix_reference: Montant,
        /// Prix saisi.
        prix: Montant,
        /// Motif.
        motif: Code,
    },
    /// Ligne supprimée du panier (JET `LIGNE_SUPPRIMEE`, agrégé : D-INA-12).
    LigneSupprimee {
        /// Ligne.
        num: u32,
        /// Code de l'article.
        code_article: Code,
        /// Quantité.
        quantite: Quantite,
        /// Motif.
        motif: Option<Code>,
    },
}

/// Ligne en entrée de l'assemblage (domaine positif).
pub(crate) struct LigneSource {
    pub num: u32,
    pub parent_num: Option<u32>,
    pub ref_num: Option<u32>,
    pub description: DescriptionLigne,
    pub quantite: Quantite,
    pub brut: Montant,
    pub remises: Vec<RemiseAppliquee>,
    pub parts: Vec<Montant>,
}

/// Résultat de l'assemblage.
pub(crate) struct Assemblage {
    pub lignes: Vec<LigneTicket>,
    pub remises: Vec<RemiseTicketVentilee>,
    pub tva: Vec<VentilationTaux>,
    pub totaux: MontantsLigne,
}

fn ventilation_vec(m: BTreeMap<TauxTva, MontantsLigne>) -> Vec<VentilationTaux> {
    m.into_iter()
        .map(|(taux, montants)| VentilationTaux { taux, montants })
        .collect()
}

fn ajouter(
    m: &mut BTreeMap<TauxTva, MontantsLigne>,
    t: TauxTva,
    x: MontantsLigne,
) -> Result<(), ErreurCalcul> {
    let e = m.entry(t).or_insert(MontantsLigne::ZERO);
    *e = e.checked_add(x)?;
    Ok(())
}

/// Calcule montants, ventilations et totaux (MET § 4.3, § 4.4, § 4.8). TVA par ligne sur le net,
/// ventilation par taux = somme des lignes ; aucun arrondi au niveau du ticket.
pub(crate) fn assembler(
    base: BasePrix,
    sources: Vec<LigneSource>,
    remises_def: &[(Libelle, Option<Code>)],
) -> Result<Assemblage, ErreurVente> {
    let k = remises_def.len();
    let mut vent_remises: Vec<BTreeMap<TauxTva, MontantsLigne>> = vec![BTreeMap::new(); k];
    let mut montants_remises: Vec<Montant> = vec![Montant::ZERO; k];
    let mut tva: BTreeMap<TauxTva, MontantsLigne> = BTreeMap::new();
    let mut lignes = Vec::with_capacity(sources.len());
    for s in sources {
        if s.parts.len() != k {
            return Err(ErreurVente::OperationInterdite(
                "nombre de parts de remise incohérent".to_owned(),
            ));
        }
        let remise_totale = Montant::somme(s.remises.iter().map(|r| r.montant))?;
        let net = s.brut.checked_sub(remise_totale)?;
        if net.est_negatif() || remise_totale.est_negatif() {
            return Err(ErreurCalcul::RemiseSuperieureAuBrut.into());
        }
        let part_totale = Montant::somme(s.parts.iter().copied())?;
        let (montants, montants_nets) = match (&s.description.taux, s.description.role) {
            (None, RoleLigne::Composition) => {
                if !s.brut.est_nul() || !part_totale.est_nul() {
                    return Err(ErreurVente::OperationInterdite(
                        "montants sur une ligne COMPOSITION".to_owned(),
                    ));
                }
                (MontantsLigne::ZERO, MontantsLigne::ZERO)
            }
            (Some(t), role) if role != RoleLigne::Composition => {
                let t = t.taux;
                let m0 = calcul::montants_ligne(net, t, base)?;
                let mut courant = net;
                let mut avant = m0;
                for ((p, vent), total_k) in s
                    .parts
                    .iter()
                    .zip(vent_remises.iter_mut())
                    .zip(montants_remises.iter_mut())
                {
                    courant = courant.checked_sub(*p)?;
                    if courant.est_negatif() || p.est_negatif() {
                        return Err(ErreurCalcul::RemiseSuperieureAuBrut.into());
                    }
                    let apres = calcul::montants_ligne(courant, t, base)?;
                    ajouter(vent, t, avant.checked_sub(apres)?)?;
                    *total_k = total_k.checked_add(*p)?;
                    avant = apres;
                }
                ajouter(&mut tva, t, avant)?;
                (m0, avant)
            }
            _ => {
                return Err(ErreurVente::OperationInterdite(
                    "taux absent ou inattendu".to_owned(),
                ));
            }
        };
        lignes.push(LigneTicket {
            num: s.num,
            parent_num: s.parent_num,
            ref_num: s.ref_num,
            description: s.description,
            quantite: s.quantite,
            brut: s.brut,
            remises: s.remises,
            remise_totale,
            montants,
            parts_remise_ticket: s.parts,
            part_remise_ticket: part_totale,
            montants_nets,
        });
    }
    let remises = remises_def
        .iter()
        .zip(vent_remises)
        .zip(montants_remises)
        .map(|(((libelle, motif), vent), montant)| RemiseTicketVentilee {
            libelle: libelle.clone(),
            motif: motif.clone(),
            montant,
            ventilation: ventilation_vec(vent),
        })
        .collect();
    let tva = ventilation_vec(tva);
    let totaux = tva
        .iter()
        .try_fold(MontantsLigne::ZERO, |acc, v| acc.checked_add(v.montants))?;
    Ok(Assemblage {
        lignes,
        remises,
        tva,
        totaux,
    })
}

/// Ticket validé : résultat **pur et immuable** du calcul. Seules voies de construction :
/// [`crate::vente::Panier::valider`], [`TicketValide::annulation`], [`TicketValide::retour`],
/// qui vérifient toutes les invariants I-VEN avant de rendre le ticket.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TicketValide {
    pub(crate) nature: NatureTicket,
    pub(crate) devise: Devise,
    pub(crate) base_calcul: BasePrix,
    pub(crate) moteur_v: u16,
    pub(crate) origine: Option<ReferenceDocument>,
    pub(crate) lignes: Vec<LigneTicket>,
    pub(crate) remises: Vec<RemiseTicketVentilee>,
    pub(crate) tva: Vec<VentilationTaux>,
    pub(crate) totaux: MontantsLigne,
    pub(crate) reglements: Vec<Reglement>,
    pub(crate) evenements: Vec<EvenementVente>,
}

fn violation(invariant: &'static str, detail: impl Into<String>) -> ErreurInvariant {
    ErreurInvariant {
        invariant,
        detail: detail.into(),
    }
}

fn exiger(
    cond: bool,
    invariant: &'static str,
    detail: impl Into<String>,
) -> Result<(), ErreurInvariant> {
    if cond {
        Ok(())
    } else {
        Err(violation(invariant, detail))
    }
}

fn calc<T>(r: Result<T, ErreurCalcul>, invariant: &'static str) -> Result<T, ErreurInvariant> {
    r.map_err(|e| violation(invariant, e.to_string()))
}

/// Valeur de base (TTC ou HT selon la base) de montants.
fn valeur_base(m: &MontantsLigne, base: BasePrix) -> Montant {
    match base {
        BasePrix::Ttc => m.ttc,
        BasePrix::Ht => m.ht,
    }
}

impl TicketValide {
    /// Nature.
    pub fn nature(&self) -> NatureTicket {
        self.nature
    }
    /// Devise.
    pub fn devise(&self) -> Devise {
        self.devise
    }
    /// Base de calcul (une seule par ticket).
    pub fn base_calcul(&self) -> BasePrix {
        self.base_calcul
    }
    /// Version du moteur de calcul.
    pub fn moteur_v(&self) -> u16 {
        self.moteur_v
    }
    /// Document d'origine (corrections).
    pub fn origine(&self) -> Option<&ReferenceDocument> {
        self.origine.as_ref()
    }
    /// Lignes.
    pub fn lignes(&self) -> &[LigneTicket] {
        &self.lignes
    }
    /// Remises de ticket ventilées.
    pub fn remises(&self) -> &[RemiseTicketVentilee] {
        &self.remises
    }
    /// Ventilation par taux.
    pub fn tva(&self) -> &[VentilationTaux] {
        &self.tva
    }
    /// Totaux HT, TVA, TTC.
    pub fn totaux(&self) -> MontantsLigne {
        self.totaux
    }
    /// Règlements.
    pub fn reglements(&self) -> &[Reglement] {
        &self.reglements
    }
    /// Événements à journaliser.
    pub fn evenements(&self) -> &[EvenementVente] {
        &self.evenements
    }

    /// Vérifie les invariants I-VEN-01 à I-VEN-12 (hors I-VEN-10 et I-VEN-14, voir README),
    /// sans relire le catalogue. Utilisable à l'ingestion et par `tilo-verify`.
    pub fn verifier_invariants(&self) -> Result<(), ErreurInvariant> {
        let base = self.base_calcul;
        let vente = self.nature == NatureTicket::Vente;
        let k = self.remises.len();
        let mut par_num: BTreeMap<u32, &LigneTicket> = BTreeMap::new();
        let mut tva: BTreeMap<TauxTva, MontantsLigne> = BTreeMap::new();
        let mut diff_remises: BTreeMap<TauxTva, MontantsLigne> = BTreeMap::new();
        let mut parts_k = vec![Montant::ZERO; k];
        let mut somme_lignes_ttc = Montant::ZERO;
        let mut precedent: Option<u32> = None;
        exiger(!self.lignes.is_empty(), "I-VEN-04", "ticket sans ligne")?;
        exiger(
            vente == self.origine.is_none(),
            "I-VEN-12",
            "origine absente ou inattendue",
        )?;
        for l in &self.lignes {
            let d = &l.description;
            let n = l.num;
            exiger(
                precedent.is_none_or(|p| p < n),
                "I-VEN-09",
                format!("numéros non croissants à {n}"),
            )?;
            precedent = Some(n);
            exiger(
                d.base_calcul == base,
                "I-VEN-01",
                format!("ligne {n} : base mélangée"),
            )?;
            exiger(
                !d.pu.est_negatif(),
                "I-VEN-03",
                format!("ligne {n} : PU négatif"),
            )?;
            // I-VEN-09 : parent avant enfant, rôles compatibles, profondeur d'options ≤ 3.
            match (d.role, l.parent_num) {
                (RoleLigne::Article | RoleLigne::Composition, None) => {}
                (RoleLigne::Composant, Some(p)) => exiger(
                    par_num
                        .get(&p)
                        .is_some_and(|x| x.description.role == RoleLigne::Composition),
                    "I-VEN-09",
                    format!("ligne {n} : composant sans menu parent"),
                )?,
                (RoleLigne::Option, Some(p)) => {
                    let mut profondeur = 1_u8;
                    let mut courant = par_num.get(&p).copied();
                    exiger(
                        courant.is_some(),
                        "I-VEN-09",
                        format!("ligne {n} : parent inconnu"),
                    )?;
                    while let Some(x) = courant {
                        match x.description.role {
                            RoleLigne::Option => {
                                profondeur = profondeur.saturating_add(1);
                                courant = x.parent_num.and_then(|q| par_num.get(&q).copied());
                            }
                            RoleLigne::Article | RoleLigne::Composant => break,
                            RoleLigne::Composition => {
                                return Err(violation(
                                    "I-VEN-09",
                                    format!("ligne {n} : option d'un menu"),
                                ));
                            }
                        }
                    }
                    exiger(
                        profondeur <= 3,
                        "I-VEN-09",
                        format!("ligne {n} : profondeur d'options > 3"),
                    )?;
                }
                _ => {
                    return Err(violation(
                        "I-VEN-09",
                        format!("ligne {n} : rôle et parent incompatibles"),
                    ));
                }
            }
            par_num.insert(n, l);

            let somme_remises = calc(
                Montant::somme(l.remises.iter().map(|r| r.montant)),
                "I-VEN-02",
            )?;
            exiger(
                somme_remises == l.remise_totale,
                "I-VEN-02",
                format!("ligne {n} : somme des remises"),
            )?;
            let somme_parts = calc(
                Montant::somme(l.parts_remise_ticket.iter().copied()),
                "I-VEN-11",
            )?;
            exiger(
                somme_parts == l.part_remise_ticket,
                "I-VEN-11",
                format!("ligne {n} : somme des parts"),
            )?;
            exiger(
                l.parts_remise_ticket.len() == k,
                "I-VEN-11",
                format!("ligne {n} : nombre de parts"),
            )?;

            if d.role == RoleLigne::Composition {
                exiger(
                    d.taux.is_none()
                        && l.brut.est_nul()
                        && l.remise_totale.est_nul()
                        && l.part_remise_ticket.est_nul()
                        && l.montants == MontantsLigne::ZERO
                        && l.montants_nets == MontantsLigne::ZERO,
                    "I-VEN-02",
                    format!("ligne {n} : COMPOSITION à montants non nuls"),
                )?;
                continue;
            }
            let Some(t) = d.taux.as_ref().map(|t| t.taux) else {
                return Err(violation("I-VEN-01", format!("ligne {n} : taux absent")));
            };
            // Signes (I-VEN-03).
            if vente {
                exiger(
                    l.quantite.est_positive(),
                    "I-VEN-03",
                    format!("ligne {n} : quantité ≤ 0"),
                )?;
                exiger(
                    !l.remise_totale.est_negatif()
                        && l.remise_totale <= l.brut
                        && !l.part_remise_ticket.est_negatif(),
                    "I-VEN-03",
                    format!("ligne {n} : remise hors [0, brut]"),
                )?;
            } else {
                exiger(
                    l.quantite.milliemes() < 0,
                    "I-VEN-03",
                    format!("ligne {n} : quantité ≥ 0 sur une correction"),
                )?;
                exiger(
                    !l.brut.est_positif()
                        && !l.remise_totale.est_positif()
                        && l.remise_totale >= l.brut
                        && !l.part_remise_ticket.est_positif(),
                    "I-VEN-03",
                    format!("ligne {n} : signes incohérents"),
                )?;
            }
            // I-VEN-02 : brut = arrondir(pu × q / 1000) (vente, annulation ; un retour partiel
            // porte la part au plus fort reste du brut restant, voir correction.rs).
            if self.nature != NatureTicket::Retour {
                let b = calc(calcul::brut(d.pu, l.quantite), "I-VEN-02")?;
                exiger(
                    b == l.brut,
                    "I-VEN-02",
                    format!("ligne {n} : brut {} ≠ {}", l.brut, b),
                )?;
            }
            let net = calc(l.brut.checked_sub(l.remise_totale), "I-VEN-02")?;
            let net_final = calc(net.checked_sub(l.part_remise_ticket), "I-VEN-11")?;
            // I-VEN-01 : cohérence et formule normative de la base.
            let attendu = calc(calcul::montants_ligne(net, t, base), "I-VEN-01")?;
            exiger(
                l.montants == attendu,
                "I-VEN-01",
                format!("ligne {n} : montants avant remise de ticket"),
            )?;
            let attendu_net = calc(calcul::montants_ligne(net_final, t, base), "I-VEN-01")?;
            exiger(
                l.montants_nets == attendu_net,
                "I-VEN-01",
                format!("ligne {n} : montants nets"),
            )?;
            exiger(
                valeur_base(&l.montants, base) == net,
                "I-VEN-01",
                format!("ligne {n} : base"),
            )?;
            exiger(
                l.montants.est_coherent() && l.montants_nets.est_coherent(),
                "I-VEN-01",
                format!("ligne {n}"),
            )?;

            somme_lignes_ttc = calc(somme_lignes_ttc.checked_add(l.montants.ttc), "I-VEN-04")?;
            calc(ajouter(&mut tva, t, l.montants_nets), "I-VEN-05")?;
            calc(
                ajouter(
                    &mut diff_remises,
                    t,
                    calc(l.montants.checked_sub(l.montants_nets), "I-VEN-05")?,
                ),
                "I-VEN-05",
            )?;
            for (acc, p) in parts_k.iter_mut().zip(&l.parts_remise_ticket) {
                *acc = calc(acc.checked_add(*p), "I-VEN-11")?;
            }
        }
        // I-VEN-05 : une entrée par taux, égale à Σ lignes(t) − Σ ventilations(t).
        exiger(
            ventilation_vec(tva) == self.tva,
            "I-VEN-05",
            "ventilation par taux",
        )?;
        let mut vent_remises: BTreeMap<TauxTva, MontantsLigne> = BTreeMap::new();
        let mut remises_ttc = Montant::ZERO;
        for (r, p) in self.remises.iter().zip(&parts_k) {
            exiger(
                r.montant == *p,
                "I-VEN-11",
                format!("remise {} : Σ parts ≠ montant", r.libelle),
            )?;
            for v in &r.ventilation {
                calc(ajouter(&mut vent_remises, v.taux, v.montants), "I-VEN-05")?;
                remises_ttc = calc(remises_ttc.checked_add(v.montants.ttc), "I-VEN-04")?;
            }
        }
        vent_remises.retain(|_, m| *m != MontantsLigne::ZERO);
        diff_remises.retain(|_, m| *m != MontantsLigne::ZERO);
        exiger(
            vent_remises == diff_remises,
            "I-VEN-05",
            "ventilation des remises de ticket",
        )?;
        // I-VEN-04.
        let somme_tva = calc(
            self.tva
                .iter()
                .try_fold(MontantsLigne::ZERO, |a, v| a.checked_add(v.montants)),
            "I-VEN-04",
        )?;
        exiger(somme_tva == self.totaux, "I-VEN-04", "totaux ≠ Σ tva[]")?;
        exiger(
            calc(somme_lignes_ttc.checked_sub(remises_ttc), "I-VEN-04")? == self.totaux.ttc,
            "I-VEN-04",
            "ttc ≠ Σ lignes − Σ remises",
        )?;
        exiger(self.totaux.est_coherent(), "I-VEN-04", "totaux incohérents")?;
        // I-VEN-06 et I-VEN-07.
        let mut encaisse = Montant::ZERO;
        for r in &self.reglements {
            exiger(
                !r.rendu.est_negatif() && r.rendu <= r.montant.abs(),
                "I-VEN-07",
                format!("règlement {}", r.num),
            )?;
            exiger(
                vente || r.rendu.est_nul(),
                "I-VEN-07",
                "rendu sur une correction",
            )?;
            encaisse = calc(
                encaisse.checked_add(calc(r.montant.checked_sub(r.rendu), "I-VEN-06")?),
                "I-VEN-06",
            )?;
        }
        exiger(
            encaisse == self.totaux.ttc,
            "I-VEN-06",
            format!("Σ règlements {encaisse} ≠ total {}", self.totaux.ttc),
        )?;
        Ok(())
    }
}
