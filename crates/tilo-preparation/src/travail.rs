// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Travail de la cuisine** : construction unique des tâches de préparation à partir des bons des
//! postes, des commandes des bornes et du site et des tâches d'avance (F-RES-07, F-WEB-03).
//!
//! L'écran de cuisine et le choix des créneaux du site partagent ces règles, faute de quoi un
//! créneau proposé au client serait déjà en retard en cuisine :
//! - une commande du site est promise pour le **début** de son créneau de retrait ;
//! - une ligne terminée, annulée ou d'un document clos n'occupe plus la cuisine ;
//! - une annulation réduit d'abord ce qui n'est pas commencé ;
//! - l'échéance d'une tâche d'avance est une heure murale, juste aussi les jours de changement
//!   d'heure ; de la veille, il ne reste que les tâches en cours (service de nuit).
//!
//! Étapes : [`Sources::rassembler`], lecture des états de [`Releve::ids`] par l'appelant,
//! [`Releve::avec_etats`], puis [`Travail::taches`] pour [`crate::planifier`] ou
//! [`crate::promesses_tenables`].

use core::cmp::Reverse;
use std::collections::BTreeMap;

use tilo_domain::commandes_table::EtatCommandeTable;
use tilo_domain::fuseau::{Fuseau, JourLocal};
use tilo_domain::restauration::{EtatBon, LigneBon, NatureBon, POSTE_PAR_DEFAUT, PlanSalle};

use crate::{EtatTache, ParametresPreparation, Tache};

/// Bon de préparation d'un poste de caisse, envoi ou annulation.
#[derive(Clone, Copy, Debug)]
pub struct Bon<'a> {
    /// Identifiant.
    pub bon_id: &'a str,
    /// Poste de caisse émetteur.
    pub source: &'a str,
    /// Commande (panier de la table).
    pub commande: &'a str,
    /// Table.
    pub table: Option<&'a str>,
    /// Poste de préparation.
    pub poste: &'a str,
    /// Envoi ou annulation.
    pub nature: NatureBon,
    /// Rang dans la commande.
    pub rang: u32,
    /// Lignes.
    pub lignes: &'a [LigneBon],
    /// Émission (ms Unix).
    pub emis_ms: i64,
    /// État.
    pub etat: EtatBon,
}

/// Commande d'une borne de table.
#[derive(Clone, Copy, Debug)]
pub struct CommandeBorne<'a> {
    /// Identifiant.
    pub commande_id: &'a str,
    /// Table.
    pub table: &'a str,
    /// Lignes, numérotées à partir de 1.
    pub lignes: &'a [LigneBon],
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// État.
    pub etat: EtatCommandeTable,
}

/// Situation d'une commande du site, vue de la cuisine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EtatSite {
    /// Créneau réservé, paiement attendu : rien à préparer, mais la place est prise.
    Reservee,
    /// À préparer ou en préparation.
    APreparer,
    /// Prête ou remise au client.
    Close,
    /// Annulée ou expirée.
    Annulee,
}

/// Commande du site de vente en ligne.
#[derive(Clone, Copy, Debug)]
pub struct CommandeSite<'a> {
    /// Identifiant.
    pub commande_id: &'a str,
    /// Lignes, numérotées à partir de 1.
    pub lignes: &'a [LigneBon],
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// **Début** du créneau de retrait (ms Unix) : c'est l'heure promise (F-RES-07).
    pub creneau_debut_ms: i64,
    /// Situation.
    pub etat: EtatSite,
}

/// Occurrence d'une tâche d'avance.
#[derive(Clone, Copy, Debug)]
pub struct TacheAvance<'a> {
    /// Identifiant stable de l'occurrence (`AVANCE:<tâche>:<jour>`).
    pub id: &'a str,
    /// Jour de l'occurrence, l'un de [`jours_d_avance`].
    pub jour: JourLocal,
    /// Libellé.
    pub libelle: &'a str,
    /// Quantité (millièmes).
    pub quantite_milli: i64,
    /// Poste de préparation.
    pub poste: &'a str,
    /// Durée totale (secondes) ; `None` : temps du poste.
    pub duree_s: Option<u32>,
    /// Échéance : heure murale, en minutes depuis minuit.
    pub echeance_min: u16,
    /// Création (ms Unix).
    pub creee_ms: i64,
    /// État de l'occurrence.
    pub etat: EtatConnu,
}

/// Dernier état inscrit d'une tâche ; par défaut, `A_FAIRE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EtatConnu {
    /// État.
    pub etat: EtatTache,
    /// Instant de cet état (ms Unix) ; en `EN_COURS`, la prise en charge.
    pub depuis_ms: Option<i64>,
}

/// Routage des commandes de borne et du site vers les postes de préparation.
#[derive(Clone, Copy, Debug, Default)]
pub struct Routage<'a> {
    /// Plan de salle.
    pub plan: Option<&'a PlanSalle>,
    /// Catégorie de chaque article ; `None` : carte indisponible.
    pub categories: Option<&'a BTreeMap<String, String>>,
}

impl Routage<'_> {
    /// Poste qui prépare un article.
    #[must_use]
    pub fn poste(&self, code_article: &str) -> String {
        let categorie = self
            .categories
            .and_then(|c| c.get(code_article))
            .map_or("", String::as_str);
        self.plan
            .and_then(|p| p.poste_pour(categorie, code_article))
            .map_or_else(|| POSTE_PAR_DEFAUT.to_owned(), |p| p.code.clone())
    }
}

/// Jours dont les tâches d'avance sont à lire : la veille, puis le jour local de `maintenant_ms` ;
/// `None` hors calendrier.
#[must_use]
pub fn jours_d_avance(fuseau: Fuseau, maintenant_ms: i64) -> Option<[JourLocal; 2]> {
    let jour = fuseau.jour_local(maintenant_ms)?;
    Some([jour.veille()?, jour])
}

/// Documents qui donnent du travail à la cuisine d'un établissement.
#[derive(Clone, Debug, Default)]
pub struct Sources<'a> {
    /// Bons des postes, envois **et** annulations, clos récents compris.
    pub bons: Vec<Bon<'a>>,
    /// Commandes des bornes.
    pub bornes: Vec<CommandeBorne<'a>>,
    /// Commandes du site.
    pub site: Vec<CommandeSite<'a>>,
    /// Tâches d'avance des deux jours de [`jours_d_avance`].
    pub avance: Vec<TacheAvance<'a>>,
}

/// Document d'où vient une ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Document {
    /// Bon d'envoi d'un poste de caisse.
    Bon {
        /// Identifiant du bon.
        bon_id: String,
    },
    /// Commande d'une borne de table.
    Borne {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Commande du site.
    Site {
        /// Identifiant de la commande.
        commande_id: String,
    },
    /// Tâche d'avance.
    Avance,
}

impl Document {
    /// Commande dont les lignes doivent finir ensemble ; aucune pour une tâche d'avance.
    #[must_use]
    pub fn commande(&self) -> Option<&str> {
        match self {
            Document::Bon { bon_id } => Some(bon_id),
            Document::Borne { commande_id } | Document::Site { commande_id } => Some(commande_id),
            Document::Avance => None,
        }
    }

    /// Identifiant stable de la ligne `num`, clé de l'historique des états.
    fn id_ligne(&self, num: u32) -> String {
        let origine = match self {
            Document::Bon { .. } => "BON",
            Document::Borne { .. } => "BORNE",
            Document::Site { .. } => "WEB",
            Document::Avance => "AVANCE",
        };
        format!("{origine}:{}:{num}", self.commande().unwrap_or_default())
    }
}

/// Ligne à préparer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LigneTravail {
    /// Identifiant stable de la tâche (`BON:<bon>:<n>`, `BORNE:…`, `WEB:…`, `AVANCE:…`).
    pub id: String,
    /// Document d'origine.
    pub document: Document,
    /// Document clos : bon prêt ou servi, commande servie, prête ou remise, jour passé.
    pub close: bool,
    /// Créneau réservé mais commande pas encore payée.
    pub reservee: bool,
    /// Poste de préparation.
    pub poste: String,
    /// Faux : carte indisponible, le poste est inconnu.
    pub routee: bool,
    /// Article ; `None` pour une tâche d'avance.
    pub code_article: Option<String>,
    /// Libellé.
    pub libelle: String,
    /// Quantité demandée (millièmes).
    pub prevue_milli: i64,
    /// Quantité restante, annulations déduites (millièmes).
    pub restante_milli: i64,
    /// Durée propre à la tâche d'avance (secondes).
    pub duree_s: Option<u64>,
    /// Heure promise ou échéance (ms Unix).
    pub promise_ms: Option<i64>,
    /// Réception (ms Unix).
    pub recue_ms: i64,
    /// État de la tâche.
    pub etat: EtatConnu,
}

impl LigneTravail {
    /// Entièrement annulée.
    #[must_use]
    pub const fn annulee(&self) -> bool {
        self.restante_milli <= 0
    }

    /// Montrée en cuisine : à faire ou en cours. Annulée, elle ne reste que si quelqu'un y
    /// travaille ; une commande pas encore payée n'est pas montrée.
    #[must_use]
    pub fn affichee(&self) -> bool {
        match self.etat.etat {
            EtatTache::AFaire => !self.annulee() && !self.close && !self.reservee,
            EtatTache::EnCours => self.annulee() || !self.close,
            EtatTache::Terminee | EtatTache::Annulee => false,
        }
    }

    /// Occupe la cuisine : ni annulée, ni close, ni terminée.
    #[must_use]
    pub fn occupe(&self) -> bool {
        !self.annulee()
            && !self.close
            && matches!(self.etat.etat, EtatTache::AFaire | EtatTache::EnCours)
    }
}

/// Bon d'annulation, une ligne à la fois.
#[derive(Clone, Debug)]
struct Annulation {
    source: String,
    commande: String,
    rang: u32,
    poste: String,
    num: u32,
    detail: AnnulationSansTache,
}

/// Annulation (ou part d'annulation) qui ne vise aucune tâche connue : à vérifier en cuisine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnulationSansTache {
    /// Bon d'annulation.
    pub bon_id: String,
    /// Table.
    pub table: Option<String>,
    /// Émission (ms Unix).
    pub emis_ms: i64,
    /// Article.
    pub code_article: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité sans tâche (millièmes).
    pub quantite_milli: i64,
}

/// Envoi visé par une annulation : poste de caisse, commande et rang du bon, table de la borne.
#[derive(Clone, Debug)]
enum Provenance {
    Bon {
        source: String,
        commande: String,
        rang: u32,
        num: u32,
    },
    Borne {
        table: String,
    },
    Autre,
}

/// Lignes rassemblées, **sans** leur état : à compléter par [`Releve::avec_etats`].
#[derive(Clone, Debug)]
pub struct Releve {
    lignes: Vec<(LigneTravail, Provenance)>,
    annulations: Vec<Annulation>,
}

impl Sources<'_> {
    /// Lignes de tous les documents, avec leur poste et leur heure promise.
    #[must_use]
    pub fn rassembler(&self, routage: &Routage<'_>, fuseau: Fuseau, maintenant_ms: i64) -> Releve {
        let mut lignes = Vec::new();
        let mut annulations = Vec::new();
        for b in &self.bons {
            if b.nature == NatureBon::Annulation {
                annulations.extend(b.lignes.iter().map(|l| Annulation {
                    source: b.source.to_owned(),
                    commande: b.commande.to_owned(),
                    rang: b.rang,
                    poste: b.poste.to_owned(),
                    num: l.num,
                    detail: AnnulationSansTache {
                        bon_id: b.bon_id.to_owned(),
                        table: b.table.map(str::to_owned),
                        emis_ms: b.emis_ms,
                        code_article: l.code_article.clone(),
                        libelle: l.libelle.clone(),
                        quantite_milli: l.quantite_milli,
                    },
                }));
                continue;
            }
            let document = Document::Bon {
                bon_id: b.bon_id.to_owned(),
            };
            lignes.extend(b.lignes.iter().map(|l| {
                let ligne = LigneTravail {
                    close: b.etat >= EtatBon::Pret,
                    poste: b.poste.to_owned(),
                    ..ligne(&document, l, b.emis_ms)
                };
                let provenance = Provenance::Bon {
                    source: b.source.to_owned(),
                    commande: b.commande.to_owned(),
                    rang: b.rang,
                    num: l.num,
                };
                (ligne, provenance)
            }));
        }
        let routee = routage.categories.is_some();
        for c in &self.bornes {
            let document = Document::Borne {
                commande_id: c.commande_id.to_owned(),
            };
            let annulee = c.etat == EtatCommandeTable::Annulee;
            lignes.extend(c.lignes.iter().map(|l| {
                let ligne = LigneTravail {
                    close: c.etat >= EtatCommandeTable::Servie,
                    poste: routage.poste(&l.code_article),
                    routee,
                    restante_milli: if annulee { 0 } else { l.quantite_milli },
                    ..ligne(&document, l, c.recue_ms)
                };
                let provenance = Provenance::Borne {
                    table: c.table.to_owned(),
                };
                (ligne, provenance)
            }));
        }
        for c in &self.site {
            let document = Document::Site {
                commande_id: c.commande_id.to_owned(),
            };
            let annulee = c.etat == EtatSite::Annulee;
            lignes.extend(c.lignes.iter().map(|l| {
                let ligne = LigneTravail {
                    close: c.etat == EtatSite::Close,
                    reservee: c.etat == EtatSite::Reservee,
                    poste: routage.poste(&l.code_article),
                    routee,
                    restante_milli: if annulee { 0 } else { l.quantite_milli },
                    promise_ms: Some(c.creneau_debut_ms),
                    ..ligne(&document, l, c.recue_ms)
                };
                (ligne, Provenance::Autre)
            }));
        }
        let aujourd_hui = fuseau.jour_local(maintenant_ms);
        lignes.extend(self.avance.iter().map(|t| {
            let ligne = LigneTravail {
                id: t.id.to_owned(),
                document: Document::Avance,
                // D'un autre jour, il ne reste que ce que quelqu'un a commencé.
                close: Some(t.jour) != aujourd_hui && t.etat.etat != EtatTache::EnCours,
                reservee: false,
                poste: t.poste.to_owned(),
                routee: true,
                code_article: None,
                libelle: t.libelle.to_owned(),
                prevue_milli: t.quantite_milli,
                restante_milli: t.quantite_milli,
                duree_s: t.duree_s.map(u64::from),
                promise_ms: Some(fuseau.instant_mural(t.jour, t.echeance_min)),
                recue_ms: t.creee_ms,
                etat: t.etat,
            };
            (ligne, Provenance::Autre)
        }));
        annulations.sort_by_key(|a| a.rang);
        Releve {
            lignes,
            annulations,
        }
    }
}

fn ligne(document: &Document, l: &LigneBon, recue_ms: i64) -> LigneTravail {
    LigneTravail {
        id: document.id_ligne(l.num),
        document: document.clone(),
        close: false,
        reservee: false,
        poste: String::new(),
        routee: true,
        code_article: Some(l.code_article.clone()),
        libelle: l.libelle.clone(),
        prevue_milli: l.quantite_milli,
        restante_milli: l.quantite_milli,
        duree_s: None,
        promise_ms: None,
        recue_ms,
        etat: EtatConnu::default(),
    }
}

impl Releve {
    /// Identifiants des tâches dont l'état est à lire (les tâches d'avance portent déjà le leur).
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.lignes
            .iter()
            .filter(|(l, _)| l.document != Document::Avance)
            .map(|(l, _)| l.id.as_str())
    }

    /// Applique les états lus (une tâche absente est `A_FAIRE`), puis les annulations : la même
    /// ligne de la même commande, envoyée avant elles ; à défaut (commande de borne reprise en
    /// caisse, jamais renvoyée en cuisine), le même article commandé avant par la borne de la
    /// table.
    #[must_use]
    pub fn avec_etats(mut self, etats: &BTreeMap<String, EtatConnu>) -> Travail {
        for (l, _) in &mut self.lignes {
            if let Some(e) = etats.get(&l.id) {
                l.etat = *e;
            }
        }
        let mut sans_tache = Vec::new();
        for mut a in self.annulations {
            let reste = deduire(
                &mut self.lignes,
                a.detail.quantite_milli,
                &a.poste,
                |_, p| {
                    matches!(p, Provenance::Bon { source, commande, rang, num }
                        if *num == a.num && *source == a.source
                            && *commande == a.commande && *rang < a.rang)
                },
            );
            let reste = deduire(&mut self.lignes, reste, &a.poste, |l, p| {
                matches!(p, Provenance::Borne { table } if Some(table) == a.detail.table.as_ref())
                    && l.code_article.as_ref() == Some(&a.detail.code_article)
                    && l.recue_ms <= a.detail.emis_ms
            });
            if reste > 0 {
                a.detail.quantite_milli = reste;
                sans_tache.push(a.detail);
            }
        }
        Travail {
            lignes: self.lignes.into_iter().map(|(l, _)| l).collect(),
            annulations_sans_tache: sans_tache,
        }
    }
}

/// Répartit `quantite_milli` annulée sur les lignes visées : d'abord celles du poste qui reçoit
/// l'annulation ; parmi elles, celles déjà retirées ou pas commencées, puis en cours, puis
/// terminées ; à égalité, la plus récente. Rend le reste.
fn deduire(
    lignes: &mut [(LigneTravail, Provenance)],
    quantite_milli: i64,
    poste: &str,
    visee: impl Fn(&LigneTravail, &Provenance) -> bool,
) -> i64 {
    let avancement = |l: &LigneTravail| match l.etat.etat {
        EtatTache::Annulee => 0,
        EtatTache::AFaire if !l.close => 1,
        EtatTache::EnCours if !l.close => 2,
        _ => 3,
    };
    let mut visees: Vec<&mut LigneTravail> = lignes
        .iter_mut()
        .filter(|(l, p)| !l.annulee() && visee(l, p))
        .map(|(l, _)| l)
        .collect();
    visees.sort_by_key(|l| (l.poste != poste, avancement(l), Reverse(l.recue_ms)));
    let mut reste = quantite_milli;
    for l in visees {
        let part = reste.min(l.restante_milli);
        l.restante_milli -= part;
        reste -= part;
    }
    reste
}

/// Commandes du site dont le créneau est réservé sans être encore payées.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reservations {
    /// Comptées : choix des créneaux encore tenables.
    Comptees,
    /// Ignorées : écran de cuisine, rien n'est à préparer avant le paiement.
    Ignorees,
}

/// Tout ce qu'il y a à préparer, états et annulations appliqués.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Travail {
    /// Lignes de tous les documents, closes et annulées comprises.
    pub lignes: Vec<LigneTravail>,
    /// Annulations sans tâche visée.
    pub annulations_sans_tache: Vec<AnnulationSansTache>,
}

impl Travail {
    /// Tâches qui occupent la cuisine, pour [`crate::planifier`] et
    /// [`crate::promesses_tenables`].
    #[must_use]
    pub fn taches(
        &self,
        parametres: &ParametresPreparation,
        reservations: Reservations,
    ) -> Vec<Tache> {
        self.lignes
            .iter()
            .filter(|l| l.occupe() && (reservations == Reservations::Comptees || !l.reservee))
            .map(|l| Tache {
                id: l.id.clone(),
                commande: l.document.commande().map(str::to_owned),
                poste: l.poste.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: l.restante_milli,
                duree_s: l.duree_s.or_else(|| {
                    let article = l.code_article.as_deref()?;
                    parametres.duree_article_s(article, l.restante_milli)
                }),
                promise_ms: l.promise_ms,
                recue_ms: l.recue_ms,
                etat: l.etat.etat,
                commencee_ms: l.etat.depuis_ms,
                preparateur: None,
            })
            .collect()
    }
}
