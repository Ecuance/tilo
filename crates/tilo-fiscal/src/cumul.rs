// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Cumul des corrections sur un original (INV-INALT-05, INV-INALT-06 ; CL § 3.2 règle 1 ;
//! IN § 4.4) : contrôle **pur**, sur les tickets scellés connus, qu'une correction
//! - vise un original connu, de hash identique (I-INA-06) ;
//! - ne corrige pas une correction (seule une `REEMISSION` vise une annulation, une seule fois) ;
//! - n'annule pas deux fois le même original (**une seule annulation totale**), ni un original déjà
//!   partiellement rendu (l'annulation, inverse exact, dépasserait le montant restant) ;
//! - ne rend pas au-delà de l'original : Σ des retours ≤ original (dans la base du ticket), et par
//!   ligne Σ quantités rendues ≤ quantité vendue ;
//! - est, pour une annulation, l'**inverse exact** de l'original : lignes, `tva[]`, totaux et
//!   règlements nets par moyen (INV-INALT-05, I-VEN-12) ;
//! - recopie, pour un retour, article, prix unitaire et taux de l'original, et rembourse au prorata
//!   de la quantité rendue ([`proportionnel`]) (IN § 4.3 règle 3) ;
//! - recopie, pour une ré-émission, la vente annulée ; seuls les règlements changent (IN § 4.2).
//!
//! Le poste contrôle **avant** de sceller sur tout ce qu'il connaît (sa chaîne) ; le serveur et
//! `tilo-verify` rejouent le même registre sur l'ensemble des sources (IN § 4.4 : un dépassement
//! inter-postes constaté à l'ingestion est signalé par `RETOUR_EXCEDENTAIRE`, pas mis en
//! quarantaine).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::chaine::RefEnregistrement;
use crate::hachage::{Empreinte512, sha512};
use crate::numerotation::{Seq, SourceId};
use crate::schema::{ErreurSchema, absolu, difference, somme};
use crate::ticket::{
    BaseCalcul, LigneTicket, LigneTva, Montants, NatureTicket, TicketCanonV1, TypeCorrection,
};

/// Refus d'une correction par le registre des cumuls.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCumul {
    /// L'original n'est pas connu du registre (autre poste hors ligne, ou référence forgée).
    #[error("original {source_id} seq {seq} inconnu du registre")]
    OriginalInconnu {
        /// Source de l'original.
        source_id: String,
        /// Position de l'original.
        seq: u64,
    },
    /// Règle de correction violée.
    #[error("{invariant} : {detail}")]
    Incoherence {
        /// Identifiant d'invariant.
        invariant: &'static str,
        /// Détail.
        detail: String,
    },
    /// Dépassement de la borne canonique.
    #[error(transparent)]
    Schema(#[from] ErreurSchema),
}

fn refus(invariant: &'static str, detail: impl Into<String>) -> ErreurCumul {
    ErreurCumul::Incoherence {
        invariant,
        detail: detail.into(),
    }
}

/// Ce qu'une correction doit reprendre de l'original, sous forme compacte.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Contenu {
    base: BaseCalcul,
    lignes: Vec<LigneOriginale>,
    /// Montants des remises de ticket.
    remises_globales: Vec<i64>,
    tva: Vec<LigneTva>,
    totaux: Montants,
    /// Règlements nets (montant − rendu) par moyen, sans les nets nuls.
    reglements: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LigneOriginale {
    num: u32,
    parent_num: Option<u32>,
    /// Empreinte des valeurs recopiées (rôle, article, libellé, unité, prix unitaire, taux).
    description: Empreinte512,
    quantite: i64,
    brut: i64,
    remises: Vec<i64>,
    parts: Vec<i64>,
    total: Montants,
    net: Montants,
}

/// Empreinte des valeurs qu'une correction recopie de la ligne d'origine. Sert seulement à comparer
/// deux lignes en mémoire : elle n'est ni scellée ni enregistrée.
fn description(l: &LigneTicket) -> Empreinte512 {
    let mut octets = Vec::new();
    for champ in [
        l.role.code(),
        &l.article_ref.id,
        &l.code_article,
        &l.libelle,
        &l.categorie,
        &l.unite,
        &l.nature_operation,
    ] {
        octets.extend(champ.len().to_be_bytes());
        octets.extend(champ.as_bytes());
    }
    octets.extend(l.article_ref.version.to_be_bytes());
    octets.extend(l.pu.to_be_bytes());
    octets.extend(l.taux_tva_bp.map_or(-1, i64::from).to_be_bytes());
    sha512(&octets)
}

impl Contenu {
    fn depuis(t: &TicketCanonV1) -> Result<Self, ErreurSchema> {
        let mut reglements: BTreeMap<String, i64> = BTreeMap::new();
        for r in &t.reglements {
            let e = reglements.entry(r.moyen.clone()).or_insert(0);
            *e = somme(*e, difference(r.montant, r.rendu)?)?;
        }
        reglements.retain(|_, net| *net != 0);
        Ok(Contenu {
            base: t.base_calcul,
            lignes: t
                .lignes
                .iter()
                .map(|l| LigneOriginale {
                    num: l.num,
                    parent_num: l.parent_num,
                    description: description(l),
                    quantite: l.quantite_milli,
                    brut: l.brut,
                    remises: l.remises.iter().map(|r| r.montant).collect(),
                    parts: l.parts_remise_ticket.clone(),
                    total: l.total,
                    net: l.net,
                })
                .collect(),
            remises_globales: t.remises_globales.iter().map(|r| r.montant).collect(),
            tva: t.tva.clone(),
            totaux: t.totaux,
            reglements,
        })
    }

    /// Montant total dans la base du ticket : c'est lui qui se répartit sans écart d'arrondi entre
    /// les retours successifs (en base HT, la TVA est arrondie à chaque retour).
    fn montant(&self) -> i64 {
        match self.base {
            BaseCalcul::Ttc => self.totaux.ttc,
            BaseCalcul::Ht => self.totaux.ht,
        }
    }

    fn ligne(&self, num: u32) -> Option<&LigneOriginale> {
        self.lignes.iter().find(|l| l.num == num)
    }

    /// Ligne de premier niveau dont dépend `num` (menu d'un composant, article d'une option).
    fn racine(&self, num: u32) -> Option<&LigneOriginale> {
        let mut l = self.ligne(num)?;
        // Un parent précède toujours sa ligne (I-VEN-09) : la remontée se termine.
        while let Some(p) = l.parent_num.filter(|p| *p < l.num) {
            l = self.ligne(p)?;
        }
        Some(l)
    }

    /// `self` est-il l'opposé exact de `o`, ligne à ligne (hors numéros et règlements) ?
    fn est_oppose(&self, o: &Contenu) -> Result<(), &'static str> {
        let opposes = |a: &[i64], b: &[i64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.checked_add(*y) == Some(0))
        };
        let montants = |a: &Montants, b: &Montants| a.plus(b) == Ok(Montants::ZERO);
        if self.base != o.base {
            return Err("base de calcul");
        }
        if self.lignes.len() != o.lignes.len() {
            return Err("nombre de lignes");
        }
        for (a, b) in self.lignes.iter().zip(&o.lignes) {
            if a.description != b.description {
                return Err("article, libellé, prix unitaire ou taux d'une ligne");
            }
            if !opposes(&[a.quantite, a.brut], &[b.quantite, b.brut])
                || !opposes(&a.remises, &b.remises)
                || !opposes(&a.parts, &b.parts)
                || !montants(&a.total, &b.total)
                || !montants(&a.net, &b.net)
            {
                return Err("quantité ou montants d'une ligne");
            }
        }
        if !opposes(&self.remises_globales, &o.remises_globales) {
            return Err("remises de ticket");
        }
        let tva =
            self.tva.len() == o.tva.len()
                && self.tva.iter().zip(&o.tva).all(|(a, b)| {
                    a.taux_tva_bp == b.taux_tva_bp && montants(&a.montants, &b.montants)
                });
        if !tva || !montants(&self.totaux, &o.totaux) {
            return Err("tva[] ou totaux");
        }
        Ok(())
    }
}

/// `part` (d'un `total`) est-elle le prorata de `q` sur `q_total`, aux arrondis admis près ?
///
/// Chaque retour prend la part `q / restant` du montant **restant**, arrondie au plus proche : un
/// retour isolé s'écarte d'au plus ½ unité du prorata exact, et chacun des `k` retours antérieurs
/// peut décaler ce prorata d'au plus ½ unité encore (son propre arrondi, pondéré par
/// `q / restant ≤ 1`). D'où `|part − total × q / q_total| ≤ (1 + k) / 2`. Le retour complet de la
/// ligne (aucun retour antérieur possible) est donc exact. `k` majore le nombre de retours connus de
/// l'émetteur : ceux du registre, plus une marge pour les postes dont la chaîne n'est pas encore lue.
///
/// `arrondis` : demi-unités d'écart propres à un retour, 1 pour une quantité ou un brut. Les
/// réductions d'une ligne (remises de ligne, puis parts de remise de ticket) peuvent en cumuler
/// davantage : quand leurs arrondis feraient sortir le net de `[0, net restant de l'original]`, la
/// réduction fautive est ajustée d'autant (modele-donnees-metier.md § 4.4). Borner le net ne
/// l'éloigne jamais du prorata exact ; l'ajustement de la réduction n° `m` compense donc au plus
/// les `m` arrondis qui la précèdent (brut et réductions antérieures), soit `m / 2` unités.
fn proportionnel(part: i64, total: i64, q: i64, q_total: i64, k: u32, arrondis: usize) -> bool {
    let [part, total, q, qt] = [part, total, q, q_total].map(i128::from);
    if part < 0 || part > total || q <= 0 || q > qt {
        return false;
    }
    let marge = i128::from(k)
        .saturating_add(i128::from(RETOURS_INCONNUS))
        .min(qt.saturating_sub(q));
    let ecart = part
        .saturating_mul(qt)
        .saturating_sub(total.saturating_mul(q))
        .saturating_abs();
    // Ligne rendue entière : exact, sans aucun arrondi.
    if q == qt {
        return part == total;
    }
    let arrondis = i128::try_from(arrondis.max(1)).unwrap_or(i128::MAX);
    ecart.saturating_mul(2)
        <= marge
            .saturating_add(1)
            .saturating_mul(arrondis)
            .saturating_mul(qt)
}

/// Marge sur le nombre de retours antérieurs d'un même ticket émis par d'autres postes et non
/// encore lus (ordre inter-sources inconnu) : quelques centimes de tolérance au plus.
const RETOURS_INCONNUS: u32 = 5;

/// État d'un ticket pouvant être corrigé (vente) ou ré-émis (annulation).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Original {
    hash: Empreinte512,
    nature: NatureTicket,
    /// Contenu à recopier ou à inverser (partagé : le registre est cloné à chaque lot).
    contenu: Arc<Contenu>,
    /// Nombre de retours déjà enregistrés.
    nb_retours: u32,
    /// Σ des montants rendus par les retours déjà enregistrés, dans la base du ticket.
    rendu: i64,
    /// Σ |quantités| rendues par ligne de l'original.
    rendu_quantites: BTreeMap<u32, i64>,
    annule: bool,
    reemis: bool,
}

/// Clé d'un original : (source, position).
type CleOriginal = (SourceId, Seq);

/// Registre des originaux et de leurs corrections, alimenté dans l'ordre de validation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistreCorrections {
    originaux: BTreeMap<CleOriginal, Original>,
}

impl RegistreCorrections {
    /// Registre vide.
    #[must_use]
    pub fn nouveau() -> Self {
        Self::default()
    }

    /// L'original `(source, seq)` est-il connu ?
    #[must_use]
    pub fn connait(&self, source_id: &SourceId, seq: Seq) -> bool {
        self.originaux.contains_key(&(source_id.clone(), seq))
    }

    /// Nombre de tickets suivis.
    #[must_use]
    pub fn len(&self) -> usize {
        self.originaux.len()
    }

    /// Registre vide ?
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.originaux.is_empty()
    }

    /// Contrôle une correction **avant** son scellement, sans rien modifier. Un ticket sans
    /// correction est toujours admis.
    pub fn controler(&self, t: &TicketCanonV1) -> Result<(), ErreurCumul> {
        self.effet(t).map(|_| ())
    }

    /// Enregistre un ticket scellé et validé : applique sa correction au cumul de l'original
    /// (après contrôle) et le retient comme original possible d'une correction future.
    pub fn enregistrer(
        &mut self,
        reference: &RefEnregistrement,
        t: &TicketCanonV1,
    ) -> Result<(), ErreurCumul> {
        if let Some((cle, nouvel)) = self.effet(t)? {
            self.originaux.insert(cle, nouvel);
        }
        if matches!(t.nature, NatureTicket::Vente | NatureTicket::Annulation) {
            self.originaux.insert(
                (reference.source_id.clone(), reference.seq),
                Original {
                    hash: reference.hash,
                    nature: t.nature,
                    contenu: Arc::new(Contenu::depuis(t)?),
                    nb_retours: 0,
                    rendu: 0,
                    rendu_quantites: BTreeMap::new(),
                    annule: false,
                    reemis: false,
                },
            );
        }
        Ok(())
    }

    /// Nouvel état de l'original visé par la correction de `t` (aucun si `t` n'en porte pas).
    fn effet(&self, t: &TicketCanonV1) -> Result<Option<(CleOriginal, Original)>, ErreurCumul> {
        let Some(c) = &t.correction else {
            return Ok(None);
        };
        let cle = (c.origine.source_id.clone(), c.origine.seq);
        let Some(o) = self.originaux.get(&cle) else {
            return Err(ErreurCumul::OriginalInconnu {
                source_id: c.origine.source_id.as_str().to_owned(),
                seq: c.origine.seq.get(),
            });
        };
        if o.hash != c.origine.hash {
            return Err(refus(
                "INV-INALT-05",
                "hash de l'original différent de la référence",
            ));
        }
        let mut n = o.clone();
        match c.type_correction {
            TypeCorrection::Reemission => {
                if o.nature != NatureTicket::Annulation {
                    return Err(refus("INV-INALT-06", "une ré-émission vise une annulation"));
                }
                if o.reemis {
                    return Err(refus("INV-INALT-06", "annulation déjà ré-émise"));
                }
                // IN § 4.2 : copie de la vente annulée ; seuls les règlements sont libres.
                Contenu::depuis(t)?.est_oppose(&o.contenu).map_err(|quoi| {
                    refus(
                        "INV-INALT-05",
                        format!("la ré-émission ne recopie pas la vente annulée : {quoi}"),
                    )
                })?;
                n.reemis = true;
            }
            TypeCorrection::AnnulationTotale | TypeCorrection::CorrectionReglement => {
                if o.nature != NatureTicket::Vente {
                    return Err(refus("INV-INALT-06", "pas de correction de correction"));
                }
                if o.annule {
                    return Err(refus(
                        "INV-INALT-06",
                        "original déjà annulé : une seule annulation totale",
                    ));
                }
                if o.nb_retours != 0 || !o.rendu_quantites.is_empty() {
                    return Err(refus(
                        "INV-INALT-06",
                        "original déjà partiellement rendu : l'annulation dépasserait le restant",
                    ));
                }
                controler_inverse(t, &o.contenu)?;
                n.annule = true;
            }
            TypeCorrection::RetourPartiel | TypeCorrection::RetourEchange => {
                if o.nature != NatureTicket::Vente {
                    return Err(refus("INV-INALT-06", "pas de correction de correction"));
                }
                if o.annule {
                    return Err(refus("INV-INALT-06", "retour sur un original annulé"));
                }
                let retour = Contenu::depuis(t)?;
                let vendu = o.contenu.montant();
                n.nb_retours = o.nb_retours.saturating_add(1);
                n.rendu = somme(o.rendu, absolu(retour.montant())?)?;
                if n.rendu > vendu {
                    return Err(refus(
                        "INV-INALT-06",
                        format!(
                            "retours cumulés {} > montant de l'original {vendu}",
                            n.rendu
                        ),
                    ));
                }
                controler_retour(t, &retour, o)?;
                for l in &t.lignes {
                    let Some(k) = l.ref_num else { continue };
                    let Some(vendu) = o.contenu.ligne(k).map(|x| x.quantite) else {
                        return Err(refus(
                            "INV-INALT-06",
                            format!("ligne {k} absente de l'original"),
                        ));
                    };
                    let e = n.rendu_quantites.entry(k).or_insert(0);
                    *e = somme(*e, absolu(l.quantite_milli)?)?;
                    if *e > vendu {
                        return Err(refus(
                            "INV-INALT-06",
                            format!("ligne {k} : quantité rendue au-delà de la quantité vendue"),
                        ));
                    }
                }
            }
        }
        Ok(Some((cle, n)))
    }
}

/// Annulation : inverse exact de la vente, règlements compris (remboursés par les moyens d'origine,
/// au net du rendu) (INV-INALT-05, I-VEN-12).
fn controler_inverse(t: &TicketCanonV1, o: &Contenu) -> Result<(), ErreurCumul> {
    let ecart = |quoi: &str| {
        refus(
            "INV-INALT-05",
            format!("une annulation est l'inverse exact de l'original : {quoi}"),
        )
    };
    let a = Contenu::depuis(t)?;
    a.est_oppose(o).map_err(ecart)?;
    let lignes =
        t.lignes.iter().zip(&o.lignes).all(|(l, x)| {
            l.num == x.num && l.ref_num == Some(x.num) && l.parent_num == x.parent_num
        });
    if !lignes {
        return Err(ecart("numéros ou références des lignes"));
    }
    let reglements = a.reglements.len() == o.reglements.len()
        && a.reglements
            .iter()
            .all(|(m, net)| o.reglements.get(m).and_then(|x| x.checked_add(*net)) == Some(0));
    if !reglements {
        return Err(ecart("règlements par moyen"));
    }
    Ok(())
}

/// Retour : valeurs recopiées de l'original et montants au prorata de la quantité rendue de la
/// ligne de premier niveau (un menu ou un article à options se rend entier).
fn controler_retour(t: &TicketCanonV1, r: &Contenu, o: &Original) -> Result<(), ErreurCumul> {
    let original = &o.contenu;
    let ecart = |num: u32, quoi: &str| refus("INV-INALT-05", format!("ligne {num} : {quoi}"));
    if r.base != original.base || r.remises_globales.len() != original.remises_globales.len() {
        return Err(refus(
            "INV-INALT-05",
            "base de calcul ou remises de ticket différentes de l'original",
        ));
    }
    let mut rendues: BTreeMap<u32, i64> = BTreeMap::new();
    for l in &t.lignes {
        let Some(k) = l.ref_num else {
            return Err(ecart(l.num, "ref_num absent"));
        };
        if rendues.insert(k, absolu(l.quantite_milli)?).is_some() {
            return Err(ecart(k, "rendue deux fois par le même ticket"));
        }
    }
    // Lignes de premier niveau rendues : toutes leurs lignes filles le sont aussi.
    let racines: BTreeSet<u32> = rendues
        .keys()
        .filter_map(|k| original.racine(*k).map(|x| x.num))
        .collect();
    for x in &original.lignes {
        if original
            .racine(x.num)
            .is_some_and(|p| racines.contains(&p.num))
            && !rendues.contains_key(&x.num)
        {
            return Err(ecart(x.num, "non rendue avec la ligne dont elle dépend"));
        }
    }
    for (l, c) in t.lignes.iter().zip(&r.lignes) {
        let k = l.ref_num.unwrap_or_default();
        let (Some(x), Some(racine)) = (original.ligne(k), original.racine(k)) else {
            return Err(ecart(k, "absente de l'original"));
        };
        if c.description != x.description {
            return Err(ecart(
                k,
                "article, libellé, prix unitaire ou taux différents de l'original",
            ));
        }
        let q = rendues.get(&racine.num).copied().unwrap_or_default();
        let prorata = |part: i64, total: i64, arrondis: usize| {
            part.checked_neg().is_some_and(|p| {
                proportionnel(p, total, q, racine.quantite, o.nb_retours, arrondis)
            })
        };
        // `avant` : nombre de réductions qui précèdent celles-ci sur la ligne.
        let tous = |a: &[i64], b: &[i64], avant: usize| {
            a.len() == b.len()
                && (avant.saturating_add(1)..)
                    .zip(a.iter().zip(b))
                    .all(|(m, (p, t))| prorata(*p, *t, m))
        };
        if !prorata(c.quantite, x.quantite, 1)
            || !prorata(c.brut, x.brut, 1)
            || !tous(&c.remises, &x.remises, 0)
            || !tous(&c.parts, &x.parts, x.remises.len())
        {
            return Err(ecart(
                k,
                "montant remboursé sans rapport avec la quantité rendue",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Plus fort reste à deux poids (à égalité, la part rendue est servie) : `q / restant` de `r`.
    fn part(r: i64, q: i64, restant: i64) -> i64 {
        (2 * r * q + restant) / (2 * restant)
    }

    /// Réductions d'un retour selon modele-donnees-metier.md § 4.4, avec leur plafonnement.
    fn reductions(brut: i64, brut_restant: i64, restants: &[i64], q: i64, qr: i64) -> Vec<i64> {
        let brutes: Vec<i64> = restants.iter().map(|r| part(*r, q, qr)).collect();
        let (mut net, mut plafond, mut correcte) = (brut, brut_restant, true);
        for (p, r) in brutes.iter().zip(restants) {
            net -= p;
            plafond -= r;
            correcte &= (0..=plafond).contains(&net);
        }
        if correcte {
            return brutes;
        }
        let (mut net, mut plafond) = (brut, brut_restant);
        brutes
            .iter()
            .zip(restants)
            .map(|(p, r)| {
                plafond -= r;
                let apres = (net - p).min(plafond).max(0);
                let ajustee = net - apres;
                net = apres;
                ajustee
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]
        /// Toute suite de retours conforme au § 4.4 reste dans la tolérance du recalcul.
        #[test]
        fn retours_plafonnes_admis(
            brut in 1i64..3_000,
            fractions in prop::collection::vec(0i64..=100, 1..5),
            rendus in prop::collection::vec(1i64..4, 1..8),
            // Pièces, ou pesées au millième près.
            echelle in prop::sample::select(vec![1i64, 1000]),
        ) {
            let mut totaux = Vec::new();
            let mut net = brut;
            for f in fractions {
                let r = net * f / 100;
                totaux.push(r);
                net -= r;
            }
            let q_total: i64 = rendus.iter().sum();
            let (mut qr, mut brut_restant) = (q_total, brut);
            let mut restants = totaux.clone();
            for (k, q) in rendus.iter().enumerate() {
                let k = u32::try_from(k).unwrap();
                let b = part(brut_restant, *q, qr);
                prop_assert!(proportionnel(b, brut, *q * echelle, q_total * echelle, k, 1));
                let rs = reductions(b, brut_restant, &restants, *q, qr);
                for (i, r) in rs.iter().enumerate() {
                    prop_assert!(
                        proportionnel(*r, totaux[i], *q * echelle, q_total * echelle, k, i + 1),
                        "retour {k}, réduction {i} : {r}"
                    );
                    restants[i] -= r;
                }
                brut_restant -= b;
                qr -= q;
            }
            prop_assert_eq!(brut_restant, 0);
            prop_assert!(restants.iter().all(|r| *r == 0));
        }
    }
}
