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
//! Les tâches viennent de `tilo_preparation::travail`, partagé avec le choix des créneaux du site
//! (une commande du site est promise pour le début de son créneau). Le planning est recalculé à
//! chaque lecture par `tilo_preparation::planifier` ; heures,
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
use tilo_api_types::restauration::{EtatBon, POSTE_PAR_DEFAUT};
use tilo_carte::Fuseau;
use tilo_domain::fuseau::JourLocal;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::travail::{
    AnnulationSansTache, Bon, CommandeBorne, CommandeSite, Document, EtatConnu, EtatSite,
    LigneTravail, Reservations, Routage, Sources, TacheAvance, Travail, jours_d_avance,
};
use tilo_preparation::{Capacites, EtatTache, ParametresPreparation, Planning, planifier};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::planning::SourcesPlanning;
use tilo_store_pg::preparation::{
    ActionTache, DemandeTache, EtatTacheLu, NouvelleTacheAvance, RefTache, TacheAvanceDuJour,
};
use tilo_store_pg::restauration::{EcranCuisine, RoleEcran};
use tilo_store_pg::vente_en_ligne::EtatCommandeWeb;

use crate::api::{EtatBorne, erreur, indisponible};
use crate::cuisine::{acteur, categories, ecran};

const QUART_MS: i64 = 900_000;
/// Quarts d'heure de charge montrés au responsable (2 heures).
const QUARTS: i64 = 8;
/// Durée d'affichage d'une annulation qui ne vise aucune tâche connue.
const ALERTE_MS: i64 = 30 * 60_000;

/// Mot des tâches dont l'heure promise est passée.
const EN_RETARD: &str = "En retard";

/// Ce que l'écran suit d'un document, et que son travail ne dit pas.
#[derive(Clone, Copy, Debug)]
enum Suivi<'a> {
    Bon(EtatBon),
    Borne,
    Site {
        site: &'a str,
        etat: EtatCommandeWeb,
    },
}

/// Document affiché : origine lisible et suivi.
struct DocumentLu<'a> {
    origine: String,
    suivi: Suivi<'a>,
}

/// Ligne à préparer et tâche inscrite au registre.
struct Ligne {
    reference: RefTache,
    travail: LigneTravail,
    etat: EtatTacheLu,
    origine: String,
}

impl Ligne {
    fn visible(&self, ecran: &EcranCuisine) -> bool {
        !self.travail.routee
            || ecran
                .poste_preparation
                .as_ref()
                .is_none_or(|p| *p == self.travail.poste)
    }
}

/// Tout ce qu'il y a à préparer dans l'établissement à un instant.
struct Cuisine {
    maintenant: i64,
    sources: SourcesPlanning,
    travail: Travail,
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

/// Date d'un jour local, au type du registre.
fn date_du(jour: JourLocal) -> Result<DateMetier, Response> {
    DateMetier::depuis_texte(&jour.date().to_string()).map_err(|e| indisponible(&e))
}

/// Date locale de l'instant.
fn aujourd_hui(maintenant: i64, fuseau: Fuseau) -> Result<DateMetier, Response> {
    let jour = fuseau
        .jour_local(maintenant)
        .ok_or_else(|| indisponible(&"horloge hors calendrier"))?;
    date_du(jour)
}

/// « 12:15 », précédée de la date si ce n'est pas aujourd'hui.
pub(crate) fn heure(ms: i64, maintenant: i64, fuseau: Fuseau) -> String {
    let minutes = ms
        .div_euclid(60_000)
        .saturating_add(i64::from(fuseau.decalage_min(ms)))
        .rem_euclid(24 * 60);
    let hm = format!("{:02}:{:02}", minutes / 60, minutes % 60);
    let jour = fuseau.jour_local(ms);
    if jour == fuseau.jour_local(maintenant) {
        return hm;
    }
    let date = jour.map(|j| j.date().to_string()).unwrap_or_default();
    match date.split('-').collect::<Vec<_>>().as_slice() {
        [_, mois, jour] => format!("{jour}/{mois} {hm}"),
        _ => hm,
    }
}

/// Minutes entières, arrondies au-dessus.
fn minutes(ms: i64) -> i64 {
    ms.saturating_add(59_999) / 60_000
}

fn origine_bon(table: Option<&str>) -> String {
    table.map_or_else(|| "Comptoir".to_owned(), |t| format!("Table {t}"))
}

/// Situation d'une commande du site, vue de la cuisine.
const fn etat_site(etat: EtatCommandeWeb) -> EtatSite {
    match etat {
        EtatCommandeWeb::EnPaiement => EtatSite::Reservee,
        EtatCommandeWeb::Payee
        | EtatCommandeWeb::PayeeARetirer
        | EtatCommandeWeb::EnPreparation => EtatSite::APreparer,
        EtatCommandeWeb::Prete | EtatCommandeWeb::Retiree => EtatSite::Close,
        EtatCommandeWeb::Annulee | EtatCommandeWeb::Expiree => EtatSite::Annulee,
    }
}

const fn connu(e: &EtatTacheLu) -> EtatConnu {
    EtatConnu {
        etat: e.etat,
        depuis_ms: e.depuis_ms,
    }
}

/// Documents lus, dans la forme partagée avec le choix des créneaux.
fn sources_travail<'a>(
    lues: &'a SourcesPlanning,
    avance: &'a [(String, JourLocal, TacheAvanceDuJour)],
) -> Sources<'a> {
    Sources {
        bons: lues
            .bons
            .iter()
            .map(|b| Bon {
                bon_id: &b.bon_id,
                source: &b.source,
                commande: &b.commande,
                table: b.table.as_deref(),
                poste: &b.poste,
                nature: b.nature,
                rang: b.rang,
                lignes: &b.lignes,
                emis_ms: b.emis_ms,
                etat: b.etat,
            })
            .collect(),
        bornes: lues
            .bornes
            .iter()
            .map(|c| CommandeBorne {
                commande_id: &c.commande_id,
                table: &c.table,
                lignes: &c.lignes,
                recue_ms: c.recue_ms,
                etat: c.etat,
            })
            .collect(),
        site: lues
            .site
            .iter()
            .map(|c| CommandeSite {
                commande_id: &c.commande_id,
                lignes: &c.lignes,
                recue_ms: c.recue_ms,
                creneau_debut_ms: c.promise_ms,
                etat: etat_site(c.etat),
            })
            .collect(),
        avance: avance
            .iter()
            .map(|(id, jour, t)| TacheAvance {
                id,
                jour: *jour,
                libelle: &t.libelle,
                quantite_milli: t.quantite_milli,
                poste: &t.poste,
                duree_s: t.duree_s,
                echeance_min: t.echeance_min,
                creee_ms: t.creee_ms,
                etat: connu(&t.etat),
            })
            .collect(),
    }
}

/// Documents par identifiant de commande ([`Document::commande`]).
fn documents(lues: &SourcesPlanning) -> BTreeMap<&str, DocumentLu<'_>> {
    let bons = lues.bons.iter().map(|b| {
        let origine = origine_bon(b.table.as_deref());
        (b.bon_id.as_str(), origine, Suivi::Bon(b.etat))
    });
    let bornes = lues.bornes.iter().map(|c| {
        let origine = format!("Table {} · borne n° {}", c.table, c.numero);
        (c.commande_id.as_str(), origine, Suivi::Borne)
    });
    let site = lues.site.iter().map(|c| {
        let suivi = Suivi::Site {
            site: &c.site,
            etat: c.etat,
        };
        (c.commande_id.as_str(), origine_site(c.numero), suivi)
    });
    bons.chain(bornes)
        .chain(site)
        .map(|(id, origine, suivi)| (id, DocumentLu { origine, suivi }))
        .collect()
}

pub(crate) fn origine_site(numero: i64) -> String {
    format!("Site n° {numero}")
}

fn alerte(a: &AnnulationSansTache, maintenant: i64, fuseau: Fuseau) -> String {
    format!(
        "Annulation à vérifier : {} × {}, {} à {}",
        quantite(a.quantite_milli),
        a.libelle,
        origine_bon(a.table.as_deref()),
        heure(a.emis_ms, maintenant, fuseau)
    )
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
        let jours = jours_d_avance(fuseau, maintenant)
            .ok_or_else(|| indisponible(&"horloge hors calendrier"))?;
        let mut avance = Vec::new();
        for jour in jours {
            let taches = depot
                .taches_avance(etablissement, date_du(jour)?)
                .await
                .map_err(|e| indisponible(&e))?;
            avance.extend(taches.into_iter().map(|t| (t.tache.code(), jour, t)));
        }
        let categories = categories(etat, etablissement).await;
        let routage = Routage {
            plan: plan.as_ref(),
            categories: categories.as_ref(),
        };
        let releve = sources_travail(&sources, &avance).rassembler(&routage, fuseau, maintenant);
        let refs: Vec<RefTache> = releve.ids().filter_map(RefTache::depuis_code).collect();
        let mut lus = depot
            .etats_taches(etablissement, &refs)
            .await
            .map_err(|e| indisponible(&e))?;
        let connus = lus.iter().map(|(id, e)| (id.clone(), connu(e))).collect();
        let travail = releve.avec_etats(&connus);
        lus.extend(avance.into_iter().map(|(id, _, t)| (id, t.etat)));
        let origines = documents(&sources);
        let lignes: Vec<Ligne> = travail
            .lignes
            .iter()
            .filter_map(|l| {
                // Toujours lisible : les deux crates partagent la forme des identifiants (test).
                let reference = RefTache::depuis_code(&l.id)?;
                let document = l.document.commande().and_then(|c| origines.get(c));
                Some(Ligne {
                    reference,
                    etat: lus.remove(&l.id).unwrap_or_default(),
                    origine: document.map_or_else(|| "D'avance".to_owned(), |d| d.origine.clone()),
                    travail: l.clone(),
                })
            })
            .collect();
        drop(origines);
        let mut alertes: Vec<String> = travail
            .annulations_sans_tache
            .iter()
            .filter(|a| a.emis_ms > maintenant - ALERTE_MS)
            .map(|a| alerte(a, maintenant, fuseau))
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
        for l in &travail.lignes {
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
            sources,
            travail,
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
        // Par document : (une tâche commencée, toutes terminées).
        let mut avancements: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
        for l in self.travail.lignes.iter().filter(|l| !l.annulee()) {
            let Some(commande) = l.document.commande() else {
                continue;
            };
            let finie = l.etat.etat == EtatTache::Terminee;
            let commencee = finie || l.etat.etat == EtatTache::EnCours;
            let a = avancements.entry(commande).or_insert((false, true));
            *a = (a.0 || commencee, a.1 && finie);
        }
        let documents = documents(&self.sources);
        for (id, (commencee, toutes)) in avancements {
            let issue = match documents.get(id).map(|d| d.suivi) {
                Some(Suivi::Bon(EtatBon::Recu)) if toutes => etat
                    .depot
                    .marquer_bon(etab, id, EtatBon::Pret, &acteur, instant)
                    .await
                    .map(|_| ()),
                Some(Suivi::Site { site, etat: e })
                    if commencee && etat_site(e) == EtatSite::APreparer =>
                {
                    let mut suites = Vec::new();
                    if e != EtatCommandeWeb::EnPreparation {
                        suites.push(EtatCommandeWeb::EnPreparation);
                    }
                    if toutes {
                        suites.push(EtatCommandeWeb::Prete);
                    }
                    let mut issue = Ok(());
                    for suivant in suites {
                        issue = etat
                            .depot
                            .changer_etat_commande_web(site, id, suivant, &acteur, None, instant)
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
        let taches = self
            .travail
            .taches(&self.parametres, Reservations::Ignorees);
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
    let Ligne {
        travail: t,
        etat: lu,
        ..
    } = l;
    let en_cours = lu.etat == EtatTache::EnCours;
    let avance = t.document == Document::Avance;
    let signal = if !en_cours || t.restante_milli == t.prevue_milli && !t.annulee() {
        None
    } else if t.annulee() {
        Some(Signal {
            nature: "ANNULEE",
            texte: "Annulée : arrêter la préparation".to_owned(),
        })
    } else {
        Some(Signal {
            nature: "REDUITE",
            texte: format!(
                "Quantité réduite : {} au lieu de {}",
                quantite(t.restante_milli),
                quantite(t.prevue_milli)
            ),
        })
    };
    let actions = match (en_cours, t.annulee()) {
        (_, true) => vec!["RETIRER"],
        (false, _) => vec!["PRENDRE"],
        (true, _) if responsable => vec!["TERMINER", "RENDRE", "REAFFECTER"],
        (true, _) => vec!["TERMINER", "RENDRE"],
    };
    let depasse = t
        .promise_ms
        .filter(|_| !t.annulee())
        .map_or(0, |p| c.maintenant - p);
    let commence = en_cours || debut_ms.is_none_or(|d| d <= c.maintenant);
    TacheVue {
        id: t.id.clone(),
        rang: lu.rang,
        groupe: match (avance, commence) {
            (true, _) => "AVANCE",
            (_, true) => "MAINTENANT",
            _ => "ENSUITE",
        },
        poste: t.poste.clone(),
        libelle_poste: c.postes.get(&t.poste).unwrap_or(&t.poste).clone(),
        quantite: quantite(if t.annulee() {
            t.prevue_milli
        } else {
            t.restante_milli
        }),
        libelle: t.libelle.clone(),
        origine: l.origine.clone(),
        promesse: t.promise_ms.map(|p| {
            let h = heure(p, c.maintenant, fuseau);
            format!("{} {h}", if avance { "avant" } else { "pour" })
        }),
        debut: debut_ms
            .filter(|_| !commence)
            .map(|d| heure(d, c.maintenant, fuseau)),
        etat: lu.etat.code(),
        preparateur: lu
            .preparateur
            .clone()
            .or_else(|| lu.preparateur_id.as_ref().map(|_| "effacé".to_owned())),
        preparateur_id: lu.preparateur_id.clone(),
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
    let aujourd_hui = aujourd_hui(c.maintenant, fuseau)?;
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
        .filter(|l| l.travail.affichee() && l.visible(e))
        .map(|l| (l.travail.id.clone(), l))
        .collect();
    // Tâches annulées en cours d'abord : quelqu'un travaille pour rien.
    let mut taches: Vec<TacheVue> = lignes
        .values()
        .filter(|l| l.travail.annulee())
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
        .find(|l| l.visible(&e) && l.travail.id == code)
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
        if retrait && !l.travail.annulee() {
            return Err(refus_tache("cette tâche n'est pas annulée"));
        }
        if l.travail.annulee() && !retrait && !rendue {
            return Err(refus_tache("tâche annulée : ne pas la préparer"));
        }
        if l.travail.close && !l.travail.annulee() {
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
        None => aujourd_hui(maintenant, etat.config.fuseau)?,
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
    let aujourd_hui = aujourd_hui(etat.horloge.ms_unix(), etat.config.fuseau)?;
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

/// Termine les tâches restantes d'un bon qui **vient** d'être marqué « prêt » ou « servi » depuis
/// l'écran de cuisine, par la suite prévue (prise puis fin). Une panne ici est sans suite : les
/// tâches d'un bon clos ne sont plus affichées et n'occupent plus la cuisine.
pub(crate) async fn terminer_bon(
    etat: &EtatBorne,
    e: &EcranCuisine,
    bon: &str,
) -> Result<(), ErreurDepot> {
    let maintenant = etat.horloge.ms_unix();
    let instant = Horodatage::depuis_ms_unix(maintenant)
        .map_err(|x| ErreurDepot::Preparation(x.to_string()))?;
    let acteur = acteur(e);
    let sources = etat
        .depot
        .sources_planning(&e.etablissement, instant)
        .await?;
    let releve = sources_travail(&sources, &[]).rassembler(
        &Routage::default(),
        etat.config.fuseau,
        maintenant,
    );
    let refs: Vec<RefTache> = releve.ids().filter_map(RefTache::depuis_code).collect();
    let lus = etat.depot.etats_taches(&e.etablissement, &refs).await?;
    let connus = lus.iter().map(|(id, e)| (id.clone(), connu(e))).collect();
    for l in releve.avec_etats(&connus).lignes {
        // Une tâche annulée en cours reste signalée jusqu'à ce que quelqu'un la retire.
        if l.document.commande() != Some(bon) || l.annulee() {
            continue;
        }
        let Some(reference) = RefTache::depuis_code(&l.id) else {
            continue;
        };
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
                    &reference,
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
                Err(x) => return Err(x),
            };
        }
    }
    Ok(())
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
    use tilo_api_types::commandes_table::EtatCommandeTable;
    use tilo_api_types::restauration::{LigneBon, NatureBon};
    use tilo_store_pg::planning::{BonPlanning, CommandeBornePlanning, CommandeSitePlanning};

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
        let midi = Horodatage::depuis_rfc3339("2027-03-28T10:00:00.000Z")
            .unwrap()
            .ms_unix();
        let jour = Fuseau::Paris.jour_local(midi).unwrap();
        let instant = Fuseau::Paris.instant_mural(jour, 17 * 60);
        assert_eq!(
            Horodatage::depuis_ms_unix(instant).unwrap().en_rfc3339(),
            "2027-03-28T15:00:00.000Z"
        );
        assert_eq!(heure(instant, midi, Fuseau::Paris), "17:00");
        assert_eq!(
            heure(instant + 86_400_000, midi, Fuseau::Paris),
            "29/03 17:00"
        );
    }

    const COMMANDE: &str = "00000000-0000-4000-8000-000000000001";

    /// Les identifiants du travail partagé sont ceux des tâches inscrites au registre : sans cela,
    /// une tâche terminée reviendrait à l'écran. Chaque ligne d'une commande garde son origine.
    #[test]
    fn identifiants_du_travail_relus_par_le_registre() {
        let lignes = bon(1, NatureBon::Envoi, 1).lignes;
        let sources = SourcesPlanning {
            bons: vec![bon(1, NatureBon::Envoi, 1)],
            bornes: vec![CommandeBornePlanning {
                commande_id: COMMANDE.into(),
                numero: 7,
                table: "T1".into(),
                lignes: lignes.clone(),
                recue_ms: 1,
                etat: EtatCommandeTable::Recue,
            }],
            site: vec![CommandeSitePlanning {
                commande_id: COMMANDE.replace('1', "2"),
                numero: 41,
                site: "SHOP1".into(),
                lignes,
                recue_ms: 1,
                promise_ms: 900_000,
                etat: EtatCommandeWeb::Payee,
            }],
        };
        let jour = Fuseau::Paris.jour_local(1_000).unwrap();
        let tache = RefTache::Avance {
            tache_avance_id: COMMANDE.into(),
            date: date_du(jour).unwrap(),
        };
        let avance = [(
            tache.code(),
            jour,
            TacheAvanceDuJour {
                tache,
                libelle: "Pâtons".into(),
                quantite_milli: 1000,
                poste: "CUISINE".into(),
                duree_s: None,
                echeance_min: 600,
                creee_ms: 0,
                etat: EtatTacheLu::default(),
            },
        )];
        let travail = sources_travail(&sources, &avance)
            .rassembler(&Routage::default(), Fuseau::Paris, 1_000)
            .avec_etats(&BTreeMap::new());
        assert_eq!(travail.lignes.len(), 4);
        let documents = documents(&sources);
        let mut origines = Vec::new();
        for l in &travail.lignes {
            assert_eq!(RefTache::depuis_code(&l.id).unwrap().code(), l.id);
            origines.extend(l.document.commande().map(|c| documents[c].origine.as_str()));
        }
        assert_eq!(
            origines,
            ["Table T1", "Table T1 · borne n° 7", "Site n° 41"]
        );
        // F-RES-07 : promise pour le début du créneau.
        assert_eq!(travail.lignes[2].promise_ms, Some(900_000));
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

    fn travail(sources: &SourcesPlanning, en_cours: &[&str]) -> Travail {
        let etats = en_cours
            .iter()
            .map(|id| {
                let etat = EtatTache::EnCours;
                (
                    (*id).to_owned(),
                    EtatConnu {
                        etat,
                        depuis_ms: Some(1),
                    },
                )
            })
            .collect();
        sources_travail(sources, &[])
            .rassembler(&Routage::default(), Fuseau::Paris, 1_000)
            .avec_etats(&etats)
    }

    fn restantes(t: &Travail) -> Vec<i64> {
        t.lignes.iter().map(|l| l.restante_milli / 1000).collect()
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
        let t = travail(&sources, &[]);
        assert!(t.annulations_sans_tache.is_empty());
        assert_eq!(restantes(&t), [1, 0, 1]);
        // L'envoi 2 est en cours : l'envoi 1, pas commencé, est retiré en premier.
        let t = travail(&sources, &["BON:P:C:2:CUISINE:1"]);
        assert_eq!(restantes(&t), [0, 1, 1]);
    }

    /// Commande de borne reprise en caisse : le bon d'annulation porte une autre commande.
    #[test]
    fn annulation_d_une_commande_de_borne_reprise_en_caisse() {
        let mut sources = SourcesPlanning {
            bons: vec![bon(2, NatureBon::Annulation, 3)],
            bornes: vec![CommandeBornePlanning {
                commande_id: COMMANDE.into(),
                numero: 7,
                table: "T1".into(),
                lignes: bon(1, NatureBon::Envoi, 2).lignes,
                recue_ms: 1,
                etat: EtatCommandeTable::EnPreparation,
            }],
            ..SourcesPlanning::default()
        };
        let t = travail(&sources, &[]);
        assert_eq!(restantes(&t), [0]);
        assert_eq!(
            alerte(&t.annulations_sans_tache[0], 2, Fuseau::Paris),
            "Annulation à vérifier : 1 × Pizza, Table T1 à 01:00",
            "le reste est signalé"
        );
        sources.bornes[0].table = "T2".into();
        assert_eq!(restantes(&travail(&sources, &[])), [2], "autre table");
    }
}
