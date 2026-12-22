// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Créneaux tenables en cuisine (F-WEB-03, F-RES-07).
//!
//! **Règle** : un créneau est plein en cuisine si, en ajoutant une **commande type** promise pour
//! sa fin, le planning dépasse cette fin, ou met en retard une tâche qui ne l'était pas. La
//! commande type est la commande de durée médiane parmi les cinquante dernières commandes en
//! ligne de l'établissement sur trente jours ; à défaut, l'article de durée médiane de la carte.
//!
//! - Sans temps de préparation configurés, la règle ne ferme aucun créneau.
//! - Elle ne filtre que les créneaux **proposés** : une commande envoyée avant que le planning ne
//!   change n'est pas refusée ; la capacité en nombre de commandes reste, elle, garantie.

use std::collections::{BTreeMap, BTreeSet};

use tilo_domain::catalogue::Canal;
use tilo_domain::commandes_table::{EtatCommandeTable, LigneCommandeTableDto};
use tilo_domain::restauration::{EtatBon, NatureBon, POSTE_PAR_DEFAUT, PlanSalle};
use tilo_fiscal::temps::Horodatage;
use tilo_preparation::{Capacites, EtatTache, ParametresPreparation, Tache, planifier};
use tilo_store_pg::DepotPg;
use tilo_store_pg::preparation::RefTache;
use tilo_store_pg::vente_en_ligne::CreneauLibre;

use super::{ErreurWeb, decaler, instant};
use tilo_carte::CatalogueVente;

/// Commandes retenues pour la commande type (30 jours).
const HISTORIQUE_MS: i64 = 30 * 86_400_000;

/// Paramètres d'un établissement pour transformer des lignes en tâches.
struct Cuisine<'a> {
    parametres: ParametresPreparation,
    capacites: Capacites,
    plan: Option<PlanSalle>,
    categories: BTreeMap<&'a str, &'a str>,
}

impl Cuisine<'_> {
    fn poste(&self, code_article: &str) -> String {
        let categorie = self.categories.get(code_article).copied().unwrap_or("");
        self.plan
            .as_ref()
            .and_then(|p| p.poste_pour(categorie, code_article))
            .map_or_else(|| POSTE_PAR_DEFAUT.to_owned(), |p| p.code.clone())
    }

    fn tache(
        &self,
        id: String,
        commande: &str,
        (code_article, quantite_milli): (&str, i64),
        recue_ms: i64,
        promise_ms: Option<i64>,
    ) -> Tache {
        Tache {
            id,
            commande: Some(commande.to_owned()),
            poste: self.poste(code_article),
            libelle: String::new(),
            quantite_milli,
            duree_s: self
                .parametres
                .duree_article_s(code_article, quantite_milli),
            promise_ms,
            recue_ms,
            etat: EtatTache::AFaire,
            commencee_ms: None,
            preparateur: None,
        }
    }

    fn commande(
        &self,
        prefixe: &str,
        id: &str,
        lignes: &[LigneCommandeTableDto],
        recue_ms: i64,
        promise_ms: Option<i64>,
    ) -> Vec<Tache> {
        (1_u32..)
            .zip(lignes)
            .map(|(num, l)| {
                self.tache(
                    format!("{prefixe}:{id}:{num}"),
                    id,
                    (&l.code_article, l.quantite_milli),
                    recue_ms,
                    promise_ms,
                )
            })
            .collect()
    }

    /// Travail total d'une commande (secondes).
    fn duree_totale(&self, taches: &[Tache]) -> u64 {
        taches.iter().fold(0_u64, |s, t| {
            s.saturating_add(t.duree_s.unwrap_or_else(|| {
                self.capacites
                    .poste(&t.poste)
                    .temps
                    .duree_s(t.quantite_milli)
            }))
        })
    }

    /// Élément de durée médiane (le plus long des deux du milieu, par prudence).
    fn mediane(&self, mut commandes: Vec<Vec<Tache>>) -> Option<Vec<Tache>> {
        commandes.sort_by_key(|c| self.duree_totale(c));
        let milieu = commandes.len() / 2;
        commandes.into_iter().nth(milieu)
    }

    fn en_retard(&self, taches: &[Tache], maintenant_ms: i64) -> BTreeSet<String> {
        planifier(taches, &self.capacites, maintenant_ms)
            .taches
            .into_iter()
            .filter(|t| t.retard_ms > 0)
            .map(|t| t.tache.id)
            .collect()
    }
}

/// Ne garde que les créneaux où une commande type peut encore être tenue.
pub(super) async fn creneaux_tenables(
    depot: &DepotPg,
    etablissement: &str,
    catalogue: &CatalogueVente,
    creneaux: Vec<CreneauLibre>,
    maintenant: Horodatage,
) -> Result<Vec<CreneauLibre>, ErreurWeb> {
    debug_assert_eq!(catalogue.parametres().canal, Canal::Web);
    let Some(temps) = depot.temps_preparation(etablissement).await? else {
        return Ok(creneaux);
    };
    if creneaux.is_empty()
        || (temps.parametres.postes.is_empty() && temps.parametres.articles.is_empty())
    {
        return Ok(creneaux);
    }
    let carte = catalogue.carte(instant(maintenant))?;
    let cuisine = Cuisine {
        capacites: temps.parametres.capacites().map_err(ErreurWeb::interne)?,
        parametres: temps.parametres,
        plan: depot
            .plan_salle(etablissement)
            .await?
            .map(|p| p.version.plan),
        categories: carte
            .articles
            .iter()
            .map(|a| (a.code.as_str(), a.categorie.as_str()))
            .collect(),
    };
    let taches = taches_en_cours(depot, etablissement, &cuisine, maintenant).await?;
    let recentes: Vec<Vec<Tache>> = depot
        .commandes_web_recentes(etablissement, decaler(maintenant, -HISTORIQUE_MS)?)
        .await?
        .iter()
        .map(|c| cuisine.commande("TYPE", "TYPE", &c.lignes, maintenant.ms_unix(), None))
        .collect();
    let candidates = if recentes.is_empty() {
        carte
            .articles
            .iter()
            .map(|a| {
                vec![cuisine.tache(
                    "TYPE:TYPE:1".to_owned(),
                    "TYPE",
                    (&a.code, 1000),
                    maintenant.ms_unix(),
                    None,
                )]
            })
            .collect()
    } else {
        recentes
    };
    let Some(type_) = cuisine.mediane(candidates) else {
        return Ok(creneaux);
    };
    let ms = maintenant.ms_unix();
    let deja = cuisine.en_retard(&taches, ms);
    Ok(creneaux
        .into_iter()
        .filter(|c| {
            let mut toutes = taches.clone();
            toutes.extend(type_.iter().cloned().map(|t| Tache {
                promise_ms: Some(c.creneau.fin.ms_unix()),
                ..t
            }));
            cuisine.en_retard(&toutes, ms).is_subset(&deja)
        })
        .collect())
}

/// Travail déjà connu : commandes en ligne, de borne, bons des postes, tâches d'avance du jour.
async fn taches_en_cours(
    depot: &DepotPg,
    etablissement: &str,
    cuisine: &Cuisine<'_>,
    maintenant: Horodatage,
) -> Result<Vec<Tache>, ErreurWeb> {
    let mut taches = Vec::new();
    for c in depot
        .commandes_web_en_cuisine(etablissement, maintenant)
        .await?
    {
        taches.extend(cuisine.commande(
            "WEB",
            &c.commande_id,
            &c.lignes,
            c.recue_le.ms_unix(),
            Some(c.creneau.fin.ms_unix()),
        ));
    }
    let ms = |texte: &str| -> Result<i64, ErreurWeb> {
        Ok(Horodatage::depuis_rfc3339(texte)
            .map_err(ErreurWeb::interne)?
            .ms_unix())
    };
    let mut suivies: Vec<(RefTache, Tache)> = Vec::new();
    let file = depot.file_commandes_table(etablissement).await?;
    for c in file
        .commandes
        .iter()
        .filter(|c| c.etat < EtatCommandeTable::Servie)
    {
        let lignes = cuisine.commande("BORNE", &c.commande_id, &c.lignes, ms(&c.recue_le)?, None);
        for (num, t) in (1_u32..).zip(lignes) {
            suivies.push((
                RefTache::LigneBorne {
                    commande_id: c.commande_id.clone(),
                    num,
                },
                t,
            ));
        }
    }
    for b in depot
        .bons_cuisine(etablissement, None)
        .await?
        .iter()
        .filter(|b| b.nature == NatureBon::Envoi && b.etat == EtatBon::Recu)
    {
        for l in &b.lignes {
            let r = RefTache::LigneBon {
                bon_id: b.bon_id.clone(),
                num: l.num,
            };
            let t = Tache {
                poste: b.poste_preparation.clone(),
                ..cuisine.tache(
                    r.code(),
                    &b.bon_id,
                    (&l.code_article, l.quantite_milli),
                    ms(&b.emis_le)?,
                    None,
                )
            };
            suivies.push((r, t));
        }
    }
    let refs: Vec<RefTache> = suivies.iter().map(|(r, _)| r.clone()).collect();
    let etats = depot.etats_taches(etablissement, &refs).await?;
    taches.extend(suivies.into_iter().map(|(r, t)| {
        let e = etats.get(&r.code());
        Tache {
            etat: e.map_or(EtatTache::AFaire, |e| e.etat),
            commencee_ms: e.and_then(|e| e.depuis_ms),
            ..t
        }
    }));
    let local = instant(maintenant);
    // Minuit local du jour, en ms Unix.
    let decalage = i64::from(local.tz_min) * 60_000;
    let depuis_minuit = maintenant
        .ms_unix()
        .checked_add(decalage)
        .ok_or_else(|| ErreurWeb::interne("instant hors plage"))?
        .rem_euclid(86_400_000);
    let minuit = maintenant.ms_unix().saturating_sub(depuis_minuit);
    for a in depot
        .taches_avance(etablissement, local.date_metier()?)
        .await?
    {
        taches.push(Tache {
            id: a.tache.code(),
            commande: None,
            poste: a.poste,
            libelle: a.libelle,
            quantite_milli: a.quantite_milli,
            duree_s: a.duree_s.map(u64::from),
            promise_ms: Some(minuit.saturating_add(i64::from(a.echeance_min) * 60_000)),
            recue_ms: a.creee_ms,
            etat: a.etat.etat,
            commencee_ms: a.etat.depuis_ms,
            preparateur: None,
        });
    }
    Ok(taches)
}
