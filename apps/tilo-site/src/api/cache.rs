// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Cache court de la carte et des créneaux (F-WEB-01, F-WEB-03). Il ne sert qu'à l'affichage : le
//! panier est toujours calculé par le serveur, qui revérifie la carte, le total et le créneau à
//! l'envoi.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use tilo_api_types::web::{
    CarteSiteDto, CommandeCreeeDto, CommandeSuivieDto, CreneauxDto, DemandePanierDto,
    IssueSimuleeDto, NouvelleCommandeDto, PaiementAOuvrirDto, PanierCalculeDto, TicketEnLigneDto,
};
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::{ApiVente, ErreurApi, Notification, Reponse};

const DUREE_CARTE: Duration = Duration::from_secs(10);
const DUREE_CRENEAUX: Duration = Duration::from_secs(5);
/// Un échec est gardé aussi : sinon, serveur muet, chaque visiteur attendrait son tour puis le
/// délai entier.
const DUREE_ECHEC: Duration = Duration::from_secs(2);
/// Jours gardés : les sept jours proposés, et ceux de la veille à minuit.
const JOURS_MAX: usize = 16;

/// Réponse gardée ; le verrou est tenu pendant l'appel : un seul appel pour tous les visiteurs.
type Case<T> = Mutex<Option<(Instant, Result<T, ErreurApi>)>>;

/// Client du serveur avec cache.
pub struct ApiCache<A> {
    api: A,
    carte: Case<CarteSiteDto>,
    creneaux: std::sync::Mutex<BTreeMap<String, Arc<Case<CreneauxDto>>>>,
}

async fn lire<T: Clone>(
    case: &Case<T>,
    duree: Duration,
    appel: impl Future<Output = Result<T, ErreurApi>>,
) -> Result<T, ErreurApi> {
    let mut garde = case.lock().await;
    if let Some((lue, r)) = garde.as_ref()
        && lue.elapsed() < if r.is_ok() { duree } else { DUREE_ECHEC }
    {
        return r.clone();
    }
    let r = appel.await;
    *garde = Some((Instant::now(), r.clone()));
    r
}

impl<A: ApiVente> ApiCache<A> {
    /// Cache devant `api`.
    pub fn nouveau(api: A) -> Self {
        ApiCache {
            api,
            carte: Mutex::default(),
            creneaux: std::sync::Mutex::default(),
        }
    }

    fn case(&self, jour: &str) -> Arc<Case<CreneauxDto>> {
        let mut jours = self.creneaux.lock().unwrap_or_else(PoisonError::into_inner);
        if !jours.contains_key(jour) && jours.len() >= JOURS_MAX {
            jours.clear();
        }
        Arc::clone(jours.entry(jour.to_owned()).or_default())
    }
}

impl<A: ApiVente> ApiVente for ApiCache<A> {
    fn carte(&self) -> Reponse<'_, CarteSiteDto> {
        Box::pin(lire(&self.carte, DUREE_CARTE, async {
            self.api.carte().await
        }))
    }

    fn carte_a_jour(&self) -> Reponse<'_, CarteSiteDto> {
        Box::pin(lire(&self.carte, Duration::ZERO, async {
            self.api.carte().await
        }))
    }

    fn panier(&self, demande: DemandePanierDto) -> Reponse<'_, PanierCalculeDto> {
        self.api.panier(demande)
    }

    fn creneaux(&self, jour: String) -> Reponse<'_, CreneauxDto> {
        Box::pin(async move {
            let case = self.case(&jour);
            lire(&case, DUREE_CRENEAUX, async {
                self.api.creneaux(jour).await
            })
            .await
        })
    }

    fn commander(&self, commande: NouvelleCommandeDto) -> Reponse<'_, CommandeCreeeDto> {
        Box::pin(async move {
            let r = self.api.commander(commande).await;
            // Une place prise, ou refusée : les créneaux gardés sont dépassés.
            self.creneaux
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            r
        })
    }

    fn suivre<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, CommandeSuivieDto> {
        self.api.suivre(id, secret)
    }

    fn payer<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, PaiementAOuvrirDto> {
        self.api.payer(id, secret)
    }

    fn ticket<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, TicketEnLigneDto> {
        self.api.ticket(id, secret)
    }

    fn notifier(&self, notification: Notification) -> Reponse<'_, ()> {
        self.api.notifier(notification)
    }

    fn simuler(&self, transaction_id: String, issue: IssueSimuleeDto) -> Reponse<'_, ()> {
        self.api.simuler(transaction_id, issue)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::api::ApiFactice;

    #[tokio::test]
    async fn visiteurs_simultanes_un_seul_appel() {
        let api = ApiCache::nouveau(ApiFactice::default());
        api.api.ralentir("creneaux", Duration::from_millis(30));
        let lire = || api.creneaux("2027-01-04".to_owned());
        let (a, b, c) = tokio::join!(lire(), lire(), lire());
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(c.unwrap().creneaux.len(), 2);
        assert_eq!(api.api.appels("creneaux"), 1);
        api.creneaux("2027-01-05".to_owned()).await.unwrap();
        assert_eq!(api.api.appels("creneaux"), 2, "un autre jour");
        for _ in 0..3 {
            api.carte().await.unwrap();
        }
        assert_eq!(api.api.appels("carte"), 1);
        api.carte_a_jour().await.unwrap();
        assert_eq!(api.api.appels("carte"), 2);
    }

    #[tokio::test]
    async fn echec_garde_brievement() {
        let panne = ErreurApi::Injoignable("panne".to_owned());
        let api = ApiCache::nouveau(ApiFactice::default());
        api.api.casser("carte", panne.clone());
        assert_eq!(api.carte().await.unwrap_err(), panne);
        assert_eq!(api.carte().await.unwrap_err(), panne);
        assert_eq!(api.api.appels("carte"), 1);
        api.api.reparer();
        *api.carte.lock().await =
            Some((Instant::now().checked_sub(DUREE_ECHEC).unwrap(), Err(panne)));
        api.carte().await.unwrap();
    }
}
