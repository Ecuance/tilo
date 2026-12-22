// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de la **restauration** (F-RES-01, F-RES-02, F-RES-07 ; lot M) : plan de salle (zones,
//! tables, couverts), routage des articles vers les postes de préparation (cuisine, bar) et
//! écrans de cuisine.
//!
//! Le plan de salle est un référentiel **non fiscal** versionné en ajout seul : chaque
//! définition crée une nouvelle version, inscrite au JET de la chaîne serveur (`PARAM_MODIFIE`,
//! auteur `MCP:<compte>`, TECH-JET-01) dans la même transaction ; aucune validation ligne à
//! ligne n'est demandée au commerçant (l'IA agit, la trace fait foi). Les postes reçoivent le
//! plan au cycle de synchronisation suivant. Droit exigé : `CATALOGUE_GERER` (D-RES-04).

use app::models::Droit;
use app::services::registre::maintenant;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tilo_domain::restauration::{
    FormeTable, PlanSalle, PostePreparation, SortiePreparation, TableSalle, Zone,
};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::restauration::{DemandeEcran, EcranCuisine, RoleEcran};

use crate::ServeurMcp;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;

/// Zone du plan.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ZoneSaisie {
    /// Code (`SALLE`, `TERRASSE` ; [A-Z0-9_-], 16 au plus).
    pub code: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Ordre d'affichage (défaut : rang dans la liste).
    pub ordre: Option<u16>,
}

/// Table du plan.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TableSaisie {
    /// Code de la table (`T1`, `TERRASSE-4`), unique dans l'établissement ; c'est aussi le code
    /// de sa borne de commande.
    pub code: String,
    /// Zone (code).
    pub zone: String,
    /// Couverts habituels (1 à 99).
    pub couverts: u16,
    /// Position x sur le plan (0 à 1000) ; défaut : grille automatique.
    pub x: Option<u16>,
    /// Position y sur le plan (0 à 1000) ; défaut : grille automatique.
    pub y: Option<u16>,
    /// Forme : CARREE (défaut), RONDE, RECTANGULAIRE.
    pub forme: Option<String>,
}

/// Poste de préparation et son routage.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PosteSaisie {
    /// Code (`CUISINE`, `BAR`).
    pub code: String,
    /// Libellé (« Cuisine chaude »).
    pub libelle: String,
    /// Catégories d'articles routées (codes de catégorie du catalogue).
    #[serde(default)]
    pub categories: Vec<String>,
    /// Articles routés (prioritaires sur les catégories).
    #[serde(default)]
    pub articles: Vec<String>,
    /// Sortie : ECRAN (défaut), IMPRIMANTE_POSTE, ou une adresse « hôte:port » d'imprimante
    /// ESC/POS réseau.
    pub sortie: Option<String>,
    /// Reçoit les lignes non routées (un seul poste).
    #[serde(default)]
    pub defaut: bool,
}

/// Définition complète du plan de salle.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DefinitionPlan {
    /// Établissement (`E01`…).
    pub etablissement: String,
    /// Zones.
    pub zones: Vec<ZoneSaisie>,
    /// Tables.
    pub tables: Vec<TableSaisie>,
    /// Postes de préparation ; absent : ceux de la version courante sont conservés.
    pub postes_preparation: Option<Vec<PosteSaisie>>,
}

/// Définition du routage seul (postes de préparation).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DefinitionRoutage {
    /// Établissement.
    pub etablissement: String,
    /// Postes de préparation et routage (remplacent ceux de la version courante).
    pub postes_preparation: Vec<PosteSaisie>,
}

/// Établissement visé.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Etablissement {
    /// Établissement (`E01`…).
    pub etablissement: String,
    /// Poste de préparation (bons_cuisine_lister) ; vide : tous.
    pub poste_preparation: Option<String>,
}

/// Enregistrement d'un écran de cuisine.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EnregistrementEcran {
    /// Établissement.
    pub etablissement: String,
    /// Poste de préparation affiché ; vide : tous.
    pub poste_preparation: Option<String>,
    /// Libellé (« Écran cuisine chaude »).
    pub libelle: String,
    /// Rôle au planning de préparation : PREPARATEUR (défaut) prend, termine et rend les tâches ;
    /// RESPONSABLE réaffecte aussi et gère les tâches d'avance.
    pub role: Option<String>,
}

/// Révocation d'un écran de cuisine.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RevocationEcran {
    /// Identifiant (UUID) de l'écran.
    pub ecran_id: String,
    /// Motif inscrit au JET.
    pub motif: String,
    /// Doit valoir `true` : la révocation est définitive.
    pub confirmer: Option<bool>,
}

fn erreur_depot(e: ErreurDepot) -> ErreurOutil {
    match e {
        ErreurDepot::Restauration(m) => ErreurOutil::Saisie(m),
        autre => ErreurOutil::from(autre),
    }
}

fn etablissement(e: &str) -> String {
    e.trim().to_ascii_uppercase()
}

fn forme(texte: Option<&str>) -> Result<FormeTable, ErreurOutil> {
    match texte.map(|t| t.trim().to_ascii_uppercase()).as_deref() {
        None | Some("" | "CARREE") => Ok(FormeTable::Carree),
        Some("RONDE") => Ok(FormeTable::Ronde),
        Some("RECTANGULAIRE") => Ok(FormeTable::Rectangulaire),
        Some(autre) => Err(ErreurOutil::Saisie(format!(
            "forme {autre} : CARREE, RONDE ou RECTANGULAIRE"
        ))),
    }
}

fn sortie(texte: Option<&str>) -> SortiePreparation {
    match texte.map(str::trim) {
        None | Some("" | "ECRAN") => SortiePreparation::Ecran,
        Some("IMPRIMANTE_POSTE") => SortiePreparation::ImprimantePoste,
        Some(adresse) => SortiePreparation::ImprimanteReseau {
            adresse: adresse.to_owned(),
        },
    }
}

fn postes(saisie: Vec<PosteSaisie>) -> Vec<PostePreparation> {
    saisie
        .into_iter()
        .map(|p| PostePreparation {
            code: p.code.trim().to_ascii_uppercase(),
            libelle: p.libelle.trim().to_owned(),
            categories: p
                .categories
                .into_iter()
                .map(|c| c.trim().to_owned())
                .collect(),
            articles: p
                .articles
                .into_iter()
                .map(|a| a.trim().to_owned())
                .collect(),
            sortie: sortie(p.sortie.as_deref()),
            defaut: p.defaut,
        })
        .collect()
}

/// Plan construit depuis la saisie ; positions manquantes : grille de 6 colonnes par zone.
fn construire(
    zones: Vec<ZoneSaisie>,
    tables: Vec<TableSaisie>,
    postes_preparation: Vec<PostePreparation>,
) -> Result<PlanSalle, ErreurOutil> {
    let zones: Vec<Zone> = zones
        .into_iter()
        .enumerate()
        .map(|(i, z)| Zone {
            code: z.code.trim().to_ascii_uppercase(),
            libelle: z.libelle.trim().to_owned(),
            ordre: z
                .ordre
                .unwrap_or_else(|| u16::try_from(i).unwrap_or(u16::MAX)),
        })
        .collect();
    let mut rang_zone: std::collections::BTreeMap<String, u16> = Default::default();
    let mut sortie_tables = Vec::with_capacity(tables.len());
    for t in tables {
        let zone = t.zone.trim().to_ascii_uppercase();
        let rang = rang_zone.entry(zone.clone()).or_insert(0);
        let (gx, gy) = ((*rang % 6) * 160 + 20, (*rang / 6) * 160 + 20);
        *rang = rang.saturating_add(1);
        sortie_tables.push(TableSalle {
            code: t.code.trim().to_ascii_uppercase(),
            zone,
            couverts: t.couverts,
            x: t.x.unwrap_or(gx.min(1000)),
            y: t.y.unwrap_or(gy.min(1000)),
            forme: forme(t.forme.as_deref())?,
        });
    }
    let plan = PlanSalle {
        zones,
        tables: sortie_tables,
        postes_preparation,
    };
    plan.valider()
        .map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    Ok(plan)
}

fn vue_plan(plan: &PlanSalle) -> Value {
    json!({
        "zones": plan.zones.iter().map(|z| json!({
            "code": z.code, "libelle": z.libelle, "ordre": z.ordre,
            "tables": plan.tables.iter().filter(|t| t.zone == z.code).count(),
        })).collect::<Vec<_>>(),
        "tables": plan.tables.iter().map(|t| json!({
            "code": t.code, "zone": t.zone, "couverts": t.couverts,
            "x": t.x, "y": t.y, "forme": t.forme.code(),
        })).collect::<Vec<_>>(),
        "postes_preparation": plan.postes_preparation.iter().map(|p| json!({
            "code": p.code, "libelle": p.libelle, "categories": p.categories,
            "articles": p.articles, "defaut": p.defaut,
            "sortie": match &p.sortie {
                SortiePreparation::Ecran => "ECRAN".to_owned(),
                SortiePreparation::ImprimantePoste => "IMPRIMANTE_POSTE".to_owned(),
                SortiePreparation::ImprimanteReseau { adresse } => adresse.clone(),
            },
        })).collect::<Vec<_>>(),
        "couverts_total": plan.tables.iter().map(|t| u32::from(t.couverts)).sum::<u32>(),
    })
}

fn vue_ecran(e: &EcranCuisine) -> Value {
    json!({
        "ecran_id": e.ecran_id,
        "etablissement": e.etablissement,
        "poste_preparation": e.poste_preparation,
        "libelle": e.libelle,
        "role": e.role.code(),
        "jeton_prefixe": e.jeton_prefixe,
        "enregistre_le": e.enregistre_le,
        "auteur": e.auteur,
        "actif": e.actif(),
        "revocation": e.revocation.as_ref().map(|(le, motif)| json!({"revoque_le": le, "motif": motif})),
    })
}

/// Plan de salle courant.
pub async fn lire(ctx: Contexte, p: Etablissement) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let registre = registre().await?;
    let plan = registre
        .depot()
        .plan_salle(&etab)
        .await
        .map_err(erreur_depot)?;
    Ok(match plan {
        None => json!({
            "etablissement": etab,
            "plan": null,
            "conseil": "aucun plan : plan_salle_definir (zones, tables, postes de préparation)",
        }),
        Some(p) => json!({
            "etablissement": etab,
            "version": p.version.version,
            "hash_contenu": p.version.hash_contenu,
            "cree_le": p.cree_le,
            "auteur": p.auteur,
            "jet_seq": p.jet_seq,
            "plan": vue_plan(&p.version.plan),
        }),
    })
}

async fn enregistrer(ctx: &Contexte, etab: &str, plan: &PlanSalle) -> Result<Value, ErreurOutil> {
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let e = registre
        .depot()
        .definir_plan_salle(serveur, etab, plan, &auteur, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "etablissement": etab,
        "version": e.version,
        "hash_contenu": e.hash_contenu,
        "jet_seq": e.jet_seq,
        "inchange": e.jet_seq.is_none(),
        "plan": vue_plan(plan),
        "diffusion": "les postes de l'établissement reçoivent le plan au prochain cycle de synchronisation",
    }))
}

/// Définit le plan de salle (nouvelle version, JET `PARAM_MODIFIE`).
pub async fn definir(ctx: Contexte, p: DefinitionPlan) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let postes_preparation = match p.postes_preparation {
        Some(s) => postes(s),
        None => registre()
            .await?
            .depot()
            .plan_salle(&etab)
            .await
            .map_err(erreur_depot)?
            .map(|c| c.version.plan.postes_preparation)
            .unwrap_or_default(),
    };
    let plan = construire(p.zones, p.tables, postes_preparation)?;
    enregistrer(&ctx, &etab, &plan).await
}

/// Redéfinit le routage vers les postes de préparation (zones et tables conservées).
pub async fn definir_routage(ctx: Contexte, p: DefinitionRoutage) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let mut plan = registre()
        .await?
        .depot()
        .plan_salle(&etab)
        .await
        .map_err(erreur_depot)?
        .map(|c| c.version.plan)
        .unwrap_or_default();
    plan.postes_preparation = postes(p.postes_preparation);
    plan.valider()
        .map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    enregistrer(&ctx, &etab, &plan).await
}

/// Bons de préparation affichés en cuisine (non servis).
pub async fn bons(ctx: Contexte, p: Etablissement) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let poste = p
        .poste_preparation
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let bons = registre()
        .await?
        .depot()
        .bons_cuisine(&etab, poste)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({ "etablissement": etab, "bons": bons, "nombre": bons.len() }))
}

/// Rôle d'un écran ; absent ou vide : le plus restreint.
fn role_ecran(texte: Option<&str>) -> Result<RoleEcran, ErreurOutil> {
    match texte.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(RoleEcran::default()),
        Some(r) => RoleEcran::depuis_code(&r.to_ascii_uppercase())
            .ok_or_else(|| ErreurOutil::Saisie("rôle PREPARATEUR ou RESPONSABLE attendu".into())),
    }
}

/// Enregistre un écran de cuisine (jeton remis une fois).
pub async fn enregistrer_ecran(
    ctx: Contexte,
    p: EnregistrementEcran,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let poste = p
        .poste_preparation
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());
    let role = role_ecran(p.role.as_deref())?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let demande = DemandeEcran {
        etablissement: etab,
        poste_preparation: poste,
        libelle: p.libelle,
        role,
    };
    let e = registre
        .depot()
        .enregistrer_ecran_cuisine(serveur, &demande, &auteur, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "ecran": vue_ecran(&e.ecran),
        "jeton": e.jeton,
        "jet_seq": e.jet_seq,
        "adresse": "servi par tilo-borne : bons sur /cuisine#jeton=<jeton>, planning sur /cuisine/planning#jeton=<jeton> (le jeton reste dans le fragment d'URL)",
        "avertissement": "jeton affiché une seule fois (seule son empreinte SHA-512 est conservée)",
    }))
}

/// Liste les écrans de cuisine.
pub async fn lister_ecrans(ctx: Contexte, p: Etablissement) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let etab = etablissement(&p.etablissement);
    let ecrans = registre()
        .await?
        .depot()
        .ecrans_cuisine(Some(&etab))
        .await
        .map_err(erreur_depot)?;
    Ok(json!({ "ecrans": ecrans.iter().map(vue_ecran).collect::<Vec<_>>() }))
}

/// Révoque un écran de cuisine (`confirmer = true`).
pub async fn revoquer_ecran(ctx: Contexte, p: RevocationEcran) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    exiger_confirmation(p.confirmer, "révocation d'écran de cuisine")?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let e = registre
        .depot()
        .revoquer_ecran_cuisine(serveur, p.ecran_id.trim(), &p.motif, &auteur, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({ "ecran": vue_ecran(&e) }))
}

#[tool_router(router = outils_restauration, vis = "pub(crate)")]
impl ServeurMcp {
    /// Plan de salle courant d'un établissement (zones, tables, couverts, postes de préparation).
    #[tool(
        name = "plan_salle_lire",
        annotations(
            title = "Plan de salle",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn plan_salle_lire(
        &self,
        Parameters(p): Parameters<Etablissement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("plan_salle_lire", move |c| lire(c, p)).await
    }

    /// Définit le plan de salle (zones, tables, couverts ; nouvelle version en ajout seul, JET PARAM_MODIFIE).
    #[tool(
        name = "plan_salle_definir",
        annotations(
            title = "Définir le plan de salle",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn plan_salle_definir(
        &self,
        Parameters(p): Parameters<DefinitionPlan>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("plan_salle_definir", move |c| definir(c, p))
            .await
    }

    /// Définit le routage cuisine / bar : postes de préparation, catégories et articles routés, sortie (écran, imprimante).
    #[tool(
        name = "routage_cuisine_definir",
        annotations(
            title = "Routage cuisine et bar",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn routage_cuisine_definir(
        &self,
        Parameters(p): Parameters<DefinitionRoutage>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("routage_cuisine_definir", move |c| definir_routage(c, p))
            .await
    }

    /// Bons de préparation en cours en cuisine et au bar (non servis).
    #[tool(
        name = "bons_cuisine_lister",
        annotations(
            title = "Bons en cuisine",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn bons_cuisine_lister(
        &self,
        Parameters(p): Parameters<Etablissement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("bons_cuisine_lister", move |c| bons(c, p))
            .await
    }

    /// Enregistre un écran de cuisine (KDS) : jeton remis une seule fois ; JET PARAM_MODIFIE.
    #[tool(
        name = "ecran_cuisine_enregistrer",
        annotations(
            title = "Enregistrer un écran de cuisine",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn ecran_cuisine_enregistrer(
        &self,
        Parameters(p): Parameters<EnregistrementEcran>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("ecran_cuisine_enregistrer", move |c| {
            enregistrer_ecran(c, p)
        })
        .await
    }

    /// Liste les écrans de cuisine (actifs et révoqués), sans jeton.
    #[tool(
        name = "ecrans_cuisine_lister",
        annotations(
            title = "Écrans de cuisine",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ecrans_cuisine_lister(
        &self,
        Parameters(p): Parameters<Etablissement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("ecrans_cuisine_lister", move |c| lister_ecrans(c, p))
            .await
    }

    /// Révoque définitivement un écran de cuisine ; confirmer=true ; JET PARAM_MODIFIE.
    #[tool(
        name = "ecran_cuisine_revoquer",
        annotations(
            title = "Révoquer un écran de cuisine",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn ecran_cuisine_revoquer(
        &self,
        Parameters(p): Parameters<RevocationEcran>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("ecran_cuisine_revoquer", move |c| revoquer_ecran(c, p))
            .await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn role_d_ecran_le_plus_restreint_par_defaut() {
        for absent in [None, Some(" ")] {
            assert_eq!(role_ecran(absent).unwrap(), RoleEcran::Preparateur);
        }
        let r = role_ecran(Some("responsable")).unwrap();
        assert_eq!(r, RoleEcran::Responsable);
        assert!(role_ecran(Some("ADMIN")).is_err());
    }

    #[test]
    fn plan_construit_avec_grille_automatique_et_controle() {
        let plan = construire(
            vec![ZoneSaisie {
                code: "salle".into(),
                libelle: "Salle".into(),
                ordre: None,
            }],
            (1..=8)
                .map(|i| TableSaisie {
                    code: format!("T{i}"),
                    zone: "SALLE".into(),
                    couverts: 4,
                    x: None,
                    y: None,
                    forme: None,
                })
                .collect(),
            postes(vec![PosteSaisie {
                code: "bar".into(),
                libelle: "Bar".into(),
                categories: vec!["BOISSONS".into()],
                articles: vec![],
                sortie: Some("192.168.1.50:9100".into()),
                defaut: false,
            }]),
        )
        .unwrap();
        assert_eq!(plan.zones[0].code, "SALLE");
        assert_eq!(plan.tables[6].y, 180, "7e table sur la 2e rangée");
        assert!(matches!(
            plan.postes_preparation[0].sortie,
            SortiePreparation::ImprimanteReseau { .. }
        ));
        assert!(
            construire(
                vec![],
                vec![TableSaisie {
                    code: "T1".into(),
                    zone: "X".into(),
                    couverts: 2,
                    x: None,
                    y: None,
                    forme: None,
                }],
                vec![]
            )
            .is_err()
        );
    }
}
