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
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::edition::derniere_version;
use tilo_referentiel::modele::{Contenu, Domaine, ValeurPromotion};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::catalogue::BilanImport;

use crate::http::handlers::imports_catalogue::exiger_gestionnaire;
use crate::models::{Compte, DecisionProposition, Proposition};
use crate::services::edition::{self, DonneesArticle, DonneesPrix, DonneesPromotion, DonneesTaux};
use crate::services::format;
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

/// Écrit des versions par le service commun ; `Err(motif)` pour un refus du référentiel.
async fn ecrire(
    registre: &Registre,
    versions: &[VersionScellee],
    auteur: &str,
    validateurs: &[String],
) -> laravel::Result<Result<BilanImport, String>> {
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    match registre
        .depot()
        .importer_catalogue(serveur, versions, auteur, validateurs, maintenant()?)
        .await
    {
        Ok(b) => Ok(Ok(b)),
        Err(ErreurDepot::Referentiel(motif)) => Ok(Err(motif)),
        Err(e) => Err(e.into()),
    }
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
    /// Date d'effet.
    #[validate(max_length(10))]
    effet: Option<String>,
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
            effet: self.effet.clone(),
        }
    }
}

/// Période de prix affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VuePeriode {
    /// Liste.
    pub liste: String,
    /// Palier.
    pub palier: String,
    /// Début.
    pub debut: String,
    /// Fin exclue.
    pub fin: Option<String>,
    /// Montant formaté.
    pub montant: String,
}

/// Version historique.
#[derive(Clone, Debug, Serialize)]
pub struct VueVersion {
    /// Numéro.
    pub version: u32,
    /// Valide depuis.
    pub valide_depuis: String,
    /// Effet.
    pub effet: String,
    /// Empreinte (début).
    pub empreinte: String,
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
    let prix: Vec<VuePeriode> = Vec::new();
    let historique: Vec<VueVersion> = Vec::new();
    Ok(inertia::render(
        "Catalogue/Article",
        props! { references, article, prix, historique },
    ))
}

/// Fiche d'un article (dernière version, prix, historique des versions).
pub async fn afficher(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params(id): Params<String>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let Some(derniere) = derniere_version(&versions, Domaine::Article, &id) else {
        return Err(laravel::abort(404));
    };
    let mut article = serde_json::to_value(&derniere.version.contenu)
        .map_err(|_| laravel::abort(500))?
        .get("article")
        .cloned()
        .unwrap_or_default();
    if let Some(objet) = article.as_object_mut() {
        objet.insert("id".to_owned(), serde_json::json!(id));
        objet.insert(
            "version".to_owned(),
            serde_json::json!(derniere.version.version),
        );
        objet.insert(
            "effet".to_owned(),
            serde_json::json!(derniere.version.effet),
        );
    }
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let nom_liste = |l: &str| {
        references
            .listes
            .iter()
            .find(|c| c.valeur == l)
            .map_or_else(|| l.to_owned(), |c| c.libelle.clone())
    };
    let mut prix = Vec::new();
    let mut series: Vec<&VersionScellee> = versions
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.article == id))
        .collect();
    series.sort_by_key(|v| (v.version.id.clone(), core::cmp::Reverse(v.version.version)));
    series.dedup_by(|a, b| a.version.id == b.version.id);
    for s in series {
        if let Contenu::Prix(p) = &s.version.contenu {
            for periode in &p.periodes {
                prix.push(VuePeriode {
                    liste: nom_liste(&p.liste),
                    palier: format::quantite(periode.palier_milli),
                    debut: periode.debut.clone(),
                    fin: periode.fin.clone(),
                    montant: format::montant(periode.montant),
                });
            }
        }
    }
    let mut historique: Vec<VueVersion> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::Article && v.version.id == id)
        .map(|v| VueVersion {
            version: v.version.version,
            valide_depuis: v.version.valide_depuis.clone(),
            effet: v.version.effet.clone(),
            empreinte: v.hash.en_hex().chars().take(16).collect(),
        })
        .collect();
    historique.sort_by_key(|v| core::cmp::Reverse(v.version));
    Ok(inertia::render(
        "Catalogue/Article",
        props! { references, article, prix, historique },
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
    let id = article.version.id.clone();
    let mut nouvelles = vec![article];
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
            Ok(v) => nouvelles.push(v),
            Err(e) => invalid!(prix => e.0),
        }
    }
    match ecrire(&registre, &nouvelles, &compte.identifiant, &[]).await? {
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
    let version =
        match edition::version_article(&versions, Some(&id), &form.donnees(), maintenant_ms) {
            Ok(v) => v,
            Err(e) => invalid!(formulaire => e.0),
        };
    match ecrire(&registre, &[version], &compte.identifiant, &[]).await? {
        Ok(_) => {
            inertia::flash(
                "succes",
                "Nouvelle version de l'article enregistrée (à publier).",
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
    let version = match edition::version_prix(&versions, &id, &donnees, maintenant_ms) {
        Ok(v) => v,
        Err(e) => invalid!(montant => e.0),
    };
    match ecrire(&registre, &[version], &compte.identifiant, &[]).await? {
        Ok(_) => {
            inertia::flash("succes", "Prix enregistré (à publier).")?;
            Ok(Redirect::to(format!("/catalogue/articles/{id}")))
        }
        Err(motif) => invalid!(montant => motif),
    }
}

// ---------------------------------------------------------------------------------------------
// Promotions
// ---------------------------------------------------------------------------------------------

/// Promotion affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VuePromotion {
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Valeur lisible.
    pub valeur: String,
    /// Début.
    pub debut: String,
    /// Fin.
    pub fin: Option<String>,
    /// Établissements.
    pub etablissements: Vec<String>,
    /// Annonce de réduction.
    pub annonce_reduction: bool,
    /// Prix de référence (article, montant formaté).
    pub prix_reference: Vec<(String, String)>,
}

/// Liste des promotions et formulaire.
pub async fn promotions(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let nom_article = |a: &str| {
        references
            .articles
            .iter()
            .find(|c| c.valeur == a)
            .map_or_else(|| a.to_owned(), |c| c.libelle.clone())
    };
    let promotions: Vec<VuePromotion> = versions
        .iter()
        .filter_map(|v| match &v.version.contenu {
            Contenu::ReglePrix(r) => Some(VuePromotion {
                code: r.code.clone(),
                libelle: r.libelle.clone(),
                valeur: match &r.valeur {
                    ValeurPromotion::PrixFixe(m) => format!("prix fixe {}", format::montant(*m)),
                    ValeurPromotion::RemisePourcent(bp) => {
                        format!("remise {} %", format::taux(u32::from(*bp)))
                    }
                    ValeurPromotion::RemiseMontant(m) => {
                        format!("remise {}", format::montant(*m))
                    }
                },
                debut: r.debut.clone(),
                fin: r.fin.clone(),
                etablissements: r.etablissements.clone(),
                annonce_reduction: r.annonce_reduction,
                prix_reference: r
                    .prix_reference
                    .iter()
                    .map(|p| (nom_article(&p.article), format::montant(p.montant)))
                    .collect(),
            }),
            _ => None,
        })
        .collect();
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
    let donnees = (|| {
        let valeur = match form.type_valeur.as_str() {
            "PRIX_FIXE" => ValeurPromotion::PrixFixe(edition::centimes(&form.valeur)?),
            "REMISE_POURCENT" => {
                ValeurPromotion::RemisePourcent(edition::points_de_base(&form.valeur)?)
            }
            "REMISE_MONTANT" => ValeurPromotion::RemiseMontant(edition::centimes(&form.valeur)?),
            _ => return Err(edition::ErreurSaisie("type de valeur inconnu".to_owned())),
        };
        Ok(DonneesPromotion {
            code: form.code.clone(),
            libelle: form.libelle.clone(),
            valeur,
            debut_ms: ms_saisi(form.debut.as_deref(), Some(maintenant_ms))?
                .unwrap_or(maintenant_ms),
            fin_ms: ms_saisi(form.fin.as_deref(), None)?,
            etablissements: form.etablissements.clone().unwrap_or_default(),
            articles: form.articles.clone().unwrap_or_default(),
            quantite_min_milli: match vide(form.quantite_min.clone()) {
                Some(q) => edition::milliemes(&q)?,
                None => 0,
            },
            cumulable: form.cumulable.unwrap_or(false),
            priorite: form.priorite.unwrap_or(0),
            annonce_reduction: form.annonce_reduction.unwrap_or(false),
        })
    })();
    let donnees = match donnees {
        Ok(d) => d,
        Err(e) => invalid!(formulaire => e.0),
    };
    let version = match edition::version_promotion(
        &versions,
        &donnees,
        registre.etablissement().as_deref(),
        maintenant_ms,
    ) {
        Ok(v) => v,
        Err(e) => invalid!(formulaire => e.0),
    };
    match ecrire(&registre, &[version], &compte.identifiant, &[]).await? {
        Ok(_) => {
            inertia::flash("succes", "Promotion créée (à publier).")?;
            Ok(Redirect::to("/catalogue/promotions"))
        }
        Err(motif) => invalid!(formulaire => motif),
    }
}

// ---------------------------------------------------------------------------------------------
// Aperçu
// ---------------------------------------------------------------------------------------------

/// Bascule affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueBascule {
    /// Objet.
    pub objet: String,
    /// Version.
    pub version: u32,
    /// Effet.
    pub effet: String,
}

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
    let nommer = |domaine: &str, id: &str, numero: u32| {
        versions
            .iter()
            .find(|v| {
                v.version.domaine().code() == domaine
                    && v.version.id == id
                    && v.version.version == numero
            })
            .map_or_else(
                || format!("{domaine} {id}"),
                |v| edition::libelle(&versions, &v.version),
            )
    };
    let nouvelles: Vec<VueBascule> = a
        .nouvelles
        .iter()
        .map(|(d, id, n)| {
            let effet = versions
                .iter()
                .find(|v| v.version.id == *id && v.version.version == *n)
                .map(|v| v.version.effet.clone())
                .unwrap_or_default();
            VueBascule {
                objet: nommer(d, id, *n),
                version: *n,
                effet,
            }
        })
        .collect();
    let bascules: Vec<VueBascule> = a
        .bascules
        .iter()
        .map(|b| VueBascule {
            objet: nommer(&b.domaine, &b.objet_id, b.version),
            version: b.version,
            effet: b.effet.clone(),
        })
        .collect();
    let apercu = serde_json::json!({
        "jeu": a.jeu_hash.en_hex().chars().take(16).collect::<String>(),
        "identique": a.identique,
        "nb_versions": a.nb_versions,
        "nouvelles": nouvelles,
        "bascules": bascules,
        "nb_bascules": a.nb_bascules,
        "erreur": a.coherence.err(),
        "etablissement": etab,
    });
    Ok(inertia::render("Catalogue/Apercu", props! { apercu }))
}

// ---------------------------------------------------------------------------------------------
// Propositions (double validation des paramètres fiscaux)
// ---------------------------------------------------------------------------------------------

/// Proposition affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueProposition {
    /// Clé.
    pub id: u64,
    /// Auteur.
    pub auteur: String,
    /// Nature.
    pub nature: String,
    /// Résumé.
    pub resume: String,
    /// Empreinte (début).
    pub empreinte: String,
    /// Date.
    pub creee: String,
    /// Décision (`VALIDEE`, `REFUSEE`) ou `None` (en attente).
    pub decision: Option<String>,
    /// Validateur.
    pub validateur: Option<String>,
    /// Motif ou bilan.
    pub motif: Option<String>,
    /// Le compte connecté peut décider (autre compte, proposition en attente).
    pub peut_decider: bool,
}

/// Propositions et formulaires de classe fiscale et de taux.
pub async fn propositions(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
) -> laravel::Result<Page> {
    exiger_gestionnaire(&compte)?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let liste = Proposition::query()
        .order_by(Proposition::id.desc())
        .limit(100)
        .get()
        .await?;
    let decisions = DecisionProposition::query().get().await?;
    let propositions: Vec<VueProposition> = liste
        .into_iter()
        .map(|p| {
            let d = decisions.iter().find(|d| d.proposition_id == p.id);
            VueProposition {
                id: p.id,
                peut_decider: d.is_none() && p.compte_id != compte.id,
                auteur: p.auteur,
                nature: p.nature,
                resume: p.resume,
                empreinte: p.empreinte.chars().take(16).collect(),
                creee: p.created_at.to_string(),
                decision: d.map(|d| d.decision.clone()),
                validateur: d.map(|d| d.validateur.clone()),
                motif: d.and_then(|d| d.motif.clone()),
            }
        })
        .collect();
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
        .map(|(v, c)| serde_json::json!({ "id": v.version.id, "code": c.code, "actif": c.actif, "version": v.version.version }))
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
        props! { references, propositions, classes, taux },
    ))
}

async fn proposer(
    compte: &Compte,
    nature: &str,
    versions: &[VersionScellee],
    tout: &[VersionScellee],
) -> laravel::Result<Result<u64, String>> {
    let (json, empreinte) = match edition::figer(versions) {
        Ok(f) => f,
        Err(e) => return Ok(Err(e.0)),
    };
    let resume = versions
        .iter()
        .map(|v| {
            format!(
                "{} (v{}, effet {})",
                edition::libelle(tout, &v.version),
                v.version.version,
                v.version.effet
            )
        })
        .collect::<Vec<_>>()
        .join(" ; ");
    let p = create!(Proposition {
        compte_id: compte.id,
        auteur: &compte.identifiant,
        nature,
        resume: &resume,
        versions: &json,
        empreinte: &empreinte,
    })
    .await?;
    Ok(Ok(p.id))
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
    match proposer(&compte, "CLASSE_FISCALE", &[v], &versions).await? {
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
    match proposer(&compte, "TAUX_TVA", &[v], &versions).await? {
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

async fn deja_decidee(p: &Proposition) -> laravel::Result<bool> {
    DecisionProposition::query()
        .filter(DecisionProposition::proposition_id.eq(p.id))
        .exists()
        .await
}

/// Valide une proposition : écrit ses versions avec deux validateurs distincts (auteur et
/// validateur), JET `PARAM_FISCAL_MODIFIE` (REF § 1.5, TECH-JET-01), puis inscrit la décision.
pub async fn valider(
    registre: Inject<Registre>,
    service: Inject<SecondFacteur>,
    session: Session,
    Authenticated(compte): Authenticated<Compte>,
    proposition: Proposition,
) -> laravel::Result<Redirect> {
    exiger_ecriture(&registre, &service, &session, &compte)?;
    if proposition.compte_id == compte.id {
        inertia::flash(
            "erreur",
            "Double validation : l'auteur ne peut pas valider sa propre proposition.",
        )?;
        return Ok(Redirect::to("/catalogue/propositions"));
    }
    if deja_decidee(&proposition).await? {
        inertia::flash("erreur", "Proposition déjà décidée.")?;
        return Ok(Redirect::to("/catalogue/propositions"));
    }
    let versions = match edition::relire(&proposition.versions, &proposition.empreinte) {
        Ok(v) => v,
        Err(e) => {
            inertia::flash("erreur", format!("Proposition refusée : {}", e.0))?;
            return Ok(Redirect::to("/catalogue/propositions"));
        }
    };
    let validateurs = vec![proposition.auteur.clone(), compte.identifiant.clone()];
    match ecrire(&registre, &versions, &proposition.auteur, &validateurs).await? {
        Ok(bilan) => {
            let bilan = format!(
                "{} version(s) inscrite(s), {} déjà présente(s)",
                bilan.inserees, bilan.deja_presentes
            );
            create!(DecisionProposition {
                proposition_id: proposition.id,
                compte_id: compte.id,
                validateur: &compte.identifiant,
                decision: "VALIDEE",
                motif: Some(bilan.clone()),
            })
            .await?;
            inertia::flash(
                "succes",
                format!("Proposition validée : {bilan} (à publier)."),
            )?;
        }
        Err(motif) => {
            inertia::flash("erreur", format!("Écriture refusée : {motif}"))?;
        }
    }
    Ok(Redirect::to("/catalogue/propositions"))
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
    Authenticated(compte): Authenticated<Compte>,
    proposition: Proposition,
    Valid(form): Valid<FormRefus>,
) -> laravel::Result<Redirect> {
    exiger_gestionnaire(&compte)?;
    if deja_decidee(&proposition).await? {
        inertia::flash("erreur", "Proposition déjà décidée.")?;
        return Ok(Redirect::to("/catalogue/propositions"));
    }
    create!(DecisionProposition {
        proposition_id: proposition.id,
        compte_id: compte.id,
        validateur: &compte.identifiant,
        decision: "REFUSEE",
        motif: Some(form.motif.trim().to_owned()),
    })
    .await?;
    inertia::flash("succes", "Proposition refusée.")?;
    Ok(Redirect::to("/catalogue/propositions"))
}
