// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul du planning, **à rebours** depuis l'heure promise.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Capacites, EtatTache};

/// Reste estimé d'une tâche en cours qui a dépassé sa durée : elle occupe toujours son poste.
pub const RESTE_MINIMAL_S: u64 = 60;

/// Tâche à planifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tache {
    /// Identifiant stable.
    pub id: String,
    /// Commande d'origine (`None` : tâche d'avance).
    pub commande: Option<String>,
    /// Poste de préparation.
    pub poste: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Quantité (millièmes).
    pub quantite_milli: i64,
    /// Durée connue, en secondes ; `None` : temps du poste.
    pub duree_s: Option<u64>,
    /// Heure promise ou échéance (ms Unix) ; `None` : à faire dès réception.
    pub promise_ms: Option<i64>,
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// État.
    pub etat: EtatTache,
    /// Prise en charge (ms Unix) d'une tâche en cours ; `None` : elle commence maintenant.
    pub commencee_ms: Option<i64>,
    /// Préparateur affecté.
    pub preparateur: Option<String>,
}

/// Tâche placée dans le planning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TachePlanifiee {
    /// Tâche.
    pub tache: Tache,
    /// Durée retenue (au moins 1 seconde).
    pub duree_s: u64,
    /// Début conseillé (ms Unix) ; prise en charge d'une tâche en cours.
    pub debut_ms: i64,
    /// Fin prévue (ms Unix).
    pub fin_ms: i64,
    /// Heure promise − durée ; `None` sans heure promise.
    pub debut_au_plus_tard_ms: Option<i64>,
    /// Dépassement prévu de l'heure promise (ms) ; 0 : à l'heure, ou aucune heure promise.
    pub retard_ms: i64,
}

/// Planning calculé : tâches à faire et en cours, par début conseillé.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planning {
    /// Tâches, dans l'ordre conseillé.
    pub taches: Vec<TachePlanifiee>,
}

/// Occupation d'un poste : variations du nombre de tâches de front, par instant. Instants sur
/// 128 bits : aucune somme de durées ne déborde.
#[derive(Clone, Default)]
struct Occupation(BTreeMap<i128, i64>);

impl Occupation {
    fn occuper(&mut self, debut: i128, fin: i128) {
        *self.0.entry(debut).or_default() += 1;
        *self.0.entry(fin).or_default() -= 1;
    }

    fn liberer(&mut self, debut: i128, fin: i128) {
        self.occuper(fin, debut);
    }

    /// Premier début `≥ depuis` laissant une place libre pendant toute la durée.
    fn premier_debut(&self, depuis: i128, duree: i128, capacite: i64) -> i128 {
        premier_debut(
            self.0.iter().map(|(t, v)| (*t, *v)),
            depuis,
            duree,
            capacite,
        )
    }

    /// Dernier début dont la fin est `≤ jusqu_a` : le même calcul, temps inversé.
    fn dernier_debut(&self, jusqu_a: i128, duree: i128, capacite: i64) -> i128 {
        let inverse = self.0.iter().rev().map(|(t, v)| (-*t, -*v));
        -premier_debut(inverse, -jusqu_a, duree, capacite) - duree
    }
}

fn premier_debut(
    variations: impl Iterator<Item = (i128, i64)>,
    depuis: i128,
    duree: i128,
    capacite: i64,
) -> i128 {
    let mut debut = depuis;
    let mut de_front = 0_i64;
    for (instant, variation) in variations {
        // `de_front` vaut jusqu'à `instant`.
        if instant > debut {
            if de_front >= capacite {
                debut = instant;
            } else if instant >= debut + duree {
                return debut;
            }
        }
        de_front += variation;
    }
    debut
}

fn ms(secondes: u64) -> i128 {
    i128::from(secondes) * 1000
}

fn borner(instant: i128) -> i64 {
    i64::try_from(instant).unwrap_or(if instant < 0 { i64::MIN } else { i64::MAX })
}

/// Tâche en cours de placement.
struct Placement<'a> {
    tache: &'a Tache,
    duree_s: u64,
    /// Échéance de classement : heure promise ou, à défaut, réception + délai visé.
    echeance: i128,
    /// Fin visée ; `None` sans heure promise.
    cible: Option<i128>,
    /// Début visé, puis retenu.
    debut: i128,
    fin: i128,
}

impl Placement<'_> {
    /// Urgence : échéance, puis ancienneté, puis identifiant (ordre total et stable).
    fn urgence(&self) -> (i128, i64, &str) {
        (self.echeance, self.tache.recue_ms, &self.tache.id)
    }
}

/// Premier début possible pour `duree`, en avançant au besoin des tâches promises déjà placées
/// (elles n'en finissent que plus tôt). Elles ne bougent que si cela avance vraiment ce début.
fn premier_debut_en_avancant(
    places: &mut [Placement<'_>],
    occupation: &mut Occupation,
    duree: i128,
    capacite: i64,
    maintenant: i128,
) -> i128 {
    let mut meilleur = occupation.premier_debut(maintenant, duree, capacite);
    let mut promises: Vec<&mut Placement<'_>> = places
        .iter_mut()
        .filter(|p| p.cible.is_some() && p.debut > maintenant && p.debut < meilleur)
        .collect();
    promises.sort_by_key(|p| p.debut);
    let mut essai = occupation.clone();
    let mut debuts = Vec::with_capacity(promises.len());
    let mut retenus = 0;
    for p in &promises {
        if p.debut >= meilleur {
            break;
        }
        essai.liberer(p.debut, p.fin);
        let debut = essai.premier_debut(maintenant, ms(p.duree_s), capacite);
        essai.occuper(debut, debut + ms(p.duree_s));
        debuts.push(debut);
        let obtenu = essai.premier_debut(maintenant, duree, capacite);
        if obtenu < meilleur {
            meilleur = obtenu;
            retenus = debuts.len();
        }
    }
    for (p, debut) in promises.into_iter().zip(debuts).take(retenus) {
        occupation.liberer(p.debut, p.fin);
        p.debut = debut;
        p.fin = debut + ms(p.duree_s);
        occupation.occuper(p.debut, p.fin);
    }
    meilleur
}

/// Place les tâches `A_FAIRE` d'un poste ; `occupation` contient ses tâches en cours.
fn placer(a_faire: &mut [Placement<'_>], occupation: &Occupation, capacite: i64, maintenant: i128) {
    // 1. Tâches promises, à rebours, la fin la plus lointaine d'abord : dernier début qui tient
    //    la fin visée. Une place occupée avance le début, au besoin dans le passé.
    let mut a_rebours = occupation.clone();
    a_faire.sort_by(|a, b| (b.cible, b.urgence()).cmp(&(a.cible, a.urgence())));
    for p in a_faire.iter_mut() {
        if let Some(cible) = p.cible {
            p.debut = a_rebours.dernier_debut(cible, ms(p.duree_s), capacite);
            a_rebours.occuper(p.debut, p.debut + ms(p.duree_s));
        }
    }
    // 2. Toutes, par urgence, à partir de maintenant : une tâche ne gêne jamais une plus urgente.
    a_faire.sort_by(|a, b| a.urgence().cmp(&b.urgence()));
    let mut retenue = occupation.clone();
    for i in 0..a_faire.len() {
        let (places, reste) = a_faire.split_at_mut(i);
        let Some(p) = reste.first_mut() else { break };
        let duree = ms(p.duree_s);
        p.debut = match p.cible {
            None => premier_debut_en_avancant(places, &mut retenue, duree, capacite, maintenant),
            Some(cible) => {
                let vise = retenue.premier_debut(p.debut.max(maintenant), duree, capacite);
                if vise + duree <= cible {
                    vise
                } else {
                    // Fin visée manquée : une place plus tôt est préférée au retard.
                    let premier = premier_debut_en_avancant(
                        places,
                        &mut retenue,
                        duree,
                        capacite,
                        maintenant,
                    );
                    if premier + duree > cible {
                        premier
                    } else {
                        retenue.dernier_debut(cible, duree, capacite)
                    }
                }
            }
        };
        p.fin = p.debut + duree;
        retenue.occuper(p.debut, p.fin);
    }
}

/// Calcule le planning à l'instant `maintenant_ms` : fonction **pure et déterministe**,
/// indépendante de l'ordre des tâches (identifiants uniques).
///
/// - Les tâches `EN_COURS` occupent leur poste jusqu'à leur fin prévue, au moins
///   [`RESTE_MINIMAL_S`] encore ; `TERMINEE` et `ANNULEE` ne figurent pas au planning.
/// - Avec heure promise : début = fin visée − durée, plus tôt si le poste est plein. Les lignes
///   d'une commande visent la même fin : l'heure promise ou, si la durée d'une ligne la rend
///   intenable, la première fin possible de cette ligne.
/// - Sans heure promise : dès que le poste a une place, sans mettre en retard une promesse tenable
///   et plus urgente. Son urgence est celle d'une promesse à réception + délai visé
///   ([`Capacites::delai_sans_promesse_s`]) : en vieillissant, elle passe devant les promesses
///   plus lointaines. Elle n'est jamais signalée en retard.
#[must_use]
pub fn planifier(taches: &[Tache], capacites: &Capacites, maintenant_ms: i64) -> Planning {
    let maintenant = i128::from(maintenant_ms);
    let delai = ms(u64::from(capacites.delai_sans_promesse_s()));
    let mut placements: Vec<Placement<'_>> = taches
        .iter()
        .filter(|t| matches!(t.etat, EtatTache::AFaire | EtatTache::EnCours))
        .map(|tache| {
            let duree_s = tache
                .duree_s
                .unwrap_or_else(|| {
                    let temps = capacites.poste(&tache.poste).temps;
                    temps.duree_s(tache.quantite_milli)
                })
                .max(1);
            // Première fin possible, sans tenir compte des autres tâches du poste.
            let (debut, fin) = if tache.etat == EtatTache::EnCours {
                let debut = i128::from(tache.commencee_ms.unwrap_or(maintenant_ms)).min(maintenant);
                let fin = (debut + ms(duree_s)).max(maintenant + ms(RESTE_MINIMAL_S));
                (debut, fin)
            } else {
                (maintenant, maintenant + ms(duree_s))
            };
            Placement {
                tache,
                duree_s,
                echeance: tache.promise_ms.map_or_else(
                    // Une horloge de poste en avance ne recule pas l'échéance.
                    || i128::from(tache.recue_ms.min(maintenant_ms)) + delai,
                    i128::from,
                ),
                cible: tache.promise_ms.map(i128::from),
                debut,
                fin,
            }
        })
        .collect();

    let mut fin_commande: BTreeMap<&str, i128> = BTreeMap::new();
    for p in placements.iter().filter(|p| p.cible.is_some()) {
        if let Some(c) = &p.tache.commande {
            let fin = fin_commande.entry(c).or_insert(p.fin);
            *fin = p.fin.max(*fin);
        }
    }
    for p in &mut placements {
        let possible = p
            .tache
            .commande
            .as_deref()
            .and_then(|c| fin_commande.get(c));
        if let (Some(cible), Some(possible)) = (p.cible, possible) {
            p.cible = Some(cible.max(*possible));
        }
    }

    let mut occupations: BTreeMap<&str, Occupation> = BTreeMap::new();
    let mut a_faire: BTreeMap<&str, Vec<Placement<'_>>> = BTreeMap::new();
    let mut places = Vec::with_capacity(placements.len());
    for p in placements {
        let poste = p.tache.poste.as_str();
        if p.tache.etat == EtatTache::EnCours {
            occupations
                .entry(poste)
                .or_default()
                .occuper(p.debut, p.fin);
            places.push(p);
        } else {
            a_faire.entry(poste).or_default().push(p);
        }
    }
    for (poste, mut du_poste) in a_faire {
        placer(
            &mut du_poste,
            occupations.entry(poste).or_default(),
            i64::from(capacites.poste(poste).capacite),
            maintenant,
        );
        places.append(&mut du_poste);
    }

    places.sort_by(|a, b| (a.debut, a.fin, a.urgence()).cmp(&(b.debut, b.fin, b.urgence())));
    Planning {
        taches: places
            .into_iter()
            .map(|p| {
                let promise = p.tache.promise_ms.map(i128::from);
                TachePlanifiee {
                    tache: p.tache.clone(),
                    duree_s: p.duree_s,
                    debut_ms: borner(p.debut),
                    fin_ms: borner(p.fin),
                    debut_au_plus_tard_ms: promise.map(|x| borner(x - ms(p.duree_s))),
                    retard_ms: promise.map_or(0, |x| borner((p.fin - x).max(0))),
                }
            })
            .collect(),
    }
}
