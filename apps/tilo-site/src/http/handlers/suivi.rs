// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Suivi d'une commande et remise du ticket (F-WEB-04).
//!
//! Le lien de suivi est `/commandes/<id>#<secret>` : un navigateur n'envoie jamais ce qui suit
//! `#`. Le secret n'entre donc dans aucun journal d'accès ; la page le poste une fois, puis la
//! session chiffrée le retient.

use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tilo_api_types::web::{CommandeSuivieDto, EtatCommandeDto, codes};

use super::{annoncer, indisponible, lignes, tracer, vue_creneau};
use crate::affichage::montant;
use crate::api::{ApiVente, identifiant_valide};
use crate::session::{self, CommandeOuverte};

/// Secret présenté par le lien de suivi.
#[laravel::input]
#[validate(anyone)]
pub struct Secret {
    #[validate(required, max_length(256))]
    secret: String,
}

/// Page 404 d'une commande que cette session n'ouvre pas : la même, qu'elle existe ou non.
/// `refuse` : le secret présenté n'ouvre rien.
pub(super) fn acces(id: &str, refuse: bool) -> Response {
    inertia::render(
        "Acces",
        props! { commande => identifiant_valide(id).then_some(id), refuse => refuse },
    )
    .with_status(StatusCode::NOT_FOUND)
    .into_response()
}

/// Commande relue au serveur, ou réponse à rendre à sa place.
pub(super) enum Suivie {
    Vue(Box<CommandeSuivieDto>),
    Autre(Response),
}

pub(super) async fn relire(api: &dyn ApiVente, session: &Session, id: &str) -> Suivie {
    let Some(c) = session::commande(session, id) else {
        return Suivie::Autre(acces(id, false));
    };
    match api.suivre(id, &c.secret).await {
        Ok(v) => Suivie::Vue(Box::new(v)),
        Err(e) if e.code() == Some(codes::COMMANDE_INCONNUE) => {
            session::oublier(session, id);
            Suivie::Autre(acces(id, true))
        }
        Err(e) => Suivie::Autre(indisponible(&e).into_response()),
    }
}

const fn textes(etat: EtatCommandeDto) -> (&'static str, &'static str) {
    match etat {
        EtatCommandeDto::EnPaiement => (
            "En attente de paiement",
            "La commande sera préparée dès que le paiement sera confirmé. Sans paiement, elle \
             expire au bout de quelques minutes.",
        ),
        EtatCommandeDto::Payee => (
            "Payée",
            "Votre paiement est confirmé. Nous préparerons la commande pour votre créneau.",
        ),
        EtatCommandeDto::PayeeARetirer => (
            "Confirmée, à payer au retrait",
            "Nous préparerons la commande pour votre créneau. Vous la réglerez à la caisse.",
        ),
        EtatCommandeDto::EnPreparation => ("En préparation", "Votre commande est en cuisine."),
        EtatCommandeDto::Prete => (
            "Prête",
            "Votre commande vous attend : annoncez son numéro au comptoir.",
        ),
        EtatCommandeDto::Retiree => ("Retirée", "Vous avez retiré cette commande. Merci."),
        EtatCommandeDto::Expiree => (
            "Expirée",
            "Le paiement n'a pas été reçu à temps : la commande n'a pas été préparée.",
        ),
        EtatCommandeDto::Annulee => (
            "Annulée",
            "Cette commande est annulée. Contactez l'établissement pour toute question.",
        ),
    }
}

fn vue(c: &CommandeSuivieDto) -> Value {
    let (libelle, explication) = textes(c.etat);
    let finie = matches!(
        c.etat,
        EtatCommandeDto::Retiree | EtatCommandeDto::Expiree | EtatCommandeDto::Annulee
    );
    json!({
        "id": c.commande_id,
        "numero": c.numero,
        "etat": c.etat,
        "libelle": libelle,
        "explication": explication,
        "creneau": vue_creneau(c),
        "lignes": lignes(&c.lignes),
        "total": montant(c.total_ttc),
        "mention": c.mention,
        "payable": c.etat == EtatCommandeDto::EnPaiement,
        "ticket_disponible": c.ticket_disponible,
        "actualiser": !finie,
    })
}

/// `GET /commandes/{id}` : état relu au serveur ; les paramètres d'URL ne sont pas lus.
pub async fn show(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(id): Params<String>,
) -> Response {
    let c = match relire(&*api, &session, &id).await {
        Suivie::Vue(c) => c,
        Suivie::Autre(r) => return r,
    };
    let lien = session::commande(&session, &id).map(|o| {
        let base = laravel::config().app.url.trim_end_matches('/').to_owned();
        format!("{base}/commandes/{id}#{}", o.secret)
    });
    inertia::render("Suivi", props! { commande => vue(&c), lien => lien }).into_response()
}

/// `POST /commandes/{id}/acces` : ouvre une commande avec le secret de son lien.
pub async fn ouvrir(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(id): Params<String>,
    Valid(form): Valid<Secret>,
) -> Response {
    match api.suivre(&id, &form.secret).await {
        Ok(_) => {
            session::retenir(
                &session,
                CommandeOuverte {
                    id: id.clone(),
                    secret: form.secret,
                    cle: None,
                    transaction: None,
                },
            );
            Redirect::to(format!("/commandes/{id}")).into_response()
        }
        Err(e) if e.code() == Some(codes::COMMANDE_INCONNUE) => acces(&id, true),
        Err(e) => indisponible(&e).into_response(),
    }
}

/// `GET /commandes/{id}/ticket` : page du ticket rafraîchie ou rouverte. Ne demande rien au
/// serveur : une remise est inscrite dans la chaîne fiscale et comptée (INA § 8).
pub async fn ticket_rouvert(Params(id): Params<String>) -> Redirect {
    if identifiant_valide(&id) {
        Redirect::to(format!("/commandes/{id}"))
    } else {
        Redirect::to("/")
    }
}

/// `POST /commandes/{id}/ticket` : remise du ticket, sur clic du client. Le texte part tel quel
/// dans la page et n'est gardé nulle part.
pub async fn ticket(
    api: Inject<dyn ApiVente>,
    session: Session,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    let Some(c) = session::commande(&session, &id) else {
        return Ok(acces(&id, false));
    };
    let erreur = match api.ticket(&id, &c.secret).await {
        Ok(t) => {
            return Ok(inertia::render(
                "Ticket",
                props! {
                    commande => id,
                    numero => t.numero,
                    texte => t.texte,
                    duplicata => t.duplicata,
                },
            )
            .into_response());
        }
        Err(e) => e,
    };
    tracer(&erreur);
    annoncer(match erreur.code() {
        Some(_) => erreur.message(),
        None => "Le ticket ne nous est pas parvenu. Sa remise a pu être comptée : si l'original \
                 ne s'affiche plus, vous recevrez un duplicata."
            .to_owned(),
    })?;
    Ok(Redirect::to(format!("/commandes/{id}")).into_response())
}
