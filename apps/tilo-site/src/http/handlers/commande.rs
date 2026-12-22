// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Coordonnées et envoi de la commande (F-WEB-02, F-WEB-03).
//!
//! Une commande n'est enregistrée qu'une fois : la clé d'envoi, tirée à l'affichage du
//! formulaire, accompagne chaque renvoi, et le serveur rend la même commande.

use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::ValidationError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tilo_api_types::web::{CommandeCreeeDto, ModePaiementDto, NouvelleCommandeDto, codes};

use super::{annoncer, calculer, indisponible, paiement, tracer, vue_changement, vue_panier};
use crate::affichage;
use crate::api::ApiVente;
use crate::origine::Origines;
use crate::session::{self, Achat, CommandeOuverte, EnvoiIncertain};

/// Mode de paiement choisi.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Enum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mode {
    /// En ligne, chez le prestataire.
    EnLigne,
    /// À la caisse.
    AuRetrait,
}

/// Coordonnées et choix du client.
#[laravel::input]
#[validate(anyone)]
pub struct Coordonnees {
    #[validate(
        required.message("Indiquez un nom pour le retrait."),
        max_length(80).message("80 caractères au plus.")
    )]
    nom: String,
    #[validate(
        required.message("Indiquez un numéro de téléphone."),
        max_length(30).message("Ce numéro est trop long.")
    )]
    telephone: String,
    mode: Mode,
    /// Clé d'envoi du formulaire affiché.
    #[validate(required, max_length(40))]
    cle: String,
    /// Carte dont les prix étaient affichés.
    #[validate(required, max_length(128))]
    jeu_hash: String,
    /// Total affiché (centimes) : comparé par le serveur, jamais facturé (TECH-RES-03).
    total_affiche: i64,
}

/// `GET /coordonnees`
pub async fn create(api: Inject<dyn ApiVente>, session: Session) -> laravel::Result<Response> {
    let mut achat = Achat::lire(&session);
    let calcule = calculer(&*api, &mut achat).await;
    let (panier, avis) = match calcule {
        Ok(p) => p,
        Err(e) => return Ok(indisponible(&e).into_response()),
    };
    let (Some(panier), None) = (panier, &avis) else {
        // Panier vide ou changé : le client le revoit avant d'aller plus loin.
        achat.garder(&session);
        if let Some(a) = avis {
            annoncer(a)?;
        }
        return Ok(Redirect::to("/panier").into_response());
    };
    let Some(creneau) = achat.creneau.clone() else {
        return Ok(Redirect::to("/retrait").into_response());
    };
    let carte = match api.carte().await {
        Ok(c) => c,
        Err(e) => return Ok(indisponible(&e).into_response()),
    };
    let cle = achat.cle();
    achat.garder(&session);
    let modes: Vec<Value> = carte
        .modes_paiement
        .iter()
        .map(|m| match m {
            ModePaiementDto::EnLigne => {
                json!({ "code": m, "libelle": "Payer en ligne, maintenant" })
            }
            ModePaiementDto::AuRetrait => {
                json!({ "code": m, "libelle": "Payer au retrait, à la caisse" })
            }
        })
        .collect();
    Ok(inertia::render(
        "Coordonnees",
        props! {
            changement => vue_changement(&achat, &panier),
            panier => vue_panier(&panier),
            creneau => affichage::creneau(&creneau.debut, &creneau.fin),
            modes => modes,
            information_allergenes => carte.textes.information_allergenes,
            cle => cle,
        },
    )
    .into_response())
}

/// Retient la commande rendue par le serveur et mène le client à la suite : paiement ou suivi.
fn ouvrir(
    session: &Session,
    creee: CommandeCreeeDto,
    cle: Option<&str>,
) -> laravel::Result<Response> {
    let id = creee.commande.commande_id;
    // Trop de renvois : le serveur ne délivre plus de secret, mais la session a déjà le sien.
    let secret = creee
        .secret
        .or_else(|| session::commande(session, &id).map(|c| c.secret));
    let Some(secret) = secret else {
        annoncer(
            "Votre commande est enregistrée, mais son suivi ne peut plus être ouvert ici. \
             Contactez l'établissement.",
        )?;
        return Ok(Redirect::to("/").into_response());
    };
    session::retenir(
        session,
        CommandeOuverte {
            id: id.clone(),
            secret,
            cle: cle.map(str::to_owned),
            transaction: None,
        },
    );
    match creee.paiement {
        Some(p) => paiement::rediriger(session, &id, p),
        None => Ok(Redirect::to(format!("/commandes/{id}")).into_response()),
    }
}

/// `POST /commandes`
pub async fn store(
    api: Inject<dyn ApiVente>,
    origines: Inject<Origines>,
    session: Session,
    request: Request,
) -> laravel::Result<Response> {
    let ip = request.ip();
    let form = match request.validate::<Coordonnees>().await {
        Ok(f) => f,
        // Page nommée : sans en-tête Referer, « la page précédente » serait la dernière page vue,
        // celle d'un autre onglet par exemple.
        Err(ValidationError::Invalid(e)) => {
            return Ok(Redirect::to("/coordonnees").with_errors(&e).into_response());
        }
        Err(ValidationError::Failed(e)) => return Err(e),
    };
    // Renvoi d'une page dont la commande est déjà passée.
    if let Some(c) = session::commandes(&session)
        .into_iter()
        .find(|c| c.cle.as_deref() == Some(form.cle.as_str()))
    {
        return Ok(Redirect::to(format!("/commandes/{}", c.id)).into_response());
    }
    let mut achat = Achat::lire(&session);
    let Some(creneau) = achat.creneau.clone().filter(|_| !achat.lignes.is_empty()) else {
        return Ok(Redirect::to("/panier").into_response());
    };
    if achat.cle.as_deref() != Some(form.cle.as_str()) {
        annoncer("Cette page n'était plus à jour. Vérifiez votre commande, puis confirmez-la.")?;
        return Ok(Redirect::to("/coordonnees").into_response());
    }
    let commande = NouvelleCommandeDto {
        cle: form.cle.clone(),
        lignes: achat.lignes.clone(),
        jeu_hash: form.jeu_hash,
        creneau_debut: creneau.debut.clone(),
        mode: match form.mode {
            Mode::EnLigne => ModePaiementDto::EnLigne,
            Mode::AuRetrait => ModePaiementDto::AuRetrait,
        },
        nom: form.nom,
        telephone: form.telephone,
        origine: Some(origines.etiquette(ip)),
        total_affiche: Some(form.total_affiche),
    };
    let erreur = match api.commander(commande.clone()).await {
        Ok(creee) => {
            Achat::default().garder(&session);
            return ouvrir(&session, creee, Some(&form.cle));
        }
        Err(e) => e,
    };
    tracer(&erreur);
    let suite = match erreur.code() {
        // Enregistrée ou non, on l'ignore : le même envoi, renvoyé, tranchera.
        None => {
            achat.incertain = Some(EnvoiIncertain {
                lignes: commande.lignes,
                creneau_debut: commande.creneau_debut,
                mode: commande.mode,
            });
            achat.garder(&session);
            annoncer(
                "La réponse du service ne nous est pas parvenue. Votre panier est conservé : \
                 confirmez de nouveau, la commande ne sera enregistrée qu'une seule fois.",
            )?;
            return Ok(Redirect::to("/coordonnees").into_response());
        }
        // L'envoi resté sans réponse avait abouti, et le panier a changé depuis : montrer cette
        // commande au client au lieu d'en passer une autre à son insu.
        Some(codes::CLE_REUTILISEE) => {
            let precedent = achat.incertain.take();
            achat.renouveler_cle();
            achat.garder(&session);
            if let Some(p) = precedent {
                let renvoi = NouvelleCommandeDto {
                    lignes: p.lignes,
                    creneau_debut: p.creneau_debut,
                    mode: p.mode,
                    // Déjà enregistrée : il n'y a plus de total à comparer.
                    total_affiche: None,
                    ..commande
                };
                match api.commander(renvoi).await {
                    Ok(mut creee) => {
                        annoncer(
                            "Votre envoi précédent avait déjà été enregistré : voici cette \
                             commande. Votre panier modifié est conservé ; ne le confirmez que \
                             pour passer une seconde commande.",
                        )?;
                        creee.paiement = None;
                        return ouvrir(&session, creee, Some(&form.cle));
                    }
                    Err(e) => tracer(&e),
                }
            }
            annoncer(
                "Une commande a déjà été enregistrée depuis cette page. Vérifiez avec \
                 l'établissement avant d'en confirmer une autre.",
            )?;
            return Ok(Redirect::to("/coordonnees").into_response());
        }
        // Rien n'est enregistré : l'ancien et le nouveau total sont montrés, la saisie est gardée.
        Some(codes::CARTE_CHANGEE) => {
            achat.total_refuse = Some(form.total_affiche);
            achat.garder(&session);
            "/coordonnees"
        }
        Some(codes::CRENEAU_INDISPONIBLE) => {
            achat.creneau = None;
            achat.garder(&session);
            "/retrait"
        }
        Some(_) => "/coordonnees",
    };
    annoncer(erreur.message())?;
    Ok(Redirect::to(suite).into_response())
}
