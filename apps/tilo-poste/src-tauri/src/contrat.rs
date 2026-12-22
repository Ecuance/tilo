// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrat IPC du poste de caisse (`VERSION_CONTRAT` = 2).
//!
//! Deux commandes Tauri seulement :
//! - [`tilo`] : point d'entrée **fiscal**, une [`Requete`] du noyau `tilo-poste-noyau` →
//!   [`Reponse`] ou [`ErreurIpc`] `{code, message}` (types du noyau, sans recopie) ;
//! - [`poste`] : compléments de l'application, **sans écriture fiscale** ([`RequetePoste`] →
//!   [`ReponsePoste`]) : état de démarrage, référentiel affiché, évaluations calculées par Rust
//!   (reste dû, rendu, comptage, remboursement d'un retour), journal des tickets émis.
//!
//! Règle d'architecture (ADR 0004, décision 1) : **tout calcul reste en Rust** ; React transmet
//! des intentions et affiche les vues. Montants en centimes entiers (`i64`, ≤ 2^53 − 1), quantités
//! en millièmes, taux en points de base ; aucun flottant (CLAUDE.md règle 9).
//!
//! Les types TypeScript du front (`ui/src/ipc/genere/`) sont **générés** depuis ces types et ceux
//! du noyau (ts-rs) ; le test `types_typescript_a_jour` échoue s'ils ne sont plus à jour
//! (`TILO_REGENERER_TYPES=1 cargo test -p tilo-poste` pour les régénérer).

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};
use tilo_poste_noyau::ErreurIpc;
use tilo_poste_noyau::ipc::{
    ComptageDto, FiltreTicketsDto, LigneRetourDto, PageTickets, ReglementDto, Reponse, Requete,
    VueGrille, VueTicket,
};

use crate::erreurs::erreur;
use crate::service::ServicePoste;

/// Version du contrat IPC (2 : alignement sur les types du noyau).
pub const VERSION_CONTRAT: u16 = 2;

/// Noms des commandes exposées au front (manifeste de `build.rs`, capacité `poste`).
pub const COMMANDES: &[&str] = &["tilo", "poste"];

/// Requête de l'application (aucune écriture fiscale). Sérialisée `{"type": "...", ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequetePoste {
    /// État de démarrage (prêt ou refus), configuration affichée.
    Demarrage,
    /// Opérateurs proposés à la connexion.
    Operateurs,
    /// Grille d'articles du jeu de catalogue appliqué (prix et taux résolus par le noyau,
    /// filtre et recherche en Rust) : même résultat que la requête `ARTICLES` du noyau.
    Articles {
        /// Catégorie (code) ; toutes si absente.
        #[serde(default)]
        categorie: Option<String>,
        /// Texte recherché (code ou libellé, casse et accents ignorés).
        #[serde(default)]
        recherche: Option<String>,
    },
    /// Reste dû, rendu et validité des règlements saisis pour le panier en cours.
    EvaluerReglements {
        /// Règlements saisis.
        reglements: Vec<ReglementDto>,
    },
    /// Total d'un comptage de tiroir.
    EvaluerComptage {
        /// Comptage.
        comptage: ComptageDto,
    },
    /// Remboursement exact (négatif) d'un retour, quantités partielles comprises (calcul du
    /// noyau au prorata ; détail par ligne : requête `EVALUER_RETOUR` du noyau).
    EvaluerRetour {
        /// Ticket d'origine.
        numero: String,
        /// Lignes et quantités retournées (millièmes, partielles admises).
        lignes: Vec<LigneRetourDto>,
    },
    /// 200 tickets scellés les plus récents du mode courant, relus depuis la base locale
    /// (persistants après redémarrage ; consultation paginée : requête `TICKETS` du noyau).
    Tickets,
    /// Ticket scellé du mode courant, relu depuis la base locale (consultation, sans JET ni
    /// réimpression).
    Ticket {
        /// Numéro.
        numero: String,
    },
    /// Démarrage refusé pour recul d'horloge (TECH-HORO-01) : un responsable confirme l'heure
    /// actuelle du poste (`HEURE_CORRIGEE`, aucune date réécrite), puis le poste redémarre.
    CorrigerHeureDemarrage {
        /// Responsable.
        responsable_id: String,
        /// PIN du responsable (jamais journalisé).
        pin: String,
    },
    /// Démarrage refusé (base altérée ou illisible) : restauration de la dernière sauvegarde
    /// vérifiée sur accord d'un responsable (F-ADM-04), refusée si elle ferait reculer un
    /// compteur ; JET `RESTAURATION` au redémarrage.
    RestaurerSauvegarde {
        /// Responsable.
        responsable_id: String,
        /// PIN du responsable (jamais journalisé).
        pin: String,
        /// Accord explicite pour restaurer sans connaître le dernier numéro acquitté par le
        /// serveur (refus `PLANCHER_INCONNU` sinon) ; tracé au JET `RESTAURATION`.
        #[serde(default)]
        accepte_plancher_inconnu: bool,
    },
    /// Démarrage refusé, source figée ou base perdue sans sauvegarde : ouvre la source
    /// successeur (`P01` → `P01B`, ADR 0002) sur accord d'un responsable, puis redémarre. Un
    /// poste synchronisé exige le dossier du successeur enrôlé par l'administration, déposé dans
    /// le répertoire de données.
    OuvrirSourceSuccesseur {
        /// Responsable.
        responsable_id: String,
        /// PIN du responsable (jamais journalisé).
        pin: String,
    },
    /// Tickets d'une source figée du poste, en lecture seule (poste refusé ou démarré).
    TicketsFiges {
        /// Source figée ([`VueDemarrage::sources_figees`]).
        source: String,
        /// Filtre et pagination.
        #[serde(default)]
        filtre: FiltreTicketsDto,
    },
    /// Ticket d'une source figée du poste, en lecture seule.
    TicketFige {
        /// Source figée.
        source: String,
        /// Numéro.
        numero: String,
    },
    /// Reprend l'envoi au serveur, suspendu après un refus définitif (F-SYN-02). Démarrage refusé
    /// pour une source figée : envoie au serveur ce qu'il n'a pas reçu d'elle (ADR 0002).
    RelancerSynchronisation,
}

/// Moyen de paiement affiché.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueMoyen {
    /// Code transmis dans les règlements (`ESPECES`, `CB`…).
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Rendu de monnaie autorisé (espèces seulement).
    pub rendu_autorise: bool,
}

/// Configuration de la synchronisation affichée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueConfigSync {
    /// Synchronisation activée dans la configuration.
    pub active: bool,
    /// Tâche de synchronisation démarrée.
    pub demarree: bool,
    /// URL du serveur (si active).
    pub url_serveur: Option<String>,
    /// Erreur de configuration (certificats, clés, URL).
    pub erreur: Option<String>,
}

/// Informations du poste démarré (ou dont la configuration a pu être lue).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueInfosPoste {
    /// Source réelle (`P-<etab>-<poste>`).
    pub source: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Établissement (nom).
    pub etablissement: String,
    /// Version logicielle (semver + empreinte SHA-512 du binaire, CLAUDE.md règle 10).
    pub version_logicielle: String,
    /// Configuration de développement (établissement fictif).
    pub developpement: bool,
    /// Nature des signataires (`LOGICIELS_DEVELOPPEMENT` en attendant TPM / HSM).
    pub signataires: String,
    /// Nature du référentiel (`DEVELOPPEMENT`).
    pub referentiel: String,
    /// Seuil d'écart de caisse exigeant un motif, en centimes.
    pub seuil_ecart: i64,
    /// Moyens de paiement actifs.
    pub moyens: Vec<VueMoyen>,
    /// Synchronisation.
    pub synchronisation: VueConfigSync,
}

/// Source figée du poste (ADR 0002) : consultable, jamais remise en service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueSourceFigee {
    /// Source figée.
    pub source: String,
    /// Dernier numéro d'enregistrement connu (0 si aucun).
    pub seq: u64,
    /// Raison.
    pub motif: String,
    /// Source qui la remplace, si elle est désignée.
    pub successeur: Option<String>,
    /// Enregistrements jamais acquittés par le serveur, à transmettre avant son remplacement.
    #[serde(default)]
    pub non_transmis: u64,
}

/// État de démarrage de l'application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueDemarrage {
    /// Version du contrat IPC.
    pub version_contrat: u16,
    /// Noyau démarré, opérations possibles.
    pub pret: bool,
    /// Refus de démarrer (base altérée, configuration, clés) : le poste reste bloqué.
    pub refus: Option<ErreurIpc>,
    /// Répertoire de données (bases, configuration, clés de développement).
    pub repertoire: String,
    /// Informations du poste.
    pub infos: Option<VueInfosPoste>,
    /// Dernière sauvegarde vérifiée de la base réelle, si le démarrage est refusé (F-ADM-04).
    #[serde(default)]
    pub sauvegarde_disponible: Option<String>,
    /// Sources figées du poste, de la plus récente à la plus ancienne.
    #[serde(default)]
    pub sources_figees: Vec<VueSourceFigee>,
    /// Démarrage refusé, et la source successeur peut être ouverte : poste local, ou dossier du
    /// successeur enrôlé présent.
    #[serde(default)]
    pub successeur_local: bool,
}

/// Opérateur proposé à la connexion (jamais de PIN).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueOperateurConnu {
    /// Identifiant.
    pub id: String,
    /// Nom affiché.
    pub nom_affiche: String,
    /// Rôle (`CAISSIER`, `RESPONSABLE`).
    pub role: String,
}

/// Évaluation des règlements (calculée par `tilo_domain::reglement::calculer_rendu`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueEvaluationReglements {
    /// Total dû (TTC du panier).
    pub du: i64,
    /// Somme des règlements saisis.
    pub regle: i64,
    /// Reste dû (≥ 0).
    pub reste_du: i64,
    /// Monnaie rendue en espèces.
    pub rendu: i64,
    /// Validation possible en l'état.
    pub validable: bool,
    /// Motif du refus, en français.
    pub message: Option<String>,
}

/// Total d'un comptage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueComptage {
    /// Espèces comptées.
    pub especes: i64,
    /// Total (espèces et autres moyens).
    pub total: i64,
}

/// Ticket du journal de l'application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VueTicketResume {
    /// Numéro.
    pub numero: String,
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`).
    pub nature: String,
    /// Horodatage RFC 3339.
    pub horodatage: String,
    /// Total TTC.
    pub ttc: i64,
    /// Ticket d'origine (correction).
    pub origine: Option<String>,
    /// Une correction émise depuis le lancement référence ce ticket.
    pub corrige: bool,
}

/// Réponse de l'application. Sérialisée `{"type": "...", "donnees": ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", content = "donnees", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReponsePoste {
    /// Fait, sans donnée.
    Ok,
    /// État de démarrage.
    Demarrage(Box<VueDemarrage>),
    /// Opérateurs.
    Operateurs(Vec<VueOperateurConnu>),
    /// Grille d'articles.
    Articles(VueGrille),
    /// Évaluation des règlements.
    EvaluationReglements(VueEvaluationReglements),
    /// Total d'un comptage.
    Comptage(VueComptage),
    /// Montant en centimes (remboursement d'un retour, négatif).
    Montant(i64),
    /// Journal des tickets.
    Tickets(Vec<VueTicketResume>),
    /// Ticket.
    Ticket(Box<VueTicket>),
    /// Tickets d'une source figée.
    TicketsFiges(PageTickets),
}

/// Exécute `f` hors du fil de l'interface : un paiement au TPE, une vérification d'intégrité ou
/// une impression peut durer, la fenêtre ne doit pas se figer.
async fn hors_interface<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    f: impl FnOnce(&ServicePoste) -> Result<T, ErreurIpc> + Send + 'static,
) -> Result<T, ErreurIpc> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<ServicePoste>()))
        .await
        .map_err(|e| erreur("INATTENDUE", format!("commande interrompue : {e}")))?
}

/// Point d'entrée fiscal : requête du noyau (JS : `invoke('tilo', {requete})`).
#[tauri::command]
pub async fn tilo<R: Runtime>(app: AppHandle<R>, requete: Requete) -> Result<Reponse, ErreurIpc> {
    hors_interface(app, move |s| s.traiter(requete)).await
}

/// Compléments de l'application (JS : `invoke('poste', {requete})`).
#[tauri::command]
pub async fn poste<R: Runtime>(
    app: AppHandle<R>,
    requete: RequetePoste,
) -> Result<ReponsePoste, ErreurIpc> {
    hors_interface(app, move |s| s.traiter_poste(requete)).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use ts_rs::{Config, TS};

    use super::*;

    fn dossier_genere() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/ipc/genere")
    }

    fn lire_dossier(d: &Path) -> BTreeMap<String, String> {
        let mut fichiers = BTreeMap::new();
        if let Ok(entrees) = std::fs::read_dir(d) {
            for e in entrees {
                let e = e.unwrap();
                let nom = e.file_name().to_string_lossy().into_owned();
                if nom.ends_with(".ts") {
                    let texte = std::fs::read_to_string(e.path()).unwrap();
                    fichiers.insert(nom, texte.replace("\r\n", "\n"));
                }
            }
        }
        fichiers
    }

    /// Les types TypeScript de `ui/src/ipc/genere/` sont exactement ceux générés depuis Rust
    /// (ADR 0004, « Typage partagé ») : entiers en `number` (montants ≤ 2^53 − 1, jamais de
    /// flottant), un fichier par type.
    #[test]
    fn types_typescript_a_jour() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = Config::new()
            .with_large_int("number")
            .with_out_dir(tmp.path());
        Requete::export_all(&cfg).unwrap();
        Reponse::export_all(&cfg).unwrap();
        ErreurIpc::export_all(&cfg).unwrap();
        RequetePoste::export_all(&cfg).unwrap();
        ReponsePoste::export_all(&cfg).unwrap();
        let attendu = lire_dossier(tmp.path());
        assert!(attendu.contains_key("Requete.ts") && attendu.contains_key("ReponsePoste.ts"));
        for texte in attendu.values() {
            assert!(!texte.contains("bigint"), "entiers exportés en number");
        }
        let cible = dossier_genere();
        if std::env::var("TILO_REGENERER_TYPES").is_ok_and(|v| v == "1") {
            if cible.exists() {
                std::fs::remove_dir_all(&cible).unwrap();
            }
            std::fs::create_dir_all(&cible).unwrap();
            for (nom, texte) in &attendu {
                std::fs::write(cible.join(nom), texte).unwrap();
            }
        }
        let present = lire_dossier(&cible);
        assert!(
            present == attendu,
            "types TypeScript générés périmés dans {} : lancer \
             TILO_REGENERER_TYPES=1 cargo test -p tilo-poste types_typescript_a_jour",
            cible.display()
        );
    }

    #[test]
    fn serialisation_des_requetes_poste() {
        let r: RequetePoste = serde_json::from_str(
            r#"{"type":"EVALUER_REGLEMENTS","reglements":[{"moyen":"ESPECES","montant":500}]}"#,
        )
        .unwrap();
        assert!(matches!(r, RequetePoste::EvaluerReglements { .. }));
        let json = serde_json::to_value(ReponsePoste::Montant(-250)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "MONTANT", "donnees": -250})
        );
    }
}
