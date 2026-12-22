// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Service de l'application : démarrage de `tilo-poste-noyau` dans le répertoire de données,
//! refus de démarrer conservé et affiché, synchronisation optionnelle, compléments sans
//! écriture fiscale (évaluations, journal des tickets émis).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard};
use std::time::Duration;

use tilo_domain::reglement::{MoyensPaiement, ReglementSaisi, calculer_rendu};
use tilo_domain::valeurs::{Code, Montant};
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::session::Comptage;
use tilo_poste_noyau::ipc::{
    ComptageDto, FiltreTicketsDto, LigneRetourDto, ReglementDto, Reponse, Requete, VueTicket,
};
use tilo_poste_noyau::{
    ConfigPoste, DemandeRestauration, DemandeSuccesseur, ErreurIpc, Horloge, OrigineClotureAuto,
    PosteNoyau, Services, SourceFigee, SuccesseurEnrole, TacheClotureAuto, TacheSync,
    TacheVerification, adopter_successeur, base_intacte, derniere_sauvegarde, designer_successeur,
    lire_ticket_fige, restaurer_poste, source_figee, source_remplacee, tickets_figes,
    transmettre_source_figee,
};

/// Période du contrôle du Z automatique (précision du Z après l'heure de coupure).
const PERIODE_CLOTURES_AUTO: Duration = Duration::from_secs(60);

/// Période de la vérification d'intégrité complète des bases du poste (F-FIS-06) ; elle ne peut
/// pas être désactivée sur des données réelles.
const PERIODE_VERIFICATION_INTEGRITE: Duration = Duration::from_secs(4 * 3600);

use crate::config::ConfigFichier;
use crate::contrat::{
    ReponsePoste, RequetePoste, VERSION_CONTRAT, VueComptage, VueConfigSync, VueDemarrage,
    VueEvaluationReglements, VueInfosPoste, VueOperateurConnu, VueSourceFigee, VueTicketResume,
};
use crate::erreurs::{ErreurDemarrage, erreur};
use crate::{cles, developpement, synchro};

/// Options de démarrage (l'application réelle utilise [`OptionsDemarrage::application`]).
#[derive(Clone, Default)]
pub struct OptionsDemarrage {
    /// Horloge imposée (tests) ; sinon horloge système selon la configuration.
    pub horloge: Option<Arc<dyn Horloge>>,
    /// Version logicielle imposée (tests) ; sinon semver + SHA-512 du binaire.
    pub version: Option<VersionLogicielle>,
    /// Démarrer la tâche de synchronisation si elle est configurée et active.
    pub synchronisation: bool,
    /// Démarrer le contrôle périodique du Z automatique (si `z_automatique` est configuré) ;
    /// le contrôle au démarrage (Z de secours) a lieu dans tous les cas.
    pub clotures_automatiques: bool,
    /// Démarrer la vérification d'intégrité périodique (F-FIS-06) ; la vérification complète au
    /// démarrage a lieu dans tous les cas.
    pub verifications_periodiques: bool,
}

impl core::fmt::Debug for OptionsDemarrage {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OptionsDemarrage")
            .field("synchronisation", &self.synchronisation)
            .finish_non_exhaustive()
    }
}

impl OptionsDemarrage {
    /// Options de l'application : horloge système, version du binaire, synchronisation selon
    /// la configuration.
    #[must_use]
    pub fn application() -> Self {
        OptionsDemarrage {
            synchronisation: true,
            clotures_automatiques: true,
            verifications_periodiques: true,
            ..Self::default()
        }
    }
}

/// Poste démarré.
struct Poste {
    noyau: PosteNoyau,
    moyens: MoyensPaiement,
    operateurs: Vec<VueOperateurConnu>,
    sync: Mutex<Option<TacheSync>>,
    /// Contrôle périodique du Z automatique (CL § 5.2).
    clotures_auto: Mutex<Option<TacheClotureAuto>>,
    /// Vérification d'intégrité périodique (F-FIS-06).
    verifications: Mutex<Option<TacheVerification>>,
}

/// État du service : poste démarré ou refus, et informations lues.
struct Interne {
    infos: Option<VueInfosPoste>,
    etat: Result<Poste, ErreurIpc>,
}

/// Service géré par Tauri : poste démarré, ou refus de démarrer (poste bloqué). Un refus pour
/// recul d'horloge ou base altérée peut être levé par un responsable (heure confirmée,
/// restauration de la dernière sauvegarde vérifiée) : le poste redémarre alors sur place.
pub struct ServicePoste {
    repertoire: PathBuf,
    options: OptionsDemarrage,
    interne: RwLock<Interne>,
}

impl core::fmt::Debug for ServicePoste {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ServicePoste")
            .field("repertoire", &self.repertoire)
            .field("pret", &self.interne.read().is_ok_and(|i| i.etat.is_ok()))
            .finish_non_exhaustive()
    }
}

fn verrou<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, ErreurIpc> {
    m.lock()
        .map_err(|_| erreur("VERROU", "verrou interne empoisonné"))
}

/// Version logicielle : semver du paquet + SHA-512 du binaire en cours (CLAUDE.md règle 10).
fn version_du_binaire() -> Result<VersionLogicielle, ErreurDemarrage> {
    tilo_version::version_binaire(env!("CARGO_PKG_VERSION"))
        .map_err(|e| ErreurDemarrage::Version(e.to_string()))
}

fn cf<T>(chemin: &Path, r: Result<T, String>) -> Result<T, ErreurDemarrage> {
    r.map_err(|detail| ErreurDemarrage::Configuration {
        chemin: chemin.display().to_string(),
        detail,
    })
}

impl ServicePoste {
    /// Service refusé avant toute lecture (répertoire de données indisponible).
    #[must_use]
    pub fn refuse(repertoire: PathBuf, e: ErreurDemarrage) -> Self {
        tracing::error!(erreur = %e, "démarrage du poste refusé");
        ServicePoste {
            repertoire,
            options: OptionsDemarrage::default(),
            interne: RwLock::new(Interne {
                infos: None,
                etat: Err(e.into()),
            }),
        }
    }

    /// Démarre le poste dans `repertoire` : configuration (créée en développement au premier
    /// lancement), clés logicielles de développement, référentiel de développement, puis
    /// `PosteNoyau::demarrer` (bases réelle et formation **vérifiées**). Ne panique jamais :
    /// un refus (base altérée, configuration, clés) est conservé et renvoyé à chaque commande.
    #[must_use]
    pub fn demarrer(repertoire: &Path, options: OptionsDemarrage) -> Self {
        let interne = Self::lancer(repertoire, &options, None);
        ServicePoste {
            repertoire: repertoire.to_path_buf(),
            options,
            interne: RwLock::new(interne),
        }
    }

    fn lancer(
        repertoire: &Path,
        options: &OptionsDemarrage,
        correction_heure: Option<(&str, &str)>,
    ) -> Interne {
        let mut infos = None;
        let etat = Self::demarrer_poste(repertoire, options, &mut infos, correction_heure)
            .map_err(ErreurIpc::from);
        if let Err(e) = &etat {
            tracing::error!(code = %e.code, message = %e.message, "démarrage du poste refusé");
        }
        Interne { infos, etat }
    }

    fn aujourd_hui(
        options: &OptionsDemarrage,
    ) -> Result<tilo_poste_noyau::InstantPoste, ErreurIpc> {
        let defaut = tilo_poste_noyau::HorlogeFuseau {
            tz_hiver_min: 60,
            heure_ete: tilo_poste_noyau::RegleHeureEte::UnionEuropeenne,
            coupure_min: 240,
        };
        match &options.horloge {
            Some(h) => h.maintenant(),
            None => defaut.maintenant(),
        }
        .map_err(ErreurIpc::from)
    }

    fn demarrer_poste(
        repertoire: &Path,
        options: &OptionsDemarrage,
        infos: &mut Option<VueInfosPoste>,
        correction_heure: Option<(&str, &str)>,
    ) -> Result<Poste, ErreurDemarrage> {
        std::fs::create_dir_all(repertoire)
            .map_err(|e| ErreurDemarrage::Repertoire(format!("{} : {e}", repertoire.display())))?;
        let chemin_cfg = repertoire.join(crate::config::NOM_FICHIER);
        let defaut = tilo_poste_noyau::HorlogeFuseau {
            tz_hiver_min: 60,
            heure_ete: tilo_poste_noyau::RegleHeureEte::UnionEuropeenne,
            coupure_min: 240,
        };
        let aujourd_hui = match &options.horloge {
            Some(h) => h.maintenant()?,
            None => defaut.maintenant()?,
        }
        .date_metier;
        let fichier = ConfigFichier::charger_ou_creer(repertoire, aujourd_hui)?;
        fichier.controler_exploitation()?;
        let horloge: Arc<dyn Horloge> = match &options.horloge {
            Some(h) => h.clone(),
            None => Arc::new(cf(&chemin_cfg, fichier.horloge())?),
        };
        let version = match &options.version {
            Some(v) => v.clone(),
            None => version_du_binaire()?,
        };
        let moyens = cf(&chemin_cfg, developpement::moyens())?;
        let source = cf(&chemin_cfg, fichier.source())?;

        let sync_active = fichier.synchronisation.active;
        let client =
            sync_active.then(|| synchro::construire_client(repertoire, &fichier.synchronisation));
        let mut vue_sync = VueConfigSync {
            active: sync_active,
            demarree: false,
            url_serveur: sync_active.then(|| fichier.synchronisation.url_serveur.clone()),
            erreur: client.as_ref().and_then(|r| r.as_ref().err().cloned()),
        };
        *infos = Some(VueInfosPoste {
            source: source.as_str().to_owned(),
            libelle_poste: fichier.libelle_poste.clone(),
            etablissement: fichier.etablissement.nom.clone(),
            version_logicielle: version.as_str().to_owned(),
            developpement: fichier.developpement,
            signataires: cles::NATURE_SIGNATAIRES.to_owned(),
            referentiel: if fichier.utilise_catalogue_developpement() {
                developpement::NATURE_REFERENTIEL.to_owned()
            } else {
                crate::referentiel::NATURE_REFERENTIEL.to_owned()
            },
            seuil_ecart: fichier.seuil_ecart,
            moyens: developpement::vues_moyens(),
            synchronisation: vue_sync.clone(),
        });

        if let Some(p) = &fichier.source_precedente {
            let enrole = SuccesseurEnrole {
                source: &source,
                predecesseur: p,
            };
            adopter_successeur(
                repertoire,
                &enrole,
                horloge.maintenant()?.horodatage.ms_unix(),
            )?;
        }
        let successeur = source_remplacee(repertoire, &source)?.is_some();
        let jeu = |mode| cles::jeu(repertoire, mode, &fichier.poste, successeur);
        if fichier.source_precedente.is_some() {
            cles::exiger(repertoire, &jeu("reel"))?;
        }
        let config = ConfigPoste {
            repertoire: repertoire.to_path_buf(),
            source,
            source_formation: cf(&chemin_cfg, fichier.source_formation())?,
            libelle_poste: fichier.libelle_poste.clone(),
            etab_id: fichier.etab_id.clone(),
            etablissement: cf(&chemin_cfg, fichier.etablissement())?,
            exercice: cf(&chemin_cfg, fichier.exercice())?,
            exercices_suivants: cf(&chemin_cfg, fichier.exercices_suivants())?,
            mise_en_service: cf(&chemin_cfg, fichier.date_mise_en_service())?,
            parametres_cloture: fichier.parametres_cloture(),
            version,
            justification_version: fichier.justification_version.clone(),
            moyens: moyens.clone(),
            seuil_ecart: fichier.seuil_ecart,
        };
        // Référentiel signé du serveur ; catalogue de développement sur demande explicite.
        // Territoire, régime par défaut et régimes proposés : section `vente` de la
        // configuration de l'établissement / du poste (CAT § 7.1, F-TAR-01).
        let parametres_vente = cf(&chemin_cfg, crate::referentiel::parametres_vente(&fichier))?;
        let regimes = cf(&chemin_cfg, crate::referentiel::regimes_proposes(&fichier))?;
        let referentiel = (!fichier.utilise_catalogue_developpement()).then(|| {
            Arc::new(
                tilo_poste_noyau::CatalogueReferentiel::nouveau(parametres_vente)
                    .avec_regimes(regimes),
            )
        });
        let catalogue: Arc<dyn tilo_poste_noyau::Catalogue> = match &referentiel {
            Some(c) => c.clone(),
            None => Arc::new(cf(&chemin_cfg, developpement::catalogue())?),
        };
        let services = Services {
            horloge,
            authentificateur: Arc::new(developpement::authentificateur()),
            catalogue,
            signataires: Arc::new(cles::charger_ou_generer(repertoire, &jeu("reel"))?),
            signataires_formation: Arc::new(cles::charger_ou_generer(
                repertoire,
                &jeu("formation"),
            )?),
        };
        let noyau = match correction_heure {
            // TECH-HORO-01 : heure confirmée par un responsable (HEURE_CORRIGEE avant DEMARRAGE).
            Some((responsable_id, pin)) => {
                PosteNoyau::demarrer_avec_correction_heure(config, services, responsable_id, pin)?
            }
            None => PosteNoyau::demarrer(config, services)?,
        };
        // Imprimante ESC/POS et tiroir-caisse (simulés par défaut, `peripheriques` du fichier).
        let peripheriques =
            tilo_poste_noyau::Peripheriques::depuis_config(fichier.peripheriques.clone())
                .map_err(|e| e.to_string());
        noyau.brancher_peripheriques(cf(&chemin_cfg, peripheriques)?)?;
        // TPE intégré (F-PAI-04) : sans section `tpe`, TPE autonome (D-TPE-01).
        if let Some(t) = &fichier.tpe {
            noyau.brancher_tpe(cf(&chemin_cfg, t.terminal())?)?;
        }
        if let Some(cat) = &referentiel {
            crate::referentiel::brancher(
                repertoire,
                &fichier,
                &noyau,
                cat,
                options.synchronisation,
            );
        }
        tracing::warn!(
            "poste démarré avec des clés et un référentiel de DÉVELOPPEMENT (aucune valeur probante)"
        );

        let mut tache = None;
        if let (Some(Ok(client)), true) = (client, options.synchronisation) {
            let periode = Duration::from_secs(fichier.synchronisation.periode_secondes.max(5));
            let n = noyau.clone();
            tache = Some(tauri::async_runtime::block_on(async move {
                n.demarrer_synchronisation(client, periode)
            }));
            vue_sync.demarree = true;
        }
        if let Some(i) = infos.as_mut() {
            i.synchronisation = vue_sync;
        }
        // Z automatique (CL § 5.1-5.3) : Z de secours au démarrage si la journée précédente
        // n'est pas close, puis contrôle périodique (Z à l'heure de coupure). Un échec est
        // journalisé sans empêcher le démarrage : le moteur bloque alors l'encaissement.
        let mut clotures_auto = None;
        if fichier.z_automatique {
            match noyau.cloture_automatique(OrigineClotureAuto::Demarrage) {
                Ok(c) if !c.is_empty() => {
                    tracing::info!(nb = c.len(), "Z de secours produit au démarrage");
                }
                Ok(_) => {}
                Err(e) => tracing::error!(erreur = %e, "Z de secours au démarrage en échec"),
            }
            if options.clotures_automatiques {
                let n = noyau.clone();
                clotures_auto = Some(tauri::async_runtime::block_on(async move {
                    n.demarrer_clotures_automatiques(PERIODE_CLOTURES_AUTO)
                }));
            }
        }
        // Vérification d'intégrité périodique (F-FIS-06), en plus de celle du démarrage.
        let verifications = options.verifications_periodiques.then(|| {
            let n = noyau.clone();
            tauri::async_runtime::block_on(async move {
                n.demarrer_verifications_periodiques(PERIODE_VERIFICATION_INTEGRITE)
            })
        });
        Ok(Poste {
            noyau,
            moyens,
            operateurs: developpement::operateurs(),
            sync: Mutex::new(tache),
            clotures_auto: Mutex::new(clotures_auto),
            verifications: Mutex::new(verifications),
        })
    }

    fn lire(&self) -> Result<RwLockReadGuard<'_, Interne>, ErreurIpc> {
        self.interne
            .read()
            .map_err(|_| erreur("VERROU", "verrou interne empoisonné"))
    }

    /// Redémarre le poste refusé, après une levée de blocage par un responsable.
    fn relancer(&self, correction_heure: Option<(&str, &str)>) -> Result<VueDemarrage, ErreurIpc> {
        let mut g = self
            .interne
            .write()
            .map_err(|_| erreur("VERROU", "verrou interne empoisonné"))?;
        if g.etat.is_ok() {
            return Err(erreur("INTERDIT", "le poste est déjà démarré"));
        }
        *g = Self::lancer(&self.repertoire, &self.options, correction_heure);
        drop(g);
        Ok(self.demarrage())
    }

    /// Restaure la dernière sauvegarde vérifiée de chaque base altérée ou illisible (F-ADM-04),
    /// sur accord d'un responsable, puis redémarre (JET RESTAURATION au démarrage).
    ///
    /// Le plancher vient de la copie locale du dernier accusé ; sans elle, l'accord explicite
    /// `accepte_plancher_inconnu` est exigé et tracé (TECH-NUM-01).
    fn restaurer(
        &self,
        responsable_id: &str,
        pin: &str,
        accepte_plancher_inconnu: bool,
    ) -> Result<VueDemarrage, ErreurIpc> {
        if self.lire()?.etat.is_ok() {
            return Err(erreur("INTERDIT", "le poste est déjà démarré"));
        }
        let inst = Self::aujourd_hui(&self.options)?;
        let fichier = self.configuration(&inst)?;
        let auth = developpement::authentificateur();
        let mut restaurees = 0;
        for source in [fichier.source(), fichier.source_formation()] {
            let source = source.map_err(|e| erreur("CONFIGURATION", e))?;
            if base_intacte(&self.repertoire, &source) {
                continue;
            }
            let Some(sauvegarde) = derniere_sauvegarde(&self.repertoire, &source) else {
                return Err(erreur(
                    "SAUVEGARDE_ABSENTE",
                    format!("aucune sauvegarde de la base {source}"),
                ));
            };
            restaurer_poste(
                &DemandeRestauration {
                    repertoire: &self.repertoire,
                    source: &source,
                    sauvegarde: &sauvegarde,
                    plancher: &[],
                    accepte_plancher_inconnu,
                    maintenant_ms: inst.horodatage.ms_unix(),
                },
                &auth,
                responsable_id,
                pin,
            )
            .map_err(ErreurIpc::from)?;
            restaurees += 1;
        }
        if restaurees == 0 {
            return Err(erreur(
                "INTERDIT",
                "aucune base à restaurer : les bases sont intègres",
            ));
        }
        self.relancer(None)
    }

    /// Configuration relue hors démarrage, avec le même refus des composants de développement.
    fn configuration(
        &self,
        inst: &tilo_poste_noyau::InstantPoste,
    ) -> Result<ConfigFichier, ErreurIpc> {
        let f = ConfigFichier::charger_ou_creer(&self.repertoire, inst.date_metier)?;
        f.controler_exploitation()?;
        Ok(f)
    }

    /// Ouvre la source successeur d'une source figée ou perdue (ADR 0002, D-INA-10), puis
    /// redémarre. Reprise possible à toute étape : la désignation est idempotente et la
    /// configuration n'est remplacée qu'ensuite.
    fn ouvrir_successeur(
        &self,
        responsable_id: &str,
        pin: &str,
    ) -> Result<VueDemarrage, ErreurIpc> {
        if self.lire()?.etat.is_ok() {
            return Err(erreur("INTERDIT", "le poste est déjà démarré"));
        }
        let inst = Self::aujourd_hui(&self.options)?;
        let fichier = self.configuration(&inst)?;
        let config = |e: String| erreur("CONFIGURATION", e);
        let source = fichier.source().map_err(config)?;
        let dossier = if fichier.synchronisation.active {
            let d = ConfigFichier::dossier_successeur(&self.repertoire, &source).map_err(config)?;
            Some(d.ok_or_else(|| {
                erreur(
                    "INTERDIT",
                    "poste relié au serveur : la source successeur est enrôlée par \
                     l'administration, et son dossier déposé dans le répertoire de données",
                )
            })?)
        } else {
            None
        };
        let enrole = dossier.as_ref().and_then(|(s, c)| {
            c.source_precedente.as_ref().map(|p| SuccesseurEnrole {
                source: s,
                predecesseur: p,
            })
        });
        let suivante = |s: &SourceId| {
            match &dossier {
                Some((_, d)) => fichier.pour_successeur_enrole(s, d, inst.date_metier),
                None => fichier.pour_successeur(s, inst.date_metier),
            }
            .map_err(config)
        };
        // Exercice et jour contrôlés avant toute désignation.
        suivante(dossier.as_ref().map_or(&source, |(s, _)| s))?;
        let successeur = designer_successeur(
            &DemandeSuccesseur {
                repertoire: &self.repertoire,
                source: &source,
                maintenant_ms: inst.horodatage.ms_unix(),
                enrole,
            },
            &developpement::authentificateur(),
            responsable_id,
            pin,
        )?;
        let suivante = suivante(&successeur)?;
        if let Some((s, _)) = &dossier {
            cles::installer(
                &self.repertoire.join(s.as_str()),
                &self.repertoire,
                &suivante.poste,
            )?;
        }
        suivante.ecrire(&self.repertoire)?;
        self.relancer(None)
    }

    /// Envoie au serveur ce qu'il n'a pas reçu de la source figée, avant l'enrôlement de son
    /// successeur (ADR 0002). Aucune écriture dans la chaîne figée.
    fn transmettre_figee(&self) -> Result<(), ErreurIpc> {
        let inst = Self::aujourd_hui(&self.options)?;
        let fichier = self.configuration(&inst)?;
        if !fichier.synchronisation.active {
            return Err(erreur("INTERDIT", "poste non relié au serveur"));
        }
        let config = |e: String| erreur("CONFIGURATION", e);
        let source = fichier.source().map_err(config)?;
        let client = synchro::construire_client_direct(&self.repertoire, &fichier.synchronisation)
            .map_err(config)?;
        let bilan = tauri::async_runtime::block_on(transmettre_source_figee(
            &self.repertoire,
            &source,
            &client,
        ))?;
        tracing::info!(source = %source, seq_a = ?bilan.seq_a, "source figée transmise");
        Ok(())
    }

    /// Sources figées du poste : la source configurée si elle l'est, puis celles qu'elle a
    /// remplacées, de la plus récente à la plus ancienne.
    fn sources_figees(&self, source: &SourceId) -> Vec<SourceFigee> {
        let mut v: Vec<SourceFigee> = Vec::new();
        let mut courante = source.clone();
        let mut suivante = source_figee(&self.repertoire, &courante);
        if matches!(suivante, Ok(None)) {
            suivante = source_remplacee(&self.repertoire, &courante);
        }
        while let Ok(Some(f)) = suivante {
            let Ok(s) = SourceId::nouveau(&f.source_id) else {
                break;
            };
            if v.iter().any(|x| x.source_id == f.source_id) {
                break;
            }
            courante = s;
            v.push(f);
            suivante = source_remplacee(&self.repertoire, &courante);
        }
        v
    }

    /// Consultation d'une source figée : libre tant que le poste est refusé (personne ne peut s'y
    /// connecter), réservée à un opérateur connecté ensuite.
    fn source_consultable(&self, source: &str) -> Result<SourceId, ErreurIpc> {
        if let Ok(p) = &self.lire()?.etat
            && p.noyau.etat()?.operateur.is_none()
        {
            return Err(erreur("NON_CONNECTE", "aucun opérateur connecté"));
        }
        SourceId::nouveau(source).map_err(|e| erreur("DONNEE", e.to_string()))
    }

    /// Exécute une requête du noyau (commande `tilo`). `ARRET` est réservé à l'application
    /// (fermeture de la fenêtre).
    pub fn traiter(&self, requete: Requete) -> Result<Reponse, ErreurIpc> {
        let g = self.lire()?;
        let p = g.etat.as_ref().map_err(Clone::clone)?;
        if matches!(requete, Requete::Arret) {
            return Err(erreur(
                "INTERDIT",
                "l'arrêt du poste est déclenché par la fermeture de l'application",
            ));
        }
        let ecriture_a_envoyer = matches!(
            requete,
            Requete::Valider { .. } | Requete::Annuler { .. } | Requete::Retourner { .. }
        ) || matches!(requete, Requete::OuvrirTiroir { .. });
        let reponse = p.noyau.traiter(requete)?;
        if ecriture_a_envoyer && let Some(s) = verrou(&p.sync)?.as_ref() {
            s.declencher();
        }
        Ok(reponse)
    }

    /// Exécute une requête de l'application (commande `poste`), sans écriture fiscale.
    pub fn traiter_poste(&self, requete: RequetePoste) -> Result<ReponsePoste, ErreurIpc> {
        match &requete {
            RequetePoste::Demarrage => {
                return Ok(ReponsePoste::Demarrage(Box::new(self.demarrage())));
            }
            RequetePoste::CorrigerHeureDemarrage {
                responsable_id,
                pin,
            } => {
                let v = self.relancer(Some((responsable_id, pin)))?;
                return Ok(ReponsePoste::Demarrage(Box::new(v)));
            }
            RequetePoste::RestaurerSauvegarde {
                responsable_id,
                pin,
                accepte_plancher_inconnu,
            } => {
                let v = self.restaurer(responsable_id, pin, *accepte_plancher_inconnu)?;
                return Ok(ReponsePoste::Demarrage(Box::new(v)));
            }
            RequetePoste::OuvrirSourceSuccesseur {
                responsable_id,
                pin,
            } => {
                let v = self.ouvrir_successeur(responsable_id, pin)?;
                return Ok(ReponsePoste::Demarrage(Box::new(v)));
            }
            RequetePoste::RelancerSynchronisation if self.lire()?.etat.is_err() => {
                self.transmettre_figee()?;
                return Ok(ReponsePoste::Ok);
            }
            RequetePoste::TicketsFiges { source, filtre } => {
                let s = self.source_consultable(source)?;
                return Ok(ReponsePoste::TicketsFiges(tickets_figes(
                    &self.repertoire,
                    &s,
                    filtre,
                )?));
            }
            RequetePoste::TicketFige { source, numero } => {
                let s = self.source_consultable(source)?;
                return Ok(ReponsePoste::Ticket(Box::new(lire_ticket_fige(
                    &self.repertoire,
                    &s,
                    numero,
                )?)));
            }
            _ => {}
        }
        let g = self.lire()?;
        let p = g.etat.as_ref().map_err(Clone::clone)?;
        Ok(match requete {
            RequetePoste::Demarrage
            | RequetePoste::CorrigerHeureDemarrage { .. }
            | RequetePoste::RestaurerSauvegarde { .. }
            | RequetePoste::OuvrirSourceSuccesseur { .. }
            | RequetePoste::TicketsFiges { .. }
            | RequetePoste::TicketFige { .. } => {
                return Err(erreur("INTERDIT", "requête de démarrage"));
            }
            RequetePoste::RelancerSynchronisation => match verrou(&p.sync)?.as_ref() {
                Some(s) => {
                    s.relancer();
                    ReponsePoste::Ok
                }
                None => {
                    return Err(erreur("INTERDIT", "la synchronisation n'est pas démarrée"));
                }
            },
            RequetePoste::Operateurs => ReponsePoste::Operateurs(p.operateurs.clone()),
            RequetePoste::Articles {
                categorie,
                recherche,
            } => ReponsePoste::Articles(
                p.noyau
                    .articles(categorie.as_deref(), recherche.as_deref())
                    .map_err(ErreurIpc::from)?,
            ),
            RequetePoste::EvaluerReglements { reglements } => {
                ReponsePoste::EvaluationReglements(p.evaluer_reglements(&reglements)?)
            }
            RequetePoste::EvaluerComptage { comptage } => {
                ReponsePoste::Comptage(evaluer_comptage(comptage)?)
            }
            RequetePoste::EvaluerRetour { numero, lignes } => {
                ReponsePoste::Montant(p.evaluer_retour(&numero, &lignes)?)
            }
            RequetePoste::Tickets => ReponsePoste::Tickets(p.tickets()?),
            RequetePoste::Ticket { numero } => ReponsePoste::Ticket(Box::new(p.ticket(&numero)?)),
        })
    }

    /// État de démarrage.
    #[must_use]
    pub fn demarrage(&self) -> VueDemarrage {
        let (pret, refus, infos) = match self.interne.read() {
            Ok(g) => (
                g.etat.is_ok(),
                g.etat.as_ref().err().cloned(),
                g.infos.clone(),
            ),
            Err(_) => (
                false,
                Some(erreur("VERROU", "verrou interne empoisonné")),
                None,
            ),
        };
        // Dernière sauvegarde vérifiée de la base réelle, proposée au responsable en cas de refus.
        let source = infos
            .as_ref()
            .and_then(|i| SourceId::nouveau(&i.source).ok());
        let sauvegarde_disponible = refus
            .as_ref()
            .and(source.as_ref())
            .and_then(|s| derniere_sauvegarde(&self.repertoire, s))
            .map(|p| p.display().to_string());
        let synchronise = infos.as_ref().is_some_and(|i| i.synchronisation.active);
        let sources_figees = source
            .as_ref()
            .map(|s| self.sources_figees(s))
            .unwrap_or_default()
            .into_iter()
            .map(|f| VueSourceFigee {
                non_transmis: if synchronise {
                    f.non_transmis(&self.repertoire)
                } else {
                    0
                },
                seq: f.seq(),
                source: f.source_id,
                motif: f.motif,
                successeur: f.successeur,
            })
            .collect();
        // Poste synchronisé : une fois l'ancienne source remplacée au serveur, une sauvegarde n'est
        // plus une issue.
        let successeur_local = refus.as_ref().is_some_and(|r| {
            let enrole = || {
                source.as_ref().is_some_and(|s| {
                    ConfigFichier::dossier_successeur(&self.repertoire, s)
                        .inspect_err(|e| tracing::error!(erreur = %e, "dossier illisible"))
                        .is_ok_and(|d| d.is_some())
                })
            };
            match r.code.as_str() {
                "SOURCE_FIGEE" => infos.is_some() && (!synchronise || enrole()),
                "BASE_ALTEREE" | "STOCKAGE" if synchronise => enrole(),
                "BASE_ALTEREE" | "STOCKAGE" => infos.is_some() && sauvegarde_disponible.is_none(),
                _ => false,
            }
        });
        VueDemarrage {
            version_contrat: VERSION_CONTRAT,
            pret,
            refus,
            repertoire: self.repertoire.display().to_string(),
            infos,
            sauvegarde_disponible,
            sources_figees,
            successeur_local,
        }
    }

    /// Arrêt propre : synchronisation arrêtée, puis JET `ARRET` (sans lui, le prochain
    /// démarrage signale un arrêt anormal).
    pub fn arreter(&self) {
        let Ok(g) = self.lire() else { return };
        let Ok(p) = g.etat.as_ref() else { return };
        let verifications = p.verifications.lock().ok().and_then(|mut s| s.take());
        if let Some(t) = verifications {
            tauri::async_runtime::block_on(t.arreter());
        }
        let clotures = p.clotures_auto.lock().ok().and_then(|mut s| s.take());
        if let Some(t) = clotures {
            tauri::async_runtime::block_on(t.arreter());
        }
        let tache = p.sync.lock().ok().and_then(|mut s| s.take());
        if let Some(t) = tache {
            tauri::async_runtime::block_on(t.arreter());
        }
        if let Err(e) = p.noyau.arreter() {
            tracing::error!(erreur = %e, "arrêt du noyau");
        }
    }
}

fn metier(e: impl core::fmt::Display) -> ErreurIpc {
    erreur("REFUS_METIER", e.to_string())
}

fn somme(valeurs: impl IntoIterator<Item = i64>) -> Result<i64, ErreurIpc> {
    valeurs.into_iter().try_fold(0i64, |acc, v| {
        acc.checked_add(v)
            .ok_or_else(|| metier("dépassement de capacité"))
    })
}

/// Total d'un comptage, calculé par `tilo_fiscal::session::Comptage` (mêmes contrôles que la
/// fermeture : dénominations EUR, montants positifs).
fn evaluer_comptage(c: ComptageDto) -> Result<VueComptage, ErreurIpc> {
    let mut coupures = std::collections::BTreeMap::new();
    for x in c.coupures {
        if coupures.insert(x.valeur, x.nombre).is_some() {
            return Err(metier(format!(
                "coupure de {} centimes comptée deux fois",
                x.valeur
            )));
        }
    }
    let comptage = Comptage {
        coupures,
        autres: c.autres,
    };
    comptage.valider().map_err(metier)?;
    let especes = comptage.especes().map_err(metier)?;
    let total = somme(std::iter::once(especes).chain(comptage.autres.values().copied()))?;
    Ok(VueComptage { especes, total })
}

impl Poste {
    /// Reste dû, rendu et validité : même fonction que la validation par le noyau
    /// (`calculer_rendu`, MET § 4.6, I-VEN-07).
    fn evaluer_reglements(
        &self,
        reglements: &[ReglementDto],
    ) -> Result<VueEvaluationReglements, ErreurIpc> {
        let panier = self.noyau.panier().map_err(ErreurIpc::from)?;
        let du = panier.totaux.ttc;
        let regle = somme(reglements.iter().map(|r| r.montant))?;
        let reste_du = du.checked_sub(regle).map_or(0, |r| r.max(0));
        let saisis = reglements
            .iter()
            .map(|r| {
                Ok(ReglementSaisi {
                    moyen: Code::nouveau(&r.moyen).map_err(metier)?,
                    montant: Montant::depuis_centimes(r.montant).map_err(metier)?,
                    ref_externe: r.ref_externe.clone(),
                })
            })
            .collect::<Result<Vec<_>, ErreurIpc>>()?;
        let total = Montant::depuis_centimes(du).map_err(metier)?;
        let (rendu, validable, message) = if panier.lignes.is_empty() {
            (0, false, Some("panier vide".to_owned()))
        } else if saisis.is_empty() {
            (0, false, None)
        } else {
            match calculer_rendu(total, &saisis, &self.moyens) {
                Ok(figes) => (somme(figes.iter().map(|r| r.rendu.centimes()))?, true, None),
                Err(e) => (0, false, Some(e.to_string())),
            }
        };
        Ok(VueEvaluationReglements {
            du,
            regle,
            reste_du,
            rendu,
            validable,
            message,
        })
    }

    /// Ticket scellé du mode courant, relu depuis la base locale par le noyau (lecture seule).
    fn ticket(&self, numero: &str) -> Result<VueTicket, ErreurIpc> {
        self.noyau.lire_ticket(numero).map_err(ErreurIpc::from)
    }

    /// Tickets scellés du mode courant (compatibilité de `TICKETS` : 200 plus récents), relus
    /// depuis la base locale par le noyau ; la consultation paginée et filtrée passe par la
    /// requête `TICKETS` du noyau.
    fn tickets(&self) -> Result<Vec<VueTicketResume>, ErreurIpc> {
        let page = self
            .noyau
            .tickets(&FiltreTicketsDto {
                limite: Some(200),
                ..FiltreTicketsDto::default()
            })
            .map_err(ErreurIpc::from)?;
        Ok(page
            .tickets
            .into_iter()
            .map(|t| VueTicketResume {
                numero: t.numero,
                nature: t.nature,
                horodatage: t.horodatage,
                ttc: t.ttc,
                origine: t.origine,
                corrige: t.corrige,
            })
            .collect())
    }

    /// Remboursement exact (négatif) d'un retour, quantités partielles comprises : calculé au
    /// prorata par le noyau (`EVALUER_RETOUR`, même calcul que la validation, cumul des retours
    /// antérieurs contrôlé, INV-INALT-06).
    fn evaluer_retour(&self, numero: &str, lignes: &[LigneRetourDto]) -> Result<i64, ErreurIpc> {
        if lignes.is_empty() {
            return Err(metier("aucune ligne retournée"));
        }
        Ok(self
            .noyau
            .evaluer_retour(numero, lignes)
            .map_err(ErreurIpc::from)?
            .remboursement)
    }
}
