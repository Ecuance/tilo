// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Pages « Commandes du site » et « Réglages du site » (F-WEB-01 à F-WEB-04).
//!
//! Lecture : `LECTURE_FISCALE`, sans les coordonnées du client. Annuler : `CORRECTION`. Lever une
//! réservation, traiter une alerte : `RESPONSABLE`. Réglages : `CATALOGUE_GERER`, comme la cuisine
//! (D-RES-04). Second facteur pour toute écriture (D-REF-06).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tilo_store_pg::administration_web::{DemandeAnnulation, FiltreCommandes, IssueDemande};
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::vente_en_ligne::{DefinitionSite, RegleCreneau};

use crate::http::handlers::{PAR_PAGE, exiger_droit, non_vide};
use crate::models::{Compte, Droit};
use crate::services::auteur::auteur_session;
use crate::services::registre::Registre;
use crate::services::second_facteur::SecondFacteur;
use crate::services::site_web::{self, ErreurSite};

/// Site et commandes affichés.
#[laravel::query]
pub struct Choisi {
    /// Code du site ; absent : le premier.
    pub site: Option<String>,
    /// `EN_COURS` (défaut), `CLOSES` ou `TOUTES`.
    pub filtre: Option<String>,
    /// Page (à partir de 1).
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
}

/// Codes des sites, et celui qui est affiché ; un code inconnu répond 404.
async fn choisir(
    registre: &Registre,
    demande: Option<&str>,
) -> laravel::Result<(Vec<String>, Option<String>)> {
    let sites: Vec<String> = registre
        .depot()
        .sites_web()
        .await
        .map_err(ErreurSite::from)?
        .into_iter()
        .map(|s| s.definition.site)
        .collect();
    let choisi = match non_vide(demande) {
        Some(s) if !sites.iter().any(|c| c == s) => return Err(laravel::abort(404)),
        Some(s) => Some(s.to_owned()),
        None => sites.first().cloned(),
    };
    Ok((sites, choisi))
}

/// Commandes et alertes d'un site.
pub async fn commandes(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(choisi): Query<Choisi>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let (sites, site) = choisir(&registre, choisi.site.as_deref()).await?;
    let (code, filtre) = match non_vide(choisi.filtre.as_deref()) {
        None | Some("EN_COURS") => ("EN_COURS", FiltreCommandes::EnCours),
        Some("CLOSES") => ("CLOSES", FiltreCommandes::Closes),
        Some("TOUTES") => ("TOUTES", FiltreCommandes::Toutes),
        Some(_) => return Err(laravel::abort(404)),
    };
    let decalage = choisi.page.saturating_sub(1).saturating_mul(PAR_PAGE);
    let (mut commandes, mut suite) = (Vec::new(), false);
    let (mut alertes, mut refusees) = (Vec::new(), Vec::new());
    let (mut anciennes, mut anciennes_tronquees) = (Vec::new(), false);
    if let Some(s) = &site {
        (commandes, suite) =
            site_web::commandes(&registre, s, filtre, (PAR_PAGE, decalage)).await?;
        alertes = site_web::alertes(&registre, s).await?;
        refusees = site_web::annulations_refusees(&registre, s).await?;
        (anciennes, anciennes_tronquees) = site_web::payees_non_retirees(&registre, s).await?;
    }
    let peut_traiter = compte.a_droit(Droit::Responsable);
    Ok(inertia::render(
        "Site/Commandes",
        props! {
            sites, site, filtre => code, page => choisi.page, suite, commandes, alertes, refusees,
            anciennes, anciennes_tronquees, peut_traiter,
        },
    ))
}

/// Détail d'une commande.
pub async fn commande(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Query(choisi): Query<Choisi>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let (_, Some(site)) = choisir(&registre, choisi.site.as_deref()).await? else {
        return Err(laravel::abort(404));
    };
    let peut_annuler = compte.a_droit(Droit::Correction);
    let peut_liberer = compte.a_droit(Droit::Responsable);
    let Some(commande) =
        site_web::detail(&registre, &site, &id, peut_annuler || peut_liberer).await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(inertia::render(
        "Site/Commande",
        props! { site, commande, peut_annuler, peut_liberer },
    ))
}

/// Retour à la page, ou motif du refus sous le formulaire.
fn conclure(resultat: Result<&str, ErreurSite>, retour: String) -> laravel::Result<Redirect> {
    match resultat {
        Ok(message) => {
            inertia::flash("succes", message)?;
            Ok(Redirect::to(retour))
        }
        Err(ErreurSite::Saisie(motif)) => invalid!(formulaire => motif),
        Err(e) => Err(e.into()),
    }
}

/// Annulation d'une commande.
#[laravel::input]
#[validate(authenticated)]
pub struct FormAnnulation {
    /// Site.
    #[validate(required, max_length(16))]
    site: String,
    /// Code de la liste fermée des motifs de correction.
    #[validate(required, max_length(40))]
    motif_code: String,
    /// Texte du motif.
    #[validate(required, max_length(200))]
    motif: String,
}

/// Annule une commande : aussitôt si rien n'est vendu, sinon par une demande au serveur.
pub async fn annuler(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormAnnulation>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::Correction)?;
    service.exiger(&session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let demande = DemandeAnnulation {
        motif_code: form.motif_code.clone(),
        motif: form.motif.clone(),
    };
    let r = site_web::annuler(&registre, &form.site, &id, &demande, &auteur).await;
    conclure(
        r.map(|i| match i {
            IssueDemande::Annulee => "Commande annulée.",
            IssueDemande::EnCours => {
                "Annulation demandée : le serveur rembourse le client puis émet le ticket \
                 d'annulation."
            }
        }),
        format!("/site/commandes/{id}?site={}", form.site),
    )
}

/// Levée d'une réservation.
#[laravel::input]
#[validate(authenticated)]
pub struct FormLiberation {
    /// Site.
    #[validate(required, max_length(16))]
    site: String,
    /// Poste réservataire affiché.
    #[validate(required, max_length(64))]
    poste: String,
    /// Avertissement lu.
    risque_accepte: bool,
}

/// Lève la réservation d'un poste.
pub async fn liberer(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormLiberation>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::Responsable)?;
    service.exiger(&session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = site_web::liberer(
        &registre,
        &form.site,
        &id,
        &form.poste,
        form.risque_accepte,
        &auteur,
    )
    .await;
    conclure(
        r.map(|()| "Réservation levée : un autre poste peut encaisser la commande."),
        format!("/site/commandes/{id}?site={}", form.site),
    )
}

/// Suite donnée à une alerte.
#[laravel::input]
#[validate(authenticated)]
pub struct FormAlerte {
    /// Site.
    #[validate(required, max_length(16))]
    site: String,
    /// Ce qui a été fait.
    #[validate(required, max_length(200))]
    detail: String,
}

/// Marque une alerte traitée.
pub async fn traiter_alerte(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<i64>,
    Valid(form): Valid<FormAlerte>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::Responsable)?;
    service.exiger(&session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = site_web::traiter_alerte(&registre, &form.site, id, &form.detail, &auteur).await;
    conclure(
        r.map(|()| "Alerte marquée traitée."),
        format!("/site/commandes?site={}", form.site),
    )
}

/// Réglages d'un site.
pub async fn reglages(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(choisi): Query<Choisi>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::CatalogueGerer)?;
    let (sites, site) = choisir(&registre, choisi.site.as_deref()).await?;
    let reglages = match &site {
        Some(s) => site_web::reglages(&registre, s)
            .await?
            .map(site_web::vue_reglages),
        None => None,
    };
    let etablissements = registre.etablissements().await?;
    let ecriture_possible = registre.serveur().is_ok();
    Ok(inertia::render(
        "Site/Reglages",
        props! { sites, reglages, etablissements, ecriture_possible },
    ))
}

/// Règle de créneaux saisie.
#[laravel::input]
pub struct LigneCreneau {
    /// Jour ISO (1 : lundi).
    jour: u8,
    /// Ouverture `HH:MM`.
    #[validate(max_length(5))]
    debut: String,
    /// Fermeture `HH:MM`.
    #[validate(max_length(5))]
    fin: String,
    /// Durée (minutes).
    #[validate(max_length(5))]
    duree: String,
    /// Commandes par créneau.
    #[validate(max_length(5))]
    capacite: String,
    /// Délai minimal (minutes).
    #[validate(max_length(5))]
    delai: String,
}

/// Site saisi (remplacement complet).
#[laravel::input]
#[validate(authenticated)]
pub struct FormReglages {
    /// Code du site.
    #[validate(required, max_length(16))]
    site: String,
    /// Établissement de retrait.
    #[validate(required, max_length(16))]
    etablissement: String,
    /// Libellé.
    #[validate(required, max_length(80))]
    libelle: String,
    /// Site actif.
    actif: bool,
    /// Version affichée (0 : nouveau site).
    version: u32,
    /// Créneaux.
    creneaux: Vec<LigneCreneau>,
}

impl FormReglages {
    fn definition(&self) -> Result<DefinitionSite, ErreurSite> {
        let entier = |nom: &str, texte: &str| {
            texte.trim().parse::<u16>().map_err(|_| {
                ErreurSite::Saisie(format!("{nom} : nombre entier attendu, reçu « {texte} »"))
            })
        };
        Ok(DefinitionSite {
            site: self.site.clone(),
            etablissement: self.etablissement.clone(),
            libelle: self.libelle.clone(),
            actif: self.actif,
            creneaux: self
                .creneaux
                .iter()
                .map(|c| {
                    Ok(RegleCreneau {
                        jour_semaine: c.jour,
                        debut_min: site_web::heure(&c.debut)?,
                        fin_min: site_web::heure(&c.fin)?,
                        duree_min: entier("durée", &c.duree)?,
                        capacite: entier("commandes par créneau", &c.capacite)?,
                        delai_min: entier("délai", &c.delai)?,
                    })
                })
                .collect::<Result<_, ErreurSite>>()?,
        })
    }
}

fn exiger_reglages(
    registre: &Registre,
    service: &SecondFacteur,
    session: &Session,
    compte: &Compte,
) -> laravel::Result<()> {
    exiger_droit(compte, Droit::CatalogueGerer)?;
    service.exiger(session, compte)?;
    registre.serveur()?;
    Ok(())
}

/// Enregistre un site (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormReglages>,
) -> laravel::Result<Redirect> {
    exiger_reglages(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let r = match form.definition() {
        Ok(d) => site_web::definir(&registre, &d, form.version, &auteur).await,
        Err(e) => Err(e),
    };
    conclure(
        r.map(|_| "Réglages du site enregistrés."),
        format!("/site/reglages?site={}", form.site),
    )
}

/// Textes obligatoires.
#[laravel::input]
#[validate(authenticated)]
pub struct FormTextes {
    /// Site.
    #[validate(required, max_length(16))]
    site: String,
    /// Version affichée (0 : jamais saisis).
    version: u32,
    /// Mentions légales.
    #[validate(required, max_length(100_000))]
    mentions_legales: String,
    /// Conditions de vente.
    #[validate(required, max_length(100_000))]
    conditions_vente: String,
    /// Allergènes.
    #[validate(required, max_length(100_000))]
    information_allergenes: String,
}

/// Enregistre les textes obligatoires (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir_textes(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormTextes>,
) -> laravel::Result<Redirect> {
    exiger_reglages(&registre, &service, &session, &compte)?;
    let auteur = auteur_session(&session, &compte)?;
    let textes = TextesSite {
        mentions_legales: form.mentions_legales.clone(),
        conditions_vente: form.conditions_vente.clone(),
        information_allergenes: form.information_allergenes.clone(),
    };
    let r = site_web::definir_textes(&registre, &form.site, &textes, form.version, &auteur).await;
    conclure(
        r.map(|_| "Textes du site enregistrés."),
        format!("/site/reglages?site={}", form.site),
    )
}
