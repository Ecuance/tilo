// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul du planning, **à rebours** depuis l'heure promise.

use std::collections::{BTreeMap, BTreeSet};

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

/// Occupation d'un poste : nombre de tâches de front par palier. Instants sur 128 bits : aucune
/// somme de durées ne déborde.
#[derive(Clone)]
struct Occupation {
    /// `(instant, tâches de front à partir de cet instant)`, par instant ; zéro avant le premier.
    paliers: Vec<(i128, i64)>,
    capacite: i64,
    /// Le poste est plein sans interruption de maintenant jusqu'à cet instant exclu : aucune
    /// recherche n'a à relire ce passage.
    plein: i128,
}

impl Occupation {
    fn nouvelle(capacite: i64, maintenant: i128) -> Self {
        Occupation {
            paliers: Vec::new(),
            capacite,
            plein: maintenant,
        }
    }

    /// Rang du premier palier postérieur à `instant`, et tâches de front à `instant`.
    fn situer(&self, instant: i128) -> (usize, i64) {
        let suivant = self.paliers.partition_point(|(t, _)| *t <= instant);
        let de_front = suivant
            .checked_sub(1)
            .and_then(|i| self.paliers.get(i))
            .map_or(0, |(_, n)| *n);
        (suivant, de_front)
    }

    /// Rang du palier qui commence à `instant`, créé au besoin.
    fn palier(&mut self, instant: i128) -> usize {
        let (suivant, de_front) = self.situer(instant);
        match suivant.checked_sub(1) {
            Some(i) if self.paliers.get(i).is_some_and(|(t, _)| *t == instant) => i,
            _ => {
                self.paliers.insert(suivant, (instant, de_front));
                suivant
            }
        }
    }

    fn varier(&mut self, debut: i128, fin: i128, variation: i64) {
        let premier = self.palier(debut);
        let dernier = self.palier(fin);
        for (_, n) in self.paliers.iter_mut().take(dernier).skip(premier) {
            *n += variation;
        }
    }

    fn occuper(&mut self, debut: i128, fin: i128) {
        self.varier(debut, fin, 1);
        let (suivant, mut de_front) = self.situer(self.plein);
        for (instant, apres) in self.paliers.iter().skip(suivant) {
            if de_front < self.capacite {
                break;
            }
            self.plein = *instant;
            de_front = *apres;
        }
    }

    fn liberer(&mut self, debut: i128, fin: i128) {
        self.varier(debut, fin, -1);
        self.plein = self.plein.min(debut);
    }

    /// Premier début `≥ depuis` (lui-même `≥` maintenant) laissant une place libre pendant toute
    /// la durée.
    fn premier_debut(&self, depuis: i128, duree: i128) -> i128 {
        let mut debut = depuis.max(self.plein);
        let (suivant, mut de_front) = self.situer(debut);
        for (instant, apres) in self.paliers.iter().skip(suivant) {
            if de_front >= self.capacite {
                debut = *instant;
            } else if *instant >= debut + duree {
                return debut;
            }
            de_front = *apres;
        }
        debut
    }

    /// Dernier début dont la fin est `≤ jusqu_a`, au besoin dans le passé.
    fn dernier_debut(&self, jusqu_a: i128, duree: i128) -> i128 {
        let mut fin = jusqu_a;
        let avant = self.paliers.partition_point(|(t, _)| *t < fin);
        for (instant, de_front) in self.paliers.iter().take(avant).rev() {
            if *de_front >= self.capacite {
                fin = *instant;
            } else if *instant <= fin - duree {
                break;
            }
        }
        fin - duree
    }
}

fn ms(secondes: u64) -> i128 {
    i128::from(secondes) * 1000
}

fn borner(instant: i128) -> i64 {
    i64::try_from(instant).unwrap_or(if instant < 0 { i64::MIN } else { i64::MAX })
}

/// Tâche en cours de placement.
#[derive(Clone)]
struct Placement<'a> {
    tache: &'a Tache,
    duree_s: u64,
    /// Heure promise.
    promise: Option<i128>,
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

    /// Dépassement de l'heure promise ; 0 à l'heure ou sans heure promise.
    fn retard(&self) -> i128 {
        self.promise.map_or(0, |x| (self.fin - x).max(0))
    }
}

/// Premier début possible pour `duree`, en avançant au besoin des tâches promises déjà placées
/// (elles n'en finissent que plus tôt). Elles ne bougent que si cela avance vraiment ce début.
fn premier_debut_en_avancant(
    places: &mut [Placement<'_>],
    occupation: &mut Occupation,
    duree: i128,
    maintenant: i128,
) -> i128 {
    let mut meilleur = occupation.premier_debut(maintenant, duree);
    // Une tâche qui commence au plus tard à la fin du passage plein ne peut pas être avancée.
    let mut promises: Vec<&mut Placement<'_>> = places
        .iter_mut()
        .filter(|p| p.cible.is_some() && p.debut > occupation.plein && p.debut < meilleur)
        .collect();
    if promises.is_empty() {
        return meilleur;
    }
    promises.sort_by_key(|p| p.debut);
    let mut essai = occupation.clone();
    let mut debuts = Vec::with_capacity(promises.len());
    let mut retenus = 0;
    for p in &promises {
        if p.debut >= meilleur {
            break;
        }
        if p.debut <= essai.plein {
            debuts.push(p.debut);
            continue;
        }
        essai.liberer(p.debut, p.fin);
        let debut = essai.premier_debut(maintenant, ms(p.duree_s));
        essai.occuper(debut, debut + ms(p.duree_s));
        debuts.push(debut);
        // Sans déplacement, l'occupation d'essai n'a pas changé.
        if debut != p.debut {
            let obtenu = essai.premier_debut(maintenant, duree);
            if obtenu < meilleur {
                meilleur = obtenu;
                retenus = debuts.len();
            }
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
fn placer(a_faire: &mut [Placement<'_>], occupation: Occupation, maintenant: i128) {
    // 1. Tâches promises, à rebours, la fin la plus lointaine d'abord : dernier début qui tient
    //    la fin visée. Une place occupée avance le début, au besoin dans le passé.
    let mut a_rebours = occupation.clone();
    a_faire.sort_by(|a, b| (b.cible, b.urgence()).cmp(&(a.cible, a.urgence())));
    for p in a_faire.iter_mut() {
        if let Some(cible) = p.cible {
            p.debut = a_rebours.dernier_debut(cible, ms(p.duree_s));
            a_rebours.occuper(p.debut, p.debut + ms(p.duree_s));
        }
    }
    // 2. Toutes, par urgence, à partir de maintenant : une tâche ne gêne jamais une plus urgente.
    a_faire.sort_by(|a, b| a.urgence().cmp(&b.urgence()));
    let mut retenue = occupation;
    for i in 0..a_faire.len() {
        let (places, reste) = a_faire.split_at_mut(i);
        let Some(p) = reste.first_mut() else { break };
        let duree = ms(p.duree_s);
        p.debut = match p.cible {
            None => premier_debut_en_avancant(places, &mut retenue, duree, maintenant),
            Some(cible) => {
                let vise = retenue.premier_debut(p.debut.max(maintenant), duree);
                if vise + duree <= cible {
                    vise
                } else {
                    // Fin visée manquée : une place plus tôt est préférée au retard.
                    let premier =
                        premier_debut_en_avancant(places, &mut retenue, duree, maintenant);
                    if premier + duree > cible {
                        premier
                    } else {
                        retenue.dernier_debut(cible, duree)
                    }
                }
            }
        };
        p.fin = p.debut + duree;
        retenue.occuper(p.debut, p.fin);
    }
}

/// Tâches `A_FAIRE` et `EN_COURS` à placer, fins visées de chaque commande comprises ;
/// `promise_ms` donne l'heure promise d'une tâche.
fn a_placer<'a>(
    taches: &'a [Tache],
    promise_ms: impl Fn(&Tache) -> Option<i64>,
    capacites: &Capacites,
    maintenant_ms: i64,
) -> Vec<Placement<'a>> {
    let maintenant = i128::from(maintenant_ms);
    let delai = ms(u64::from(capacites.delai_sans_promesse_s()));
    let mut placements: Vec<Placement<'_>> = taches
        .iter()
        .filter(|t| matches!(t.etat, EtatTache::AFaire | EtatTache::EnCours))
        .map(|tache| {
            let promise = promise_ms(tache).map(i128::from);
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
                promise,
                // Une horloge de poste en avance ne recule pas l'échéance.
                echeance: promise
                    .unwrap_or_else(|| i128::from(tache.recue_ms.min(maintenant_ms)) + delai),
                cible: promise,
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
    placements
}

/// Place les tâches, poste par poste : chaque poste est indépendant des autres.
fn repartir<'a>(
    placements: impl IntoIterator<Item = Placement<'a>>,
    capacites: &Capacites,
    maintenant: i128,
) -> Vec<Placement<'a>> {
    let mut postes: BTreeMap<&str, (Occupation, Vec<Placement<'a>>)> = BTreeMap::new();
    let mut places = Vec::new();
    for p in placements {
        let poste = p.tache.poste.as_str();
        let (occupation, a_faire) = postes.entry(poste).or_insert_with(|| {
            let capacite = i64::from(capacites.poste(poste).capacite);
            (Occupation::nouvelle(capacite, maintenant), Vec::new())
        });
        if p.tache.etat == EtatTache::EnCours {
            occupation.occuper(p.debut, p.fin);
            places.push(p);
        } else {
            a_faire.push(p);
        }
    }
    for (occupation, mut a_faire) in postes.into_values() {
        placer(&mut a_faire, occupation, maintenant);
        places.append(&mut a_faire);
    }
    places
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
    let placements = a_placer(taches, |t| t.promise_ms, capacites, maintenant_ms);
    let mut places = repartir(placements, capacites, i128::from(maintenant_ms));
    places.sort_by(|a, b| (a.debut, a.fin, a.urgence()).cmp(&(b.debut, b.fin, b.urgence())));
    Planning {
        taches: places
            .into_iter()
            .map(|p| TachePlanifiee {
                tache: p.tache.clone(),
                duree_s: p.duree_s,
                debut_ms: borner(p.debut),
                fin_ms: borner(p.fin),
                debut_au_plus_tard_ms: p.promise.map(|x| borner(x - ms(p.duree_s))),
                retard_ms: borner(p.retard()),
            })
            .collect(),
    }
}

/// Pour chaque heure de `promesses_ms`, vrai si la commande `ajoutee` promise à cette heure peut
/// être tenue : ajoutée à `taches`, elle est prête à l'heure et ne met en retard aucune tâche qui
/// ne l'était pas déjà (F-WEB-03). L'heure promise d'un créneau de retrait est son **début**
/// (F-RES-07).
///
/// Même résultat qu'un appel de [`planifier`] par heure, en un seul calcul : les postes que
/// `ajoutee` n'utilise pas ne sont pas replacés. Les heures promises de ses tâches sont ignorées ;
/// leurs identifiants et leur commande ne figurent pas dans `taches`.
#[must_use]
pub fn promesses_tenables(
    taches: &[Tache],
    ajoutee: &[Tache],
    promesses_ms: &[i64],
    capacites: &Capacites,
    maintenant_ms: i64,
) -> Vec<bool> {
    let maintenant = i128::from(maintenant_ms);
    let postes: BTreeSet<&str> = ajoutee.iter().map(|t| t.poste.as_str()).collect();
    let mut concernees = a_placer(taches, |t| t.promise_ms, capacites, maintenant_ms);
    concernees.retain(|p| postes.contains(p.tache.poste.as_str()));
    let deja: BTreeSet<&str> = repartir(concernees.iter().cloned(), capacites, maintenant)
        .iter()
        .filter(|p| p.retard() > 0)
        .map(|p| p.tache.id.as_str())
        .collect();
    promesses_ms
        .iter()
        .map(|promise| {
            let ajoutees = a_placer(ajoutee, |_| Some(*promise), capacites, maintenant_ms);
            let toutes = concernees.iter().cloned().chain(ajoutees);
            repartir(toutes, capacites, maintenant)
                .iter()
                .all(|p| p.retard() == 0 || deja.contains(p.tache.id.as_str()))
        })
        .collect()
}
