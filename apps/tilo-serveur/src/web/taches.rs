// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Travaux périodiques des sites : issues des paiements, expirations, remboursements, annulations
//! demandées au back-office, commandes jamais retirées, clôtures, effacement des coordonnées.
//!
//! Chaque site a sa propre tâche ([`lancer`]) : un prestataire lent ou une panique sur l'un ne
//! retient pas les autres. Chaque passe reprend tout ce qu'une coupure a laissé en suspens ; elle
//! peut être rejouée ou menée par plusieurs processus.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tilo_fiscal::paiement::{PhaseTentative, SensPaiement};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_poste_virtuel::{ErreurPosteVirtuel, IssuePaiement, PaiementInitie};
use tilo_store_pg::suivi_web::{NatureAlerte, PAGE};
use tilo_store_pg::vente_en_ligne::{EXPIRATION_PAIEMENT_MS, EtatCommandeWeb};
use tokio::task::JoinSet;

use super::paiement::{ErreurPrestataire, passagere};
use super::{ErreurWeb, EtatWeb, SiteServi, VenteEnLigne, decaler, instant};

/// Intervalle entre deux passes.
const PERIODE: Duration = Duration::from_secs(30);
/// Recherche d'une issue encore inconnue (jours).
const RELECTURE_MS: i64 = 7 * 86_400_000;
/// Conservation des coordonnées après la fin de la commande (conception, « Commande »).
const COORDONNEES_MS: i64 = 30 * 86_400_000;
/// Préavis d'un exercice suivant non réglé (jours).
const PREAVIS_EXERCICE_MS: i64 = 60 * 86_400_000;

/// Passes périodiques de chaque site, jusqu'à l'arrêt du serveur. Abandonner ce futur arrête
/// toutes les tâches.
pub async fn lancer(etat: EtatWeb) {
    let sites = etat.sites.keys().cloned().collect();
    surveiller(sites, PERIODE, |site| {
        let etat = etat.clone();
        async move {
            let Some(s) = etat.sites.get(&site) else {
                return;
            };
            let mut signale = None;
            loop {
                s.signaler("exercice suivant", s.avertir_exercice(&etat, &mut signale));
                s.passer(&etat).await;
                tokio::time::sleep(PERIODE).await;
            }
        }
    })
    .await;
}

/// Une tâche par nom ; celle qui panique est signalée puis relancée après `relance`, sans toucher
/// aux autres.
async fn surveiller<F, T>(noms: Vec<String>, relance: Duration, travail: F)
where
    F: Fn(String) -> T,
    T: Future<Output = ()> + Send + 'static,
{
    let mut taches = JoinSet::new();
    let mut suivies = HashMap::new();
    for nom in noms {
        suivies.insert(taches.spawn(travail(nom.clone())).id(), nom);
    }
    while let Some(fin) = taches.join_next_with_id().await {
        let (id, panique) = match fin {
            Ok((id, ())) => (id, false),
            Err(e) => (e.id(), e.is_panic()),
        };
        let Some(nom) = suivies.remove(&id) else {
            continue;
        };
        if panique {
            tracing::error!(site = %nom, "travaux du site interrompus par une panique : relancés");
            let suite = travail(nom.clone());
            let reprise = taches.spawn(async move {
                tokio::time::sleep(relance).await;
                suite.await;
            });
            suivies.insert(reprise.id(), nom);
        }
    }
}

/// Une passe sur tous les sites, tout entière à l'instant `maintenant`.
pub async fn passer(etat: &EtatWeb, maintenant: Horodatage) {
    let fige = EtatWeb {
        horloge: Arc::new(move || Ok(maintenant)),
        ..etat.clone()
    };
    for site in fige.sites.values() {
        site.passer(&fige).await;
    }
}

impl SiteServi {
    /// Une passe du site. L'échec d'un travail n'empêche pas les suivants ; chacun relit l'horloge,
    /// car une passe peut durer.
    async fn passer(&self, etat: &EtatWeb) {
        let mut paiements_lus = true;
        if let Some(v) = &self.vente {
            paiements_lus = self.passer_paiements(etat, v).await;
        }
        self.signaler("expiration", self.expirer(etat, paiements_lus).await);
        self.signaler("commandes jamais retirées", self.clore_oubliees(etat).await);
        if let Some(v) = &self.vente {
            self.signaler("clôtures", self.cloturer(etat, v).await);
        }
        self.signaler("coordonnées", self.effacer(etat).await);
    }

    async fn cloturer(&self, etat: &EtatWeb, v: &VenteEnLigne) -> Result<(), ErreurWeb> {
        v.poste.cloturer_echeances(etat.maintenant()?).await?;
        Ok(())
    }

    /// Prévient, une fois par jour, que l'exercice suivant manque aux réglages : passé le dernier
    /// jour, le site refuse les paiements en ligne (D-CLO-08).
    fn avertir_exercice(
        &self,
        etat: &EtatWeb,
        signale: &mut Option<DateMetier>,
    ) -> Result<(), ErreurWeb> {
        let Some(v) = &self.vente else {
            return Ok(());
        };
        let maintenant = etat.maintenant()?;
        let jour = instant(maintenant).date_metier()?;
        if *signale == Some(jour) {
            return Ok(());
        }
        if let Some(fin) = v.poste.fin_sans_suite()?
            && fin <= instant(decaler(maintenant, PREAVIS_EXERCICE_MS)?).date_metier()?
        {
            *signale = Some(jour);
            tracing::warn!(site = %self.site, dernier_jour = %fin.en_texte(),
                "exercice suivant absent des réglages du site : au-delà, aucun paiement en ligne");
        }
        Ok(())
    }

    fn signaler(&self, travail: &str, r: Result<(), ErreurWeb>) {
        match r {
            Ok(()) => {}
            Err(ErreurWeb::Vente(e @ ErreurPosteVirtuel::ClotureDifferee { .. })) => {
                tracing::info!(site = %self.site, travail, motif = %e, "à reprendre");
            }
            Err(e) => tracing::error!(site = %self.site, travail, erreur = %e, "travail du site"),
        }
    }

    /// Relit chaque paiement chez le prestataire et en tire les conséquences. Rend `false` si l'un
    /// d'eux n'a pas pu être relu : son client a peut-être payé.
    async fn passer_paiements(&self, etat: &EtatWeb, v: &VenteEnLigne) -> bool {
        let en_attente = match v.poste.paiements_en_attente().await {
            Ok(p) => p,
            Err(e) => {
                self.signaler("paiements", Err(e.into()));
                return false;
            }
        };
        let mut debits: Vec<PaiementInitie> = en_attente
            .into_iter()
            .filter(|p| p.sens == SensPaiement::Debit)
            .collect();
        let tous_relus = match self.a_relire(etat, v).await {
            Ok((p, complet)) => {
                debits.extend(p);
                complet
            }
            Err(e) => {
                self.signaler("paiements à relire", Err(e));
                false
            }
        };
        // Un prestataire injoignable l'est pour toute la passe : pas d'attente par transaction.
        let mut joignable = true;
        let mut lus = true;
        for p in &debits {
            let r = match etat.maintenant() {
                Ok(h) => self.conclure(&etat.depot, v, p, h).await,
                Err(e) => Err(e),
            };
            if let Err(e) = &r {
                lus &= !passagere(e);
                joignable = !matches!(e, ErreurWeb::Prestataire(ErreurPrestataire::Injoignable(_)));
            }
            self.signaler("paiement", r.map(|_| ()));
            if !joignable {
                break;
            }
        }
        if lus && tous_relus {
            self.signaler("paiements inconnus", self.abandonner_inconnus(etat).await);
        }
        match etat.depot.alertes_web_a_rembourser(&self.site).await {
            Ok(alertes) => {
                for a in alertes.iter().take_while(|_| joignable) {
                    let r = match etat.maintenant() {
                        Ok(h) => self.rembourser_alerte(&etat.depot, v, a, h).await,
                        Err(e) => Err(e),
                    };
                    self.signaler("remboursement", r);
                }
            }
            Err(e) => self.signaler("alertes", Err(e.into())),
        }
        match etat.depot.annulations_web_a_executer(&self.site).await {
            Ok(demandes) => {
                for a in demandes.iter().take_while(|_| joignable) {
                    let r = match etat.maintenant() {
                        Ok(h) => self.executer_annulation(v, a, h).await,
                        Err(e) => Err(e),
                    };
                    self.signaler("annulation", r);
                }
            }
            Err(e) => self.signaler("annulations", Err(e.into())),
        }
        let r = self.liberer_cloture(etat, v).await;
        self.signaler("paiements sans issue", r);
        lus
    }

    /// Paiements dont l'issue est à chercher encore ; `false` : il en reste au-delà de cette page.
    async fn a_relire(
        &self,
        etat: &EtatWeb,
        v: &VenteEnLigne,
    ) -> Result<(Vec<PaiementInitie>, bool), ErreurWeb> {
        let depuis = decaler(etat.maintenant()?, -RELECTURE_MS)?;
        let transactions = etat
            .depot
            .paiements_web_a_relire(&self.site, depuis)
            .await?;
        let complet = i64::try_from(transactions.len()).is_ok_and(|n| n < PAGE);
        let mut paiements = Vec::new();
        for t in &transactions {
            paiements.extend(v.poste.paiement(t).await?);
        }
        Ok((paiements, complet))
    }

    /// Alerte pour chaque paiement toujours inconnu après [`RELECTURE_MS`]. À n'appeler qu'une fois
    /// tous relus : après un long arrêt, une acceptation passerait sinon pour une absence d'issue.
    async fn abandonner_inconnus(&self, etat: &EtatWeb) -> Result<(), ErreurWeb> {
        let maintenant = etat.maintenant()?;
        let limite = decaler(maintenant, -RELECTURE_MS)?;
        etat.depot
            .signaler_paiements_sans_issue(&self.site, limite, maintenant)
            .await?;
        Ok(())
    }

    /// Un paiement sans issue retient le Z de sa journée, donc toute vente du lendemain. Passé
    /// `delai_issue_ms` après la coupure, son issue est scellée `INCONNUE` ; une acceptation
    /// apprise ensuite reste scellée et la vente honorée. Un paiement accepté pour un autre montant
    /// n'attend rien : il ne donnera jamais de vente, et son motif le dit (D-FON-17).
    async fn liberer_cloture(&self, etat: &EtatWeb, v: &VenteEnLigne) -> Result<(), ErreurWeb> {
        let maintenant = etat.maintenant()?;
        let aujourd_hui = instant(maintenant).date_metier()?;
        let journee = instant(decaler(maintenant, -self.delai_issue_ms)?).date_metier()?;
        let en_attente = v.poste.paiements_en_attente().await?;
        if en_attente.iter().all(|p| p.journee >= aujourd_hui) {
            return Ok(());
        }
        let alertes = etat.depot.alertes_web(&self.site).await?;
        for p in en_attente.iter().filter(|p| p.journee < aujourd_hui) {
            let recu = |a: NatureAlerte| {
                alertes
                    .iter()
                    .any(|x| x.nature == a && x.reference == p.transaction_id && x.montant_recu > 0)
            };
            let motif = if recu(NatureAlerte::MontantDifferent) {
                "Accepté par le prestataire pour un autre montant : rien vendu, remboursement \
                 demandé"
            } else if p.journee >= journee {
                continue;
            } else if recu(NatureAlerte::PaiementSansIssue) {
                "Accepté par le prestataire, vente impossible à sceller : intervention demandée"
            } else {
                "Aucune issue obtenue du prestataire après la coupure"
            };
            tracing::warn!(site = %self.site, transaction = %p.transaction_id, motif,
                "paiement non conclu après la coupure : issue INCONNUE scellée");
            let issue = IssuePaiement {
                transaction_id: p.transaction_id.clone(),
                phase: PhaseTentative::Inconnue,
                montant: p.montant,
                autorisation: None,
                code_reponse: None,
                motif: Some(motif.to_owned()),
                carte: None,
            };
            v.poste
                .sceller_echec_paiement(&p.commande_id, &issue, maintenant)
                .await?;
        }
        Ok(())
    }

    /// Commandes non payées à temps : leur place est rendue. Si des paiements n'ont pas pu être
    /// relus, elle est tenue plus longtemps, `tenue_max_ms` au plus.
    async fn expirer(&self, etat: &EtatWeb, paiements_lus: bool) -> Result<(), ErreurWeb> {
        let maintenant = etat.maintenant()?;
        let sursis = if paiements_lus {
            0
        } else {
            self.tenue_max_ms.saturating_sub(EXPIRATION_PAIEMENT_MS)
        };
        let limite = decaler(maintenant, -sursis.max(0))?;
        for (site, id) in etat.depot.commandes_web_a_expirer(limite).await? {
            if site != self.site {
                continue;
            }
            // Payée entre-temps : la transition est refusée, la passe suivante ne la verra plus.
            if let Err(e) = etat
                .depot
                .changer_etat_commande_web(
                    &site,
                    &id,
                    EtatCommandeWeb::Expiree,
                    &format!("SITE:{site}"),
                    None,
                    maintenant,
                )
                .await
            {
                tracing::info!(site, commande = %id, motif = %e, "expiration non inscrite");
            }
        }
        Ok(())
    }

    /// Commandes à payer au retrait que personne n'est venu chercher : aucun effet fiscal.
    async fn clore_oubliees(&self, etat: &EtatWeb) -> Result<(), ErreurWeb> {
        let n = etat
            .depot
            .clore_retraits_oublies(&self.site, self.cloture_retrait_min, etat.maintenant()?)
            .await?;
        if n > 0 {
            tracing::info!(site = %self.site, closes = n, "commandes jamais retirées closes");
        }
        Ok(())
    }

    async fn effacer(&self, etat: &EtatWeb) -> Result<(), ErreurWeb> {
        let limite = decaler(etat.maintenant()?, -COORDONNEES_MS)?;
        let n = etat
            .depot
            .effacer_clients_web_avant(&self.site, limite)
            .await?;
        if n > 0 {
            tracing::info!(site = %self.site, effacees = n, "coordonnées effacées");
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[tokio::test]
    async fn une_panique_relance_ce_site_sans_toucher_aux_autres() {
        let passes = Arc::new(Mutex::new(Vec::new()));
        let sites = vec!["A".to_owned(), "B".to_owned()];
        surveiller(sites, Duration::from_millis(1), |site| {
            let passes = Arc::clone(&passes);
            async move {
                let deja = {
                    let mut p = passes.lock().unwrap();
                    p.push(site.clone());
                    p.iter().filter(|s| **s == site).count()
                };
                assert!(site != "A" || deja == 3, "panique voulue");
            }
        })
        .await;
        let mut passes = passes.lock().unwrap().clone();
        passes.sort();
        assert_eq!(passes, ["A", "A", "A", "B"]);
    }
}
