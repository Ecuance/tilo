// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paiement en ligne (F-WEB-02, D-FON-09) : départ vers le prestataire, relais de ses
//! notifications, page simulée du développement. Aucune donnée de carte ne passe par le site.

use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use tilo_api_types::web::{IssueSimuleeDto, PaiementAOuvrirDto, codes};

use super::suivi::{self, Suivie};
use super::{annoncer, tracer};
use crate::affichage::montant;
use crate::api::{ApiVente, ENTETE_SIGNATURE, ErreurApi, Notification};
use crate::config::site::SiteConfig;
use crate::session;

/// Adresse des paiements du prestataire simulé.
const SIMULE: &str = "simule:";

fn simulation() -> bool {
    let config = laravel::config();
    config.section::<SiteConfig>().simulation(&config.app)
}

/// Mène le client à la page de paiement. Seules sont admises une adresse `https://` et, hors
/// production, la page simulée du site.
pub(super) fn rediriger(
    session: &Session,
    id: &str,
    paiement: PaiementAOuvrirDto,
) -> laravel::Result<Response> {
    if paiement.url.starts_with("https://") {
        return Ok(inertia::location(&paiement.url)?.into_response());
    }
    if paiement.url.starts_with(SIMULE)
        && simulation()
        && let Some(mut c) = session::commande(session, id)
    {
        let page = format!("/paiement-simule/{}", paiement.transaction_id);
        c.transaction = Some(paiement.transaction_id);
        session::retenir(session, c);
        return Ok(Redirect::to(page).into_response());
    }
    tracing::error!(
        commande = id,
        "adresse de paiement refusée : https:// attendu"
    );
    annoncer(
        "Le paiement en ligne est momentanément indisponible. Votre commande est enregistrée.",
    )?;
    Ok(Redirect::to(format!("/commandes/{id}")).into_response())
}

/// `POST /commandes/{id}/paiement`
pub async fn ouvrir(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    let Some(c) = session::commande(&session, &id) else {
        return Ok(suivi::acces(&id, false));
    };
    match api.payer(&id, &c.secret).await {
        Ok(p) => rediriger(&session, &id, p),
        Err(e) => {
            tracer(&e);
            annoncer(e.message())?;
            Ok(Redirect::to(format!("/commandes/{id}")).into_response())
        }
    }
}

/// `POST /paiements/notification` : relayée sans être lue ni crue. Le serveur l'authentifie, puis
/// interroge le prestataire. Toute autre réponse que 204 fait renotifier le prestataire.
pub async fn notifier(api: Inject<dyn ApiVente>, request: Request) -> StatusCode {
    let Some(corps) = request.content() else {
        return StatusCode::BAD_REQUEST;
    };
    let entete = |nom: &str| request.header(nom).map(str::to_owned);
    let notification = Notification {
        corps: corps.to_vec(),
        type_contenu: entete("content-type"),
        signature: entete(ENTETE_SIGNATURE),
    };
    match api.notifier(notification).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(e) => {
            tracer(&e);
            match e.code() {
                Some(codes::NOTIFICATION) => StatusCode::UNAUTHORIZED,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            }
        }
    }
}

/// Issue du paiement simulé.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Enum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Issue {
    /// Accepté.
    Accepter,
    /// Carte refusée.
    Refuser,
    /// Abandon.
    Abandonner,
}

/// Décision prise sur la page simulée.
#[laravel::input]
#[validate(anyone)]
pub struct Decision {
    issue: Issue,
}

/// `GET /paiement-simule/{transaction}` (jamais en production)
pub async fn simuler_page(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(transaction): Params<String>,
) -> laravel::Result<Response> {
    let c = commande_payee_par(&session, &transaction)?;
    match suivi::relire(&*api, &session, &c.id).await {
        Suivie::Vue(v) => Ok(inertia::render(
            "PaiementSimule",
            props! {
                transaction => transaction,
                commande => c.id,
                numero => v.numero,
                total => montant(v.total_ttc),
            },
        )
        .into_response()),
        Suivie::Autre(r) => Ok(r),
    }
}

/// `POST /paiement-simule/{transaction}` (jamais en production)
pub async fn simuler(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(transaction): Params<String>,
    Valid(decision): Valid<Decision>,
) -> laravel::Result<Redirect> {
    let c = commande_payee_par(&session, &transaction)?;
    let issue = match decision.issue {
        Issue::Accepter => IssueSimuleeDto::Accepter,
        Issue::Refuser => IssueSimuleeDto::Refuser,
        Issue::Abandonner => IssueSimuleeDto::Abandonner,
    };
    if let Err(e) = api.simuler(transaction, issue).await {
        tracer(&e);
        annoncer(match e {
            ErreurApi::Refus { .. } => "Ce paiement simulé a déjà été décidé.".to_owned(),
            ErreurApi::Injoignable(_) => e.message(),
        })?;
    } else if issue != IssueSimuleeDto::Accepter {
        annoncer("Le paiement n'a pas abouti. Votre commande attend toujours son paiement.")?;
    }
    Ok(Redirect::to(format!("/commandes/{}", c.id)))
}

fn commande_payee_par(
    session: &Session,
    transaction: &str,
) -> laravel::Result<session::CommandeOuverte> {
    let trouvee = session::commandes(session)
        .into_iter()
        .find(|c| c.transaction.as_deref() == Some(transaction));
    match trouvee {
        Some(c) => Ok(c),
        None => Err(laravel::abort(404)),
    }
}
