// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Sites servis, décrits par un fichier JSON (`TILO_SITES`). Il cite des chemins de clés, jamais
//! leur contenu ; chaque clé est lue par [`tilo_tls::fichiers::lire_secret`], qui refuse un fichier
//! lisible par d'autres comptes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use tilo_carte::Fuseau;
use tilo_domain::catalogue::TerritoireTva;
use tilo_fiscal::cloture::{Exercice, ParametresCloture};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::paiement::TerminalRef;
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;
use tilo_poste_virtuel::{ClesPosteVirtuel, PosteVirtuel, ReglagesPosteVirtuel};
use tilo_scellement::moteur::ParametresMoteur;
use tilo_store_pg::{ChaineServeur, DepotPg};

use super::paiement::{PrestatairePaiement, PrestataireSimule};
use super::{DELAI_ISSUE_MS, SiteServi, VenteEnLigne};

/// Fichier des sites.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSites {
    /// Sites.
    pub sites: Vec<ConfigSite>,
}

/// Un site.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSite {
    /// Code du site : source fiscale et certificat `WEB-<site>`.
    pub site: String,
    /// Établissement de retrait (code du référentiel).
    pub etablissement: String,
    /// Territoire de TVA (`METROPOLE` par défaut, `CORSE`).
    #[serde(default)]
    pub territoire: Territoire,
    /// Minutes après la fin de la journée du créneau avant de clore une commande à payer au retrait
    /// que personne n'est venu chercher (0 par défaut).
    #[serde(default)]
    pub cloture_retrait_min: u16,
    /// Vente en ligne. Absente : paiement au retrait seulement.
    #[serde(default)]
    pub vente: Option<ConfigVente>,
}

/// Territoire de TVA servi par les sites : ceux qui partagent l'heure de Paris.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Territoire {
    /// Métropole.
    #[default]
    Metropole,
    /// Corse.
    Corse,
}

/// Poste virtuel et prestataire d'un site.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigVente {
    /// SIRET de l'établissement.
    pub siret: String,
    /// Nom imprimé sur les tickets.
    pub nom: String,
    /// Adresse imprimée sur les tickets.
    pub adresse: String,
    /// Libellé du poste virtuel.
    pub libelle: String,
    /// Clé ML-DSA-87 (PKCS#8 DER), propre au site.
    pub cle_mldsa87: PathBuf,
    /// Clé ECDSA P-384 (PKCS#8 DER), propre au site.
    pub cle_ecdsa_p384: PathBuf,
    /// Mise en service (`AAAA-MM-JJ`).
    pub mise_en_service: String,
    /// Exercices, dans l'ordre : celui de la mise en service, puis les suivants.
    pub exercices: Vec<ConfigExercice>,
    /// Attente après la coupure avant de sceller `INCONNUE` un paiement sans issue (minutes).
    #[serde(default)]
    pub delai_issue_min: Option<u16>,
    /// Prestataire de paiement.
    pub prestataire: ConfigPrestataire,
}

/// Exercice comptable.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigExercice {
    /// Identifiant.
    pub id: String,
    /// Premier jour.
    pub debut: String,
    /// Dernier jour.
    pub fin: String,
}

/// Prestataire de paiement. Aucun prestataire réel n'est encore intégré (D-FON-09).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum ConfigPrestataire {
    /// Simulé : refusé en production.
    Simule {
        /// Fichier du secret des notifications (32 octets au moins).
        secret: PathBuf,
    },
}

/// Ce que tous les sites partagent.
pub struct Contexte<'a> {
    /// Registre.
    pub depot: &'a Arc<DepotPg>,
    /// Chaîne du serveur.
    pub serveur: &'a ChaineServeur,
    /// Entreprise.
    pub siren: Siren,
    /// Version logicielle (CLAUDE.md règle 10).
    pub version: VersionLogicielle,
    /// Production : aucun prestataire simulé.
    pub production: bool,
    /// Instant d'ouverture.
    pub maintenant: Horodatage,
}

impl ConfigSites {
    /// Lit le fichier des sites.
    pub fn lire(chemin: &Path) -> Result<Self, String> {
        let octets = std::fs::read(chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
        serde_json::from_slice(&octets).map_err(|e| format!("{} : {e}", chemin.display()))
    }

    /// Ouvre chaque site et son poste virtuel.
    pub async fn ouvrir(self, ctx: &Contexte<'_>) -> Result<BTreeMap<String, SiteServi>, String> {
        let mut sites = BTreeMap::new();
        for c in self.sites {
            let nom = c.site.clone();
            let site = c
                .ouvrir(ctx)
                .await
                .map_err(|e| format!("site {nom} : {e}"))?;
            if sites.insert(nom.clone(), site).is_some() {
                return Err(format!("site {nom} décrit deux fois"));
            }
        }
        Ok(sites)
    }
}

fn date(texte: &str) -> Result<DateMetier, String> {
    DateMetier::depuis_texte(texte).map_err(|e| format!("{texte} : {e}"))
}

fn secret(chemin: &Path) -> Result<Vec<u8>, String> {
    tilo_tls::fichiers::lire_secret(chemin)
        .map_err(|e| format!("lecture de {} : {e}", chemin.display()))
}

impl ConfigSite {
    async fn ouvrir(self, ctx: &Contexte<'_>) -> Result<SiteServi, String> {
        let source = SourceId::nouveau(&format!("WEB-{}", self.site)).map_err(|e| e.to_string())?;
        let delai_ms = self
            .vente
            .as_ref()
            .and_then(|v| v.delai_issue_min)
            .map_or(DELAI_ISSUE_MS, |m| i64::from(m) * 60_000);
        let vente = match self.vente {
            Some(v) => Some(v.ouvrir(source, ctx).await?),
            None => None,
        };
        Ok(SiteServi::nouveau(
            &self.site,
            &self.etablissement,
            match self.territoire {
                Territoire::Metropole => TerritoireTva::Metropole,
                Territoire::Corse => TerritoireTva::Corse,
            },
            vente,
            delai_ms,
        )
        .avec_cloture_retrait(u32::from(self.cloture_retrait_min)))
    }
}

impl ConfigVente {
    async fn ouvrir(self, source: SourceId, ctx: &Contexte<'_>) -> Result<VenteEnLigne, String> {
        let texte = |e: &dyn core::fmt::Display| e.to_string();
        let simule = match &self.prestataire {
            ConfigPrestataire::Simule { secret: chemin } => {
                let octets = secret(chemin)?;
                if octets.len() < 32 {
                    return Err(format!(
                        "{} : secret de 32 octets au moins",
                        chemin.display()
                    ));
                }
                Arc::new(
                    PrestataireSimule::nouveau(&octets, ctx.production).map_err(|e| texte(&e))?,
                )
            }
        };
        let mut exercices = self
            .exercices
            .iter()
            .map(|e| {
                Ok(Exercice {
                    id: e.id.clone(),
                    debut: date(&e.debut)?,
                    fin: date(&e.fin)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?
            .into_iter();
        let exercice = exercices.next().ok_or("un exercice au moins est attendu")?;
        let poste = PosteVirtuel::ouvrir(
            Arc::clone(ctx.depot),
            ctx.serveur,
            ClesPosteVirtuel {
                source: source.clone(),
                pq: SignataireMlDsa87::depuis_pkcs8(&secret(&self.cle_mldsa87)?)
                    .map_err(|e| texte(&e))?,
                cl: SignataireEcdsaP384::depuis_pkcs8(&secret(&self.cle_ecdsa_p384)?)
                    .map_err(|e| texte(&e))?,
            },
            ParametresMoteur {
                etablissement: Etablissement {
                    siren: ctx.siren.clone(),
                    siret: self.siret,
                    nom: self.nom,
                    adresse: self.adresse,
                },
                exercice,
                mise_en_service: date(&self.mise_en_service)?,
                parametres: ParametresCloture {
                    fuseau: "Europe/Paris".to_owned(),
                    heure_coupure: "00:00".to_owned(),
                    version_param: 1,
                },
            },
            ReglagesPosteVirtuel {
                libelle: self.libelle,
                fuseau: Fuseau::Paris,
                exercices_suivants: exercices.collect(),
                prestataire: TerminalRef {
                    code: simule.code().to_owned(),
                    protocole: simule.protocole().to_owned(),
                    mode_test: simule.mode_test(),
                },
                version: ctx.version.clone(),
                justification_version: None,
            },
            ctx.maintenant,
        )
        .await
        .map_err(|e| texte(&e))?;
        Ok(VenteEnLigne {
            source,
            poste,
            prestataire: simule.clone(),
            simule: Some(simule),
        })
    }
}
