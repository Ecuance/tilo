// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Travaux périodiques des sites : issues des paiements, expirations, remboursements, annulations
//! demandées au back-office, commandes jamais retirées, clôtures, effacement des coordonnées. Chaque passe reprend tout ce qu'une coupure a laissé en suspens ;
//! elle peut être rejouée ou menée par plusieurs processus.

use std::time::Duration;

use tilo_fiscal::paiement::{PhaseTentative, SensPaiement};
use tilo_fiscal::temps::Horodatage;
use tilo_poste_virtuel::{ErreurPosteVirtuel, IssuePaiement, PaiementInitie};
use tilo_store_pg::vente_en_ligne::EtatCommandeWeb;

use super::paiement::ErreurPrestataire;
use super::{ErreurWeb, EtatWeb, SiteServi, VenteEnLigne, decaler, instant};

/// Intervalle entre deux passes.
const PERIODE: Duration = Duration::from_secs(30);
/// Recherche d'une issue encore inconnue (jours).
const RELECTURE_MS: i64 = 7 * 86_400_000;
/// Conservation des coordonnées après la fin de la commande (conception, « Commande »).
const COORDONNEES_MS: i64 = 30 * 86_400_000;

/// Passes périodiques, jusqu'à l'arrêt du serveur.
pub async fn lancer(etat: EtatWeb) {
    loop {
        match (etat.horloge)() {
            Ok(h) => passer(&etat, h).await,
            Err(e) => tracing::error!(erreur = %e, "horloge du serveur"),
        }
        tokio::time::sleep(PERIODE).await;
    }
}

/// Une passe sur tous les sites. L'échec d'un travail n'empêche pas les suivants.
pub async fn passer(etat: &EtatWeb, maintenant: Horodatage) {
    for site in etat.sites.values() {
        if let Some(v) = &site.vente {
            site.passer_paiements(etat, v, maintenant).await;
        }
        site.signaler("expiration", site.expirer(etat, maintenant).await);
        site.signaler(
            "commandes jamais retirées",
            site.clore_oubliees(etat, maintenant).await,
        );
        if let Some(v) = &site.vente {
            site.signaler(
                "clôtures",
                v.poste
                    .cloturer_echeances(maintenant)
                    .await
                    .map(|_| ())
                    .map_err(ErreurWeb::from),
            );
        }
        site.signaler("coordonnées", site.effacer(etat, maintenant).await);
    }
}

impl SiteServi {
    fn signaler(&self, travail: &str, r: Result<(), ErreurWeb>) {
        match r {
            Ok(()) => {}
            Err(ErreurWeb::Vente(e @ ErreurPosteVirtuel::ClotureDifferee { .. })) => {
                tracing::info!(site = %self.site, travail, motif = %e, "à reprendre");
            }
            Err(e) => tracing::error!(site = %self.site, travail, erreur = %e, "travail du site"),
        }
    }

    async fn passer_paiements(&self, etat: &EtatWeb, v: &VenteEnLigne, maintenant: Horodatage) {
        let en_attente = match v.poste.paiements_en_attente().await {
            Ok(p) => p,
            Err(e) => return self.signaler("paiements", Err(e.into())),
        };
        let mut debits: Vec<PaiementInitie> = en_attente
            .into_iter()
            .filter(|p| p.sens == SensPaiement::Debit)
            .collect();
        match self.a_relire(etat, v, maintenant).await {
            Ok(p) => debits.extend(p),
            Err(e) => self.signaler("paiements à relire", Err(e)),
        }
        // Un prestataire injoignable l'est pour toute la passe : pas d'attente par transaction.
        let mut joignable = true;
        for p in &debits {
            if !joignable {
                break;
            }
            let r = self.conclure(&etat.depot, v, p, maintenant).await;
            joignable = !matches!(
                r,
                Err(ErreurWeb::Prestataire(ErreurPrestataire::Injoignable(_)))
            );
            self.signaler("paiement", r.map(|_| ()));
        }
        match etat.depot.alertes_web_a_rembourser(&self.site).await {
            Ok(alertes) => {
                for a in alertes.iter().take_while(|_| joignable) {
                    let r = self.rembourser_alerte(&etat.depot, v, a, maintenant).await;
                    self.signaler("remboursement", r);
                }
            }
            Err(e) => self.signaler("alertes", Err(e.into())),
        }
        match etat.depot.annulations_web_a_executer(&self.site).await {
            Ok(demandes) => {
                for a in demandes.iter().take_while(|_| joignable) {
                    let r = self.executer_annulation(v, a, maintenant).await;
                    self.signaler("annulation", r);
                }
            }
            Err(e) => self.signaler("annulations", Err(e.into())),
        }
        let r = self.liberer_cloture(v, maintenant).await;
        self.signaler("paiements sans issue", r);
    }

    async fn a_relire(
        &self,
        etat: &EtatWeb,
        v: &VenteEnLigne,
        maintenant: Horodatage,
    ) -> Result<Vec<PaiementInitie>, ErreurWeb> {
        let depuis = decaler(maintenant, -RELECTURE_MS)?;
        let mut paiements = Vec::new();
        for t in etat
            .depot
            .paiements_web_a_relire(&self.site, depuis)
            .await?
        {
            paiements.extend(v.poste.paiement(&t).await?);
        }
        Ok(paiements)
    }

    /// Un paiement sans issue retient le Z de sa journée, donc toute vente du lendemain. Passé
    /// `delai_issue_ms` après la coupure, son issue est scellée `INCONNUE` ; une acceptation
    /// apprise ensuite reste scellée et la vente honorée.
    async fn liberer_cloture(
        &self,
        v: &VenteEnLigne,
        maintenant: Horodatage,
    ) -> Result<(), ErreurWeb> {
        let journee = instant(decaler(maintenant, -self.delai_issue_ms)?).date_metier()?;
        for p in v.poste.paiements_en_attente().await? {
            if p.journee >= journee {
                continue;
            }
            tracing::warn!(site = %self.site, transaction = %p.transaction_id,
                "paiement sans issue après la coupure : issue INCONNUE scellée");
            let issue = IssuePaiement {
                transaction_id: p.transaction_id.clone(),
                phase: PhaseTentative::Inconnue,
                montant: p.montant,
                autorisation: None,
                code_reponse: None,
                motif: Some("Aucune issue obtenue du prestataire après la coupure".to_owned()),
                carte: None,
            };
            v.poste
                .sceller_echec_paiement(&p.commande_id, &issue, maintenant)
                .await?;
        }
        Ok(())
    }

    /// Commandes non payées à temps : leur place est rendue.
    async fn expirer(&self, etat: &EtatWeb, maintenant: Horodatage) -> Result<(), ErreurWeb> {
        for (site, id) in etat.depot.commandes_web_a_expirer(maintenant).await? {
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
    async fn clore_oubliees(
        &self,
        etat: &EtatWeb,
        maintenant: Horodatage,
    ) -> Result<(), ErreurWeb> {
        let n = etat
            .depot
            .clore_retraits_oublies(&self.site, self.cloture_retrait_min, maintenant)
            .await?;
        if n > 0 {
            tracing::info!(site = %self.site, closes = n, "commandes jamais retirées closes");
        }
        Ok(())
    }

    async fn effacer(&self, etat: &EtatWeb, maintenant: Horodatage) -> Result<(), ErreurWeb> {
        let limite = decaler(maintenant, -COORDONNEES_MS)?;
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
