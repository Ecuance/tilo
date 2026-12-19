//! Service de l'application : démarrage de `tilo-poste-noyau` dans le répertoire de données,
//! refus de démarrer conservé et affiché, synchronisation optionnelle, compléments sans
//! écriture fiscale (évaluations, journal des tickets émis).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tilo_domain::reglement::{MoyensPaiement, ReglementSaisi, calculer_rendu};
use tilo_domain::valeurs::{Code, Montant};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::session::Comptage;
use tilo_poste_noyau::ipc::{
    ComptageDto, LigneRetourDto, ModePoste, ReglementDto, Reponse, Requete, VueTicket,
};
use tilo_poste_noyau::{ConfigPoste, ErreurIpc, Horloge, PosteNoyau, Services, TacheSync};

use crate::config::ConfigFichier;
use crate::contrat::{
    ReponsePoste, RequetePoste, VERSION_CONTRAT, VueArticle, VueComptage, VueConfigSync,
    VueDemarrage, VueEvaluationReglements, VueInfosPoste, VueOperateurConnu, VueTicketResume,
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
            ..Self::default()
        }
    }
}

/// Poste démarré.
struct Poste {
    noyau: PosteNoyau,
    moyens: MoyensPaiement,
    articles: Vec<VueArticle>,
    operateurs: Vec<VueOperateurConnu>,
    /// Tickets émis depuis le lancement (réponses du noyau), pour la consultation à l'écran.
    /// Le noyau n'expose pas encore de consultation de la chaîne (écart signalé).
    journal: Mutex<Vec<VueTicket>>,
    sync: Mutex<Option<TacheSync>>,
}

/// Service géré par Tauri : poste démarré, ou refus de démarrer (poste bloqué).
pub struct ServicePoste {
    repertoire: PathBuf,
    infos: Option<VueInfosPoste>,
    etat: Result<Poste, ErreurIpc>,
}

impl core::fmt::Debug for ServicePoste {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ServicePoste")
            .field("repertoire", &self.repertoire)
            .field("pret", &self.etat.is_ok())
            .finish_non_exhaustive()
    }
}

fn verrou<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, ErreurIpc> {
    m.lock()
        .map_err(|_| erreur("VERROU", "verrou interne empoisonné"))
}

/// Version logicielle : semver du paquet + SHA-512 du binaire en cours (CLAUDE.md règle 10).
fn version_du_binaire() -> Result<VersionLogicielle, ErreurDemarrage> {
    let v = |e: &dyn core::fmt::Display| ErreurDemarrage::Version(e.to_string());
    let binaire = std::env::current_exe().map_err(|e| v(&e))?;
    let empreinte = sha512(&std::fs::read(&binaire).map_err(|e| v(&e))?);
    VersionLogicielle::nouvelle(&format!(
        "{}+{}",
        env!("CARGO_PKG_VERSION"),
        empreinte.en_hex()
    ))
    .map_err(|e| v(&e))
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
            infos: None,
            etat: Err(e.into()),
        }
    }

    /// Démarre le poste dans `repertoire` : configuration (créée en développement au premier
    /// lancement), clés logicielles de développement, référentiel de développement, puis
    /// `PosteNoyau::demarrer` (bases réelle et formation **vérifiées**). Ne panique jamais :
    /// un refus (base altérée, configuration, clés) est conservé et renvoyé à chaque commande.
    #[must_use]
    pub fn demarrer(repertoire: &Path, options: OptionsDemarrage) -> Self {
        let mut infos = None;
        let etat = Self::demarrer_poste(repertoire, &options, &mut infos).map_err(ErreurIpc::from);
        if let Err(e) = &etat {
            tracing::error!(code = %e.code, message = %e.message, "démarrage du poste refusé");
        }
        ServicePoste {
            repertoire: repertoire.to_path_buf(),
            infos,
            etat,
        }
    }

    fn demarrer_poste(
        repertoire: &Path,
        options: &OptionsDemarrage,
        infos: &mut Option<VueInfosPoste>,
    ) -> Result<Poste, ErreurDemarrage> {
        std::fs::create_dir_all(repertoire)
            .map_err(|e| ErreurDemarrage::Repertoire(format!("{} : {e}", repertoire.display())))?;
        let chemin_cfg = repertoire.join(crate::config::NOM_FICHIER);
        let defaut = tilo_poste_noyau::HorlogeSysteme {
            tz_min: 60,
            coupure_min: 240,
        };
        let aujourd_hui = match &options.horloge {
            Some(h) => h.maintenant()?,
            None => defaut.maintenant()?,
        }
        .date_metier;
        let fichier = ConfigFichier::charger_ou_creer(repertoire, aujourd_hui)?;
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
            referentiel: developpement::NATURE_REFERENTIEL.to_owned(),
            seuil_ecart: fichier.seuil_ecart,
            moyens: developpement::vues_moyens(),
            synchronisation: vue_sync.clone(),
        });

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
        let services = Services {
            horloge,
            authentificateur: Arc::new(developpement::authentificateur()),
            catalogue: Arc::new(cf(&chemin_cfg, developpement::catalogue())?),
            signataires: Arc::new(cles::charger_ou_generer(repertoire, "reel")?),
            signataires_formation: Arc::new(cles::charger_ou_generer(repertoire, "formation")?),
        };
        let noyau = PosteNoyau::demarrer(config, services)?;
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
        Ok(Poste {
            noyau,
            moyens,
            articles: developpement::articles(),
            operateurs: developpement::operateurs(),
            journal: Mutex::new(Vec::new()),
            sync: Mutex::new(tache),
        })
    }

    fn poste(&self) -> Result<&Poste, ErreurIpc> {
        self.etat.as_ref().map_err(Clone::clone)
    }

    /// Exécute une requête du noyau (commande `tilo`). `ARRET` est réservé à l'application
    /// (fermeture de la fenêtre).
    pub fn traiter(&self, requete: Requete) -> Result<Reponse, ErreurIpc> {
        let p = self.poste()?;
        if matches!(requete, Requete::Arret) {
            return Err(erreur(
                "INTERDIT",
                "l'arrêt du poste est déclenché par la fermeture de l'application",
            ));
        }
        let ecriture_a_envoyer = matches!(
            requete,
            Requete::Valider { .. } | Requete::Annuler { .. } | Requete::Retourner { .. }
        );
        let reponse = p.noyau.traiter(requete)?;
        if let Reponse::Ticket(t) = &reponse {
            let mut j = verrou(&p.journal)?;
            if !j.iter().any(|x| x.numero == t.numero && x.mode == t.mode) {
                j.push((**t).clone());
            }
        }
        if ecriture_a_envoyer && let Some(s) = verrou(&p.sync)?.as_ref() {
            s.declencher();
        }
        Ok(reponse)
    }

    /// Exécute une requête de l'application (commande `poste`), sans écriture fiscale.
    pub fn traiter_poste(&self, requete: RequetePoste) -> Result<ReponsePoste, ErreurIpc> {
        if matches!(requete, RequetePoste::Demarrage) {
            return Ok(ReponsePoste::Demarrage(Box::new(self.demarrage())));
        }
        let p = self.poste()?;
        Ok(match requete {
            RequetePoste::Demarrage => ReponsePoste::Demarrage(Box::new(self.demarrage())),
            RequetePoste::Operateurs => ReponsePoste::Operateurs(p.operateurs.clone()),
            RequetePoste::Articles => ReponsePoste::Articles(p.articles.clone()),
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
        VueDemarrage {
            version_contrat: VERSION_CONTRAT,
            pret: self.etat.is_ok(),
            refus: self.etat.as_ref().err().cloned(),
            repertoire: self.repertoire.display().to_string(),
            infos: self.infos.clone(),
        }
    }

    /// Arrêt propre : synchronisation arrêtée, puis JET `ARRET` (sans lui, le prochain
    /// démarrage signale un arrêt anormal).
    pub fn arreter(&self) {
        let Ok(p) = self.poste() else { return };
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
    fn mode(&self) -> Result<ModePoste, ErreurIpc> {
        Ok(self.noyau.etat().map_err(ErreurIpc::from)?.mode)
    }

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

    fn ticket(&self, numero: &str) -> Result<VueTicket, ErreurIpc> {
        let mode = self.mode()?;
        verrou(&self.journal)?
            .iter()
            .find(|t| t.numero == numero && t.mode == mode)
            .cloned()
            .ok_or_else(|| {
                erreur(
                    "DOCUMENT_INCONNU",
                    format!(
                        "ticket {numero} indisponible : seuls les tickets émis depuis le \
                         lancement du poste sont consultables"
                    ),
                )
            })
    }

    fn tickets(&self) -> Result<Vec<VueTicketResume>, ErreurIpc> {
        let mode = self.mode()?;
        let j = verrou(&self.journal)?;
        Ok(j.iter()
            .rev()
            .filter(|t| t.mode == mode)
            .map(|t| VueTicketResume {
                numero: t.numero.clone(),
                nature: t.nature.clone(),
                horodatage: t.horodatage.clone(),
                ttc: t.totaux.ttc,
                origine: t.origine.clone(),
                corrige: j
                    .iter()
                    .any(|c| c.mode == mode && c.origine.as_deref() == Some(t.numero.as_str())),
            })
            .collect())
    }

    /// Remboursement exact d'un retour de **lignes entières** : opposé de la somme des nets TTC
    /// figés dans le ticket d'origine (remise de ticket déjà répartie). Le noyau recalcule et
    /// refuse tout montant inexact (LEG-INALT-02, INV-INALT-06).
    fn evaluer_retour(&self, numero: &str, lignes: &[LigneRetourDto]) -> Result<i64, ErreurIpc> {
        let t = self.ticket(numero)?;
        if t.nature != "VENTE" {
            return Err(metier(
                "seul un ticket de vente peut faire l'objet d'un retour",
            ));
        }
        if lignes.is_empty() {
            return Err(metier("aucune ligne retournée"));
        }
        let nets = lignes
            .iter()
            .map(|l| {
                let o = t
                    .lignes
                    .iter()
                    .find(|x| x.num == l.num)
                    .ok_or_else(|| metier(format!("ligne {} absente du ticket", l.num)))?;
                if l.quantite_milli != o.quantite_milli {
                    return Err(metier("évaluation limitée au retour de lignes entières"));
                }
                Ok(o.net.ttc)
            })
            .collect::<Result<Vec<_>, ErreurIpc>>()?;
        somme(nets)?
            .checked_neg()
            .ok_or_else(|| metier("dépassement de capacité"))
    }
}
