// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Serveur MCP (`rmcp`) : routeur d'outils (`#[tool_router]`), contrôle d'identité à chaque appel
//! et rendu des résultats (contenu structuré JSON, erreurs d'outil `isError`). La journalisation
//! technique (`tracing`, sur la sortie d'erreur) est distincte du JET.

use std::future::Future;
use std::sync::Arc;

use app::services::jetons;
use laravel::Application;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData, ServerHandler, tool, tool_handler, tool_router};
use serde_json::Value;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::CodeJet;

use crate::archivage::Archivage;
use crate::config::ConfigMcp;
use crate::contexte::{Contexte, ORIGINE, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::{
    ArretPromotion, ChangementPrix, ChangementRole, CorrectionPromotion, CreationArticle,
    CreationCategorie, CreationCompte, CreationEtablissement, CreationListe, Enregistrement,
    EnrolementPoste, EtablissementFacultatif, EtatCompte, FiltresClotures, FiltresJet,
    FiltresListe, IdArticle, ModificationArticle, ModificationCategorie, Periode,
    ProductionArchive, Promotion, PropositionClasse, PropositionRegleTva, PropositionTaux,
    Publication, RefusPropositions, RemplacementPoste, ReservationCategorie, Seuil,
    SourceFacultative, ValidationPropositions, VerificationArchive,
};
use crate::{consultation, diagnostic, gestion, justification, organisation};

/// Instructions données à l'agent à l'initialisation.
pub const INSTRUCTIONS: &str = "Serveur d'administration de Tilo (caisse conforme CGI art. 286 I 3° bis). \
Vous agissez sous l'identité d'un compte back-office (outil identite). Données fiscales en ajout seul : \
aucune suppression ni modification d'une vente validée ; toute écriture crée une nouvelle version, \
inscrite au JET avec l'auteur MCP:<compte>. Classes fiscales, taux et matrice de TVA : proposition \
groupée en lot (paramètre lot), puis une seule décision par lot : par un humain au back-office \
(politique HUMAIN, défaut) ou par propositions_valider (politique AGENT_MANDATE, voir identite). Publication et archivage : confirmer=true après relecture \
(catalogue_apercu). Montants saisis en euros (« 1,80 »), jamais de flottant. Magasins : etablissement_creer puis \
poste_enroler (clés, certificat mTLS et configuration du poste préparés sans manipulation), catalogue_publier \
publie un jeu par établissement. Caisse figée ou perdue : poste_remplacer (confirmer=true ; motif, responsable et \
constat de perte déclarés par un responsable, jamais supposés).";

/// Erreur de démarrage.
#[derive(Debug, thiserror::Error)]
pub enum ErreurDemarrage {
    /// Jeton refusé.
    #[error("authentification du jeton de service : {0}")]
    Jeton(#[from] jetons::ErreurJeton),
    /// La trace de la session est exigée et n'a pas pu être inscrite.
    #[error("session refusée, JET CONNEXION impossible : {0}")]
    Jet(String),
}

/// Serveur MCP d'administration.
#[derive(Clone)]
pub struct ServeurMcp {
    app: Application,
    compte_id: u64,
    jeton_id: u64,
    config: Arc<ConfigMcp>,
    archivage: Arc<dyn Archivage>,
    tool_router: ToolRouter<Self>,
}

impl ServeurMcp {
    /// Authentifie le jeton (Argon2id) dans l'application, inscrit le JET `CONNEXION` de la
    /// session de service (méthode `JETON_SERVICE`, terminal `MCP`) et prépare le routeur. Comme
    /// au back-office, pas de session sans trace en production ou dès que la chaîne serveur est
    /// configurée ; sinon (développement) l'absence de trace est seulement signalée.
    pub async fn demarrer(
        app: Application,
        jeton: &str,
        mut config: ConfigMcp,
        archivage: Arc<dyn Archivage>,
    ) -> Result<Self, ErreurDemarrage> {
        config.siren = app
            .config()
            .section::<app::config::tilo::TiloConfig>()
            .siren
            .clone()
            .filter(|s| !s.is_empty());
        let jeton = jeton.to_owned();
        let identite = app
            .scope(async move || jetons::authentifier(&jeton).await)
            .await?;
        let (compte_id, jeton_id) = (identite.compte.id, identite.jeton.id);
        let serveur = ServeurMcp {
            app,
            compte_id,
            jeton_id,
            config: Arc::new(config),
            archivage,
            tool_router: Self::tool_router()
                + Self::outils_borne()
                + Self::outils_restauration()
                + Self::outils_cuisine()
                + Self::outils_site()
                + Self::outils_facturation(),
        };
        let ctx = serveur.contexte(identite);
        serveur
            .app
            .scope(async move || {
                journaliser_connexion(&ctx).await?;
                journaliser_politique(&ctx).await;
                Ok::<_, ErreurDemarrage>(())
            })
            .await?;
        Ok(serveur)
    }

    fn contexte(&self, identite: jetons::Identite) -> Contexte {
        Contexte {
            identite,
            config: Arc::clone(&self.config),
            archivage: Arc::clone(&self.archivage),
        }
    }

    /// Exécute un outil dans l'application : identité relue, corps, rendu, journal technique.
    pub(crate) async fn executer<F, Fut>(
        &self,
        outil: &'static str,
        corps: F,
    ) -> Result<CallToolResult, ErrorData>
    where
        F: FnOnce(Contexte) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, ErreurOutil>> + Send + 'static,
    {
        let (compte_id, jeton_id) = (self.compte_id, self.jeton_id);
        let config = Arc::clone(&self.config);
        let archivage = Arc::clone(&self.archivage);
        let resultat = self
            .app
            .scope(async move || {
                let identite = jetons::recharger(compte_id, jeton_id).await?;
                corps(Contexte {
                    identite,
                    config,
                    archivage,
                })
                .await
            })
            .await;
        match resultat {
            Ok(valeur) => {
                tracing::info!(outil, compte_id, "outil MCP exécuté");
                Ok(CallToolResult::structured(valeur))
            }
            Err(e) => {
                tracing::info!(outil, compte_id, erreur = e.code(), message = %e, "outil MCP en erreur");
                Ok(CallToolResult::structured_error(e.en_json()))
            }
        }
    }
}

/// JET `CONNEXION` de la session de service (opérateur `MCP:<identifiant>`) ; sans chaîne
/// serveur et hors production, la session n'est tracée qu'au journal technique.
async fn journaliser_connexion(ctx: &Contexte) -> Result<(), ErreurDemarrage> {
    let resultat = async {
        let registre = registre().await?;
        let serveur = registre.serveur()?;
        registre.depot().enroler_serveur(serveur).await?;
        let enr = registre
            .depot()
            .journaliser_administration(
                serveur,
                CodeJet::Connexion,
                Some(ctx.operateur()),
                vec![
                    ("methode", ValeurCanonique::chaine("JETON_SERVICE")),
                    (
                        "role_effectif",
                        ValeurCanonique::chaine(&ctx.identite.jeton.role),
                    ),
                    ("terminal", ValeurCanonique::chaine(ORIGINE)),
                ],
                app::services::registre::maintenant()?,
            )
            .await?;
        Ok::<_, ErreurOutil>(enr.en_tete.seq.get())
    }
    .await;
    match resultat {
        Ok(seq) => {
            tracing::info!(compte = %ctx.identite.compte.identifiant, seq, "session MCP ouverte (JET CONNEXION)")
        }
        Err(e) if app::services::journal_acces::exigee() => {
            return Err(ErreurDemarrage::Jet(e.to_string()));
        }
        Err(e) => {
            tracing::warn!(compte = %ctx.identite.compte.identifiant, motif = %e, "session MCP ouverte sans JET (chaîne serveur indisponible)")
        }
    }
    Ok(())
}

/// Inscrit au JET (`PARAM_MODIFIE`) la politique de validation fiscale si elle a changé depuis
/// la dernière inscrite (D-MCP-02) ; sans chaîne serveur, une politique `AGENT_MANDATE` reste
/// inopérante (la validation par mandat réessaie l'inscription et échoue sans elle).
async fn journaliser_politique(ctx: &Contexte) {
    let politique = ctx.config.validation_fiscale;
    let resultat = async {
        let registre = registre().await?;
        let enr = app::services::politique_fiscale::tracer_si_changee(
            &registre,
            politique,
            &ctx.auteur_action()?,
            ctx.operateur(),
        )
        .await?;
        Ok::<_, ErreurOutil>(enr.map(|e| e.en_tete.seq.get()))
    }
    .await;
    match resultat {
        Ok(Some(seq)) => {
            tracing::info!(
                politique = politique.code(),
                seq,
                "politique de validation fiscale changée (JET PARAM_MODIFIE)"
            );
        }
        Ok(None) => tracing::info!(
            politique = politique.code(),
            "politique de validation fiscale inchangée"
        ),
        Err(e) => {
            tracing::warn!(politique = politique.code(), motif = %e, "politique de validation fiscale non inscrite au JET");
        }
    }
}

#[tool_router]
impl ServeurMcp {
    // ----------------------------------------------------------------------------------------
    // Identité et consultation (lecture seule)
    // ----------------------------------------------------------------------------------------

    /// Identité de l'agent : compte, rôle plafond du jeton, droits effectifs, politique MCP.
    #[tool(
        name = "identite",
        annotations(
            title = "Identité et droits",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn identite(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("identite", consultation::identite).await
    }

    /// Tickets synchronisés (F-BO-01), filtrés par source et journées, 50 par page.
    #[tool(
        name = "tickets_lister",
        annotations(title = "Tickets", read_only_hint = true, open_world_hint = false)
    )]
    async fn tickets_lister(
        &self,
        Parameters(p): Parameters<FiltresListe>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("tickets_lister", move |c| consultation::tickets(c, p))
            .await
    }

    /// Détail d'un ticket (lignes, TVA, règlements, signatures ; empreinte recalculée).
    #[tool(
        name = "ticket_detail",
        annotations(
            title = "Détail d'un ticket",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ticket_detail(
        &self,
        Parameters(p): Parameters<Enregistrement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("ticket_detail", move |c| consultation::ticket(c, p))
            .await
    }

    /// Clôtures Z (J), mensuelles (M) et d'exercice (A) signées (F-BO-03).
    #[tool(
        name = "clotures_lister",
        annotations(title = "Clôtures", read_only_hint = true, open_world_hint = false)
    )]
    async fn clotures_lister(
        &self,
        Parameters(p): Parameters<FiltresClotures>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("clotures_lister", move |c| consultation::clotures(c, p))
            .await
    }

    /// Détail d'une clôture (agrégats, TVA, grand total perpétuel).
    #[tool(
        name = "cloture_detail",
        annotations(
            title = "Détail d'une clôture",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn cloture_detail(
        &self,
        Parameters(p): Parameters<Enregistrement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("cloture_detail", move |c| consultation::cloture(c, p))
            .await
    }

    /// Derniers grands totaux perpétuels par source et mode, lus dans les clôtures signées.
    #[tool(
        name = "grands_totaux",
        annotations(
            title = "Grands totaux perpétuels",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn grands_totaux(
        &self,
        Parameters(p): Parameters<SourceFacultative>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("grands_totaux", move |c| consultation::grands_totaux(c, p))
            .await
    }

    /// Journal des événements techniques (JET), filtrable par source, journées, code et gravité.
    #[tool(
        name = "jet_lister",
        annotations(title = "JET", read_only_hint = true, open_world_hint = false)
    )]
    async fn jet_lister(
        &self,
        Parameters(p): Parameters<FiltresJet>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("jet_lister", move |c| consultation::jet(c, p))
            .await
    }

    /// Détail d'un événement JET.
    #[tool(
        name = "jet_detail",
        annotations(
            title = "Détail d'un événement JET",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn jet_detail(
        &self,
        Parameters(p): Parameters<Enregistrement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("jet_detail", move |c| consultation::evenement_jet(c, p))
            .await
    }

    /// Codes du catalogue JET et gravités (valeurs des filtres de jet_lister).
    #[tool(
        name = "jet_codes",
        annotations(
            title = "Catalogue des codes JET",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn jet_codes(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("jet_codes", consultation::codes_jet).await
    }

    /// Synchronisation des postes (tête, dernière réception, blocage, quarantaines) et anomalies.
    #[tool(
        name = "synchronisation_etat",
        annotations(
            title = "Synchronisation des postes",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn synchronisation_etat(
        &self,
        Parameters(p): Parameters<Seuil>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("synchronisation_etat", move |c| {
            consultation::synchronisation(c, p)
        })
        .await
    }

    /// Archives inscrites et événements de la procédure d'archivage.
    #[tool(
        name = "archives_lister",
        annotations(title = "Archives", read_only_hint = true, open_world_hint = false)
    )]
    async fn archives_lister(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("archives_lister", consultation::archives)
            .await
    }

    /// Tableau de bord : chiffre d'affaires par journée et par taux (formation exclue).
    #[tool(
        name = "tableau_de_bord",
        annotations(
            title = "Tableau de bord",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn tableau_de_bord(
        &self,
        Parameters(p): Parameters<Periode>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("tableau_de_bord", move |c| {
            consultation::tableau_de_bord(c, p)
        })
        .await
    }

    /// Référentiel : assujetti, établissements, postes, rôles ; moyens de paiement et paramètres.
    #[tool(
        name = "referentiel_consulter",
        annotations(title = "Référentiel", read_only_hint = true, open_world_hint = false)
    )]
    async fn referentiel_consulter(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("referentiel_consulter", consultation::referentiel)
            .await
    }

    /// Comptes du back-office, rôles et jetons de service (sans secret).
    #[tool(
        name = "comptes_lister",
        annotations(
            title = "Comptes et rôles",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn comptes_lister(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("comptes_lister", consultation::comptes).await
    }

    /// Catalogue : articles (dernière version et prix) et publication courante.
    #[tool(
        name = "catalogue_consulter",
        annotations(title = "Catalogue", read_only_hint = true, open_world_hint = false)
    )]
    async fn catalogue_consulter(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("catalogue_consulter", consultation::catalogue)
            .await
    }

    /// Références de saisie : catégories, classes fiscales, listes de prix, articles, établissements.
    #[tool(
        name = "catalogue_references",
        annotations(
            title = "Références du catalogue",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn catalogue_references(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("catalogue_references", consultation::references)
            .await
    }

    /// Listes de prix : code, libellé, type, base TTC/HT, priorité, établissements, séries de prix.
    #[tool(
        name = "liste_prix_consulter",
        annotations(
            title = "Listes de prix",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn liste_prix_consulter(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("liste_prix_consulter", consultation::listes_prix)
            .await
    }

    /// Fiche d'un article : dernière version, prix datés, historique des versions.
    #[tool(
        name = "article_detail",
        annotations(
            title = "Fiche article",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn article_detail(
        &self,
        Parameters(p): Parameters<IdArticle>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("article_detail", move |c| consultation::article(c, p))
            .await
    }

    /// Promotions (avec prix de référence 30 jours figés).
    #[tool(
        name = "promotions_lister",
        annotations(title = "Promotions", read_only_hint = true, open_world_hint = false)
    )]
    async fn promotions_lister(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("promotions_lister", consultation::promotions)
            .await
    }

    /// Propositions de paramètres fiscaux et leur décision (double validation).
    #[tool(
        name = "propositions_lister",
        annotations(
            title = "Propositions fiscales",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn propositions_lister(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("propositions_lister", consultation::propositions)
            .await
    }

    /// Aperçu du jeu que publierait catalogue_publier (versions nouvelles, bascules, cohérence).
    #[tool(
        name = "catalogue_apercu",
        annotations(
            title = "Aperçu de publication",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn catalogue_apercu(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("catalogue_apercu", consultation::apercu)
            .await
    }

    /// Exports de contrôle déjà écrits.
    #[tool(
        name = "exports_lister",
        annotations(
            title = "Exports de contrôle",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn exports_lister(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("exports_lister", consultation::exports).await
    }

    // ----------------------------------------------------------------------------------------
    // Gestion (ajout seul, JET)
    // ----------------------------------------------------------------------------------------

    /// Crée un article (version 1) et son prix initial facultatif ; à publier ensuite.
    #[tool(
        name = "article_creer",
        annotations(
            title = "Créer un article",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn article_creer(
        &self,
        Parameters(p): Parameters<CreationArticle>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("article_creer", move |c| gestion::article_creer(c, p))
            .await
    }

    /// Crée une catégorie d'articles (code figé, libellé, parent, ordre) ; à publier ensuite.
    #[tool(
        name = "categorie_creer",
        annotations(
            title = "Créer une catégorie",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn categorie_creer(
        &self,
        Parameters(p): Parameters<CreationCategorie>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("categorie_creer", move |c| gestion::categorie_creer(c, p))
            .await
    }

    /// Nouvelle version d'une catégorie (libellé, parent, ordre ; code figé) ; à publier ensuite.
    #[tool(
        name = "categorie_modifier",
        annotations(
            title = "Nouvelle version de catégorie",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn categorie_modifier(
        &self,
        Parameters(p): Parameters<ModificationCategorie>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("categorie_modifier", move |c| {
            gestion::categorie_modifier(c, p)
        })
        .await
    }

    /// Crée une liste de prix (BASE unique en TTC, liste d'établissement, ou CANAL de code WEB / WEB-<site> pour la vente en ligne ; EUR) ; à publier.
    #[tool(
        name = "liste_prix_creer",
        annotations(
            title = "Créer une liste de prix",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn liste_prix_creer(
        &self,
        Parameters(p): Parameters<CreationListe>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("liste_prix_creer", move |c| gestion::liste_prix_creer(c, p))
            .await
    }

    /// Nouvelle version d'un article (l'ancienne reste dans l'historique) ; à publier ensuite.
    #[tool(
        name = "article_modifier",
        annotations(
            title = "Nouvelle version d'article",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn article_modifier(
        &self,
        Parameters(p): Parameters<ModificationArticle>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("article_modifier", move |c| gestion::article_modifier(c, p))
            .await
    }

    /// Réserve en lot les articles d'une ou plusieurs catégories (code, UUID ou préfixe `EP_*`)
    /// à des établissements (D-CAT-31) : nouvelle version de chaque article concerné ; à publier
    /// ensuite pour chaque établissement.
    #[tool(
        name = "categorie_reserver",
        annotations(
            title = "Réserver des catégories à des établissements",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn categorie_reserver(
        &self,
        Parameters(p): Parameters<ReservationCategorie>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("categorie_reserver", move |c| {
            gestion::categorie_reserver(c, p)
        })
        .await
    }

    /// Nouveau prix daté (nouvelle version de la série, jamais rétroactif) ; à publier ensuite.
    #[tool(
        name = "prix_changer",
        annotations(
            title = "Changer un prix",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn prix_changer(
        &self,
        Parameters(p): Parameters<ChangementPrix>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("prix_changer", move |c| gestion::prix_changer(c, p))
            .await
    }

    /// Crée une promotion (prix de référence 30 jours calculé si annonce de réduction).
    #[tool(
        name = "promotion_creer",
        annotations(
            title = "Créer une promotion",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn promotion_creer(
        &self,
        Parameters(p): Parameters<Promotion>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("promotion_creer", move |c| gestion::promotion_creer(c, p))
            .await
    }

    /// Arrête une promotion : en cours, elle finit maintenant ; à venir, elle est annulée. Nouvelle
    /// version (ajout seul), appliquée aux postes par catalogue_publier.
    #[tool(
        name = "promotion_arreter",
        annotations(
            title = "Arrêter une promotion",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn promotion_arreter(
        &self,
        Parameters(p): Parameters<ArretPromotion>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("promotion_arreter", move |c| {
            gestion::promotion_arreter(c, p)
        })
        .await
    }

    /// Corrige une promotion par une nouvelle version (champs absents inchangés) ; commencée, seuls
    /// le libellé et la fin changent. À publier par catalogue_publier.
    #[tool(
        name = "promotion_corriger",
        annotations(
            title = "Corriger une promotion",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn promotion_corriger(
        &self,
        Parameters(p): Parameters<CorrectionPromotion>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("promotion_corriger", move |c| {
            gestion::promotion_corriger(c, p)
        })
        .await
    }

    /// Valide par mandat un lot entier (ids, lot ou toutes) de propositions de l'agent :
    /// politique AGENT_MANDATE seulement (sinon refus POLITIQUE_HUMAIN) ; confirmer=true.
    #[tool(
        name = "propositions_valider",
        annotations(
            title = "Valider des propositions fiscales (mandat)",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn propositions_valider(
        &self,
        Parameters(p): Parameters<ValidationPropositions>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("propositions_valider", move |c| {
            gestion::propositions_valider(c, p)
        })
        .await
    }

    /// Refuse (retire) des propositions de l'agent en attente ; rien n'est inscrit au registre.
    #[tool(
        name = "propositions_refuser",
        annotations(
            title = "Refuser des propositions fiscales",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn propositions_refuser(
        &self,
        Parameters(p): Parameters<RefusPropositions>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("propositions_refuser", move |c| {
            gestion::propositions_refuser(c, p)
        })
        .await
    }

    /// Propose une classe fiscale : rien n'est inscrit avant la décision sur son lot.
    #[tool(
        name = "classe_fiscale_proposer",
        annotations(
            title = "Proposer une classe fiscale",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn classe_fiscale_proposer(
        &self,
        Parameters(p): Parameters<PropositionClasse>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("classe_fiscale_proposer", move |c| {
            gestion::classe_proposer(c, p)
        })
        .await
    }

    /// Propose un taux de TVA : rien n'est inscrit avant la décision sur son lot.
    #[tool(
        name = "taux_proposer",
        annotations(
            title = "Proposer un taux de TVA",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn taux_proposer(
        &self,
        Parameters(p): Parameters<PropositionTaux>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("taux_proposer", move |c| gestion::taux_proposer(c, p))
            .await
    }

    /// Propose la matrice de TVA d'un territoire (classe × régime → code de taux), totale pour
    /// chaque classe active ; rien n'est inscrit avant la décision sur son lot.
    #[tool(
        name = "regle_tva_proposer",
        annotations(
            title = "Proposer la matrice de TVA",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn regle_tva_proposer(
        &self,
        Parameters(p): Parameters<PropositionRegleTva>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("regle_tva_proposer", move |c| {
            gestion::regle_tva_proposer(c, p)
        })
        .await
    }

    /// Publie le jeu courant pour les postes, un jeu filtré par établissement (JET
    /// REFERENTIEL_PUBLIE signé) ; par défaut tous les établissements ; confirmer=true.
    #[tool(
        name = "catalogue_publier",
        annotations(
            title = "Publier le catalogue",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn catalogue_publier(
        &self,
        Parameters(p): Parameters<Publication>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("catalogue_publier", move |c| {
            gestion::catalogue_publier(c, p)
        })
        .await
    }

    /// Écrit un export de contrôle complet (format tilo-verify, JET compris, manifeste SHA-512),
    /// attesté par un enregistrement fiscal EXPORT et son miroir JET (auteur MCP:<compte>).
    #[tool(
        name = "export_controle_creer",
        annotations(
            title = "Export de contrôle",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn export_controle_creer(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("export_controle_creer", gestion::export_controle)
            .await
    }

    /// Crée un compte (sans mot de passe utilisable ; jamais ADMIN) ; JET PARAM_MODIFIE.
    #[tool(
        name = "compte_creer",
        annotations(
            title = "Créer un compte",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn compte_creer(
        &self,
        Parameters(p): Parameters<CreationCompte>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("compte_creer", move |c| gestion::compte_creer(c, p))
            .await
    }

    /// Change le rôle d'un compte (jamais ADMIN, jamais au-delà des droits de l'agent).
    #[tool(
        name = "compte_changer_role",
        annotations(
            title = "Changer un rôle",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn compte_changer_role(
        &self,
        Parameters(p): Parameters<ChangementRole>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("compte_changer_role", move |c| {
            gestion::compte_changer_role(c, p)
        })
        .await
    }

    /// Désactive un compte (JET COMPTE_VERROUILLE) ; ses droits cessent immédiatement.
    #[tool(
        name = "compte_desactiver",
        annotations(
            title = "Désactiver un compte",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn compte_desactiver(
        &self,
        Parameters(p): Parameters<EtatCompte>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("compte_desactiver", move |c| {
            gestion::compte_desactiver(c, p)
        })
        .await
    }

    /// Réactive un compte (JET COMPTE_VERROUILLE).
    #[tool(
        name = "compte_reactiver",
        annotations(
            title = "Réactiver un compte",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn compte_reactiver(
        &self,
        Parameters(p): Parameters<EtatCompte>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("compte_reactiver", move |c| gestion::compte_reactiver(c, p))
            .await
    }

    /// Produit, vérifie et inscrit l'archive d'un exercice terminé ; confirmer=true.
    #[tool(
        name = "archive_produire",
        annotations(
            title = "Archiver un exercice",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn archive_produire(
        &self,
        Parameters(p): Parameters<ProductionArchive>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("archive_produire", move |c| gestion::archive_produire(c, p))
            .await
    }

    /// Ancre les têtes de toutes les chaînes (F-FIS-15) : document TILO-ANCRAGE/1 horodaté
    /// RFC 3161, déposé en WORM si configuré ; à appeler chaque jour (tâche planifiée).
    #[tool(
        name = "ancrage_produire",
        annotations(
            title = "Ancrer les têtes de chaîne",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn ancrage_produire(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("ancrage_produire", gestion::ancrage_produire)
            .await
    }

    /// Dossier de justification fiscale (F-FIS-20) : version et empreinte du périmètre fiscal,
    /// fichiers du périmètre, CHANGELOG-FISCAL, matrice de traçabilité, contrôle d'intégrité,
    /// avec un manifeste SHA-512.
    #[tool(
        name = "dossier_justification",
        annotations(
            title = "Dossier de justification",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn dossier_justification(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("dossier_justification", justification::dossier)
            .await
    }

    // ----------------------------------------------------------------------------------------
    // Organisation : établissements et postes
    // ----------------------------------------------------------------------------------------

    /// Crée un établissement (code figé, enseigne, adresse, SIRET facultatif, territoire de TVA) ;
    /// JET PARAM_FISCAL_MODIFIE par mandat (politique AGENT_MANDATE).
    #[tool(
        name = "etablissement_creer",
        annotations(
            title = "Créer un établissement",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn etablissement_creer(
        &self,
        Parameters(p): Parameters<CreationEtablissement>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("etablissement_creer", move |c| {
            organisation::etablissement_creer(c, p)
        })
        .await
    }

    /// Établissements (un seul ou tous) : fiche, postes enrôlés, catalogue publié.
    #[tool(
        name = "etablissement_consulter",
        annotations(
            title = "Établissements",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn etablissement_consulter(
        &self,
        Parameters(p): Parameters<EtablissementFacultatif>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("etablissement_consulter", move |c| {
            organisation::etablissement_consulter(c, p)
        })
        .await
    }

    /// Enrôle une caisse (P01…, rôle SALLE, COMPTOIR ou BAR) : source P-<etab>-<poste>, clés
    /// ML-DSA-87 + ECDSA P-384, certificat mTLS, configuration du poste ; JET
    /// CLE_ENROLEMENT et PARAM_FISCAL_MODIFIE (mandat).
    #[tool(
        name = "poste_enroler",
        annotations(
            title = "Enrôler une caisse",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn poste_enroler(
        &self,
        Parameters(p): Parameters<EnrolementPoste>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("poste_enroler", move |c| organisation::poste_enroler(c, p))
            .await
    }

    /// Remplace une caisse dont la source est figée (sauvegarde ancienne restaurée) ou perdue :
    /// source successeur (P01 → P01B), clés, certificat mTLS et dossier de caisse ; JET
    /// SOURCE_REMPLACEE et, si des enregistrements manquent, PERTE_DONNEES (mandat, confirmer).
    /// L'ancienne source n'accepte ensuite plus aucun enregistrement : la faire transmettre avant.
    #[tool(
        name = "poste_remplacer",
        annotations(
            title = "Remplacer une caisse",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn poste_remplacer(
        &self,
        Parameters(p): Parameters<RemplacementPoste>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("poste_remplacer", move |c| {
            organisation::poste_remplacer(c, p)
        })
        .await
    }

    /// Caisses enrôlées (toutes ou d'un établissement) et état de leur synchronisation.
    #[tool(
        name = "postes_lister",
        annotations(title = "Caisses", read_only_hint = true, open_world_hint = false)
    )]
    async fn postes_lister(
        &self,
        Parameters(p): Parameters<EtablissementFacultatif>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("postes_lister", move |c| organisation::postes_lister(c, p))
            .await
    }

    // ----------------------------------------------------------------------------------------
    // Diagnostic
    // ----------------------------------------------------------------------------------------

    /// Contrôle d'intégrité de toutes les chaînes (tilo-verify : chaînage, signatures, contrôles métier).
    #[tool(
        name = "integrite_controler",
        annotations(
            title = "Contrôle d'intégrité",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn integrite_controler(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("integrite_controler", diagnostic::integrite)
            .await
    }

    /// Vérifie une archive FR-TILO-ARCHIVE/1 du répertoire configuré.
    #[tool(
        name = "archive_verifier",
        annotations(
            title = "Vérifier une archive",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn archive_verifier(
        &self,
        Parameters(p): Parameters<VerificationArchive>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("archive_verifier", move |c| diagnostic::archive(c, p))
            .await
    }

    /// État de la base : connexion, volumes par type, sources bloquées, quarantaines, tête serveur.
    #[tool(
        name = "base_etat",
        annotations(
            title = "État de la base",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn base_etat(&self) -> Result<CallToolResult, ErrorData> {
        self.executer("base_etat", diagnostic::base).await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for ServeurMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("tilo-mcp", env!("CARGO_PKG_VERSION"))
                    .with_title("Tilo — administration"),
            )
            .with_instructions(INSTRUCTIONS)
    }
}
