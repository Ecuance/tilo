// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils du **site de vente** (F-WEB-01 à F-WEB-04) : réglages, créneaux, textes obligatoires, et
//! lecture des commandes et alertes. Services communs avec le back-office
//! (`app::services::site_web`), droit `CATALOGUE_GERER` pour les réglages, JET `PARAM_MODIFIE`.
//!
//! Annuler une commande, lever la réservation d'un poste et traiter une alerte ne sont **pas**
//! proposés : ils engagent un remboursement ou une vérification sur place, au back-office avec
//! second facteur.

use app::models::Droit;
use app::services::site_web::{self, Reglages};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tilo_store_pg::administration_web::FiltreCommandes;
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::vente_en_ligne::{DefinitionSite, RegleCreneau};

use crate::ServeurMcp;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;

/// Commandes rendues au plus.
const COMMANDES_MAX: u32 = 50;

/// Site visé.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SiteVise {
    /// Code du site (`SHOP1`…).
    pub site: String,
}

/// Règle de créneaux d'un jour.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Creneaux {
    /// Jour : 1 (lundi) à 7 (dimanche).
    pub jour: u8,
    /// Ouverture `HH:MM`, heure de Paris.
    pub debut: String,
    /// Fermeture `HH:MM` (`24:00` au plus).
    pub fin: String,
    /// Durée d'un créneau, en minutes (5 à 240).
    pub duree_min: u16,
    /// Commandes par créneau.
    pub capacite: u16,
    /// Délai minimal entre la commande et le créneau, en minutes.
    pub delai_min: u16,
}

/// Définition d'un site ; une rubrique absente est conservée.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DefinitionSiteOutil {
    /// Code du site (A-Z, 0-9 ; 16 caractères au plus).
    pub site: String,
    /// Établissement de retrait ; obligatoire à la création, figé ensuite.
    pub etablissement: Option<String>,
    /// Libellé ; obligatoire à la création.
    pub libelle: Option<String>,
    /// Le site prend des commandes (`false` à la création).
    pub actif: Option<bool>,
    /// Créneaux : la liste fournie remplace la précédente en entier.
    pub creneaux: Option<Vec<Creneaux>>,
}

/// Textes obligatoires ; un texte absent est conservé.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TextesSiteOutil {
    /// Code du site.
    pub site: String,
    /// Mentions légales.
    pub mentions_legales: Option<String>,
    /// Conditions de vente.
    pub conditions_vente: Option<String>,
    /// Information sur les allergènes.
    pub information_allergenes: Option<String>,
    /// Doit valoir `true` : ces textes ont été fournis ou validés par l'exploitant.
    pub confirmer: Option<bool>,
}

fn code(texte: &str) -> String {
    texte.trim().to_ascii_uppercase()
}

fn vue(r: &Reglages) -> Value {
    let d = &r.site.definition;
    let manquants: &[&str] = if r.textes.is_none() {
        &[
            "mentions_legales",
            "conditions_vente",
            "information_allergenes",
        ]
    } else {
        &[]
    };
    json!({
        "site": d.site,
        "etablissement": d.etablissement,
        "libelle": d.libelle,
        "actif": d.actif,
        "ouvert": r.ouvert(),
        "textes_manquants": manquants,
        "version": r.site.version,
        "jet_seq": r.site.jet_seq,
        "version_textes": r.version_textes,
        "creneaux": d.creneaux.iter().map(|c| json!({
            "jour": c.jour_semaine,
            "debut": app::services::cuisine::heure_texte(c.debut_min),
            "fin": app::services::cuisine::heure_texte(c.fin_min),
            "duree_min": c.duree_min, "capacite": c.capacite, "delai_min": c.delai_min,
        })).collect::<Vec<_>>(),
        "textes": r.textes.as_ref().map(|t| json!({
            "mentions_legales": t.mentions_legales,
            "conditions_vente": t.conditions_vente,
            "information_allergenes": t.information_allergenes,
        })),
    })
}

fn inconnu(site: &str) -> ErreurOutil {
    ErreurOutil::Saisie(format!("site {site} inconnu"))
}

/// Réglages, créneaux et textes d'un site.
pub async fn lire(ctx: Contexte, p: SiteVise) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let site = code(&p.site);
    let r = site_web::reglages(&*registre().await?, &site).await?;
    r.as_ref().map(vue).ok_or_else(|| inconnu(&site))
}

/// Crée ou modifie un site (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir(ctx: Contexte, p: DefinitionSiteOutil) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let site = code(&p.site);
    let avant = site_web::reglages(&registre, &site).await?;
    let version = avant.as_ref().map_or(0, |r| r.site.version);
    let avant = avant.map(|r| r.site.definition);
    let creneaux = match p.creneaux {
        Some(l) => l
            .iter()
            .map(|c| {
                Ok(RegleCreneau {
                    jour_semaine: c.jour,
                    debut_min: site_web::heure(&c.debut)?,
                    fin_min: site_web::heure(&c.fin)?,
                    duree_min: c.duree_min,
                    capacite: c.capacite,
                    delai_min: c.delai_min,
                })
            })
            .collect::<Result<Vec<_>, ErreurOutil>>()?,
        None => avant
            .as_ref()
            .map(|d| d.creneaux.clone())
            .unwrap_or_default(),
    };
    let exige = |nom: &str| ErreurOutil::Saisie(format!("{nom} obligatoire à la création"));
    let definition = DefinitionSite {
        etablissement: p
            .etablissement
            .as_deref()
            .map(code)
            .or_else(|| avant.as_ref().map(|d| d.etablissement.clone()))
            .ok_or_else(|| exige("etablissement"))?,
        libelle: p
            .libelle
            .or_else(|| avant.as_ref().map(|d| d.libelle.clone()))
            .ok_or_else(|| exige("libelle"))?,
        actif: p
            .actif
            .unwrap_or_else(|| avant.as_ref().is_some_and(|d| d.actif)),
        site: site.clone(),
        creneaux,
    };
    site_web::definir(&registre, &definition, version, &auteur).await?;
    let r = site_web::reglages(&registre, &site).await?;
    r.as_ref().map(vue).ok_or_else(|| inconnu(&site))
}

/// Enregistre les textes obligatoires (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir_textes(ctx: Contexte, p: TextesSiteOutil) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    exiger_confirmation(p.confirmer, "textes fournis ou validés par l'exploitant")?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let site = code(&p.site);
    let avant = site_web::reglages(&registre, &site)
        .await?
        .ok_or_else(|| inconnu(&site))?;
    let courants = avant.textes.unwrap_or(TextesSite {
        mentions_legales: String::new(),
        conditions_vente: String::new(),
        information_allergenes: String::new(),
    });
    let textes = TextesSite {
        mentions_legales: p.mentions_legales.unwrap_or(courants.mentions_legales),
        conditions_vente: p.conditions_vente.unwrap_or(courants.conditions_vente),
        information_allergenes: p
            .information_allergenes
            .unwrap_or(courants.information_allergenes),
    };
    site_web::definir_textes(&registre, &site, &textes, avant.version_textes, &auteur).await?;
    let r = site_web::reglages(&registre, &site).await?;
    r.as_ref().map(vue).ok_or_else(|| inconnu(&site))
}

/// Commandes en cours, alertes à traiter et remboursements refusés ; aucune coordonnée de client.
pub async fn lister_commandes(ctx: Contexte, p: SiteVise) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let site = code(&p.site);
    if site_web::reglages(&registre, &site).await?.is_none() {
        return Err(inconnu(&site));
    }
    let bornes = (COMMANDES_MAX, 0);
    let (commandes, suite) =
        site_web::commandes(&registre, &site, FiltreCommandes::EnCours, bornes).await?;
    let (anciennes, anciennes_tronquees) = site_web::payees_non_retirees(&registre, &site).await?;
    Ok(json!({
        "site": site,
        "payees_non_retirees": anciennes,
        "payees_non_retirees_tronquees": anciennes_tronquees,
        "commandes_en_cours": commandes,
        "liste_tronquee": suite,
        "alertes": site_web::alertes(&registre, &site).await?,
        "remboursements_refuses": site_web::annulations_refusees(&registre, &site).await?
            .into_iter().map(|(id, numero)| json!({ "id": id, "numero": numero })).collect::<Vec<_>>(),
        "conseil": "annulation, levée d'une réservation et alertes : back-office, page « Commandes du site »",
    }))
}

#[tool_router(router = outils_site, vis = "pub(crate)")]
impl ServeurMcp {
    /// Réglages d'un site de vente : ouverture, établissement de retrait, créneaux, textes obligatoires et ceux qui manquent.
    #[tool(
        name = "site_lire",
        annotations(
            title = "Site de vente",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn site_lire(
        &self,
        Parameters(p): Parameters<SiteVise>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("site_lire", move |c| lire(c, p)).await
    }

    /// Crée ou modifie un site de vente (rubrique absente conservée ; JET PARAM_MODIFIE). Le site reste fermé tant que ses textes obligatoires manquent.
    #[tool(
        name = "site_definir",
        annotations(
            title = "Définir un site de vente",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn site_definir(
        &self,
        Parameters(p): Parameters<DefinitionSiteOutil>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("site_definir", move |c| definir(c, p)).await
    }

    /// Enregistre les textes obligatoires d'un site (mentions légales, conditions de vente, allergènes). Ne jamais les rédiger soi-même : les demander à l'exploitant ; confirmer=true atteste qu'il les a fournis ou validés. JET PARAM_MODIFIE.
    #[tool(
        name = "site_textes_definir",
        annotations(
            title = "Textes obligatoires du site",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn site_textes_definir(
        &self,
        Parameters(p): Parameters<TextesSiteOutil>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("site_textes_definir", move |c| definir_textes(c, p))
            .await
    }

    /// Commandes en cours d'un site, alertes à traiter et remboursements refusés (lecture seule, sans coordonnées de client).
    #[tool(
        name = "site_commandes_lister",
        annotations(
            title = "Commandes du site",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn site_commandes_lister(
        &self,
        Parameters(p): Parameters<SiteVise>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("site_commandes_lister", move |c| lister_commandes(c, p))
            .await
    }
}
