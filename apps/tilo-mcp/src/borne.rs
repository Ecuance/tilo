// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils des bornes de commande à table (F-RES-12, ADR 0005) : enregistrement d'une borne par
//! table (jeton aléatoire remis une seule fois, conservé en empreinte SHA-512, QR code),
//! inventaire et révocation. Chaque enregistrement et chaque révocation est inscrit au JET
//! (`PARAM_MODIFIE`, table `borne.borne`) avec l'auteur `MCP:<compte>`, dans la même
//! transaction (LEG-INALT-02, TECH-JET-01). Droit exigé : `CATALOGUE_GERER` (D-BOR-07).
//!
//! Une commande à table n'est pas une vente : elle est encaissée par un poste (TECH-RES-01).

use app::models::Droit;
use app::services::registre::maintenant;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::borne::{Borne, DemandeBorne};

use crate::ServeurMcp;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;

/// Variable d'environnement : URL publique de la PWA des bornes (`https://…`), utilisée quand
/// l'outil ne la reçoit pas.
pub const VAR_URL_PUBLIQUE: &str = "TILO_BORNE_URL_PUBLIQUE";

/// Nombre maximal de tables enregistrées en un appel.
const TABLES_MAX: usize = 100;

/// Enregistrement de bornes de table.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EnregistrementBornes {
    /// Établissement (`E01`…).
    pub etablissement: String,
    /// Tables à équiper (`T1`, `T2`, `TERRASSE-4`… ; `[A-Z0-9_-]`, 16 caractères au plus) :
    /// une borne (un jeton, un QR code) par table.
    pub tables: Vec<String>,
    /// Libellé commun (`Salle`, `Terrasse`… ; 80 caractères au plus).
    pub libelle: String,
    /// URL publique de la PWA (`https://…`) ; défaut : variable TILO_BORNE_URL_PUBLIQUE.
    pub url_borne: Option<String>,
}

/// Filtre de l'inventaire des bornes.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FiltreBornes {
    /// Établissement ; vide : tous.
    pub etablissement: Option<String>,
}

/// Révocation d'une borne.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RevocationBorne {
    /// Identifiant (UUID) de la borne (voir bornes_lister).
    pub borne_id: String,
    /// Motif inscrit au JET (QR code perdu, table supprimée…).
    pub motif: String,
    /// Doit valoir `true` : la révocation est définitive (ajout seul).
    pub confirmer: Option<bool>,
}

fn erreur_depot(e: ErreurDepot) -> ErreurOutil {
    match e {
        ErreurDepot::Borne(m) => ErreurOutil::Saisie(m),
        autre => ErreurOutil::from(autre),
    }
}

fn vue(b: &Borne) -> Value {
    json!({
        "borne_id": b.borne_id,
        "etablissement": b.etablissement,
        "table": b.table,
        "libelle": b.libelle,
        "jeton_prefixe": b.jeton_prefixe,
        "enregistree_le": b.enregistree_le,
        "auteur": b.auteur,
        "active": b.active(),
        "revocation": b.revocation.as_ref().map(|r| json!({
            "revoquee_le": r.revoquee_le,
            "motif": r.motif,
            "auteur": r.auteur,
        })),
    })
}

/// URL de base retenue : paramètre, sinon variable d'environnement ; `https://` exigé (le jeton
/// ne circule jamais en clair), `http://` toléré seulement en boucle locale (développement).
fn url_base(parametre: Option<&str>) -> Result<Option<String>, ErreurOutil> {
    let non_vide = |u: &str| Some(u.trim().to_owned()).filter(|u| !u.is_empty());
    parametre
        .and_then(non_vide)
        .or_else(|| {
            std::env::var(VAR_URL_PUBLIQUE)
                .ok()
                .as_deref()
                .and_then(non_vide)
        })
        .map(|u| url_controlee(&u))
        .transpose()
}

/// Contrôle l'adresse après analyse, sur l'hôte exact : `localhost.exemple.com` n'est pas la
/// machine locale, et `localhost@exemple.com` non plus.
fn url_controlee(brute: &str) -> Result<String, ErreurOutil> {
    let refus = |m: &str| ErreurOutil::Saisie(format!("url_borne : {m}"));
    let url = url::Url::parse(brute).map_err(|_| refus("adresse illisible"))?;
    let locale = match url.host() {
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => return Err(refus("adresse sans hôte")),
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && locale) {
        return Err(refus(
            "https:// exigé (le jeton de la borne ne circule jamais en clair)",
        ));
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(refus("ni identifiant, ni paramètre, ni fragment"));
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// Enregistre une borne par table : jeton remis une seule fois, URL et QR code SVG. Toutes les
/// tables sont contrôlées avant la première écriture ; si une écriture échoue ensuite, les bornes
/// déjà créées sont rendues avec leurs jetons, qu'on ne pourrait plus relire.
pub async fn enregistrer(ctx: Contexte, p: EnregistrementBornes) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    if p.tables.is_empty() || p.tables.len() > TABLES_MAX {
        return Err(ErreurOutil::Saisie(format!(
            "tables : de 1 à {TABLES_MAX} par appel"
        )));
    }
    let demandes: Vec<DemandeBorne> = p
        .tables
        .iter()
        .map(|table| DemandeBorne {
            etablissement: p.etablissement.trim().to_owned(),
            table: table.trim().to_owned(),
            libelle: p.libelle.clone(),
        })
        .collect();
    let mut vues = std::collections::BTreeSet::new();
    for d in &demandes {
        d.controler().map_err(erreur_depot)?;
        if !vues.insert(d.table.as_str()) {
            return Err(ErreurOutil::Saisie(format!("table {} en double", d.table)));
        }
    }
    let base = url_base(p.url_borne.as_deref())?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let mut bornes = Vec::with_capacity(demandes.len());
    let mut interruption = None;
    for (rang, demande) in demandes.iter().enumerate() {
        let e = match registre
            .depot()
            .enregistrer_borne(serveur, demande, &auteur, maintenant()?)
            .await
            .map_err(erreur_depot)
        {
            Ok(e) => e,
            Err(e) if bornes.is_empty() => return Err(e),
            Err(e) => {
                interruption = Some(json!({
                    "motif": e.to_string(),
                    "tables_restantes": demandes
                        .iter()
                        .skip(rang)
                        .map(|d| d.table.as_str())
                        .collect::<Vec<_>>(),
                }));
                break;
            }
        };
        let url = base.as_deref().map(|b| crate::qr::url_borne(b, &e.jeton));
        // Un QR impossible à dessiner ne fait pas perdre le jeton : l'URL suffit à le refaire.
        let qr = url.as_deref().and_then(|u| crate::qr::qr_svg(u).ok());
        bornes.push(json!({
            "borne": vue(&e.borne),
            "jeton": e.jeton,
            "url": url,
            "qr_svg": qr,
            "jet_seq": e.jet_seq,
        }));
    }
    Ok(json!({
        "bornes": bornes,
        "interruption": interruption,
        "avertissement": "Jetons affichés une seule fois (seule leur empreinte SHA-512 est conservée) : \
            imprimer les QR codes maintenant ; un QR perdu se révoque (borne_revoquer) et se remplace.",
        "url_absente": base.is_none().then_some(
            "aucune URL publique (paramètre url_borne ou variable TILO_BORNE_URL_PUBLIQUE) : QR non produit"),
    }))
}

/// Inventaire des bornes (actives et révoquées), sans jeton.
pub async fn lister(ctx: Contexte, p: FiltreBornes) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    let registre = registre().await?;
    let filtre = p
        .etablissement
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let bornes = registre
        .depot()
        .bornes(filtre)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "bornes": bornes.iter().map(vue).collect::<Vec<_>>(),
        "actives": bornes.iter().filter(|b| b.active()).count(),
    }))
}

/// Révoque définitivement une borne (JET `PARAM_MODIFIE`) ; `confirmer = true`.
pub async fn revoquer(ctx: Contexte, p: RevocationBorne) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::CatalogueGerer)?;
    exiger_confirmation(p.confirmer, "révocation de borne")?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let b = registre
        .depot()
        .revoquer_borne(serveur, p.borne_id.trim(), &p.motif, &auteur, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({ "borne": vue(&b) }))
}

#[tool_router(router = outils_borne, vis = "pub(crate)")]
impl ServeurMcp {
    /// Enregistre une borne de commande par table (jeton remis une fois, URL et QR code SVG ; JET PARAM_MODIFIE).
    #[tool(
        name = "borne_enregistrer",
        annotations(
            title = "Enregistrer des bornes de table",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn borne_enregistrer(
        &self,
        Parameters(p): Parameters<EnregistrementBornes>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("borne_enregistrer", move |c| enregistrer(c, p))
            .await
    }

    /// Liste les bornes de table (actives et révoquées), sans jeton.
    #[tool(
        name = "bornes_lister",
        annotations(
            title = "Bornes de table",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn bornes_lister(
        &self,
        Parameters(p): Parameters<FiltreBornes>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("bornes_lister", move |c| lister(c, p)).await
    }

    /// Révoque définitivement une borne (QR perdu, table supprimée) ; confirmer=true ; JET PARAM_MODIFIE.
    #[tool(
        name = "borne_revoquer",
        annotations(
            title = "Révoquer une borne",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn borne_revoquer(
        &self,
        Parameters(p): Parameters<RevocationBorne>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("borne_revoquer", move |c| revoquer(c, p))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_url_publique_exige_https_hors_boucle_locale() {
        assert_eq!(
            url_base(Some("https://borne.exemple.fr/"))
                .ok()
                .flatten()
                .as_deref(),
            Some("https://borne.exemple.fr")
        );
        assert!(url_base(Some("http://borne.exemple.fr")).is_err());
        for locale in [
            "http://127.0.0.1:8444",
            "http://localhost:8444",
            "http://[::1]:8444",
        ] {
            assert!(url_base(Some(locale)).is_ok(), "{locale}");
        }
        for refusee in [
            "http://localhost.exemple.com",
            "http://127.0.0.1.exemple.com",
            "http://localhost@exemple.com",
            "http://localhost:8444@exemple.com",
            "https://compte:secret@exemple.com",
            "https://exemple.com/?t=1",
            "ftp://localhost",
            "https://",
        ] {
            assert!(url_base(Some(refusee)).is_err(), "{refusee}");
        }
    }
}
