// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! API des sites de vente en ligne, `/v1/web/{site}/…` (F-WEB-01 à F-WEB-04) ; contrat :
//! [`tilo_api_types::web`].
//!
//! - **Accès** : certificat client `WEB-<site>`, qui n'ouvre que les routes de son site et aucune
//!   route de poste ; un certificat de poste n'ouvre aucune de ces routes.
//! - **Calcul** : carte, panier et commande sont calculés ici par `tilo-carte` ; le total affiché au
//!   client, s'il est envoyé, est comparé et jamais facturé (TECH-RES-03).
//! - **Vente** : une commande payée en ligne est scellée dans `WEB-<site>` par
//!   [`tilo_poste_virtuel`] ([`paiement`], [`taches`]) ; une commande à payer au retrait n'écrit
//!   rien de fiscal, elle est encaissée par un poste (D-FON-03).
//! - **Site fermé** tant que mentions légales, conditions de vente et information sur les
//!   allergènes ne sont pas toutes définies. Le suivi des commandes déjà passées, les paiements et
//!   les tickets restent servis.

mod catalogue;
pub mod config;
mod cuisine;
pub mod paiement;
pub mod taches;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::de::DeserializeOwned;
use tilo_api_types::web::{
    CarteSiteDto, CommandeCreeeDto, CommandeSuivieDto, CreneauDto, CreneauxDto, DemandePanierDto,
    ENTETE_SUIVI, EtatCommandeDto, MENTION_AU_RETRAIT, MENTION_EN_LIGNE, MENTION_PANIER,
    ModePaiementDto, NouvelleCommandeDto, PaiementAOuvrirDto, SimulationPaiementDto, TextesSiteDto,
    TicketEnLigneDto, codes,
};
use tilo_carte::calcul::ErreurCalcul;
use tilo_carte::{CatalogueVente, Fuseau, InstantVente};
use tilo_domain::catalogue::TerritoireTva;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_poste_virtuel::{ErreurPosteVirtuel, PosteVirtuel};
use tilo_store_pg::suivi_web::TextesSite;
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, CommandeWeb, Creneau, EtatCommandeWeb, ModePaiementWeb,
    NouvelleCommandeWeb, ReceptionCommandeWeb,
};
use tilo_store_pg::{DepotPg, ErreurDepot};

use crate::{IdentiteClient, borner_lecture_du_corps, erreur_interne, erreur_registre, refus};
use paiement::{ErreurPrestataire, PrestatairePaiement, PrestataireSimule};

/// Taille maximale d'un corps : une commande de 60 lignes tient en quelques Ko.
const TAILLE_MAX: usize = 64 * 1024;
/// Commandes acceptées par minute et par site.
const PAR_MINUTE: usize = 60;
/// Commandes acceptées d'une même origine en [`FENETRE_MS`].
const PAR_ORIGINE: usize = 6;
/// Mémoire du limiteur (10 minutes).
const FENETRE_MS: i64 = 600_000;
/// Délai par défaut après la coupure avant de sceller `INCONNUE` une issue introuvable.
pub const DELAI_ISSUE_MS: i64 = 15 * 60_000;
/// Durée par défaut de tenue d'un créneau quand le prestataire est injoignable (minutes).
pub const TENUE_MAX_MIN: u16 = 60;

/// Horloge du serveur.
pub type Horloge = Arc<dyn Fn() -> Result<Horodatage, String> + Send + Sync>;

/// Vente en ligne d'un site : poste virtuel et prestataire.
pub struct VenteEnLigne {
    /// Source fiscale.
    pub source: SourceId,
    /// Poste virtuel.
    pub poste: PosteVirtuel,
    /// Prestataire de paiement.
    pub prestataire: Arc<dyn PrestatairePaiement>,
    /// Le même prestataire, s'il est simulé : ouvre la route de simulation.
    pub simule: Option<Arc<PrestataireSimule>>,
}

/// Site servi.
pub struct SiteServi {
    site: String,
    etablissement: String,
    territoire: TerritoireTva,
    /// Absente : seul le paiement au retrait est proposé.
    vente: Option<VenteEnLigne>,
    delai_issue_ms: i64,
    /// Minutes après la journée du créneau avant de clore une commande jamais retirée.
    cloture_retrait_min: u32,
    /// Tenue d'un créneau dont le paiement ne peut pas être relu, faute de prestataire joignable.
    tenue_max_ms: i64,
    jeux: Mutex<VecDeque<Arc<CatalogueVente>>>,
    recentes: Mutex<VecDeque<(i64, Option<String>)>>,
}

impl SiteServi {
    /// Site `site` de l'établissement `etablissement`.
    #[must_use]
    pub fn nouveau(
        site: &str,
        etablissement: &str,
        territoire: TerritoireTva,
        vente: Option<VenteEnLigne>,
        delai_issue_ms: i64,
    ) -> Self {
        SiteServi {
            site: site.to_owned(),
            etablissement: etablissement.to_owned(),
            territoire,
            vente,
            delai_issue_ms,
            cloture_retrait_min: 0,
            tenue_max_ms: i64::from(TENUE_MAX_MIN) * 60_000,
            jeux: Mutex::default(),
            recentes: Mutex::default(),
        }
    }

    /// Clôt une commande à payer au retrait et jamais retirée `minutes` après la fin de la journée
    /// de son créneau (défaut : aussitôt).
    #[must_use]
    pub fn avec_cloture_retrait(mut self, minutes: u32) -> Self {
        self.cloture_retrait_min = minutes;
        self
    }

    /// Durée maximale de tenue d'un créneau pendant une panne du prestataire (défaut
    /// [`TENUE_MAX_MIN`]) : la commande est peut-être payée, mais sa place ne reste pas prise
    /// indéfiniment. Au moins le délai d'expiration ordinaire.
    #[must_use]
    pub fn avec_tenue_max(mut self, minutes: u16) -> Self {
        self.tenue_max_ms = i64::from(minutes) * 60_000;
        self
    }

    /// Rend la dernière place prise par `origine` : la commande n'a pas été créée.
    fn rendre(&self, origine: Option<&str>) {
        let origine = origine_retenue(origine);
        let mut recentes = self.recentes.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = recentes.iter().rposition(|(_, o)| *o == origine) {
            recentes.remove(i);
        }
    }

    /// Admet une création de commande, dans la limite du site et de l'origine. Seules les demandes
    /// admises sont retenues : la mémoire est bornée.
    fn admettre(&self, origine: Option<&str>, maintenant_ms: i64) -> bool {
        let origine = origine_retenue(origine);
        let mut recentes = self.recentes.lock().unwrap_or_else(PoisonError::into_inner);
        let depuis = |fenetre: i64| maintenant_ms.saturating_sub(fenetre);
        recentes.retain(|(t, _)| *t > depuis(FENETRE_MS));
        let minute = recentes.iter().filter(|(t, _)| *t > depuis(60_000)).count();
        let meme = recentes
            .iter()
            .filter(|(_, o)| o.is_some() && *o == origine)
            .count();
        if minute >= PAR_MINUTE || meme >= PAR_ORIGINE {
            return false;
        }
        recentes.push_back((maintenant_ms, origine));
        true
    }

    /// Libellé et textes du site ; refus `SITE_FERME` s'il est inactif ou incomplet.
    async fn ouvert(&self, depot: &DepotPg) -> Result<(String, TextesSite), ErreurWeb> {
        let (etablissement, libelle) = depot
            .site_actif(&self.site)
            .await?
            .ok_or_else(ErreurWeb::ferme)?;
        if etablissement != self.etablissement {
            return Err(ErreurWeb::interne(format!(
                "site {} rattaché à {etablissement}, configuré pour {}",
                self.site, self.etablissement
            )));
        }
        let textes = depot
            .textes_site(&self.site)
            .await?
            .ok_or_else(ErreurWeb::ferme)?;
        Ok((libelle, textes))
    }

    fn vente(&self) -> Result<&VenteEnLigne, ErreurWeb> {
        self.vente.as_ref().ok_or_else(|| {
            ErreurWeb::refus(
                StatusCode::CONFLICT,
                codes::PAIEMENT_REFUSE,
                "ce site n'encaisse pas en ligne",
            )
        })
    }
}

/// Étiquette d'origine gardée en mémoire, de longueur bornée.
fn origine_retenue(origine: Option<&str>) -> Option<String> {
    origine.map(|o| o.chars().take(128).collect())
}

/// État partagé des sites.
#[derive(Clone)]
pub struct EtatWeb {
    /// Registre.
    pub depot: Arc<DepotPg>,
    /// Sites servis, par code.
    pub sites: Arc<BTreeMap<String, SiteServi>>,
    /// Exige l'identité mTLS (production).
    pub exiger_mtls: bool,
    /// Horloge.
    pub horloge: Horloge,
}

/// Erreurs des routes et des travaux des sites.
#[derive(Debug, thiserror::Error)]
pub enum ErreurWeb {
    /// Vente en ligne.
    #[error(transparent)]
    Vente(#[from] ErreurPosteVirtuel),
    /// Registre.
    #[error(transparent)]
    Depot(#[from] ErreurDepot),
    /// Prestataire.
    #[error(transparent)]
    Prestataire(#[from] ErreurPrestataire),
    /// Calcul.
    #[error(transparent)]
    Calcul(#[from] ErreurCalcul),
    /// Refus adressé au site.
    #[error("{motif}")]
    Refus {
        /// Statut HTTP.
        statut: StatusCode,
        /// Code ([`codes`]).
        code: &'static str,
        /// Motif.
        motif: String,
    },
    /// Anomalie du serveur.
    #[error("{0}")]
    Interne(String),
}

impl ErreurWeb {
    fn interne(e: impl ToString) -> Self {
        ErreurWeb::Interne(e.to_string())
    }

    fn refus(statut: StatusCode, code: &'static str, motif: impl Into<String>) -> Self {
        ErreurWeb::Refus {
            statut,
            code,
            motif: motif.into(),
        }
    }

    fn ferme() -> Self {
        Self::refus(
            StatusCode::SERVICE_UNAVAILABLE,
            codes::SITE_FERME,
            "le site n'est pas ouvert aux commandes",
        )
    }

    fn inconnue() -> Self {
        Self::refus(
            StatusCode::NOT_FOUND,
            codes::COMMANDE_INCONNUE,
            "commande inconnue",
        )
    }
}

impl IntoResponse for ErreurWeb {
    fn into_response(self) -> Response {
        match &self {
            ErreurWeb::Refus {
                statut,
                code,
                motif,
            } => refus(*statut, code, motif.clone()),
            ErreurWeb::Depot(ErreurDepot::VenteEnLigne(m))
            | ErreurWeb::Calcul(ErreurCalcul::Saisie(m)) => {
                refus(StatusCode::UNPROCESSABLE_ENTITY, codes::SAISIE, m.clone())
            }
            ErreurWeb::Prestataire(ErreurPrestataire::Notification) => refus(
                StatusCode::UNAUTHORIZED,
                codes::NOTIFICATION,
                self.to_string(),
            ),
            ErreurWeb::Prestataire(_)
            | ErreurWeb::Vente(
                ErreurPosteVirtuel::ClotureDifferee { .. }
                | ErreurPosteVirtuel::ExerciceNonRegle(_),
            ) => {
                tracing::warn!(erreur = %self, "paiement en ligne momentanément indisponible");
                refus(
                    StatusCode::SERVICE_UNAVAILABLE,
                    codes::PAIEMENT_INDISPONIBLE,
                    "paiement en ligne momentanément indisponible",
                )
            }
            ErreurWeb::Vente(ErreurPosteVirtuel::TicketAbsent) => {
                refus(StatusCode::CONFLICT, codes::TICKET_ABSENT, self.to_string())
            }
            ErreurWeb::Vente(ErreurPosteVirtuel::DuplicataResponsable(_)) => refus(
                StatusCode::CONFLICT,
                codes::DUPLICATA_RESPONSABLE,
                self.to_string(),
            ),
            ErreurWeb::Depot(e) | ErreurWeb::Vente(ErreurPosteVirtuel::Depot(e)) => {
                erreur_registre(e)
            }
            autre => erreur_interne(autre),
        }
    }
}

/// Instant décalé de `ms` millisecondes.
fn decaler(h: Horodatage, ms: i64) -> Result<Horodatage, ErreurWeb> {
    h.ms_unix()
        .checked_add(ms)
        .and_then(|t| Horodatage::depuis_ms_unix(t).ok())
        .ok_or_else(|| ErreurWeb::interne("instant hors plage"))
}

/// Instant de vente à l'heure locale des établissements (métropole et Corse).
fn instant(h: Horodatage) -> InstantVente {
    InstantVente {
        ms_unix: h.ms_unix(),
        tz_min: Fuseau::Paris.decalage_min(h.ms_unix()),
    }
}

fn lire<T: DeserializeOwned>(corps: &[u8]) -> Result<T, ErreurWeb> {
    serde_json::from_slice(corps)
        .map_err(|e| ErreurWeb::refus(StatusCode::BAD_REQUEST, "REQUETE", e.to_string()))
}

impl EtatWeb {
    fn maintenant(&self) -> Result<Horodatage, ErreurWeb> {
        (self.horloge)().map_err(ErreurWeb::Interne)
    }

    /// Site de l'URL, contrôlé contre l'identité mTLS. L'identité est vérifiée d'abord : un
    /// certificat n'apprend rien d'un autre site.
    async fn site(
        &self,
        site: &str,
        identite: Option<&IdentiteClient>,
    ) -> Result<&SiteServi, ErreurWeb> {
        let interdit =
            |motif: &str| ErreurWeb::refus(StatusCode::FORBIDDEN, "IDENTITE", motif.to_owned());
        match identite {
            Some(IdentiteClient(id)) if id.as_str().strip_prefix("WEB-") == Some(site) => {
                if self.depot.tete(id).await?.is_some_and(|t| t.bloquee) {
                    return Err(ErreurWeb::refus(
                        StatusCode::LOCKED,
                        "SOURCE_BLOQUEE",
                        "source bloquée : intervention humaine requise",
                    ));
                }
            }
            Some(IdentiteClient(id)) => {
                tracing::warn!(certificat = %id, site, "accès à un site refusé");
                return Err(interdit("le certificat client n'est pas celui de ce site"));
            }
            None if self.exiger_mtls => return Err(interdit("certificat client exigé")),
            None => {}
        }
        self.sites.get(site).ok_or_else(|| {
            ErreurWeb::refus(StatusCode::NOT_FOUND, "SITE_INCONNU", "site non servi")
        })
    }

    /// Commande dont le secret de suivi est présenté.
    async fn suivie(
        &self,
        site: &SiteServi,
        id: &str,
        entetes: &HeaderMap,
    ) -> Result<CommandeWeb, ErreurWeb> {
        let secret = entetes
            .get(ENTETE_SUIVI)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(ErreurWeb::inconnue)?;
        self.depot
            .commande_web_suivie(&site.site, id, secret)
            .await?
            .ok_or_else(ErreurWeb::inconnue)
    }
}

/// Routes des sites ; se fusionne avec [`crate::routeur`].
pub fn routeur(etat: EtatWeb) -> Router {
    Router::new()
        .route("/v1/web/{site}/carte", get(carte))
        .route("/v1/web/{site}/panier", post(panier))
        .route("/v1/web/{site}/creneaux", get(creneaux))
        .route("/v1/web/{site}/commandes", post(commander))
        .route("/v1/web/{site}/commandes/{id}", get(suivre))
        .route("/v1/web/{site}/commandes/{id}/paiement", post(payer))
        .route("/v1/web/{site}/commandes/{id}/ticket", post(ticket))
        .route("/v1/web/{site}/paiements/notification", post(notifier))
        .route("/v1/web/{site}/paiements/simulation", post(simuler))
        .layer(middleware::from_fn(|r, suite| {
            borner_lecture_du_corps(r, suite, TAILLE_MAX)
        }))
        .layer(DefaultBodyLimit::max(TAILLE_MAX))
        .with_state(etat)
}

type Identite = Option<Extension<IdentiteClient>>;

async fn carte(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
) -> Result<Json<CarteSiteDto>, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let (libelle, t) = s.ouvert(&etat.depot).await?;
    let carte = s
        .catalogue_courant(&etat.depot)
        .await?
        .carte(instant(etat.maintenant()?))?;
    let mut modes_paiement = vec![ModePaiementDto::AuRetrait];
    if s.vente.is_some() {
        modes_paiement.insert(0, ModePaiementDto::EnLigne);
    }
    Ok(Json(CarteSiteDto {
        libelle,
        carte,
        textes: TextesSiteDto {
            mentions_legales: t.mentions_legales,
            conditions_vente: t.conditions_vente,
            information_allergenes: t.information_allergenes,
        },
        modes_paiement,
    }))
}

async fn panier(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
    corps: Bytes,
) -> Result<Response, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    s.ouvert(&etat.depot).await?;
    let demande: DemandePanierDto = lire(&corps)?;
    let mut calcule = s
        .catalogue_courant(&etat.depot)
        .await?
        .calculer(&demande.lignes, instant(etat.maintenant()?))?;
    let mention = if s.vente.is_some() {
        MENTION_PANIER
    } else {
        MENTION_AU_RETRAIT
    };
    mention.clone_into(&mut calcule.mention);
    Ok(Json(calcule).into_response())
}

async fn creneaux(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
    Query(parametres): Query<BTreeMap<String, String>>,
) -> Result<Json<CreneauxDto>, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    s.ouvert(&etat.depot).await?;
    let maintenant = etat.maintenant()?;
    let jour = parametres
        .get("jour")
        .and_then(|j| DateMetier::depuis_texte(j).ok())
        .ok_or_else(|| {
            ErreurWeb::refus(
                StatusCode::BAD_REQUEST,
                "REQUETE",
                "paramètre jour attendu (AAAA-MM-JJ)",
            )
        })?;
    let libres = etat
        .depot
        .creneaux_libres(&s.site, jour, maintenant)
        .await?;
    let catalogue = s.catalogue_courant(&etat.depot).await?;
    let tenables = cuisine::creneaux_tenables(
        &etat.depot,
        &s.etablissement,
        &catalogue,
        libres,
        maintenant,
    )
    .await?;
    Ok(Json(CreneauxDto {
        jour: jour.en_texte(),
        creneaux: tenables.iter().map(|c| creneau_dto(&c.creneau)).collect(),
    }))
}

pub(crate) fn creneau_dto(c: &Creneau) -> CreneauDto {
    CreneauDto {
        debut: c.debut.en_rfc3339(),
        fin: c.fin.en_rfc3339(),
    }
}

pub(crate) const fn etat_dto(e: EtatCommandeWeb) -> EtatCommandeDto {
    match e {
        EtatCommandeWeb::EnPaiement => EtatCommandeDto::EnPaiement,
        EtatCommandeWeb::Payee => EtatCommandeDto::Payee,
        EtatCommandeWeb::PayeeARetirer => EtatCommandeDto::PayeeARetirer,
        EtatCommandeWeb::EnPreparation => EtatCommandeDto::EnPreparation,
        EtatCommandeWeb::Prete => EtatCommandeDto::Prete,
        EtatCommandeWeb::Retiree => EtatCommandeDto::Retiree,
        EtatCommandeWeb::Expiree => EtatCommandeDto::Expiree,
        EtatCommandeWeb::Annulee => EtatCommandeDto::Annulee,
    }
}

pub(crate) const fn mode_dto(m: ModePaiementWeb) -> ModePaiementDto {
    match m {
        ModePaiementWeb::EnLigne => ModePaiementDto::EnLigne,
        ModePaiementWeb::AuRetrait => ModePaiementDto::AuRetrait,
    }
}

async fn commande_dto(s: &SiteServi, c: &CommandeWeb) -> Result<CommandeSuivieDto, ErreurWeb> {
    let ticket_disponible = match (c.mode, &c.ticket, &s.vente) {
        (ModePaiementWeb::EnLigne, Some(t), Some(v)) => v.poste.ticket_remettable(t.seq).await?,
        _ => false,
    };
    Ok(CommandeSuivieDto {
        commande_id: c.commande_id.clone(),
        numero: c.numero,
        etat: etat_dto(c.etat),
        mode: mode_dto(c.mode),
        lignes: c.lignes.clone(),
        total_ttc: c.total_ttc,
        recue_le: c.recue_le.en_rfc3339(),
        creneau: creneau_dto(&c.creneau),
        ticket_disponible,
        mention: match c.mode {
            ModePaiementWeb::EnLigne => MENTION_EN_LIGNE,
            ModePaiementWeb::AuRetrait => MENTION_AU_RETRAIT,
        }
        .to_owned(),
    })
}

async fn commander(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
    corps: Bytes,
) -> Result<Response, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let d: NouvelleCommandeDto = lire(&corps)?;
    let maintenant = etat.maintenant()?;
    let creneau_debut = Horodatage::depuis_rfc3339(&d.creneau_debut).map_err(|e| {
        ErreurWeb::refus(
            StatusCode::UNPROCESSABLE_ENTITY,
            codes::SAISIE,
            format!("créneau : {e}"),
        )
    })?;
    let mode = match d.mode {
        ModePaiementDto::EnLigne => ModePaiementWeb::EnLigne,
        ModePaiementDto::AuRetrait => ModePaiementWeb::AuRetrait,
    };
    let cle = CleCommandeWeb::nouvelle(&d.cle, &d.lignes, creneau_debut, mode)?;
    // Un renvoi aboutit toujours, même si le site a fermé ou la carte changé entre-temps.
    let reception = match etat.depot.commande_web_deja_recue(&s.site, &cle).await? {
        Some(r) => r,
        None => {
            s.ouvert(&etat.depot).await?;
            if mode == ModePaiementWeb::EnLigne {
                s.vente()?;
            }
            let catalogue = s.catalogue_courant(&etat.depot).await?;
            if !catalogue
                .jeu_hash()
                .en_hex()
                .eq_ignore_ascii_case(&d.jeu_hash)
            {
                return Err(ErreurWeb::refus(
                    StatusCode::CONFLICT,
                    codes::CARTE_CHANGEE,
                    "la carte a changé : le panier est à recalculer",
                ));
            }
            let local = instant(maintenant);
            let p = catalogue.calculer(&d.lignes, local)?;
            if d.total_affiche.is_some_and(|t| t != p.total_ttc) {
                return Err(ErreurWeb::refus(
                    StatusCode::CONFLICT,
                    codes::CARTE_CHANGEE,
                    "un prix a changé : le panier est à recalculer",
                ));
            }
            // Compté après le contrôle de la saisie : une faute de frappe n'est pas un essai.
            let origine = d.origine.as_deref();
            if !s.admettre(origine, maintenant.ms_unix()) {
                return Err(limite());
            }
            let r = etat
                .depot
                .creer_commande_web(&NouvelleCommandeWeb {
                    site: s.site.clone(),
                    cle,
                    mode,
                    lignes: p.lignes,
                    total_ttc: p.total_ttc,
                    jeu_hash: p.jeu_hash,
                    creneau_debut,
                    client: ClientWeb {
                        nom: d.nom,
                        telephone: d.telephone,
                    },
                    recue_le: maintenant,
                    tz_min: local.tz_min,
                })
                .await;
            if matches!(r, Err(_) | Ok(ReceptionCommandeWeb::CreneauIndisponible)) {
                s.rendre(origine);
            }
            r?
        }
    };
    let (statut, mut c) = match reception {
        ReceptionCommandeWeb::Nouvelle(c) => (StatusCode::CREATED, c),
        ReceptionCommandeWeb::DejaRecue(c) => (StatusCode::OK, c),
        ReceptionCommandeWeb::CleReutilisee => {
            return Err(ErreurWeb::refus(
                StatusCode::CONFLICT,
                codes::CLE_REUTILISEE,
                "clé d'envoi déjà employée pour une autre commande",
            ));
        }
        ReceptionCommandeWeb::CreneauIndisponible => {
            return Err(ErreurWeb::refus(
                StatusCode::CONFLICT,
                codes::CRENEAU_INDISPONIBLE,
                "ce créneau n'est plus disponible",
            ));
        }
        ReceptionCommandeWeb::Limite => return Err(limite()),
    };
    let secret = etat
        .depot
        .delivrer_secret_suivi(&c.commande_id, maintenant)
        .await?;
    let mut paiement = None;
    if c.etat == EtatCommandeWeb::EnPaiement
        && let Some(v) = &s.vente
    {
        // Commande enregistrée : un prestataire indisponible n'empêche pas de la rendre.
        match s.reprendre_ou_ouvrir(&etat.depot, v, &c, maintenant).await {
            Ok(p) => paiement = Some(p),
            Err(e) => {
                tracing::warn!(site = %s.site, commande = %c.commande_id, erreur = %e,
                    "paiement non ouvert");
                // Un paiement précédent a pu être conclu : la commande est rendue à jour.
                if let Some(relue) = etat.depot.commande_web(&s.site, &c.commande_id).await? {
                    c = relue;
                }
            }
        }
    }
    Ok((
        statut,
        Json(CommandeCreeeDto {
            commande: commande_dto(s, &c).await?,
            secret,
            paiement,
        }),
    )
        .into_response())
}

fn limite() -> ErreurWeb {
    ErreurWeb::refus(
        StatusCode::TOO_MANY_REQUESTS,
        codes::LIMITE,
        "trop de commandes en attente : réessayer plus tard",
    )
}

async fn suivre(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path((site, id)): Path<(String, String)>,
    entetes: HeaderMap,
) -> Result<Json<CommandeSuivieDto>, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let c = etat.suivie(s, &id, &entetes).await?;
    Ok(Json(commande_dto(s, &c).await?))
}

async fn payer(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path((site, id)): Path<(String, String)>,
    entetes: HeaderMap,
) -> Result<Json<PaiementAOuvrirDto>, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let c = etat.suivie(s, &id, &entetes).await?;
    let v = s.vente()?;
    let p = s
        .reprendre_ou_ouvrir(&etat.depot, v, &c, etat.maintenant()?)
        .await?;
    Ok(Json(p))
}

async fn ticket(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path((site, id)): Path<(String, String)>,
    entetes: HeaderMap,
) -> Result<Json<TicketEnLigneDto>, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let c = etat.suivie(s, &id, &entetes).await?;
    if c.mode != ModePaiementWeb::EnLigne {
        return Err(ErreurPosteVirtuel::TicketAbsent.into());
    }
    let t = s
        .vente()?
        .poste
        .remettre_ticket(&c.commande_id, etat.maintenant()?)
        .await?;
    Ok(Json(TicketEnLigneDto {
        numero: t.numero,
        texte: t.texte,
        duplicata: t.duplicata,
    }))
}

/// Relit chez le prestataire la transaction désignée et en tire les conséquences. Une erreur est
/// rendue au prestataire, qui renotifie ; la passe périodique reprend de toute façon.
async fn relire(etat: &EtatWeb, s: &SiteServi, transaction_id: &str) -> Result<(), ErreurWeb> {
    let v = s.vente()?;
    match v.poste.paiement(transaction_id).await? {
        Some(p) if p.sens == tilo_fiscal::paiement::SensPaiement::Debit => {
            s.conclure(&etat.depot, v, &p, etat.maintenant()?).await?;
        }
        _ => tracing::warn!(site = %s.site, "notification sans paiement correspondant"),
    }
    Ok(())
}

async fn notifier(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
    entetes: HeaderMap,
    corps: Bytes,
) -> Result<StatusCode, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let transaction_id = s
        .vente()?
        .prestataire
        .verifier_notification(&entetes, &corps)?;
    relire(&etat, s, &transaction_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn simuler(
    State(etat): State<EtatWeb>,
    identite: Identite,
    Path(site): Path<String>,
    corps: Bytes,
) -> Result<StatusCode, ErreurWeb> {
    let s = etat.site(&site, identite.as_deref()).await?;
    let simule = s
        .vente
        .as_ref()
        .and_then(|v| v.simule.as_ref())
        .ok_or_else(|| {
            ErreurWeb::refus(StatusCode::NOT_FOUND, "REQUETE", "aucun prestataire simulé")
        })?;
    let d: SimulationPaiementDto = lire(&corps)?;
    if !simule.decider(&d.transaction_id, d.issue, None) {
        return Err(ErreurWeb::refus(
            StatusCode::CONFLICT,
            codes::PAIEMENT_REFUSE,
            "transaction inconnue ou déjà décidée",
        ));
    }
    relire(&etat, s, &d.transaction_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
