// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Planning de préparation** (F-RES-07, F-WEB-03) : une ligne à préparer = une tâche, prise,
//! terminée ou rendue depuis un écran de cuisine ; le responsable réaffecte et gère les tâches
//! d'avance.
//!
//! | Route | Rôle |
//! |---|---|
//! | `GET /api/cuisine/planning` | tâches de l'écran, dans l'ordre conseillé ; pilotage pour le responsable |
//! | `POST /api/cuisine/taches/{tache}` | `PRENDRE`, `TERMINER`, `RENDRE`, `RETIRER` (annulée), `REAFFECTER` (responsable) |
//! | `POST /api/cuisine/taches-avance` | tâche d'avance (responsable) |
//! | `POST /api/cuisine/taches-avance/{id}/retrait` | retrait d'une tâche d'avance (responsable) |
//!
//! Le planning est recalculé à chaque lecture par `tilo_preparation::planifier` ; heures,
//! quantités et retards sont mis en forme ici, le navigateur n'affiche que. Toute action rend le
//! planning à jour et peut être renvoyée sans effet double.
//!
//! Cohérence : les tâches sont la donnée première. Toutes les tâches d'un bon terminées → bon
//! `PRET` ; première tâche d'une commande du site prise → `EN_PREPARATION`, toutes terminées →
//! `PRETE`. Ce report est refait après chaque action **et à chaque lecture** : une panne entre les
//! deux écritures se rattrape seule. L'état d'une commande de borne reste suivi par la caisse.
//!
//! Rien n'est fiscal ici : aucun prix, aucune coordonnée de client, aucune statistique par
//! personne. L'acteur inscrit est l'écran (`KDS:<préfixe du jeton>`).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::EtatCommandeTable;
use tilo_api_types::restauration::{EtatBon, NatureBon, POSTE_PAR_DEFAUT, PlanSalle};
use tilo_carte::Fuseau;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::{Capacites, EtatTache, ParametresPreparation, Planning, Tache, planifier};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::planning::{BonPlanning, SourcesPlanning};
use tilo_store_pg::preparation::{
    ActionTache, DemandeTache, EtatTacheLu, NouvelleTacheAvance, RefTache, TacheAvanceDuJour,
};
use tilo_store_pg::restauration::{EcranCuisine, RoleEcran};
use tilo_store_pg::vente_en_ligne::EtatCommandeWeb;

use crate::InstantBorne;
use crate::api::{EtatBorne, erreur, indisponible};
use crate::cuisine::{acteur, categories, ecran};

const JOUR_MS: i64 = 86_400_000;
const QUART_MS: i64 = 900_000;
/// Quarts d'heure de charge montrés au responsable (2 heures).
const QUARTS: i64 = 8;
/// Durée d'affichage d'une annulation qui ne vise aucune tâche connue.
const ALERTE_MS: i64 = 30 * 60_000;

/// Mot des tâches dont l'heure promise est passée.
const EN_RETARD: &str = "En retard";

/// Document d'où vient une tâche.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Document {
    Bon {
        bon_id: String,
        etat: EtatBon,
    },
    Borne {
        table: String,
    },
    Site {
        site: String,
        commande_id: String,
        etat: EtatCommandeWeb,
    },
    Avance,
}

/// Ligne à préparer, avant planification.
#[derive(Clone, Debug)]
struct Ligne {
    reference: RefTache,
    document: Document,
    /// Document clos : bon prêt ou servi, commande servie ou encaissée.
    close: bool,
    origine: String,
    poste: String,
    /// Faux : carte indisponible, la ligne s'affiche sur tous les écrans.
    routee: bool,
    code_article: Option<String>,
    libelle: String,
    prevue_milli: i64,
    /// Quantité encore à préparer, annulations déduites.
    restante_milli: i64,
    duree_s: Option<u64>,
    promise_ms: Option<i64>,
    recue_ms: i64,
    etat: EtatTacheLu,
}

impl Ligne {
    fn annulee(&self) -> bool {
        self.restante_milli <= 0
    }

    /// Affichée : à faire ou en cours. Annulée, elle ne reste que si quelqu'un y travaille.
    fn affichee(&self) -> bool {
        match self.etat.etat {
            EtatTache::AFaire => !self.annulee() && !self.close,
            EtatTache::EnCours => self.annulee() || !self.close,
            EtatTache::Terminee | EtatTache::Annulee => false,
        }
    }

    fn visible(&self, ecran: &EcranCuisine) -> bool {
        !self.routee
            || ecran
                .poste_preparation
                .as_ref()
                .is_none_or(|p| *p == self.poste)
    }

    /// Commande dont les lignes doivent finir ensemble.
    fn commande(&self) -> Option<String> {
        match (&self.document, &self.reference) {
            (Document::Avance, _) => None,
            (_, RefTache::LigneBon { bon_id, .. }) => Some(bon_id.clone()),
            (
                _,
                RefTache::LigneBorne { commande_id, .. } | RefTache::LigneSite { commande_id, .. },
            ) => Some(commande_id.clone()),
            (_, RefTache::Avance { .. }) => None,
        }
    }
}

/// Tout ce qu'il y a à préparer dans l'établissement à un instant.
struct Cuisine {
    maintenant: i64,
    lignes: Vec<Ligne>,
    alertes: Vec<String>,
    postes: BTreeMap<String, String>,
    parametres: ParametresPreparation,
    capacites: Capacites,
}

fn quantite(milli: i64) -> String {
    let (entier, reste) = (milli / 1000, (milli % 1000).abs());
    if reste == 0 {
        return entier.to_string();
    }
    let decimales = format!("{reste:03}");
    format!("{entier},{}", decimales.trim_end_matches('0'))
}

/// Quantité saisie (« 20 », « 1,5 ») en millièmes ; au plus trois décimales.
fn quantite_saisie(texte: &str) -> Option<i64> {
    let texte = texte.trim().replace(',', ".");
    let (entier, decimales) = texte.split_once('.').unwrap_or((&texte, "0"));
    let chiffres =
        |s: &str, max: usize| (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !chiffres(entier, 6) || !chiffres(decimales, 3) {
        return None;
    }
    let milli = format!("{entier}{decimales:0<3}").parse::<i64>().ok()?;
    (milli > 0).then_some(milli)
}

/// Minutes depuis minuit d'une heure « 17:00 ».
fn heure_saisie(texte: &str) -> Option<u16> {
    let (h, m) = texte.trim().split_once(':')?;
    let nombre = |s: &str| {
        (s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u16>().ok())
            .flatten()
    };
    let (h, m) = (nombre(h)?, nombre(m)?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Heure lue sur une horloge murale : instant local exprimé comme s'il était UTC.
fn murale(ms: i64, fuseau: Fuseau) -> i64 {
    ms.saturating_add(i64::from(fuseau.decalage_min(ms)) * 60_000)
}

/// Instant d'une heure murale (le décalage est celui de cet instant-là, pas de maintenant).
fn depuis_murale(murale_ms: i64, fuseau: Fuseau) -> i64 {
    let decaler = |ms| murale_ms.saturating_sub(i64::from(fuseau.decalage_min(ms)) * 60_000);
    decaler(decaler(murale_ms))
}

fn date_murale(murale_ms: i64) -> Result<DateMetier, String> {
    InstantBorne {
        ms_unix: murale_ms,
        tz_min: 0,
    }
    .date_metier()
    .map_err(|e| e.to_string())
}

/// « 12:15 », précédée de la date si ce n'est pas aujourd'hui.
fn heure(ms: i64, maintenant: i64, fuseau: Fuseau) -> String {
    let m = murale(ms, fuseau);
    let minutes = m.rem_euclid(JOUR_MS) / 60_000;
    let hm = format!("{:02}:{:02}", minutes / 60, minutes % 60);
    if m.div_euclid(JOUR_MS) == murale(maintenant, fuseau).div_euclid(JOUR_MS) {
        return hm;
    }
    match date_murale(m).map(|d| d.en_texte()) {
        Ok(d) => match d.split('-').collect::<Vec<_>>().as_slice() {
            [_, mois, jour] => format!("{jour}/{mois} {hm}"),
            _ => hm,
        },
        Err(_) => hm,
    }
}

/// Minutes entières, arrondies au-dessus.
fn minutes(ms: i64) -> i64 {
    ms.saturating_add(59_999) / 60_000
}

/// Répartit `quantite_milli` annulée sur les lignes visées : d'abord celles déjà retirées ou pas
/// commencées, puis en cours, puis terminées ; à égalité, la plus récente. Rend le reste.
fn deduire(lignes: &mut [Ligne], quantite_milli: i64, visee: impl Fn(&Ligne) -> bool) -> i64 {
    let avancement = |l: &Ligne| match l.etat.etat {
        EtatTache::Annulee => 0,
        EtatTache::AFaire if !l.close => 1,
        EtatTache::EnCours if !l.close => 2,
        _ => 3,
    };
    let mut visees: Vec<&mut Ligne> = lignes
        .iter_mut()
        .filter(|l| !l.annulee() && visee(l))
        .collect();
    visees.sort_by_key(|l| (avancement(l), core::cmp::Reverse(l.recue_ms)));
    let mut reste = quantite_milli;
    for l in visees {
        let part = reste.min(l.restante_milli);
        l.restante_milli -= part;
        reste -= part;
    }
    reste
}

fn origine_bon(table: Option<&str>) -> String {
    table.map_or_else(|| "Comptoir".to_owned(), |t| format!("Table {t}"))
}

/// Lignes des documents et des tâches d'avance, sans état ni annulation.
fn lignes_des_sources(
    sources: &SourcesPlanning,
    avance: Vec<(TacheAvanceDuJour, i64, bool)>,
    plan: Option<&PlanSalle>,
    categories: Option<&BTreeMap<String, String>>,
) -> Vec<Ligne> {
    let poste_de = |article: &str| {
        let categorie = categories
            .and_then(|c| c.get(article))
            .map_or("", String::as_str);
        plan.and_then(|p| p.poste_pour(categorie, article))
            .map_or_else(|| POSTE_PAR_DEFAUT.to_owned(), |p| p.code.clone())
    };
    let mut lignes = Vec::new();
    for b in sources.bons.iter().filter(|b| b.nature == NatureBon::Envoi) {
        lignes.extend(b.lignes.iter().map(|l| Ligne {
            reference: RefTache::LigneBon {
                bon_id: b.bon_id.clone(),
                num: l.num,
            },
            document: Document::Bon {
                bon_id: b.bon_id.clone(),
                etat: b.etat,
            },
            close: b.etat >= EtatBon::Pret,
            origine: origine_bon(b.table.as_deref()),
            poste: b.poste.clone(),
            routee: true,
            code_article: Some(l.code_article.clone()),
            libelle: l.libelle.clone(),
            prevue_milli: l.quantite_milli,
            restante_milli: l.quantite_milli,
            duree_s: None,
            promise_ms: None,
            recue_ms: b.emis_ms,
            etat: EtatTacheLu::default(),
        }));
    }
    for c in &sources.bornes {
        let annulee = c.etat == EtatCommandeTable::Annulee;
        lignes.extend(c.lignes.iter().map(|l| Ligne {
            reference: RefTache::LigneBorne {
                commande_id: c.commande_id.clone(),
                num: l.num,
            },
            document: Document::Borne {
                table: c.table.clone(),
            },
            close: c.etat >= EtatCommandeTable::Servie,
            origine: format!("Table {} · borne n° {}", c.table, c.numero),
            poste: poste_de(&l.code_article),
            routee: categories.is_some(),
            code_article: Some(l.code_article.clone()),
            libelle: l.libelle.clone(),
            prevue_milli: l.quantite_milli,
            restante_milli: if annulee { 0 } else { l.quantite_milli },
            duree_s: None,
            promise_ms: None,
            recue_ms: c.recue_ms,
            etat: EtatTacheLu::default(),
        }));
    }
    for c in &sources.site {
        let annulee = c.etat == EtatCommandeWeb::Annulee;
        lignes.extend(c.lignes.iter().map(|l| Ligne {
            reference: RefTache::LigneSite {
                commande_id: c.commande_id.clone(),
                num: l.num,
            },
            document: Document::Site {
                site: c.site.clone(),
                commande_id: c.commande_id.clone(),
                etat: c.etat,
            },
            close: matches!(c.etat, EtatCommandeWeb::Prete | EtatCommandeWeb::Retiree),
            origine: format!("Site n° {}", c.numero),
            poste: poste_de(&l.code_article),
            routee: categories.is_some(),
            code_article: Some(l.code_article.clone()),
            libelle: l.libelle.clone(),
            prevue_milli: l.quantite_milli,
            restante_milli: if annulee { 0 } else { l.quantite_milli },
            duree_s: None,
            promise_ms: Some(c.promise_ms),
            recue_ms: c.recue_ms,
            etat: EtatTacheLu::default(),
        }));
    }
    lignes.extend(avance.into_iter().map(|(t, promise_ms, close)| Ligne {
        reference: t.tache,
        document: Document::Avance,
        close,
        origine: "D'avance".to_owned(),
        poste: t.poste,
        routee: true,
        code_article: None,
        libelle: t.libelle,
        prevue_milli: t.quantite_milli,
        restante_milli: t.quantite_milli,
        duree_s: t.duree_s.map(u64::from),
        promise_ms: Some(promise_ms),
        recue_ms: t.creee_ms,
        etat: t.etat,
    }));
    lignes
}

/// Applique les bons d'annulation. Une annulation vise la même ligne de la même commande, envoyée
/// avant elle ; à défaut (commande de borne reprise en caisse, jamais renvoyée en cuisine), le
/// même article commandé avant par la borne de la table. Rend les annulations sans tâche visée.
fn appliquer_annulations<'a>(
    lignes: &mut [Ligne],
    bons: &'a [BonPlanning],
) -> Vec<(&'a BonPlanning, String)> {
    let envois: BTreeMap<&str, &BonPlanning> = bons
        .iter()
        .filter(|b| b.nature == NatureBon::Envoi)
        .map(|b| (b.bon_id.as_str(), b))
        .collect();
    let mut annulations: Vec<&BonPlanning> = bons
        .iter()
        .filter(|b| b.nature == NatureBon::Annulation)
        .collect();
    annulations.sort_by_key(|b| b.rang);
    let mut orphelines = Vec::new();
    for a in annulations {
        for l in &a.lignes {
            let reste = deduire(lignes, l.quantite_milli, |x| {
                matches!(&x.reference, RefTache::LigneBon { bon_id, num }
                if *num == l.num && envois.get(bon_id.as_str()).is_some_and(|e| {
                    e.source == a.source && e.commande == a.commande && e.rang < a.rang
                }))
            });
            let reste = deduire(lignes, reste, |x| {
                matches!(&x.document, Document::Borne { table } if Some(table) == a.table.as_ref())
                    && x.code_article.as_ref() == Some(&l.code_article)
                    && x.recue_ms <= a.emis_ms
            });
            if reste > 0 {
                orphelines.push((a, format!("{} × {}", quantite(reste), l.libelle)));
            }
        }
    }
    orphelines
}

impl Cuisine {
    async fn charger(etat: &EtatBorne, etablissement: &str) -> Result<Self, Response> {
        let depot = &etat.depot;
        let fuseau = etat.config.fuseau;
        let maintenant = etat.horloge.ms_unix();
        let instant = Horodatage::depuis_ms_unix(maintenant).map_err(|e| indisponible(&e))?;
        let sources = depot
            .sources_planning(etablissement, instant)
            .await
            .map_err(|e| indisponible(&e))?;
        let plan = depot
            .plan_salle(etablissement)
            .await
            .map_err(|e| indisponible(&e))?
            .map(|p| p.version.plan);
        let parametres = depot
            .temps_preparation(etablissement)
            .await
            .map_err(|e| indisponible(&e))?
            .map(|t| t.parametres)
            .unwrap_or_default();
        let capacites = parametres.capacites().map_err(|e| indisponible(&e))?;
        // Tâches d'avance du jour, et celles de la veille encore en cours (service de nuit).
        let minuit = murale(maintenant, fuseau).div_euclid(JOUR_MS) * JOUR_MS;
        let mut avance = Vec::new();
        for jour in [minuit - JOUR_MS, minuit] {
            let date = date_murale(jour).map_err(|e| indisponible(&e))?;
            let taches = depot
                .taches_avance(etablissement, date)
                .await
                .map_err(|e| indisponible(&e))?;
            avance.extend(taches.into_iter().map(|t| {
                let echeance = jour + i64::from(t.echeance_min) * 60_000;
                let close = jour != minuit && t.etat.etat != EtatTache::EnCours;
                (t, depuis_murale(echeance, fuseau), close)
            }));
        }
        let categories = categories(etat, etablissement).await;
        let mut lignes = lignes_des_sources(&sources, avance, plan.as_ref(), categories.as_ref());
        let refs: Vec<RefTache> = lignes
            .iter()
            .filter(|l| l.document != Document::Avance)
            .map(|l| l.reference.clone())
            .collect();
        let mut etats = depot
            .etats_taches(etablissement, &refs)
            .await
            .map_err(|e| indisponible(&e))?;
        for l in &mut lignes {
            if let Some(e) = etats.remove(&l.reference.code()) {
                l.etat = e;
            }
        }
        let mut alertes: Vec<String> = appliquer_annulations(&mut lignes, &sources.bons)
            .into_iter()
            .filter(|(b, _)| b.emis_ms > maintenant - ALERTE_MS)
            .map(|(b, quoi)| {
                format!(
                    "Annulation à vérifier : {quoi}, {} à {}",
                    origine_bon(b.table.as_deref()),
                    heure(b.emis_ms, maintenant, fuseau)
                )
            })
            .collect();
        if categories.is_none() {
            alertes.push(
                "Carte indisponible : les commandes des bornes et du site s'affichent sur tous \
                 les écrans"
                    .to_owned(),
            );
        }
        let mut postes: BTreeMap<String, String> = plan
            .into_iter()
            .flat_map(|p| p.postes_preparation)
            .map(|p| (p.code, p.libelle))
            .collect();
        for b in &sources.bons {
            postes
                .entry(b.poste.clone())
                .or_insert_with(|| b.libelle_poste.clone());
        }
        for l in &lignes {
            postes.entry(l.poste.clone()).or_insert_with(|| {
                if l.poste == POSTE_PAR_DEFAUT {
                    "Cuisine".to_owned()
                } else {
                    l.poste.clone()
                }
            });
        }
        Ok(Cuisine {
            maintenant,
            lignes,
            alertes,
            postes,
            parametres,
            capacites,
        })
    }

    /// Reporte l'avancement des tâches sur les bons et les commandes du site. Sans effet si c'est
    /// déjà fait ; un refus (autre écran plus rapide, commande annulée) ne change rien et la
    /// lecture suivante repart de l'état réel.
    async fn reporter(&self, etat: &EtatBorne, ecran: &EcranCuisine) {
        let Ok(instant) = Horodatage::depuis_ms_unix(self.maintenant) else {
            return;
        };
        let acteur = acteur(ecran);
        let etab = ecran.etablissement.as_str();
        // Par document : (une tâche commencée, une tâche terminée, toutes terminées).
        let mut documents: Vec<(&Document, bool, bool, bool)> = Vec::new();
        for l in self.lignes.iter().filter(|l| !l.annulee()) {
            let finie = l.etat.etat == EtatTache::Terminee;
            let commencee = finie || l.etat.etat == EtatTache::EnCours;
            match documents.iter_mut().find(|(d, ..)| *d == &l.document) {
                Some((_, c, f, t)) => {
                    *c |= commencee;
                    *f |= finie;
                    *t &= finie;
                }
                None => documents.push((&l.document, commencee, finie, finie)),
            }
        }
        for (document, commencee, finie, toutes) in documents {
            let issue = match document {
                Document::Bon { bon_id, etat: e } if *e == EtatBon::Recu && finie && toutes => etat
                    .depot
                    .marquer_bon(etab, bon_id, EtatBon::Pret, &acteur, instant)
                    .await
                    .map(|_| ()),
                Document::Site {
                    site,
                    commande_id,
                    etat: e,
                } if commencee
                    && !matches!(e, EtatCommandeWeb::Prete | EtatCommandeWeb::Retiree) =>
                {
                    let mut suites = Vec::new();
                    if *e != EtatCommandeWeb::EnPreparation {
                        suites.push(EtatCommandeWeb::EnPreparation);
                    }
                    if toutes {
                        suites.push(EtatCommandeWeb::Prete);
                    }
                    let mut issue = Ok(());
                    for suivant in suites {
                        issue = etat
                            .depot
                            .changer_etat_commande_web(
                                site,
                                commande_id,
                                suivant,
                                &acteur,
                                None,
                                instant,
                            )
                            .await
                            .map(|_| ());
                        if issue.is_err() {
                            break;
                        }
                    }
                    issue
                }
                _ => Ok(()),
            };
            if let Err(e) = issue {
                tracing::warn!(etablissement = etab, erreur = %e,
                    "planning : avancement non reporté, repris à la prochaine lecture");
            }
        }
    }

    fn planning(&self) -> Planning {
        let taches: Vec<Tache> = self
            .lignes
            .iter()
            .filter(|l| l.affichee() && !l.annulee())
            .map(|l| Tache {
                id: l.reference.code(),
                commande: l.commande(),
                poste: l.poste.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: l.restante_milli,
                duree_s: l.duree_s.or_else(|| {
                    let article = l.code_article.as_deref()?;
                    self.parametres.duree_article_s(article, l.restante_milli)
                }),
                promise_ms: l.promise_ms,
                recue_ms: l.recue_ms,
                etat: l.etat.etat,
                commencee_ms: l.etat.depuis_ms,
                preparateur: None,
            })
            .collect();
        planifier(&taches, &self.capacites, self.maintenant)
    }
}

/// Préparateur proposé à l'écran.
#[derive(Debug, Serialize)]
pub struct PreparateurVue {
    /// Identifiant (UUID).
    pub id: String,
    /// Prénom ou code.
    pub nom: String,
}

/// Annulation qui touche une tâche en cours.
#[derive(Debug, Serialize)]
pub struct Signal {
    /// `ANNULEE` ou `REDUITE`.
    pub nature: &'static str,
    /// Texte affiché.
    pub texte: String,
}

/// Tâche affichée.
#[derive(Debug, Serialize)]
pub struct TacheVue {
    /// Référence stable.
    pub id: String,
    /// Rang de l'état affiché, à renvoyer avec l'action.
    pub rang: u32,
    /// `MAINTENANT`, `ENSUITE` ou `AVANCE`.
    pub groupe: &'static str,
    /// Poste de préparation.
    pub poste: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Quantité (« 3 », « 1,5 »).
    pub quantite: String,
    /// Libellé.
    pub libelle: String,
    /// « Table T4 », « Site n° 41 », « D'avance ».
    pub origine: String,
    /// « pour 12:15 », « avant 17:00 ».
    pub promesse: Option<String>,
    /// Début conseillé d'une tâche à faire plus tard (« 12:08 »).
    pub debut: Option<String>,
    /// `A_FAIRE` ou `EN_COURS`.
    pub etat: &'static str,
    /// Préparateur affecté.
    pub preparateur: Option<String>,
    /// Identifiant du préparateur affecté.
    pub preparateur_id: Option<String>,
    /// « En retard de 6 min » ou « Retard prévu : 4 min ».
    pub retard: Option<String>,
    /// Annulation à prendre en compte.
    pub signal: Option<Signal>,
    /// Actions permises à cet écran.
    pub actions: Vec<&'static str>,
}

/// Charge d'un poste pendant un quart d'heure.
#[derive(Debug, Serialize)]
pub struct ChargeQuart {
    /// Tâches en cours pendant ce quart d'heure.
    pub taches: usize,
    /// Part de la capacité occupée (%).
    pub pourcent: i64,
}

/// Charge d'un poste.
#[derive(Debug, Serialize)]
pub struct ChargePoste {
    /// Code.
    pub poste: String,
    /// Libellé.
    pub libelle: String,
    /// Tâches menées de front au plus.
    pub capacite: u16,
    /// Quarts d'heure, dans l'ordre de [`Pilotage::quarts`].
    pub quarts: Vec<ChargeQuart>,
}

/// Tâche d'avance définie.
#[derive(Debug, Serialize)]
pub struct TacheAvanceVue {
    /// Identifiant (UUID).
    pub id: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité.
    pub quantite: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// « avant 17:00 ».
    pub echeance: String,
    /// « le 04/01 », ou « lun, mer dès le 04/01 ».
    pub jours: String,
}

/// Poste proposé à la saisie.
#[derive(Debug, Serialize)]
pub struct PosteVue {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
}

/// Vue du responsable.
#[derive(Debug, Serialize)]
pub struct Pilotage {
    /// Débuts des quarts d'heure.
    pub quarts: Vec<String>,
    /// Charge par poste.
    pub charge: Vec<ChargePoste>,
    /// Tâches d'avance qui ont encore un jour prévu.
    pub taches_avance: Vec<TacheAvanceVue>,
    /// Postes pour la saisie d'une tâche d'avance.
    pub postes: Vec<PosteVue>,
}

/// Planning affiché par un écran.
#[derive(Debug, Serialize)]
pub struct VuePlanning {
    /// Heure locale (« 12:04 »).
    pub heure: String,
    /// Libellé du poste, ou « Tous les postes ».
    pub titre: String,
    /// Libellé de l'écran.
    pub ecran: String,
    /// `PREPARATEUR` ou `RESPONSABLE`.
    pub role: &'static str,
    /// Tâches dont l'heure promise est passée.
    pub en_retard: usize,
    /// Tâches qui finiront après l'heure promise.
    pub retards_prevus: usize,
    /// Tâches, dans l'ordre conseillé.
    pub taches: Vec<TacheVue>,
    /// Préparateurs actifs.
    pub preparateurs: Vec<PreparateurVue>,
    /// Messages à lire.
    pub alertes: Vec<String>,
    /// Vue du responsable ; absente pour un préparateur.
    pub pilotage: Option<Pilotage>,
}

fn tache_vue(
    c: &Cuisine,
    l: &Ligne,
    debut_ms: Option<i64>,
    retard_ms: i64,
    responsable: bool,
    fuseau: Fuseau,
) -> TacheVue {
    let en_cours = l.etat.etat == EtatTache::EnCours;
    let avance = l.document == Document::Avance;
    let signal = if !en_cours || l.restante_milli == l.prevue_milli && !l.annulee() {
        None
    } else if l.annulee() {
        Some(Signal {
            nature: "ANNULEE",
            texte: "Annulée : arrêter la préparation".to_owned(),
        })
    } else {
        Some(Signal {
            nature: "REDUITE",
            texte: format!(
                "Quantité réduite : {} au lieu de {}",
                quantite(l.restante_milli),
                quantite(l.prevue_milli)
            ),
        })
    };
    let actions = match (en_cours, l.annulee()) {
        (_, true) => vec!["RETIRER"],
        (false, _) => vec!["PRENDRE"],
        (true, _) if responsable => vec!["TERMINER", "RENDRE", "REAFFECTER"],
        (true, _) => vec!["TERMINER", "RENDRE"],
    };
    let depasse = l
        .promise_ms
        .filter(|_| !l.annulee())
        .map_or(0, |p| c.maintenant - p);
    let commence = en_cours || debut_ms.is_none_or(|d| d <= c.maintenant);
    TacheVue {
        id: l.reference.code(),
        rang: l.etat.rang,
        groupe: match (avance, commence) {
            (true, _) => "AVANCE",
            (_, true) => "MAINTENANT",
            _ => "ENSUITE",
        },
        poste: l.poste.clone(),
        libelle_poste: c.postes.get(&l.poste).unwrap_or(&l.poste).clone(),
        quantite: quantite(if l.annulee() {
            l.prevue_milli
        } else {
            l.restante_milli
        }),
        libelle: l.libelle.clone(),
        origine: l.origine.clone(),
        promesse: l.promise_ms.map(|p| {
            let h = heure(p, c.maintenant, fuseau);
            format!("{} {h}", if avance { "avant" } else { "pour" })
        }),
        debut: debut_ms
            .filter(|_| !commence)
            .map(|d| heure(d, c.maintenant, fuseau)),
        etat: l.etat.etat.code(),
        preparateur: l
            .etat
            .preparateur
            .clone()
            .or_else(|| l.etat.preparateur_id.as_ref().map(|_| "effacé".to_owned())),
        preparateur_id: l.etat.preparateur_id.clone(),
        retard: if depasse > 0 {
            Some(format!("{EN_RETARD} de {} min", minutes(depasse)))
        } else if retard_ms > 0 {
            Some(format!("Retard prévu : {} min", minutes(retard_ms)))
        } else {
            None
        },
        signal,
        actions,
    }
}

fn charge(c: &Cuisine, planning: &Planning, premier: i64, code: &str) -> Vec<ChargeQuart> {
    let capacite = i64::from(c.capacites.poste(code).capacite);
    (0..QUARTS)
        .map(|i| {
            let debut = premier + i * QUART_MS;
            let occupations: Vec<i64> = planning
                .taches
                .iter()
                .filter(|t| t.tache.poste == code)
                .map(|t| t.fin_ms.min(debut + QUART_MS) - t.debut_ms.max(debut))
                .filter(|d| *d > 0)
                .collect();
            ChargeQuart {
                taches: occupations.len(),
                // Arrondi au-dessus : une tâche n'occupe jamais « 0 % ».
                pourcent: (occupations.iter().sum::<i64>() * 100 + capacite * QUART_MS - 1)
                    / (capacite * QUART_MS),
            }
        })
        .collect()
}

fn jours_texte(d: &NouvelleTacheAvance) -> String {
    const NOMS: [&str; 7] = ["lun", "mar", "mer", "jeu", "ven", "sam", "dim"];
    let date = d.a_partir_du.en_texte();
    let date = match date.split('-').collect::<Vec<_>>().as_slice() {
        [_, mois, jour] => format!("{jour}/{mois}"),
        _ => date.clone(),
    };
    match d.jours.len() {
        0 => format!("le {date}"),
        7 => format!("tous les jours dès le {date}"),
        _ => {
            let noms: Vec<&str> = d
                .jours
                .iter()
                .filter_map(|j| NOMS.get(usize::from(*j).checked_sub(1)?).copied())
                .collect();
            format!("{} dès le {date}", noms.join(", "))
        }
    }
}

async fn pilotage(
    etat: &EtatBorne,
    e: &EcranCuisine,
    c: &Cuisine,
    planning: &Planning,
) -> Result<Pilotage, Response> {
    let fuseau = etat.config.fuseau;
    let premier = c.maintenant.div_euclid(QUART_MS) * QUART_MS;
    let du_poste = |code: &str| e.poste_preparation.as_deref().is_none_or(|p| p == code);
    let postes: Vec<(&String, &String)> = c.postes.iter().filter(|(p, _)| du_poste(p)).collect();
    let aujourd_hui = date_murale(murale(c.maintenant, fuseau)).map_err(|x| indisponible(&x))?;
    let definies = etat
        .depot
        .taches_avance_definies(&e.etablissement, aujourd_hui)
        .await
        .map_err(|x| indisponible(&x))?;
    Ok(Pilotage {
        quarts: (0..QUARTS)
            .map(|i| heure(premier + i * QUART_MS, c.maintenant, fuseau))
            .collect(),
        charge: postes
            .iter()
            .map(|(code, libelle)| ChargePoste {
                poste: (*code).clone(),
                libelle: (*libelle).clone(),
                capacite: c.capacites.poste(code).capacite,
                quarts: charge(c, planning, premier, code),
            })
            .collect(),
        taches_avance: definies
            .into_iter()
            .filter(|d| du_poste(&d.definition.poste))
            .map(|d| {
                let t = d.definition;
                TacheAvanceVue {
                    id: d.tache_avance_id,
                    quantite: quantite(t.quantite_milli),
                    libelle_poste: c.postes.get(&t.poste).unwrap_or(&t.poste).clone(),
                    echeance: format!(
                        "avant {:02}:{:02}",
                        t.echeance_min / 60,
                        t.echeance_min % 60
                    ),
                    jours: jours_texte(&t),
                    libelle: t.libelle,
                }
            })
            .collect(),
        postes: postes
            .into_iter()
            .map(|(code, libelle)| PosteVue {
                code: code.clone(),
                libelle: libelle.clone(),
            })
            .collect(),
    })
}

/// Planning à jour de l'écran, après report de l'avancement.
async fn vue(etat: &EtatBorne, e: &EcranCuisine) -> Result<Response, Response> {
    let c = Cuisine::charger(etat, &e.etablissement).await?;
    c.reporter(etat, e).await;
    let fuseau = etat.config.fuseau;
    let responsable = e.role == RoleEcran::Responsable;
    let planning = c.planning();
    let lignes: BTreeMap<String, &Ligne> = c
        .lignes
        .iter()
        .filter(|l| l.affichee() && l.visible(e))
        .map(|l| (l.reference.code(), l))
        .collect();
    // Tâches annulées en cours d'abord : quelqu'un travaille pour rien.
    let mut taches: Vec<TacheVue> = lignes
        .values()
        .filter(|l| l.annulee())
        .map(|l| tache_vue(&c, l, None, 0, responsable, fuseau))
        .collect();
    taches.extend(planning.taches.iter().filter_map(|t| {
        let l = lignes.get(&t.tache.id)?;
        Some(tache_vue(
            &c,
            l,
            Some(t.debut_ms),
            t.retard_ms,
            responsable,
            fuseau,
        ))
    }));
    // Puis les retards : à début égal, le planning place les tâches courtes d'abord.
    let en_retard = |t: &TacheVue| t.retard.as_ref().is_some_and(|r| r.starts_with(EN_RETARD));
    taches.sort_by_key(|t| match &t.signal {
        Some(s) if s.nature == "ANNULEE" => 0,
        _ if en_retard(t) => 1,
        _ => 2,
    });
    let preparateurs = etat
        .depot
        .preparateurs(&e.etablissement)
        .await
        .map_err(|x| indisponible(&x))?
        .into_iter()
        .filter(|p| p.actif)
        .filter_map(|p| {
            Some(PreparateurVue {
                id: p.preparateur_id,
                nom: p.nom?,
            })
        })
        .collect();
    let pilotage = if responsable {
        Some(pilotage(etat, e, &c, &planning).await?)
    } else {
        None
    };
    Ok(Json(VuePlanning {
        heure: heure(c.maintenant, c.maintenant, fuseau),
        titre: e.poste_preparation.as_ref().map_or_else(
            || "Tous les postes".to_owned(),
            |p| c.postes.get(p).unwrap_or(p).clone(),
        ),
        ecran: e.libelle.clone(),
        role: e.role.code(),
        en_retard: taches.iter().filter(|t| en_retard(t)).count(),
        retards_prevus: taches
            .iter()
            .filter(|t| t.retard.is_some() && !en_retard(t))
            .count(),
        taches,
        preparateurs,
        alertes: c.alertes,
        pilotage,
    })
    .into_response())
}

fn refus_tache(message: impl Into<String>) -> Response {
    erreur(StatusCode::CONFLICT, "TACHE", message)
}

fn erreur_tache(e: &ErreurDepot) -> Response {
    match e {
        ErreurDepot::TacheIndisponible {
            courant,
            preparateur,
            ..
        } => refus_tache(match (courant, preparateur) {
            (EtatTache::AFaire, _) => {
                "tâche rendue entre-temps : elle est de nouveau à faire".into()
            }
            (EtatTache::EnCours, Some(p)) => format!("tâche déjà prise par {p}"),
            (EtatTache::EnCours, None) => "tâche déjà prise sur un autre écran".to_owned(),
            (EtatTache::Terminee, _) => "tâche déjà terminée".to_owned(),
            (EtatTache::Annulee, _) => "tâche annulée".to_owned(),
        }),
        ErreurDepot::Preparation(m) => {
            erreur(StatusCode::UNPROCESSABLE_ENTITY, "SAISIE", m.clone())
        }
        autre => indisponible(autre),
    }
}

fn exiger_responsable(e: &EcranCuisine) -> Result<(), Response> {
    if e.role == RoleEcran::Responsable {
        Ok(())
    } else {
        Err(erreur(
            StatusCode::FORBIDDEN,
            "ROLE",
            "action réservée à l'écran du responsable",
        ))
    }
}

/// Action demandée sur une tâche.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeAction {
    /// `PRENDRE`, `TERMINER`, `RENDRE`, `RETIRER` ou `REAFFECTER`.
    pub action: String,
    /// Rang de l'état affiché.
    pub rang: u32,
    /// Préparateur (UUID), à la prise ou à la réaffectation.
    #[serde(default)]
    pub preparateur: Option<String>,
}

async fn agir(
    etat: &EtatBorne,
    entetes: &HeaderMap,
    code: &str,
    demande: &DemandeAction,
) -> Result<Response, Response> {
    let e = ecran(etat, entetes).await?;
    let action = match demande.action.as_str() {
        "PRENDRE" => ActionTache::Etat(EtatTache::EnCours),
        "TERMINER" => ActionTache::Etat(EtatTache::Terminee),
        "RENDRE" => ActionTache::Etat(EtatTache::AFaire),
        "RETIRER" => ActionTache::Etat(EtatTache::Annulee),
        "REAFFECTER" => {
            exiger_responsable(&e)?;
            ActionTache::Reaffecter
        }
        _ => {
            return Err(erreur(
                StatusCode::UNPROCESSABLE_ENTITY,
                "SAISIE",
                "action inconnue",
            ));
        }
    };
    let c = Cuisine::charger(etat, &e.etablissement).await?;
    let Some(l) = c
        .lignes
        .iter()
        .find(|l| l.visible(&e) && l.reference.code() == code)
    else {
        return Err(erreur(
            StatusCode::NOT_FOUND,
            "TACHE",
            "tâche inconnue de cet écran",
        ));
    };
    // Une demande déjà exécutée (rang dépassé) n'est pas rejugée : le dépôt la reconnaît.
    if l.etat.rang == demande.rang {
        let retrait = action == ActionTache::Etat(EtatTache::Annulee);
        let rendue = action == ActionTache::Etat(EtatTache::AFaire);
        if retrait && !l.annulee() {
            return Err(refus_tache("cette tâche n'est pas annulée"));
        }
        if l.annulee() && !retrait && !rendue {
            return Err(refus_tache("tâche annulée : ne pas la préparer"));
        }
        if l.close && !l.annulee() {
            return Err(refus_tache("commande déjà prête"));
        }
    }
    let instant = Horodatage::depuis_ms_unix(c.maintenant).map_err(|x| indisponible(&x))?;
    let demande = DemandeTache {
        action,
        rang_vu: demande.rang,
        preparateur: demande.preparateur.as_deref(),
        acteur: &acteur(&e),
    };
    etat.depot
        .demander_tache(&e.etablissement, &l.reference, &demande, instant)
        .await
        .map_err(|x| erreur_tache(&x))?
        .ok_or_else(|| erreur(StatusCode::NOT_FOUND, "TACHE", "tâche inconnue"))?;
    vue(etat, &e).await
}

/// Tâche d'avance saisie par le responsable.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaisieTacheAvance {
    /// UUID tiré par l'écran : un renvoi ne crée pas de doublon.
    pub id: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité (« 20 », « 1,5 »).
    pub quantite: String,
    /// Poste de préparation.
    pub poste: String,
    /// Durée (minutes) ; absente : temps du poste.
    #[serde(default)]
    pub duree_min: Option<u32>,
    /// À finir avant (« 17:00 »).
    pub echeance: String,
    /// Premier jour (`AAAA-MM-JJ`) ; absent : aujourd'hui.
    #[serde(default)]
    pub a_partir_du: Option<String>,
    /// Jours de répétition (1 = lundi) ; vide : une seule fois.
    #[serde(default)]
    pub jours: Vec<u8>,
}

async fn ajouter(
    etat: &EtatBorne,
    entetes: &HeaderMap,
    s: SaisieTacheAvance,
) -> Result<Response, Response> {
    let e = ecran(etat, entetes).await?;
    exiger_responsable(&e)?;
    let refus = |m: &str| erreur(StatusCode::UNPROCESSABLE_ENTITY, "SAISIE", m);
    if e.poste_preparation.as_ref().is_some_and(|p| *p != s.poste) {
        return Err(refus("cet écran ne gère que son poste"));
    }
    let maintenant = etat.horloge.ms_unix();
    let a_partir_du = match s.a_partir_du.as_deref().filter(|d| !d.is_empty()) {
        Some(d) => DateMetier::depuis_texte(d).map_err(|_| refus("date invalide"))?,
        None => {
            date_murale(murale(maintenant, etat.config.fuseau)).map_err(|x| indisponible(&x))?
        }
    };
    let duree_s = s
        .duree_min
        .map(|m| m.checked_mul(60).ok_or_else(|| refus("durée trop longue")))
        .transpose()?;
    let tache = NouvelleTacheAvance {
        libelle: s.libelle,
        quantite_milli: quantite_saisie(&s.quantite)
            .ok_or_else(|| refus("quantité invalide (exemples : 20 ou 1,5)"))?,
        poste: s.poste,
        duree_s,
        echeance_min: heure_saisie(&s.echeance)
            .ok_or_else(|| refus("heure invalide (exemple : 17:00)"))?,
        a_partir_du,
        jours: s.jours,
    };
    let instant = Horodatage::depuis_ms_unix(maintenant).map_err(|x| indisponible(&x))?;
    etat.depot
        .enregistrer_tache_avance(&e.etablissement, &s.id, &tache, &acteur(&e), instant)
        .await
        .map_err(|x| erreur_tache(&x))?;
    vue(etat, &e).await
}

async fn retirer(etat: &EtatBorne, entetes: &HeaderMap, id: &str) -> Result<Response, Response> {
    let e = ecran(etat, entetes).await?;
    exiger_responsable(&e)?;
    let inconnue = || erreur(StatusCode::NOT_FOUND, "TACHE", "tâche d'avance inconnue");
    let aujourd_hui = date_murale(murale(etat.horloge.ms_unix(), etat.config.fuseau))
        .map_err(|x| indisponible(&x))?;
    let reference = RefTache::depuis_code(&format!("AVANCE:{id}:{}", aujourd_hui.en_texte()))
        .ok_or_else(inconnue)?;
    let connue = etat
        .depot
        .tache_avance(&e.etablissement, id)
        .await
        .map_err(|x| indisponible(&x))?;
    if !connue.is_some_and(|t| {
        e.poste_preparation
            .as_ref()
            .is_none_or(|p| *p == t.definition.poste)
    }) {
        return Err(inconnue());
    }
    // Quelqu'un y travaille : l'occurrence du jour reste affichée, le retrait vaut dès demain.
    let etats = etat
        .depot
        .etats_taches(&e.etablissement, std::slice::from_ref(&reference))
        .await
        .map_err(|x| indisponible(&x))?;
    let en_cours = etats.values().any(|t| t.etat == EtatTache::EnCours);
    let a_partir_du = if en_cours {
        aujourd_hui.lendemain().map_err(|x| indisponible(&x))?
    } else {
        aujourd_hui
    };
    let instant =
        Horodatage::depuis_ms_unix(etat.horloge.ms_unix()).map_err(|x| indisponible(&x))?;
    etat.depot
        .retirer_tache_avance(&e.etablissement, id, a_partir_du, &acteur(&e), instant)
        .await
        .map_err(|x| indisponible(&x))?;
    vue(etat, &e).await
}

/// Termine les tâches restantes d'un bon marqué « prêt » ou « servi » depuis l'écran de cuisine,
/// par la suite prévue (prise puis fin). Rend l'état du bon avant l'appel, s'il est affichable.
///
/// Les tâches passent **avant** le bon : une panne entre les deux laisse un bon dont toutes les
/// tâches sont terminées, que la lecture suivante du planning marque « prêt ».
pub(crate) async fn terminer_bon(
    etat: &EtatBorne,
    e: &EcranCuisine,
    bon: &str,
) -> Result<Option<EtatBon>, Response> {
    let c = Cuisine::charger(etat, &e.etablissement).await?;
    let instant = Horodatage::depuis_ms_unix(c.maintenant).map_err(|x| indisponible(&x))?;
    let acteur = acteur(e);
    let mut avant = None;
    for l in &c.lignes {
        match &l.document {
            Document::Bon { bon_id, etat } if bon_id == bon => avant = Some(*etat),
            _ => continue,
        }
        // Une tâche annulée en cours reste signalée jusqu'à ce que quelqu'un la retire.
        if l.annulee() {
            continue;
        }
        let mut courant = l.etat.etat;
        while matches!(courant, EtatTache::AFaire | EtatTache::EnCours) {
            let suivant = if courant == EtatTache::AFaire {
                EtatTache::EnCours
            } else {
                EtatTache::Terminee
            };
            courant = match etat
                .depot
                .changer_tache(
                    &e.etablissement,
                    &l.reference,
                    suivant,
                    None,
                    &acteur,
                    instant,
                )
                .await
            {
                Ok(true) => suivant,
                Ok(false) => break,
                // Un autre écran agit en même temps : repartir de l'état qu'il a laissé.
                Err(ErreurDepot::TacheIndisponible { courant, .. }) => courant,
                Err(x) => return Err(indisponible(&x)),
            };
        }
    }
    Ok(avant)
}

fn reponse(r: Result<Response, Response>) -> Response {
    r.unwrap_or_else(|e| e)
}

async fn lire_route(State(etat): State<EtatBorne>, entetes: HeaderMap) -> Response {
    match ecran(&etat, &entetes).await {
        Ok(e) => reponse(vue(&etat, &e).await),
        Err(r) => r,
    }
}

async fn agir_route(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Path(tache): Path<String>,
    Json(demande): Json<DemandeAction>,
) -> Response {
    reponse(agir(&etat, &entetes, &tache, &demande).await)
}

async fn ajouter_route(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Json(saisie): Json<SaisieTacheAvance>,
) -> Response {
    reponse(ajouter(&etat, &entetes, saisie).await)
}

async fn retirer_route(
    State(etat): State<EtatBorne>,
    entetes: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    reponse(retirer(&etat, &entetes, &id).await)
}

/// Routes du planning.
pub fn routes(r: axum::Router<EtatBorne>) -> axum::Router<EtatBorne> {
    use axum::routing::{get, post};
    r.route("/api/cuisine/planning", get(lire_route))
        .route("/api/cuisine/taches/{tache}", post(agir_route))
        .route("/api/cuisine/taches-avance", post(ajouter_route))
        .route(
            "/api/cuisine/taches-avance/{id}/retrait",
            post(retirer_route),
        )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use tilo_api_types::restauration::LigneBon;
    use tilo_store_pg::planning::CommandeBornePlanning;

    #[test]
    fn quantites_et_heures_saisies() {
        for (texte, milli) in [
            ("20", Some(20_000)),
            (" 1,5 ", Some(1500)),
            ("0.125", Some(125)),
            ("0", None),
            ("-1", None),
            ("1,2345", None),
            ("1,", None),
            ("", None),
        ] {
            assert_eq!(quantite_saisie(texte), milli, "{texte}");
        }
        assert_eq!(quantite(1500), "1,5");
        assert_eq!(quantite(3000), "3");
        assert_eq!(heure_saisie("17:05"), Some(1025));
        for faux in ["24:00", "12:60", "9:00", "midi", "+1:00"] {
            assert_eq!(heure_saisie(faux), None, "{faux}");
        }
    }

    /// Passage à l'heure d'été du 28 mars 2027 à Paris : 17:00 reste 17:00.
    #[test]
    fn echeance_a_l_heure_du_mur() {
        let minuit = Horodatage::depuis_rfc3339("2027-03-28T00:00:00.000Z")
            .unwrap()
            .ms_unix();
        let instant = depuis_murale(minuit + 17 * 3_600_000, Fuseau::Paris);
        assert_eq!(
            Horodatage::depuis_ms_unix(instant).unwrap().en_rfc3339(),
            "2027-03-28T15:00:00.000Z"
        );
        assert_eq!(heure(instant, instant, Fuseau::Paris), "17:00");
        assert_eq!(
            heure(instant + JOUR_MS, instant, Fuseau::Paris),
            "29/03 17:00"
        );
    }

    fn bon(rang: u32, nature: NatureBon, quantite: i64) -> BonPlanning {
        BonPlanning {
            bon_id: format!("P:C:{rang}:CUISINE"),
            source: "P".into(),
            commande: "C".into(),
            table: Some("T1".into()),
            poste: "CUISINE".into(),
            libelle_poste: "Cuisine".into(),
            nature,
            rang,
            lignes: vec![LigneBon {
                num: 1,
                code_article: "PIZZA".into(),
                libelle: "Pizza".into(),
                quantite_milli: quantite * 1000,
            }],
            emis_ms: i64::from(rang),
            etat: EtatBon::Recu,
        }
    }

    fn restantes(lignes: &[Ligne]) -> Vec<i64> {
        lignes.iter().map(|l| l.restante_milli / 1000).collect()
    }

    #[test]
    fn annulation_vise_les_envois_precedents_pas_commences_d_abord() {
        let sources = SourcesPlanning {
            bons: vec![
                bon(1, NatureBon::Envoi, 2),
                bon(2, NatureBon::Envoi, 1),
                bon(3, NatureBon::Annulation, 2),
                bon(4, NatureBon::Envoi, 1),
            ],
            ..SourcesPlanning::default()
        };
        let lignes = || lignes_des_sources(&sources, vec![], None, None);
        let mut l = lignes();
        assert!(appliquer_annulations(&mut l, &sources.bons).is_empty());
        assert_eq!(restantes(&l), [1, 0, 1]);
        // L'envoi 2 est en cours : l'envoi 1, pas commencé, est retiré en premier.
        let mut l = lignes();
        l[1].etat.etat = EtatTache::EnCours;
        appliquer_annulations(&mut l, &sources.bons);
        assert_eq!(restantes(&l), [0, 1, 1]);
    }

    /// Commande de borne reprise en caisse : le bon d'annulation porte une autre commande.
    #[test]
    fn annulation_d_une_commande_de_borne_reprise_en_caisse() {
        let mut sources = SourcesPlanning {
            bons: vec![bon(2, NatureBon::Annulation, 3)],
            bornes: vec![CommandeBornePlanning {
                commande_id: "c".into(),
                numero: 7,
                table: "T1".into(),
                lignes: bon(1, NatureBon::Envoi, 2).lignes,
                recue_ms: 1,
                etat: EtatCommandeTable::EnPreparation,
            }],
            ..SourcesPlanning::default()
        };
        let mut l = lignes_des_sources(&sources, vec![], None, None);
        let orphelines = appliquer_annulations(&mut l, &sources.bons);
        assert_eq!(restantes(&l), [0]);
        assert_eq!(orphelines[0].1, "1 × Pizza", "le reste est signalé");
        sources.bornes[0].table = "T2".into();
        let mut l = lignes_des_sources(&sources, vec![], None, None);
        appliquer_annulations(&mut l, &sources.bons);
        assert_eq!(restantes(&l), [2], "autre table");
    }
}
