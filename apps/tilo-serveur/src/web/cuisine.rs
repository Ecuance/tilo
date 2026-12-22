// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Créneaux tenables en cuisine (F-WEB-03, F-RES-07).
//!
//! **Règle** ([`promesses_tenables`]) : un créneau est plein en cuisine si une **commande type**
//! promise pour son **début** ne peut pas être prête à l'heure, ou met en retard une tâche qui ne
//! l'était pas. La commande type est la commande de durée médiane parmi les cinquante dernières
//! commandes en ligne de l'établissement sur trente jours ; à défaut, l'article de durée médiane de
//! la carte.
//!
//! - Le travail déjà connu est construit par [`tilo_preparation::travail`], comme sur l'écran de
//!   cuisine ; s'y ajoutent les commandes dont le paiement est en cours, qui tiennent leur place.
//! - Sans temps de préparation configurés, la règle ne ferme aucun créneau.
//! - Elle ne filtre que les créneaux **proposés** : une commande envoyée avant que le planning ne
//!   change n'est pas refusée ; la capacité en nombre de commandes reste, elle, garantie.

use std::collections::BTreeMap;

use tilo_carte::{CatalogueVente, Fuseau};
use tilo_domain::catalogue::Canal;
use tilo_domain::commandes_table::LigneCommandeTableDto;
use tilo_domain::restauration::{LigneBon, PlanSalle};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::travail::{
    Bon, CommandeBorne, CommandeSite, EtatConnu, EtatSite, Reservations, Routage, Sources,
    TacheAvance, jours_d_avance,
};
use tilo_preparation::{Capacites, EtatTache, ParametresPreparation, Tache, promesses_tenables};
use tilo_store_pg::DepotPg;
use tilo_store_pg::preparation::RefTache;
use tilo_store_pg::vente_en_ligne::{CreneauLibre, EtatCommandeWeb};

use super::{ErreurWeb, decaler, instant};

/// Commandes retenues pour la commande type (30 jours).
const HISTORIQUE_MS: i64 = 30 * 86_400_000;

/// Réglages de cuisine d'un établissement.
struct Cuisine {
    parametres: ParametresPreparation,
    capacites: Capacites,
    plan: Option<PlanSalle>,
    categories: BTreeMap<String, String>,
}

impl Cuisine {
    fn routage(&self) -> Routage<'_> {
        Routage {
            plan: self.plan.as_ref(),
            categories: Some(&self.categories),
        }
    }

    /// Tâches d'une commande type ; son heure promise est celle du créneau essayé.
    fn commande_type<'a>(
        &self,
        lignes: impl Iterator<Item = (&'a str, i64)>,
        recue_ms: i64,
    ) -> Vec<Tache> {
        (1_u32..)
            .zip(lignes)
            .map(|(num, (code_article, quantite_milli))| Tache {
                id: format!("TYPE:{num}"),
                commande: Some("TYPE".to_owned()),
                poste: self.routage().poste(code_article),
                libelle: String::new(),
                quantite_milli,
                duree_s: self
                    .parametres
                    .duree_article_s(code_article, quantite_milli),
                promise_ms: None,
                recue_ms,
                etat: EtatTache::AFaire,
                commencee_ms: None,
                preparateur: None,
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
    let ms = maintenant.ms_unix();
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
            .map(|a| (a.code.clone(), a.categorie.clone()))
            .collect(),
    };
    let recentes: Vec<Vec<Tache>> = depot
        .commandes_web_recentes(etablissement, decaler(maintenant, -HISTORIQUE_MS)?)
        .await?
        .iter()
        .map(|c| {
            let lignes = c.lignes.iter();
            cuisine.commande_type(
                lignes.map(|l| (l.code_article.as_str(), l.quantite_milli)),
                ms,
            )
        })
        .collect();
    let candidates = if recentes.is_empty() {
        let articles = carte.articles.iter();
        articles
            .map(|a| cuisine.commande_type(std::iter::once((a.code.as_str(), 1000)), ms))
            .collect()
    } else {
        recentes
    };
    let Some(type_) = cuisine.mediane(candidates) else {
        return Ok(creneaux);
    };
    let taches = travail_connu(depot, etablissement, &cuisine, maintenant).await?;
    let promesses: Vec<i64> = creneaux.iter().map(|c| c.creneau.debut.ms_unix()).collect();
    let tenables = promesses_tenables(&taches, &type_, &promesses, &cuisine.capacites, ms);
    Ok(creneaux
        .into_iter()
        .zip(tenables)
        .filter_map(|(c, tenable)| tenable.then_some(c))
        .collect())
}

const fn etat_site(e: EtatCommandeWeb) -> EtatSite {
    match e {
        EtatCommandeWeb::EnPaiement => EtatSite::Reservee,
        EtatCommandeWeb::Payee
        | EtatCommandeWeb::PayeeARetirer
        | EtatCommandeWeb::EnPreparation => EtatSite::APreparer,
        EtatCommandeWeb::Prete | EtatCommandeWeb::Retiree => EtatSite::Close,
        EtatCommandeWeb::Expiree | EtatCommandeWeb::Annulee => EtatSite::Annulee,
    }
}

fn lignes_bon(lignes: &[LigneCommandeTableDto]) -> Vec<LigneBon> {
    (1..)
        .zip(lignes)
        .map(|(num, l)| LigneBon {
            num,
            code_article: l.code_article.clone(),
            libelle: l.libelle.clone(),
            quantite_milli: l.quantite_milli,
        })
        .collect()
}

/// Travail déjà connu : bons des postes, commandes des bornes et du site, tâches d'avance.
async fn travail_connu(
    depot: &DepotPg,
    etablissement: &str,
    cuisine: &Cuisine,
    maintenant: Horodatage,
) -> Result<Vec<Tache>, ErreurWeb> {
    let ms = maintenant.ms_unix();
    let lues = depot.sources_planning(etablissement, maintenant).await?;
    // Paiements en cours compris, absents de l'écran de cuisine.
    let site: Vec<_> = depot
        .commandes_web_en_cuisine(etablissement, maintenant)
        .await?
        .into_iter()
        .map(|c| (lignes_bon(&c.lignes), c))
        .collect();
    let jours = jours_d_avance(Fuseau::Paris, ms)
        .ok_or_else(|| ErreurWeb::interne("instant hors calendrier"))?;
    let mut avance = Vec::new();
    for jour in jours {
        let date =
            DateMetier::depuis_texte(&jour.date().to_string()).map_err(ErreurWeb::interne)?;
        for t in depot.taches_avance(etablissement, date).await? {
            avance.push((jour, t.tache.code(), t));
        }
    }
    let sources = Sources {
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
        site: site
            .iter()
            .map(|(lignes, c)| CommandeSite {
                commande_id: &c.commande_id,
                lignes,
                recue_ms: c.recue_le.ms_unix(),
                creneau_debut_ms: c.creneau.debut.ms_unix(),
                etat: etat_site(c.etat),
            })
            .collect(),
        avance: avance
            .iter()
            .map(|(jour, id, t)| TacheAvance {
                id,
                jour: *jour,
                libelle: &t.libelle,
                quantite_milli: t.quantite_milli,
                poste: &t.poste,
                duree_s: t.duree_s,
                echeance_min: t.echeance_min,
                creee_ms: t.creee_ms,
                etat: EtatConnu {
                    etat: t.etat.etat,
                    depuis_ms: t.etat.depuis_ms,
                },
            })
            .collect(),
    };
    let releve = sources.rassembler(&cuisine.routage(), Fuseau::Paris, ms);
    let refs: Vec<RefTache> = releve.ids().filter_map(RefTache::depuis_code).collect();
    let etats: BTreeMap<String, EtatConnu> = depot
        .etats_taches(etablissement, &refs)
        .await?
        .into_iter()
        .map(|(id, e)| {
            let connu = EtatConnu {
                etat: e.etat,
                depuis_ms: e.depuis_ms,
            };
            (id, connu)
        })
        .collect();
    Ok(releve
        .avec_etats(&etats)
        .taches(&cuisine.parametres, Reservations::Comptees))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use tilo_domain::commandes_table::EtatCommandeTable;
    use tilo_domain::restauration::{EtatBon, NatureBon};

    use super::*;

    /// Les états des tâches sont lus par leur identifiant : celui du travail de la cuisine doit
    /// être celui du registre, sinon toute tâche paraîtrait à faire.
    #[test]
    fn identifiants_du_travail_lus_par_le_registre() {
        let uuid = "00000000-0000-4000-8000-000000000001";
        let lignes = [LigneBon {
            num: 1,
            code_article: "CAFE".to_owned(),
            libelle: "Café".to_owned(),
            quantite_milli: 1000,
        }];
        let sources = Sources {
            bons: vec![Bon {
                bon_id: "B1",
                source: "P-E01-P01",
                commande: "C1",
                table: None,
                poste: "BAR",
                nature: NatureBon::Envoi,
                rang: 1,
                lignes: &lignes,
                emis_ms: 0,
                etat: EtatBon::Recu,
            }],
            bornes: vec![CommandeBorne {
                commande_id: uuid,
                table: "T1",
                lignes: &lignes,
                recue_ms: 0,
                etat: EtatCommandeTable::Recue,
            }],
            site: vec![CommandeSite {
                commande_id: uuid,
                lignes: &lignes,
                recue_ms: 0,
                creneau_debut_ms: 0,
                etat: EtatSite::APreparer,
            }],
            avance: Vec::new(),
        };
        let releve = sources.rassembler(&Routage::default(), Fuseau::Paris, 0);
        let ids: Vec<&str> = releve.ids().collect();
        assert_eq!(ids.len(), 3);
        for id in ids {
            assert_eq!(RefTache::depuis_code(id).unwrap().code(), id);
        }
    }
}
