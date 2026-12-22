// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de la **cuisine** (F-RES-07, F-WEB-03) : temps de préparation et capacités des postes,
//! préparateurs, tâches d'avance (en lecture : elles se créent aux écrans de cuisine).
//!
//! Mêmes règles que le plan de salle ([`crate::restauration`], D-RES-04) : droit
//! `CATALOGUE_GERER`, paramètres non fiscaux sans validation ligne à ligne, chaque écriture
//! inscrite au JET (`PARAM_MODIFIE`, auteur `MCP:<compte>`, TECH-JET-01). Le prénom d'un
//! préparateur n'entre jamais dans le JET. Services communs avec le back-office
//! (`app::services::cuisine`).

use std::collections::BTreeMap;

use app::models::Droit;
use app::services::cuisine::{self, Reglages};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tilo_fiscal::temps::DateMetier;
use tilo_preparation::{CapacitePoste, TempsPreparation};
use tilo_store_pg::preparation::{Preparateur, PreparateurEnregistre, TacheAvanceDefinie};

use crate::ServeurMcp;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;

/// Établissement visé.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EtablissementCuisine {
    /// Établissement (`E01`…).
    pub etablissement: String,
}

/// Capacité et temps d'un poste.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TempsPoste {
    /// Code du poste de préparation (plan de salle).
    pub code: String,
    /// Tâches menées de front (1 à 99).
    pub capacite: u16,
    /// Durée fixe d'une tâche, en secondes, quelle que soit la quantité.
    #[serde(default)]
    pub fixe_s: u32,
    /// Durée par unité, en secondes.
    #[serde(default)]
    pub par_unite_s: u32,
}

/// Temps propre à un article (prioritaire sur celui du poste).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TempsArticle {
    /// Code de l'article (catalogue).
    pub code: String,
    /// Durée fixe, en secondes.
    #[serde(default)]
    pub fixe_s: u32,
    /// Durée par unité, en secondes.
    #[serde(default)]
    pub par_unite_s: u32,
}

/// Définition des temps ; une rubrique absente est conservée, une rubrique fournie est remplacée
/// en entier.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DefinitionTemps {
    /// Établissement.
    pub etablissement: String,
    /// Postes réglés ; un poste omis revient aux valeurs par défaut (1 tâche, 5 minutes).
    pub postes: Option<Vec<TempsPoste>>,
    /// Articles ayant leur propre temps ; un article omis reprend le temps de son poste.
    pub articles: Option<Vec<TempsArticle>>,
    /// Délai visé d'une tâche sans heure promise, en secondes (900 par défaut).
    pub delai_sans_promesse_s: Option<u32>,
}

/// Création d'un préparateur.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationPreparateur {
    /// Établissement.
    pub etablissement: String,
    /// Prénom ou code affiché (24 caractères au plus ; pas de nom de famille).
    pub nom: String,
}

/// Modification d'un préparateur.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ModificationPreparateur {
    /// Établissement.
    pub etablissement: String,
    /// Identifiant (UUID, voir preparateurs_lister).
    pub preparateur_id: String,
    /// Nouveau prénom ou code ; absent : conservé.
    pub nom: Option<String>,
    /// Peut prendre des tâches ; absent : conservé.
    pub actif: Option<bool>,
}

/// Effacement d'un préparateur.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EffacementPreparateur {
    /// Établissement.
    pub etablissement: String,
    /// Identifiant (UUID).
    pub preparateur_id: String,
    /// Doit valoir `true` : l'effacement est définitif.
    pub confirmer: Option<bool>,
}

/// Tâches d'avance à venir.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RechercheTaches {
    /// Établissement.
    pub etablissement: String,
    /// Premier jour (`AAAA-MM-JJ`) ; défaut : aujourd'hui.
    pub a_partir_du: Option<String>,
}

fn code_majuscule(texte: &str) -> String {
    texte.trim().to_ascii_uppercase()
}

fn vue_temps(etab: &str, r: &Reglages) -> Value {
    let p = &r.parametres;
    let hors_plan: Vec<&String> = p
        .postes
        .keys()
        .filter(|c| !r.postes.iter().any(|q| q.code == **c))
        .collect();
    json!({
        "etablissement": etab,
        "version": r.version(),
        "cree_le": r.enregistres.as_ref().map(|e| &e.cree_le),
        "auteur": r.enregistres.as_ref().map(|e| &e.auteur),
        "postes": r.postes.iter().map(|q| json!({
            "code": q.code, "libelle": q.libelle, "capacite": q.capacite.capacite,
            "fixe_s": q.capacite.temps.fixe_s, "par_unite_s": q.capacite.temps.par_unite_s,
            "parametre": q.parametre,
        })).collect::<Vec<_>>(),
        "postes_hors_plan": hors_plan,
        "articles": p.articles.iter().map(|(code, t)| json!({
            "code": code, "fixe_s": t.fixe_s, "par_unite_s": t.par_unite_s,
        })).collect::<Vec<_>>(),
        "delai_sans_promesse_s": p.delai_sans_promesse_s,
    })
}

fn vue_preparateur(p: &Preparateur) -> Value {
    json!({
        "preparateur_id": p.preparateur_id,
        "nom": p.nom,
        "actif": p.actif,
        "efface": p.nom.is_none(),
        "version": p.version,
    })
}

fn bilan_preparateur(e: &PreparateurEnregistre) -> Value {
    json!({
        "preparateur": vue_preparateur(&e.preparateur),
        "jet_seq": e.jet_seq,
        "inchange": e.jet_seq.is_none(),
    })
}

fn vue_tache(t: &TacheAvanceDefinie) -> Value {
    let d = &t.definition;
    json!({
        "tache_avance_id": t.tache_avance_id,
        "libelle": d.libelle,
        "quantite_milli": d.quantite_milli,
        "poste": d.poste,
        "duree_s": d.duree_s,
        "echeance": cuisine::heure_texte(d.echeance_min),
        "a_partir_du": d.a_partir_du.en_texte(),
        "jours": cuisine::jours_texte(t),
    })
}

/// Temps et capacités en vigueur.
pub async fn lire_temps(ctx: Contexte, p: EtablissementCuisine) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = code_majuscule(&p.etablissement);
    let registre = registre().await?;
    Ok(vue_temps(
        &etab,
        &cuisine::reglages(&registre, &etab).await?,
    ))
}

/// Définit temps et capacités (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir_temps(ctx: Contexte, p: DefinitionTemps) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = code_majuscule(&p.etablissement);
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let avant = cuisine::reglages(&registre, &etab).await?;
    let version_lue = avant.version();
    let mut parametres = avant.parametres;
    if let Some(postes) = p.postes {
        parametres.postes = BTreeMap::new();
        for q in postes {
            let capacite = CapacitePoste {
                capacite: q.capacite,
                temps: TempsPreparation {
                    fixe_s: q.fixe_s,
                    par_unite_s: q.par_unite_s,
                },
            };
            cuisine::inserer_unique(&mut parametres.postes, code_majuscule(&q.code), capacite)?;
        }
    }
    if let Some(articles) = p.articles {
        parametres.articles = BTreeMap::new();
        for a in articles {
            let temps = TempsPreparation {
                fixe_s: a.fixe_s,
                par_unite_s: a.par_unite_s,
            };
            cuisine::inserer_unique(&mut parametres.articles, a.code.trim().to_owned(), temps)?;
        }
    }
    if let Some(delai) = p.delai_sans_promesse_s {
        parametres.delai_sans_promesse_s = delai;
    }
    // Les rubriques conservées viennent de la version lue : refus si elle a changé entre-temps.
    let e =
        cuisine::definir_temps(&registre, &etab, &parametres, Some(version_lue), &auteur).await?;
    let mut vue = vue_temps(&etab, &cuisine::reglages(&registre, &etab).await?);
    if let Some(objet) = vue.as_object_mut() {
        objet.insert("jet_seq".to_owned(), json!(e.jet_seq));
        objet.insert("inchange".to_owned(), json!(e.jet_seq.is_none()));
    }
    Ok(vue)
}

/// Liste les préparateurs.
pub async fn lister_preparateurs(
    ctx: Contexte,
    p: EtablissementCuisine,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = code_majuscule(&p.etablissement);
    let connus = registre().await?.depot().preparateurs(&etab).await?;
    Ok(json!({
        "etablissement": etab,
        "nombre": connus.len(),
        "preparateurs": connus.iter().map(vue_preparateur).collect::<Vec<_>>(),
    }))
}

/// Crée un préparateur.
pub async fn creer_preparateur(
    ctx: Contexte,
    p: CreationPreparateur,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = code_majuscule(&p.etablissement);
    let auteur = ctx.auteur_action()?;
    let e = cuisine::creer_preparateur(&*registre().await?, &etab, &p.nom, &auteur).await?;
    Ok(bilan_preparateur(&e))
}

/// Renomme, active ou désactive un préparateur.
pub async fn modifier_preparateur(
    ctx: Contexte,
    p: ModificationPreparateur,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let auteur = ctx.auteur_action()?;
    let e = cuisine::modifier_preparateur(
        &*registre().await?,
        &code_majuscule(&p.etablissement),
        p.preparateur_id.trim(),
        p.nom.as_deref(),
        p.actif,
        &auteur,
    )
    .await?;
    Ok(bilan_preparateur(&e))
}

/// Efface un préparateur (`confirmer = true`).
pub async fn effacer_preparateur(
    ctx: Contexte,
    p: EffacementPreparateur,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    exiger_confirmation(p.confirmer, "effacement d'un préparateur")?;
    let auteur = ctx.auteur_action()?;
    let e = cuisine::effacer_preparateur(
        &*registre().await?,
        &code_majuscule(&p.etablissement),
        p.preparateur_id.trim(),
        &auteur,
    )
    .await?;
    Ok(bilan_preparateur(&e))
}

/// Liste les tâches d'avance encore prévues.
pub async fn lister_taches(ctx: Contexte, p: RechercheTaches) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = code_majuscule(&p.etablissement);
    let date = p
        .a_partir_du
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(DateMetier::depuis_texte)
        .transpose()
        .map_err(|e| ErreurOutil::Saisie(format!("a_partir_du : {e}")))?;
    let taches = cuisine::taches_avance(&*registre().await?, &etab, date).await?;
    Ok(json!({
        "etablissement": etab,
        "nombre": taches.len(),
        "taches": taches.iter().map(vue_tache).collect::<Vec<_>>(),
        "conseil": "création et retrait : écran de cuisine de rôle RESPONSABLE",
    }))
}

#[tool_router(router = outils_cuisine, vis = "pub(crate)")]
impl ServeurMcp {
    /// Temps de préparation et capacités en vigueur : postes du plan de salle, articles, délai sans heure promise.
    #[tool(
        name = "temps_preparation_lire",
        annotations(
            title = "Temps de préparation",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn temps_preparation_lire(
        &self,
        Parameters(p): Parameters<EtablissementCuisine>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("temps_preparation_lire", move |c| lire_temps(c, p))
            .await
    }

    /// Définit temps et capacités (nouvelle version en ajout seul, JET PARAM_MODIFIE) ; rubrique absente conservée.
    #[tool(
        name = "temps_preparation_definir",
        annotations(
            title = "Définir les temps de préparation",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn temps_preparation_definir(
        &self,
        Parameters(p): Parameters<DefinitionTemps>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("temps_preparation_definir", move |c| definir_temps(c, p))
            .await
    }

    /// Liste les préparateurs d'un établissement (actifs, inactifs, effacés).
    #[tool(
        name = "preparateurs_lister",
        annotations(title = "Préparateurs", read_only_hint = true, open_world_hint = false)
    )]
    async fn preparateurs_lister(
        &self,
        Parameters(p): Parameters<EtablissementCuisine>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("preparateurs_lister", move |c| lister_preparateurs(c, p))
            .await
    }

    /// Crée un préparateur (prénom ou code affiché au planning) ; JET PARAM_MODIFIE, sans le prénom.
    #[tool(
        name = "preparateur_creer",
        annotations(
            title = "Créer un préparateur",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn preparateur_creer(
        &self,
        Parameters(p): Parameters<CreationPreparateur>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("preparateur_creer", move |c| creer_preparateur(c, p))
            .await
    }

    /// Renomme, active ou désactive un préparateur ; JET PARAM_MODIFIE.
    #[tool(
        name = "preparateur_modifier",
        annotations(
            title = "Modifier un préparateur",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn preparateur_modifier(
        &self,
        Parameters(p): Parameters<ModificationPreparateur>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("preparateur_modifier", move |c| modifier_preparateur(c, p))
            .await
    }

    /// Efface définitivement le prénom d'un préparateur (RGPD ; ses tâches restent) ; confirmer=true ; JET PARAM_MODIFIE.
    #[tool(
        name = "preparateur_effacer",
        annotations(
            title = "Effacer un préparateur",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn preparateur_effacer(
        &self,
        Parameters(p): Parameters<EffacementPreparateur>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("preparateur_effacer", move |c| effacer_preparateur(c, p))
            .await
    }

    /// Liste les tâches d'avance encore prévues (créées aux écrans de cuisine).
    #[tool(
        name = "taches_avance_lister",
        annotations(
            title = "Tâches d'avance",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn taches_avance_lister(
        &self,
        Parameters(p): Parameters<RechercheTaches>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("taches_avance_lister", move |c| lister_taches(c, p))
            .await
    }
}
