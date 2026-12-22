// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue au back-office (F-CAT) : articles et leurs versions, prix datés par
//! liste, promotions (prix de référence 30 jours calculé en Rust, LEG-CAT-11), aperçu du jeu
//! avant publication et **double validation** des paramètres fiscaux (proposition par un
//! gestionnaire, validation par un autre : REF § 1.5, CAT § 8.2).
//!
//! Chaque formulaire produit de **nouvelles versions** (ajout seul, LEG-INALT-01) écrites par
//! `DepotPg::importer_catalogue` avec leur JET (`PARAM_MODIFIE` ou `PARAM_FISCAL_MODIFIE`,
//! TECH-JET-01) ; jamais par l'ORM. Toute écriture exige le rôle de gestionnaire et, selon la
//! politique, le second facteur vérifié (D-REF-06).

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tilo_referentiel::edition::{date_de, derniere_version};
use tilo_referentiel::modele::{Contenu, Domaine};

use crate::http::handlers::exiger_droit;
use crate::http::handlers::imports_catalogue::exiger_gestionnaire;
use crate::models::{Compte, Droit, Proposition};
use crate::services::auteur::auteur_session;
use crate::services::catalogue::{self, FicheArticle};
use crate::services::edition::{
    self, DonneesArticle, DonneesListe, DonneesPrix, DonneesPromotion, DonneesTaux,
};
use crate::services::format;
use crate::services::politique_fiscale::{self, PolitiqueValidation};
use crate::services::programmation::en_vigueur;
use crate::services::registre::{Registre, maintenant};
use crate::services::second_facteur::SecondFacteur;

/// Contrôles communs à toute écriture : rôle, second facteur, chaîne serveur.
fn exiger_ecriture(
    registre: &Registre,
    service: &SecondFacteur,
    session: &Session,
    compte: &Compte,
) -> laravel::Result<()> {
    exiger_gestionnaire(compte)?;
    service.exiger(session, compte)?;
    registre.serveur()?;
    Ok(())
}

fn vide(o: Option<String>) -> Option<String> {
    o.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn ms_saisi(o: Option<&str>, defaut: Option<i64>) -> Result<Option<i64>, edition::ErreurSaisie> {
    match o.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(defaut),
        Some(t) => edition::instant(Some(t), 0).map(Some),
    }
}

// ---------------------------------------------------------------------------------------------
// Articles
// ---------------------------------------------------------------------------------------------

/// Formulaire d'article (création ou nouvelle version).
#[laravel::input]
#[validate(authenticated)]
pub struct FormArticle {
    /// Code (figé après création).
    #[validate(required, max_length(64))]
    code: String,
    /// Libellé.
    #[validate(required, max_length(200))]
    libelle: String,
    /// Libellé du ticket.
    #[validate(max_length(40))]
    libelle_ticket: Option<String>,
    /// Catégorie.
    #[validate(required, max_length(64))]
    categorie: String,
    /// Classe fiscale.
    #[validate(required, max_length(64))]
    classe_fiscale: String,
    /// Nature.
    #[validate(required, max_length(32))]
    nature: String,
    /// Nature d'opération.
    #[validate(required, max_length(32))]
    nature_operation: String,
    /// Unité.
    #[validate(required, max_length(32))]
    unite: String,
    /// Mode de quantité.
    #[validate(required, max_length(32))]
    mode_quantite: String,
    /// Prix libre.
    prix_libre: Option<bool>,
    /// Actif.
    actif: Option<bool>,
    /// Codes-barres.
    codes_barres: Option<Vec<String>>,
    /// Établissements de la portée (D-CAT-31) ; vide : tous.
    etablissements: Option<Vec<String>>,
    /// Date d'effet.
    #[validate(max_length(10))]
    effet: Option<String>,
    /// Version affichée : seuls les champs qui en diffèrent sont modifiés.
    version: Option<u32>,
    /// Dernière version inscrite à l'affichage : la saisie est refusée si une autre a suivi.
    derniere: Option<u32>,
    /// Liste du prix initial (création).
    #[validate(max_length(64))]
    liste: Option<String>,
    /// Prix initial (création), en euros.
    #[validate(max_length(20))]
    prix: Option<String>,
}

impl FormArticle {
    fn donnees(&self) -> DonneesArticle {
        DonneesArticle {
            code: self.code.clone(),
            libelle: self.libelle.clone(),
            libelle_ticket: self.libelle_ticket.clone(),
            categorie: self.categorie.clone(),
            classe_fiscale: self.classe_fiscale.clone(),
            nature: self.nature.clone(),
            nature_operation: self.nature_operation.clone(),
            unite: self.unite.clone(),
            mode_quantite: self.mode_quantite.clone(),
            prix_libre: self.prix_libre.unwrap_or(false),
            actif: self.actif.unwrap_or(true),
            codes_barres: self.codes_barres.clone().unwrap_or_default(),
            // Le formulaire envoie toujours la portée complète (vide : tous).
            etablissements: Some(self.etablissements.clone().unwrap_or_default()),
            effet: self.effet.clone(),
            lue: self.version,
        }
    }
}

/// Formulaire de création d'article.
pub async fn nouveau(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let article: Option<serde_json::Value> = None;
    let prix: Vec<catalogue::VuePeriode> = Vec::new();
    let historique: Vec<catalogue::VueVersion> = Vec::new();
    let programmes: Vec<catalogue::VueProgramme> = Vec::new();
    Ok(inertia::render(
        "Catalogue/Article",
        props! { references, article, programmes, prix, historique },
    ))
}

/// Jour dont on veut voir l'article (défaut : aujourd'hui).
#[laravel::query]
pub struct JourArticle {
    /// Jour (`AAAA-MM-JJ`).
    au: Option<String>,
}

/// Fiche d'un article : version en vigueur, changements programmés, prix, historique.
pub async fn afficher(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Query(q): Query<JourArticle>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let aujourd_hui = date_de(maintenant()?.ms_unix())
        .map_err(edition::ErreurSaisie::from)?
        .en_texte();
    let jour =
        q.au.filter(|j| tilo_referentiel::modele::date(j).is_ok())
            .map_or_else(|| aujourd_hui.clone(), |j| j.max(aujourd_hui.clone()));
    let Some(fiche) = catalogue::fiche_article(&versions, &references, &id, &jour) else {
        return Err(laravel::abort(404));
    };
    let FicheArticle {
        article,
        programmes,
        prix,
        historique,
    } = fiche;
    Ok(inertia::render(
        "Catalogue/Article",
        props! {
            references,
            article,
            programmes,
            prix,
            historique,
            jour => (jour != aujourd_hui).then_some(jour),
        },
    ))
}

/// Crée un article (version 1), avec son prix initial facultatif.
pub async fn creer(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormArticle>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let article = match edition::version_article(&versions, None, &form.donnees(), maintenant_ms) {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    let Some(id) = article.first().map(|v| v.version.id.clone()) else {
        invalid!(formulaire => "article non créé".to_owned());
    };
    let mut nouvelles = article;
    if let (Some(liste), Some(prix)) = (vide(form.liste.clone()), vide(form.prix.clone())) {
        let montant = match edition::centimes(&prix) {
            Ok(m) => m,
            Err(e) => invalid!(prix => e.0),
        };
        let mut avec = versions.clone();
        avec.extend(nouvelles.iter().cloned());
        let donnees = DonneesPrix {
            liste,
            montant,
            palier_milli: 0,
            debut_ms: maintenant_ms,
            fin_ms: None,
        };
        match edition::version_prix(&avec, &id, &donnees, maintenant_ms) {
            Ok(v) => nouvelles.extend(v),
            Err(e) => invalid!(prix => e.0),
        }
    }
    match catalogue::ecrire(&registre, &nouvelles, &auteur_session(&session, &compte)?).await? {
        Ok(_) => {
            inertia::flash("succes", "Article créé (à publier).")?;
            Ok(Redirect::to(format!("/catalogue/articles/{id}")))
        }
        Err(motif) => invalid!(formulaire => motif),
    }
}

/// Nouvelle version d'un article.
pub async fn modifier(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormArticle>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let derniere = derniere_version(&versions, Domaine::Article, &id).map(|v| v.version.version);
    if form.derniere.is_some() && form.derniere != derniere {
        invalid!(formulaire => format!("Article {}", catalogue::MODIFIE_ENTRE_TEMPS));
    }
    let nouvelles =
        match edition::version_article(&versions, Some(&id), &form.donnees(), maintenant_ms) {
            Ok(v) => v,
            Err(e) => invalid!(formulaire => e.0),
        };
    match catalogue::ecrire(&registre, &nouvelles, &auteur_session(&session, &compte)?).await? {
        Ok(_) => {
            inertia::flash(
                "succes",
                if nouvelles.len() > 1 {
                    "Article modifié (à publier). Les changements programmés sont conservés."
                } else {
                    "Article modifié (à publier)."
                },
            )?;
            Ok(Redirect::to(format!("/catalogue/articles/{id}")))
        }
        Err(motif) => invalid!(formulaire => motif),
    }
}

/// Changement de prix.
#[laravel::input]
#[validate(authenticated)]
pub struct FormPrix {
    /// Liste de prix.
    #[validate(required, max_length(64))]
    liste: String,
    /// Prix en euros.
    #[validate(required, max_length(20))]
    montant: String,
    /// Palier de quantité.
    #[validate(max_length(20))]
    palier: Option<String>,
    /// Début (RFC 3339 ; défaut : maintenant).
    #[validate(max_length(40))]
    debut: Option<String>,
    /// Fin exclue.
    #[validate(max_length(40))]
    fin: Option<String>,
}

/// Nouvelle version de la série de prix (liste, article), non rétroactive (I-CAT-06).
pub async fn changer_prix(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormPrix>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let donnees = (|| {
        Ok::<_, edition::ErreurSaisie>(DonneesPrix {
            liste: form.liste.clone(),
            montant: edition::centimes(&form.montant)?,
            palier_milli: match vide(form.palier.clone()) {
                Some(p) => edition::milliemes(&p)?,
                None => 0,
            },
            debut_ms: ms_saisi(form.debut.as_deref(), Some(maintenant_ms))?
                .unwrap_or(maintenant_ms),
            fin_ms: ms_saisi(form.fin.as_deref(), None)?,
        })
    })();
    let donnees = match donnees {
        Ok(d) => d,
        Err(e) => invalid!(montant => e.0),
    };
    let nouvelles = match edition::version_prix(&versions, &id, &donnees, maintenant_ms) {
        Ok(v) => v,
        Err(e) => invalid!(montant => e.0),
    };
    match catalogue::ecrire(&registre, &nouvelles, &auteur_session(&session, &compte)?).await? {
        Ok(_) => {
            inertia::flash("succes", "Prix enregistré (à publier).")?;
            Ok(Redirect::to(format!("/catalogue/articles/{id}")))
        }
        Err(motif) => invalid!(montant => motif),
    }
}

// ---------------------------------------------------------------------------------------------
// Listes de prix
// ---------------------------------------------------------------------------------------------

/// Listes de prix et création de celle du site.
pub async fn listes(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let etablissements = registre.etablissements().await?;
    Ok(inertia::render(
        "Catalogue/Listes",
        props! { listes => references.listes, etablissements },
    ))
}

/// Liste de prix de la vente en ligne.
#[laravel::input]
#[validate(authenticated)]
pub struct FormListe {
    /// `WEB` ou `WEB-<site>`.
    #[validate(required, max_length(20))]
    code: String,
    /// Libellé.
    #[validate(required, max_length(80))]
    libelle: String,
    /// Établissements visés (vide : tous, pour `WEB` seulement).
    etablissements: Option<Vec<String>>,
}

/// Crée la liste de prix du site (type `CANAL`, TTC, F-WEB-01) ; ses prix se saisissent ensuite
/// article par article, et s'appliquent après publication.
pub async fn creer_liste(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormListe>,
) -> laravel::Result<Redirect> {
    exiger_droit(&compte, Droit::PrixGerer)?;
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let etablissements = form.etablissements.clone().unwrap_or_default();
    let connus = registre.etablissements().await?;
    if let Some(inconnu) = etablissements.iter().find(|e| !connus.contains(e)) {
        invalid!(formulaire => format!("établissement {inconnu} inconnu"));
    }
    let versions = registre.depot().versions_catalogue_completes().await?;
    let donnees = DonneesListe {
        code: form.code.clone(),
        libelle: form.libelle.clone(),
        type_liste: "CANAL".to_owned(),
        base_prix: "TTC".to_owned(),
        priorite: 10,
        etablissements,
        devise: "EUR".to_owned(),
    };
    let version = match edition::version_liste(&versions, &donnees, maintenant()?.ms_unix()) {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    let auteur = auteur_session(&session, &compte)?;
    match catalogue::ecrire(&registre, &[version], &auteur).await? {
        Ok(_) => {
            inertia::flash("succes", "Liste de prix créée (à publier).")?;
            Ok(Redirect::to("/catalogue/listes"))
        }
        Err(motif) => invalid!(formulaire => motif),
    }
}

// ---------------------------------------------------------------------------------------------
// Promotions
// ---------------------------------------------------------------------------------------------

/// Liste des promotions et formulaire.
pub async fn promotions(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let promotions = catalogue::promotions(&versions, &references, maintenant()?.ms_unix())?;
    Ok(inertia::render(
        "Catalogue/Promotions",
        props! { references, promotions },
    ))
}

/// Formulaire de promotion.
#[laravel::input]
#[validate(authenticated)]
pub struct FormPromotion {
    /// Code.
    #[validate(required, max_length(64))]
    code: String,
    /// Libellé imprimé.
    #[validate(required, max_length(100))]
    libelle: String,
    /// `PRIX_FIXE`, `REMISE_POURCENT` ou `REMISE_MONTANT`.
    #[validate(required, max_length(20))]
    type_valeur: String,
    /// Valeur (euros ou pourcentage).
    #[validate(required, max_length(20))]
    valeur: String,
    /// Début (RFC 3339 ; défaut : maintenant).
    #[validate(max_length(40))]
    debut: Option<String>,
    /// Fin exclue.
    #[validate(max_length(40))]
    fin: Option<String>,
    /// Établissements (vide : partout).
    etablissements: Option<Vec<String>>,
    /// Articles ciblés.
    articles: Option<Vec<String>>,
    /// Quantité minimale.
    #[validate(max_length(20))]
    quantite_min: Option<String>,
    /// Cumulable.
    cumulable: Option<bool>,
    /// Priorité.
    priorite: Option<i32>,
    /// Annonce de réduction (prix barré).
    annonce_reduction: Option<bool>,
    /// Version affichée (correction).
    version: Option<u32>,
}

impl FormPromotion {
    fn donnees(&self, maintenant_ms: i64) -> Result<DonneesPromotion, edition::ErreurSaisie> {
        Ok(DonneesPromotion {
            code: self.code.clone(),
            libelle: self.libelle.clone(),
            valeur: edition::valeur_promotion(&self.type_valeur, &self.valeur)?,
            debut_ms: ms_saisi(self.debut.as_deref(), Some(maintenant_ms))?
                .unwrap_or(maintenant_ms),
            fin_ms: ms_saisi(self.fin.as_deref(), None)?,
            etablissements: self.etablissements.clone().unwrap_or_default(),
            articles: self.articles.clone().unwrap_or_default(),
            quantite_min_milli: match vide(self.quantite_min.clone()) {
                Some(q) => edition::milliemes(&q)?,
                None => 0,
            },
            cumulable: self.cumulable.unwrap_or(false),
            priorite: self.priorite.unwrap_or(0),
            annonce_reduction: self.annonce_reduction.unwrap_or(false),
        })
    }
}

/// Écrit la version d'une promotion et revient à la liste.
async fn ecrire_promotion(
    registre: &Registre,
    session: &Session,
    compte: &Compte,
    version: Result<tilo_referentiel::VersionScellee, edition::ErreurSaisie>,
    succes: &str,
) -> laravel::Result<Redirect> {
    let version = match version {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    let auteur = auteur_session(session, compte)?;
    match catalogue::ecrire(registre, &[version], &auteur).await? {
        Ok(_) => {
            inertia::flash("succes", succes)?;
            Ok(Redirect::to("/catalogue/promotions"))
        }
        Err(motif) => invalid!(formulaire => motif),
    }
}

/// Crée une promotion ; avec annonce de réduction, le prix de référence de chaque article est
/// calculé et figé (plus bas prix pratiqué pendant les 30 jours précédents, LEG-CAT-11).
pub async fn creer_promotion(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormPromotion>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let etab = registre.etablissement();
    let version = form
        .donnees(maintenant_ms)
        .and_then(|d| edition::version_promotion(&versions, &d, etab.as_deref(), maintenant_ms));
    let succes = "Promotion créée (à publier).";
    ecrire_promotion(&registre, &session, &compte, version, succes).await
}

/// Refuse une action sur une promotion modifiée depuis l'affichage.
fn promotion_inchangee(
    versions: &[tilo_referentiel::VersionScellee],
    id: &str,
    lue: Option<u32>,
) -> Result<(), edition::ErreurSaisie> {
    let courante = derniere_version(versions, Domaine::ReglePrix, id).map(|v| v.version.version);
    if lue.is_some() && lue != courante {
        return Err(edition::ErreurSaisie(format!(
            "Promotion {}",
            catalogue::MODIFIE_ENTRE_TEMPS
        )));
    }
    Ok(())
}

/// Corrige une promotion par une nouvelle version (ajout seul, LEG-INALT-01).
pub async fn corriger_promotion(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormPromotion>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let etab = registre.etablissement();
    let version = promotion_inchangee(&versions, &id, form.version)
        .and_then(|()| form.donnees(maintenant_ms))
        .and_then(|d| {
            edition::correction_promotion(&versions, &id, &d, etab.as_deref(), maintenant_ms)
        });
    let succes = "Promotion corrigée (à publier).";
    ecrire_promotion(&registre, &session, &compte, version, succes).await
}

/// Arrêt d'une promotion.
#[laravel::input]
#[validate(authenticated)]
pub struct FormArret {
    /// Version affichée.
    #[validate(required)]
    version: u32,
}

/// Arrête une promotion en cours, ou annule une promotion à venir, par une nouvelle version. Les
/// postes l'appliquent après publication.
pub async fn arreter_promotion(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
    Valid(form): Valid<FormArret>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let version = promotion_inchangee(&versions, &id, Some(form.version))
        .and_then(|()| edition::arret_promotion(&versions, &id, maintenant_ms));
    let succes = "Promotion arrêtée. Publiez le catalogue pour l'arrêter aux postes.";
    ecrire_promotion(&registre, &session, &compte, version, succes).await
}

// ---------------------------------------------------------------------------------------------
// Aperçu
// ---------------------------------------------------------------------------------------------

/// Aperçu du jeu que publierait la publication (lecture seule).
pub async fn apercu(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let Some(etab) = registre.etablissement() else {
        inertia::flash(
            "erreur",
            "Chaîne serveur non configurée : aperçu impossible.",
        )?;
        return Ok(inertia::render(
            "Catalogue/Apercu",
            props! { apercu => None::<()> },
        ));
    };
    let versions = registre.depot().versions_catalogue_completes().await?;
    let a = registre
        .depot()
        .apercu_catalogue(&etab, "POSTE", maintenant()?)
        .await?;
    let apercu = catalogue::apercu(&versions, &a, &etab);
    Ok(inertia::render("Catalogue/Apercu", props! { apercu }))
}

// ---------------------------------------------------------------------------------------------
// Propositions (double validation des paramètres fiscaux)
// ---------------------------------------------------------------------------------------------

/// Propositions et formulaires de classe fiscale et de taux.
pub async fn propositions(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let (lots, journal) = catalogue::lots(&registre, compte.id).await?;
    let tracee = politique_fiscale::derniere_tracee(&registre)
        .await
        .ok()
        .flatten();
    let code = tracee
        .as_ref()
        .map_or("HUMAIN", |t| t.politique.as_str())
        .to_owned();
    let explication = if code == PolitiqueValidation::AgentMandate.code() {
        PolitiqueValidation::AgentMandate.explication()
    } else {
        PolitiqueValidation::Humain.explication()
    };
    let politique = serde_json::json!({
        "code": code,
        "explication": explication,
        "variable": politique_fiscale::VAR_POLITIQUE,
        "trace": tracee,
    });
    let aujourd_hui = date_de(maintenant()?.ms_unix())
        .map_err(edition::ErreurSaisie::from)?
        .en_texte();
    let classes: Vec<serde_json::Value> = versions
        .iter()
        .filter_map(|v| match &v.version.contenu {
            Contenu::ClasseFiscale(c) => Some((v, c)),
            _ => None,
        })
        .filter(|(v, _)| {
            derniere_version(&versions, Domaine::ClasseFiscale, &v.version.id)
                .is_some_and(|d| d.version.version == v.version.version)
        })
        .filter_map(|(v, c)| {
            let id = &v.version.id;
            let (courante, futures) =
                en_vigueur(&versions, Domaine::ClasseFiscale, id, &aujourd_hui)?;
            let actif = |v: &tilo_referentiel::VersionScellee| {
                matches!(&v.version.contenu, Contenu::ClasseFiscale(c) if c.actif)
            };
            let programmes: Vec<_> = futures
                .iter()
                .map(|f| (f.depuis.clone(), actif(f.version)))
                .collect();
            Some(serde_json::json!({
                "id": id,
                "code": c.code,
                "actif": actif(courante),
                "version": courante.version.version,
                "programmes": programmes,
            }))
        })
        .collect();
    let taux: Vec<serde_json::Value> = versions
        .iter()
        .filter_map(|v| match &v.version.contenu {
            Contenu::TauxTva(t) => Some((v, t)),
            _ => None,
        })
        .filter(|(v, _)| {
            derniere_version(&versions, Domaine::TauxTva, &v.version.id)
                .is_some_and(|d| d.version.version == v.version.version)
        })
        .map(|(v, t)| {
            serde_json::json!({
                "libelle": edition::libelle(&versions, &v.version),
                "periodes": t.periodes.iter().map(|p| serde_json::json!({
                    "debut": p.debut,
                    "fin": p.fin,
                    "taux": format::taux(u32::from(p.taux_bp)),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(inertia::render(
        "Catalogue/Propositions",
        props! { references, politique, lots, journal, classes, taux },
    ))
}

/// Proposition de classe fiscale.
#[laravel::input]
#[validate(authenticated)]
pub struct FormClasse {
    /// Classe existante (nouvelle version) ou vide (création).
    #[validate(max_length(64))]
    id: Option<String>,
    /// Code.
    #[validate(required, max_length(64))]
    code: String,
    /// Active.
    actif: Option<bool>,
    /// Date d'effet.
    #[validate(max_length(10))]
    effet: Option<String>,
}

/// Propose une classe fiscale (écrite seulement après validation par un autre compte).
pub async fn proposer_classe(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormClasse>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let v = match edition::version_classe(
        &versions,
        form.id.as_deref(),
        &form.code,
        form.actif.unwrap_or(true),
        form.effet.as_deref(),
        maintenant()?.ms_unix(),
    ) {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    match catalogue::proposer(
        compte.id,
        &compte.identifiant,
        "CLASSE_FISCALE",
        None,
        &v,
        &versions,
    )
    .await?
    {
        Ok(_) => {
            inertia::flash(
                "succes",
                "Proposition enregistrée : un autre gestionnaire doit la valider.",
            )?;
            Ok(Redirect::to("/catalogue/propositions"))
        }
        Err(m) => invalid!(formulaire => m),
    }
}

/// Proposition de taux.
#[laravel::input]
#[validate(authenticated)]
pub struct FormTaux {
    /// Code de taux.
    #[validate(required, max_length(32))]
    code_taux: String,
    /// Territoire.
    #[validate(required, max_length(32))]
    territoire: String,
    /// Début (`AAAA-MM-JJ`).
    #[validate(required, max_length(10))]
    debut: String,
    /// Fin exclue.
    #[validate(max_length(10))]
    fin: Option<String>,
    /// Taux en pourcentage.
    #[validate(required, max_length(10))]
    taux: String,
    /// Catégorie UNTDID.
    #[validate(required, max_length(4))]
    categorie: String,
    /// VATEX.
    #[validate(max_length(40))]
    vatex: Option<String>,
    /// Mention.
    #[validate(max_length(200))]
    mention: Option<String>,
}

/// Propose un changement de taux (non rétroactif, double validation).
pub async fn proposer_taux(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormTaux>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let taux_bp = match edition::points_de_base(&form.taux) {
        Ok(t) => t,
        Err(e) => invalid!(taux => e.0),
    };
    let donnees = DonneesTaux {
        code_taux: form.code_taux.clone(),
        territoire: form.territoire.clone(),
        debut: form.debut.clone(),
        fin: form.fin.clone(),
        taux_bp,
        categorie: form.categorie.clone(),
        vatex: form.vatex.clone(),
        mention: form.mention.clone(),
    };
    let v = match edition::version_taux(&versions, &donnees, maintenant()?.ms_unix()) {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    match catalogue::proposer(
        compte.id,
        &compte.identifiant,
        "TAUX_TVA",
        None,
        &v,
        &versions,
    )
    .await?
    {
        Ok(_) => {
            inertia::flash(
                "succes",
                "Proposition enregistrée : un autre gestionnaire doit la valider.",
            )?;
            Ok(Redirect::to("/catalogue/propositions"))
        }
        Err(m) => invalid!(formulaire => m),
    }
}

/// Valide un lot (en une écriture) au nom du compte connecté, après second facteur : versions
/// en ajout seul, JET `PARAM_FISCAL_MODIFIE` avec deux validateurs (l'auteur puis ce compte,
/// REF § 1.5), une décision par proposition.
async fn valider_ids(
    registre: &Registre,
    session: &Session,
    compte: &Compte,
    ids: &[u64],
) -> laravel::Result<Redirect> {
    let propositions = match catalogue::en_attente(registre, ids).await? {
        Ok(p) => p,
        Err(m) => {
            inertia::flash("erreur", m)?;
            return Ok(Redirect::to("/catalogue/propositions"));
        }
    };
    let decideur = catalogue::Decideur::Humain {
        compte_id: compte.id,
        identifiant: compte.identifiant.clone(),
    };
    let auteur = auteur_session(session, compte)?;
    match catalogue::valider_lot(registre, &propositions, &decideur, &auteur).await? {
        Ok(bilan) => inertia::flash(
            "succes",
            format!(
                "Accepté : {} version(s) inscrite(s), {} déjà présente(s) (à publier).",
                bilan.inserees, bilan.deja_presentes
            ),
        )?,
        Err(motif) => inertia::flash("erreur", format!("Écriture refusée : {motif}"))?,
    }
    Ok(Redirect::to("/catalogue/propositions"))
}

/// Valide une seule proposition (lot d'une proposition).
pub async fn valider(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    proposition: Proposition,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    valider_ids(&registre, &session, &compte, &[proposition.id]).await
}

/// Refus d'une proposition.
#[laravel::input]
#[validate(authenticated)]
pub struct FormRefus {
    /// Motif.
    #[validate(required, max_length(500))]
    motif: String,
}

/// Refuse une proposition (décision inscrite, rien n'est écrit au registre fiscal).
pub async fn refuser(
    registre: Inject<Registre>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    proposition: Proposition,
    Valid(form): Valid<FormRefus>,
) -> laravel::Result<Redirect> {
    exiger_gestionnaire(&compte)?;
    refuser_ids(&registre, &session, &compte, &[proposition.id], &form.motif).await
}

async fn refuser_ids(
    registre: &Registre,
    session: &Session,
    compte: &Compte,
    ids: &[u64],
    motif: &str,
) -> laravel::Result<Redirect> {
    let propositions = match catalogue::en_attente(registre, ids).await? {
        Ok(p) => p,
        Err(m) => {
            inertia::flash("erreur", m)?;
            return Ok(Redirect::to("/catalogue/propositions"));
        }
    };
    let auteur = auteur_session(session, compte)?;
    match catalogue::refuser_lot(
        registre,
        &propositions,
        &auteur,
        compte.id,
        &compte.identifiant,
        motif,
    )
    .await?
    {
        Ok(()) => inertia::flash("succes", "Refusé : le catalogue n'a pas changé.")?,
        Err(m) => inertia::flash("erreur", m)?,
    }
    Ok(Redirect::to("/catalogue/propositions"))
}

/// Décision sur un lot (une seule décision pour toute l'opération, D-MCP-02).
#[laravel::input]
#[validate(authenticated)]
pub struct FormLot {
    /// Propositions du lot.
    #[validate(required)]
    ids: Vec<u64>,
}

/// Accepte un lot entier en une décision (second facteur, double validation).
pub async fn accepter_lot(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormLot>,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    valider_ids(&registre, &session, &compte, &form.ids).await
}

/// Refus d'un lot.
#[laravel::input]
#[validate(authenticated)]
pub struct FormRefusLot {
    /// Propositions du lot.
    #[validate(required)]
    ids: Vec<u64>,
    /// Motif.
    #[validate(required, max_length(500))]
    motif: String,
}

/// Refuse un lot entier en une décision (rien n'est écrit au registre fiscal).
pub async fn refuser_lot(
    registre: Inject<Registre>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    Valid(form): Valid<FormRefusLot>,
) -> laravel::Result<Redirect> {
    exiger_gestionnaire(&compte)?;
    refuser_ids(&registre, &session, &compte, &form.ids, &form.motif).await
}
