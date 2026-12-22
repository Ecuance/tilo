// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Service applicatif du poste : [`PosteNoyau`], poignée partagée (`Clone`, `Send`, `Sync`)
//! sur le cœur protégé par un verrou. Chaque opération prend le verrou, lit l'horloge, scelle et
//! écrit atomiquement, puis rend une vue calculée. La synchronisation (tâche de fond) partage le
//! même cœur mais ne tient jamais le verrou pendant un échange réseau : la vente hors ligne
//! n'est jamais bloquée.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Libelle, Montant, Quantite};
use tilo_domain::vente::{Panier, RemiseManuelle, RemiseTicket, TypeRemiseLigne, TypeRemiseTicket};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{CodeJet, Gravite};
use tilo_fiscal::session::{Comptage, NatureMouvement};
use tilo_fiscal::temps::Horodatage;
use tilo_scellement::moteur::{Formation, Reel};
use tilo_sync::{BilanSync, ClientSync, ErreurSync};

use crate::chaine::Chaine;
use crate::erreurs::{ErreurIpc, ErreurNoyau, metier};
use crate::ipc::{
    ComptageDto, EtatPoste, LigneRetourDto, NatureMouvementDto, ReglementDto, RemiseDto, Reponse,
    Requete, TypeRemiseDto, VueCloture, VueFermeture, VueOperateur, VuePanier, VueSession,
    VueTicket,
};
use crate::operations::{self as op, Ctx, entier};
use crate::services::{ConfigPoste, InstantPoste, Operateur, RoleOperateur, Services};
use crate::sync::{FileOutbox, TacheSync};
use crate::vues::{marquages, mode_poste, vue_cloture, vue_panier};

/// Exécute `$corps` avec `$c` lié à la chaîne du mode courant (`Chaine<Reel>` ou
/// `Chaine<Formation>`) : le mode reste un paramètre de type jusque dans le moteur.
macro_rules! dans_chaine {
    ($coeur:expr, $c:ident => $corps:expr) => {
        match $coeur.mode {
            Mode::Reel => {
                let $c = &mut $coeur.reel;
                $corps
            }
            Mode::Formation => {
                let $c = &mut $coeur.formation;
                $corps
            }
        }
    };
}

/// Panier en cours (un seul, dans le mode courant).
struct PanierEnCours {
    panier: Panier,
    commande: String,
}

/// Correction demandée : annulation totale, ou retour partiel (lignes et remboursements).
struct DemandeCorrection {
    retour: Option<(Vec<tilo_domain::vente::DemandeRetour>, Vec<ReglementSaisi>)>,
    motif_code: String,
    motif: Option<String>,
}

/// État de la synchronisation (tenu par la tâche de fond).
#[derive(Debug, Default)]
pub(crate) struct EtatSync {
    pub(crate) en_ligne: bool,
    pub(crate) hors_ligne_depuis: Option<Horodatage>,
    /// Première tentative échouée d'un envoi dont les reprises continuent.
    pub(crate) coupure_depuis: Option<Horodatage>,
    pub(crate) derniere_erreur: Option<String>,
    /// Dernier refus du référentiel par le serveur ou par le poste (hors panne de réseau).
    pub(crate) erreur_referentiel: Option<String>,
    /// Envoi suspendu après un refus définitif du serveur : motif affiché à l'opérateur.
    pub(crate) suspendue: Option<String>,
    /// Acquittements en attente de `SYNC_OK` agrégé (D-INA-09).
    pub(crate) sync_ok: journal_sync::AgregatSyncOk,
}

/// Cœur du poste (sous verrou).
pub(crate) struct Coeur {
    cfg: ConfigPoste,
    services: Services,
    pub(crate) reel: Chaine<Reel>,
    formation: Chaine<Formation>,
    mode: Mode,
    operateur: Option<Operateur>,
    panier: Option<PanierEnCours>,
    /// Échecs de PIN et comptes verrouillés (F-SEC-02).
    acces: crate::acces::RegistreAcces,
    compteur_paniers: u64,
    tickets_formation: u64,
    demarre_le: Horodatage,
    pub(crate) sync: EtatSync,
    /// Journée commerciale du démarrage (Z automatique à l'heure de coupure, CL § 5.2).
    demarre_jour: tilo_fiscal::temps::DateMetier,
    /// Pilote physique du tiroir (point d'extension, INA § 10.4).
    tiroir: Option<Arc<dyn CommandeTiroir>>,
    /// Ouvertures du tiroir sans vente de la session réelle : (`seq` de la session, nombre).
    tiroir_session: Option<(u64, u32)>,
    /// TPE intégré et index des tentatives de paiement (F-PAI-04).
    tpe: paiement_carte::EtatTpe,
    /// Régime de consommation choisi pour le ticket en cours (F-TAR-01) ; `None` : régime par
    /// défaut du poste.
    regime_ticket: Option<tilo_domain::catalogue::RegimeConsommation>,
    /// Paniers en attente de la source réelle et de la source de formation (F-ENC-09, non
    /// fiscaux, fichiers séparés).
    attente_reel: crate::attente::RegistreAttente,
    attente_formation: crate::attente::RegistreAttente,
    /// Commandes à table reçues des bornes (F-RES-12, non fiscales).
    tables: table::EtatTables,
    /// Commandes du site à remettre au comptoir (F-WEB-03, non fiscales).
    retraits: retrait::EtatRetraits,
    /// Commandes ouvertes par table (F-RES-01, non fiscales, fichiers séparés par mode).
    salle_reel: crate::salle::RegistreSalle,
    salle_formation: crate::salle::RegistreSalle,
    /// Table chargée dans le panier en cours.
    salle_active: Option<salle::TableActive>,
    /// Dernière publication du référentiel refusée et motif (refus déjà inscrit au JET).
    referentiel_refuse: Option<(tilo_fiscal::hachage::Empreinte512, String)>,
    /// Caisse verrouillée (F-SEC-03) : aucun opérateur, panier conservé.
    verrouille: bool,
}

fn texte(s: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(s)
}

fn comptage(c: ComptageDto) -> Result<Comptage, ErreurNoyau> {
    let mut coupures = std::collections::BTreeMap::new();
    for x in c.coupures {
        if coupures.insert(x.valeur, x.nombre).is_some() {
            return Err(ErreurNoyau::Metier(format!(
                "coupure de {} centimes comptée deux fois",
                x.valeur
            )));
        }
    }
    Ok(Comptage {
        coupures,
        autres: c.autres,
    })
}

fn reglements(r: &[ReglementDto]) -> Result<Vec<ReglementSaisi>, ErreurNoyau> {
    r.iter()
        .map(|r| {
            Ok(ReglementSaisi {
                moyen: Code::nouveau(&r.moyen).map_err(metier)?,
                montant: Montant::depuis_centimes(r.montant).map_err(metier)?,
                // Forme unique scellée et comparée (bons d'avoir, F-PAI-08) : une référence
                // saisie avec des espaces est la même référence.
                ref_externe: r
                    .ref_externe
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect()
}

/// Contexte d'opération construit champ par champ (emprunts disjoints de la chaîne courante).
macro_rules! ctx {
    ($coeur:expr, $inst:expr) => {
        Ctx {
            cfg: &$coeur.cfg,
            inst: $inst,
            operateur: $coeur.operateur.as_ref(),
            hors_ligne: !$coeur.sync.en_ligne,
        }
    };
}

// Compléments du poste (consultation, tiroir, remises, retours, Z automatique, SYNC_OK) : modules
// enfants, déclarés après les macros qu'ils peuvent utiliser.
mod automatique;
mod complements;
mod consultation;
mod encaissement;
mod exploitation;
mod impression;
mod journal_sync;
mod paiement_carte;
mod rapports;
mod referentiel;
mod retrait;
mod salle;
mod succession;
mod table;
mod tiroir;
mod vente;

pub use automatique::{OrigineClotureAuto, TacheClotureAuto};
pub(crate) use consultation::ouvrir_figee;
pub use consultation::{lire_ticket_fige, tickets_figes};
pub(crate) use exploitation::retenir_dernier_accuse;
pub use exploitation::{
    DemandeRestauration, REPERTOIRE_SAUVEGARDES, SAUVEGARDES_CONSERVEES, TacheVerification,
    base_intacte, derniere_sauvegarde, restaurer_poste,
};
pub(crate) use paiement_carte::tentative_citee;
pub use paiement_carte::{MOYEN_CB, reference_reglement};
pub use succession::{
    DemandeSuccesseur, DernierZ, PredecesseurEnrole, SourceFigee, SuccesseurEnrole,
    adopter_successeur, designer_successeur, source_figee, source_remplacee,
};
pub use tiroir::{CommandeTiroir, PermisTiroir, SEUIL_TIROIR_SESSION};

impl Coeur {
    /// Répertoire de données du poste.
    pub(crate) fn repertoire(&self) -> &std::path::Path {
        &self.cfg.repertoire
    }

    fn maintenant(&self) -> Result<InstantPoste, ErreurNoyau> {
        self.services.horloge.maintenant()
    }

    fn exiger_operateur(&self) -> Result<&Operateur, ErreurNoyau> {
        self.operateur.as_ref().ok_or(ErreurNoyau::NonConnecte)
    }

    fn session_ouverte(&self) -> bool {
        match self.mode {
            Mode::Reel => self.reel.moteur.session_ouverte().is_some(),
            Mode::Formation => self.formation.moteur.session_ouverte().is_some(),
        }
    }

    /// JET de démarrage (`DEMARRAGE`) puis, si la version a changé depuis le dernier événement
    /// de la chaîne, `VERSION_LOGICIEL` (INV-INALT-14, CLAUDE.md règles 3 et 10).
    fn journaliser_demarrage(&mut self, inst: InstantPoste) -> Result<(), ErreurNoyau> {
        let ancienne = self.reel.derniere_version_jet.clone();
        // Premier démarrage : seuls les JET d'enrôlement (et de report, pour une source
        // successeur) précèdent : ce n'est pas un arrêt anormal.
        let arret_anormal = self.reel.dernier_code_jet.is_some_and(|c| {
            !matches!(
                c,
                CodeJet::Arret | CodeJet::CleEnrolement | CodeJet::CompteursReport
            )
        });
        let tete = self.reel.tete()?;
        let build = self
            .cfg
            .version
            .as_str()
            .split_once('+')
            .map_or("INCONNU", |(_, b)| b)
            .to_owned();
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: None,
            hors_ligne: true,
        };
        let mut ev = self
            .reel
            .evenement(CodeJet::Demarrage, &inst, &self.cfg.version, None)
            .avec_detail("arret_anormal", ValeurCanonique::Booleen(arret_anormal))
            .avec_detail("version", texte(self.cfg.version.as_str()))
            .avec_detail("build_hash", texte(&build))
            .avec_detail("schema_empreinte_ok", ValeurCanonique::Booleen(true))
            .avec_detail(
                "verif",
                texte(&format!(
                    "OK : {} enregistrement(s) vérifié(s) au démarrage",
                    self.reel.nb_enregistrements
                )),
            )
            .avec_detail("ntp", ValeurCanonique::Booleen(false))
            .avec_detail("tete_signataire", texte(&tete.hash));
        if arret_anormal {
            ev.gravite = Gravite::Alerte;
        }
        self.reel.ecrire_jet(&ev, &x.meta())?;
        if let Some(a) = ancienne.filter(|a| *a != self.cfg.version) {
            op::justifier_version(&mut self.reel, &x, &a)?;
        }
        // Clôtures M / A différées restées en attente (poste éteint en fin de mois, CL § 4.4 :
        // « en cascade au redémarrage »).
        op::rattraper(&mut self.reel, &x, inst.date_metier)?;
        Ok(())
    }

    /// Vérifie un PIN : **seul chemin** du noyau, échecs comptés, temporisés et inscrits au JET
    /// (F-SEC-02, voir [`crate::acces`]).
    fn authentifier(&mut self, id: &str, pin: &str) -> Result<Operateur, ErreurNoyau> {
        let ms = self.maintenant()?.horodatage.ms_unix();
        let authentificateur = Arc::clone(&self.services.authentificateur);
        let r = self
            .acces
            .authentifier(authentificateur.as_ref(), id, pin, ms);
        self.journaliser_acces();
        r
    }

    /// Accord d'un responsable, désigné par son identifiant et son PIN (F-SEC-04).
    fn accord_responsable(
        &mut self,
        operation: &str,
        id: &str,
        pin: &str,
    ) -> Result<Operateur, ErreurNoyau> {
        let r = self.authentifier(id, pin)?;
        if r.role != RoleOperateur::Responsable {
            return Err(ErreurNoyau::Habilitation(format!(
                "{operation} : l'accord doit venir d'un responsable"
            )));
        }
        Ok(r)
    }

    /// Accord d'un responsable pour une opération sensible d'un caissier (F-SEC-04) ; rend le
    /// responsable à citer, `None` si l'opérateur connecté est lui-même responsable.
    fn exiger_responsable(
        &mut self,
        operation: &str,
        autorisation: Option<crate::ipc::AutorisationDto>,
    ) -> Result<Option<Operateur>, ErreurNoyau> {
        if self.exiger_operateur()?.role == RoleOperateur::Responsable {
            return Ok(None);
        }
        let a = autorisation.ok_or_else(|| {
            ErreurNoyau::Habilitation(format!("{operation} : l'accord d'un responsable est exigé"))
        })?;
        self.accord_responsable(operation, &a.responsable_id, &a.pin)
            .map(Some)
    }

    /// Inscrit au JET les échecs d'authentification en attente. Si la chaîne ne peut pas être
    /// écrite, ils restent dans le registre des accès jusqu'à l'occasion suivante.
    fn journaliser_acces(&mut self) {
        while let Some(e) = self.acces.a_journaliser() {
            let ecrit = self.maintenant().and_then(|inst| {
                let x = ctx!(self, inst);
                dans_chaine!(self, c => {
                    let operateur = x.operateur.map(Operateur::reference);
                    let mut echec = c
                        .evenement(
                            CodeJet::EchecConnexion,
                            &inst,
                            &x.cfg.version,
                            operateur.clone(),
                        )
                        .avec_detail("methode", texte("PIN"))
                        .avec_detail("identifiant", texte(&e.identifiant))
                        .avec_detail("echecs_consecutifs", entier(u64::from(e.echecs)));
                    let verrou = e.verrouillage_s.map(|duree| {
                        echec.gravite = Gravite::Alerte;
                        c.evenement(CodeJet::CompteVerrouille, &inst, &x.cfg.version, operateur)
                            .avec_detail("utilisateur", texte(&e.identifiant))
                            .avec_detail("action", texte("VERROUILLE"))
                            .avec_detail(
                                "motif",
                                texte(&format!("{} échecs consécutifs", e.echecs)),
                            )
                            .avec_detail("duree_s", entier(duree))
                    });
                    c.lot(|lot| {
                        lot.ecrire_jet(&echec, &x.meta())?;
                        if let Some(v) = &verrou {
                            lot.ecrire_jet(v, &x.meta())?;
                        }
                        Ok(())
                    })
                })
            });
            if let Err(e) = ecrit {
                tracing::warn!(erreur = %e, "ECHEC_CONNEXION en attente de journalisation");
                return;
            }
            self.acces.journalise();
        }
    }

    fn connecter(&mut self, operateur_id: &str, pin: &str) -> Result<VueOperateur, ErreurNoyau> {
        if self.operateur.is_some() {
            return Err(ErreurNoyau::Interdit(
                "un opérateur est déjà connecté".to_owned(),
            ));
        }
        let o = self.authentifier(operateur_id, pin)?;
        self.etablir_connexion(o)
    }

    /// `CONNEXION` d'un opérateur déjà authentifié.
    fn etablir_connexion(&mut self, o: Operateur) -> Result<VueOperateur, ErreurNoyau> {
        let inst = self.maintenant()?;
        let vue = VueOperateur {
            id: o.id.clone(),
            nom_affiche: o.nom_affiche.clone(),
            role: o.role.code().to_owned(),
        };
        let details = vec![
            ("methode", texte("PIN")),
            ("role_effectif", texte(o.role.code())),
            ("terminal", texte(&self.cfg.libelle_poste)),
        ];
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: Some(&o),
            hors_ligne: !self.sync.en_ligne,
        };
        dans_chaine!(self, c => op::jet(c, &x, CodeJet::Connexion, details))?;
        self.operateur = Some(o);
        self.verrouille = false;
        Ok(vue)
    }

    fn deconnecter(&mut self) -> Result<(), ErreurNoyau> {
        self.exiger_operateur()?;
        if self.panier.is_some() {
            return Err(ErreurNoyau::Interdit(
                "panier en cours : valider ou abandonner avant la déconnexion".to_owned(),
            ));
        }
        let inst = self.maintenant()?;
        let x = ctx!(self, inst);
        let details = vec![("motif", texte("OPERATEUR"))];
        dans_chaine!(self, c => op::jet(c, &x, CodeJet::Deconnexion, details))?;
        self.operateur = None;
        Ok(())
    }

    fn panier_mut(&mut self) -> Result<&mut PanierEnCours, ErreurNoyau> {
        self.exiger_operateur()?;
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        if self.panier.is_none() {
            self.compteur_paniers = self.compteur_paniers.saturating_add(1);
            let source = match self.mode {
                Mode::Reel => &self.reel.source,
                Mode::Formation => &self.formation.source,
            };
            // Identifiant unique d'un démarrage à l'autre (idempotence de la validation, F-ENC-16).
            self.panier = Some(PanierEnCours {
                panier: Panier::nouveau(tilo_domain::valeurs::BasePrix::Ttc),
                commande: format!(
                    "{source}-PANIER-{}-{}",
                    self.demarre_le.ms_unix(),
                    self.compteur_paniers
                ),
            });
        }
        self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)
    }

    fn vue_panier(&self) -> Result<VuePanier, ErreurNoyau> {
        let mut vue = vue_panier(
            self.panier.as_ref().map(|p| &p.panier),
            self.mode,
            self.regimes_panier(),
        )?;
        vue.commande = self.panier.as_ref().map(|p| p.commande.clone());
        vue.nb_en_attente = u32::try_from(self.attente().visibles().count()).unwrap_or(u32::MAX);
        Ok(vue)
    }

    fn ajouter_ligne(
        &mut self,
        code_article: &str,
        quantite_milli: i64,
    ) -> Result<VuePanier, ErreurNoyau> {
        let inst = self.maintenant()?;
        let quantite = Quantite::depuis_milliemes(quantite_milli).map_err(metier)?;
        let ligne = self.services.catalogue.resoudre_regime(
            code_article,
            quantite,
            &inst,
            self.regime_ticket,
        )?;
        self.panier_mut()?.panier.ajouter(ligne).map_err(metier)?;
        self.vue_panier()
    }

    fn retirer_ligne(&mut self, num: u32, motif: Option<String>) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        let inst = self.maintenant()?;
        let motif_code = op::code_motif(motif.as_deref())?;
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        let retiree = pc
            .panier
            .lignes()
            .iter()
            .find(|l| l.num == num)
            .map(|l| {
                (
                    l.ligne.code_article.as_str().to_owned(),
                    l.ligne.quantite.milliemes(),
                )
            })
            .ok_or_else(|| ErreurNoyau::Metier(format!("ligne {num} inconnue")))?;
        pc.panier.supprimer(num, motif_code).map_err(metier)?;
        let commande = pc.commande.clone();
        let x = ctx!(self, inst);
        let lignes = ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
            ("num", entier(u64::from(num))),
            ("code_article", texte(&retiree.0)),
            ("quantite_milli", ValeurCanonique::Entier(retiree.1)),
        ])]);
        let details = vec![
            ("commande", texte(&commande)),
            ("lignes", lignes),
            ("agregee", ValeurCanonique::Booleen(false)),
        ];
        dans_chaine!(self, c => op::jet(c, &x, CodeJet::LigneSupprimee, details))?;
        self.abandonner_panier_vide();
        self.vue_panier()
    }

    fn remise_ligne(&mut self, num: u32, r: RemiseDto) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        let remise = RemiseManuelle {
            type_remise: match r.type_remise {
                TypeRemiseDto::Pourcent { points_de_base } => {
                    TypeRemiseLigne::Pourcent(points_de_base)
                }
                TypeRemiseDto::Montant { centimes } => {
                    TypeRemiseLigne::Montant(Montant::depuis_centimes(centimes).map_err(metier)?)
                }
                TypeRemiseDto::Offert => TypeRemiseLigne::Offert,
            },
            libelle: Libelle::nouveau(&r.libelle).map_err(metier)?,
            motif: op::code_motif(r.motif.as_deref())?,
        };
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        pc.panier.remise_ligne(num, remise).map_err(metier)?;
        self.vue_panier()
    }

    fn remise_ticket(&mut self, r: RemiseDto) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        let remise = RemiseTicket {
            type_remise: match r.type_remise {
                TypeRemiseDto::Pourcent { points_de_base } => {
                    TypeRemiseTicket::Pourcent(points_de_base)
                }
                TypeRemiseDto::Montant { centimes } => {
                    TypeRemiseTicket::Montant(Montant::depuis_centimes(centimes).map_err(metier)?)
                }
                TypeRemiseDto::Offert => {
                    return Err(ErreurNoyau::Metier(
                        "« offert » n'existe que sur une ligne".to_owned(),
                    ));
                }
            },
            libelle: Libelle::nouveau(&r.libelle).map_err(metier)?,
            motif: op::code_motif(r.motif.as_deref())?,
        };
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        pc.panier.ajouter_remise_ticket(remise).map_err(metier)?;
        self.vue_panier()
    }

    fn abandonner_panier(&mut self, motif: &str) -> Result<(), ErreurNoyau> {
        self.exiger_operateur()?;
        self.avant_abandon_salle()?;
        let inst = self.maintenant()?;
        // Le panier n'est retiré qu'une fois son abandon inscrit au JET (LEG-INALT-03).
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        let id_commande = pc.commande.clone();
        let ttc = if pc.panier.lignes().is_empty() {
            0
        } else {
            pc.panier.totaux().map_err(metier)?.ttc.centimes()
        };
        let x = ctx!(self, inst);
        let details = vec![
            ("commande", texte(&pc.commande)),
            (
                "nb_lignes",
                entier(u64::try_from(pc.panier.lignes().len()).unwrap_or(u64::MAX)),
            ),
            ("montant_ttc", ValeurCanonique::Entier(ttc)),
            ("motif", texte(motif)),
        ];
        dans_chaine!(self, c => op::jet(c, &x, CodeJet::VenteAbandonnee, details))?;
        self.panier = None;
        self.regime_ticket = None;
        self.oublier_attente(&id_commande);
        self.apres_abandon_table(&id_commande);
        self.apres_abandon_salle();
        Ok(())
    }

    fn valider(
        &mut self,
        r: &[ReglementDto],
        commande: Option<&str>,
    ) -> Result<(VueTicket, bool), ErreurNoyau> {
        self.exiger_operateur()?;
        // Idempotence (F-ENC-16) : une relance du même panier rend le ticket déjà scellé.
        if let Some(vue) = self.validation_deja_faite(commande)? {
            return Ok((vue, true));
        }
        let inst = self.maintenant()?;
        let saisis = reglements(r)?;
        dans_chaine!(self, c => encaissement::controler_bons(c, true, &saisis))?;
        // TPE intégré : chaque règlement électronique cite un paiement accepté (F-PAI-04).
        self.controler_reglements_tpe(&saisis)?;
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        let id_commande = pc.commande.clone();
        self.sans_tentative_en_suspens(&id_commande)?;
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        let mut liens = vec![op::lien_panier(&id_commande)];
        liens.extend(self.lien_commande_table(&id_commande));
        liens.extend(self.lien_retrait(&id_commande));
        // Le panier n'est consommé qu'après le stockage durable du ticket.
        let ticket = pc
            .panier
            .clone()
            .valider(&saisis, &self.cfg.moyens)
            .map_err(metier)?;
        let x = ctx!(self, inst);
        let vue = dans_chaine!(self, c => op::vendre(c, &x, &ticket, None, &liens))?;
        self.panier = None;
        self.regime_ticket = None;
        self.oublier_attente(&id_commande);
        self.apres_validation_table(&id_commande, &vue);
        self.apres_validation_salle(&id_commande);
        if self.mode == Mode::Formation {
            self.tickets_formation = self.tickets_formation.saturating_add(1);
        }
        Ok((vue, false))
    }

    fn sans_panier(&self) -> Result<(), ErreurNoyau> {
        if self.panier.is_some() {
            return Err(ErreurNoyau::Interdit("panier en cours".to_owned()));
        }
        Ok(())
    }

    /// Ticket correctif prêt à sceller (aucune écriture).
    fn preparer_correction(
        &self,
        x: &Ctx<'_>,
        numero: &str,
        d: &DemandeCorrection,
        credits: &[paiement_carte::CreditCarte],
    ) -> Result<op::CorrectionPrete, ErreurNoyau> {
        fn preparer<M: tilo_scellement::moteur::ModeCloture>(
            c: &Chaine<M>,
            x: &Ctx<'_>,
            numero: &str,
            d: &DemandeCorrection,
            credits: &[paiement_carte::CreditCarte],
        ) -> Result<op::CorrectionPrete, ErreurNoyau> {
            let (code, motif) = (d.motif_code.clone(), d.motif.clone());
            let Some((lignes, rembs)) = &d.retour else {
                return op::preparer_annulation(c, x, numero, code, motif);
            };
            encaissement::controler_bons(c, false, rembs)?;
            // Le règlement négatif cite le crédit obtenu au TPE.
            let mut libres: Vec<_> = credits.iter().collect();
            let rembs: Vec<ReglementSaisi> = rembs
                .iter()
                .cloned()
                .map(|mut r| {
                    if let Some(i) = libres
                        .iter()
                        .position(|c| c.correspond(r.moyen.as_str(), r.montant.centimes()))
                    {
                        r.ref_externe = Some(libres.remove(i).reference.clone());
                    }
                    r
                })
                .collect();
            op::preparer_retour(c, x, numero, lignes, &rembs, code, motif)
        }
        match self.mode {
            Mode::Reel => preparer(&self.reel, x, numero, d, credits),
            Mode::Formation => preparer(&self.formation, x, numero, d, credits),
        }
    }

    /// Remboursements électroniques d'une correction, éprouvée à blanc : une correction que la
    /// chaîne refuserait n'atteint jamais le TPE.
    fn remboursements_a_crediter(
        &mut self,
        numero: &str,
        d: &DemandeCorrection,
    ) -> Result<Vec<(String, i64)>, ErreurNoyau> {
        self.exiger_operateur()?;
        let inst = self.maintenant()?;
        let operateur = self.operateur.clone();
        let cfg = self.cfg.clone();
        let x = Ctx {
            cfg: &cfg,
            inst,
            operateur: operateur.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        let prete = self.preparer_correction(&x, numero, d, &[])?;
        dans_chaine!(self, c => op::eprouver(c, &x, &prete))?;
        Ok(prete
            .ticket
            .reglements()
            .iter()
            .filter(|r| {
                self.cfg
                    .moyens
                    .actif(&r.moyen)
                    .is_ok_and(|m| m.famille == tilo_domain::reglement::FamilleMoyen::Electronique)
            })
            .map(|r| {
                (
                    r.moyen.as_str().to_owned(),
                    r.montant.centimes().saturating_neg(),
                )
            })
            .filter(|(_, m)| *m > 0)
            .collect())
    }

    /// Scelle une correction et la relie aux crédits qu'elle solde (même transaction).
    fn sceller_correction(
        &mut self,
        numero: &str,
        d: &DemandeCorrection,
        credits: &[paiement_carte::CreditCarte],
    ) -> Result<VueTicket, ErreurNoyau> {
        let inst = self.maintenant()?;
        let operateur = self.operateur.clone();
        let cfg = self.cfg.clone();
        let x = Ctx {
            cfg: &cfg,
            inst,
            operateur: operateur.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        let prete = self.preparer_correction(&x, numero, d, credits)?;
        let liens: Vec<String> = credits
            .iter()
            .map(|c| op::lien_remboursement(&c.tentative))
            .collect();
        dans_chaine!(self, c => op::vendre(c, &x, &prete.ticket, Some(prete.correction), &liens))
    }

    fn compter_formation(&mut self) {
        if self.mode == Mode::Formation {
            self.tickets_formation = self.tickets_formation.saturating_add(1);
        }
    }

    // F-FIS-07 : Mode formation isolé.
    fn entrer_formation(&mut self, responsable_id: &str, pin: &str) -> Result<(), ErreurNoyau> {
        let op_ref = self.exiger_operateur()?.reference();
        if self.mode == Mode::Formation {
            return Err(ErreurNoyau::Interdit("déjà en mode formation".to_owned()));
        }
        self.sans_panier()?;
        let inst = self.maintenant()?;
        let responsable = self.accord_responsable("entrée en formation", responsable_id, pin)?;
        let x = ctx!(self, inst);
        let mut ev = self
            .reel
            .evenement(CodeJet::EntreeEcole, &inst, &self.cfg.version, Some(op_ref))
            .avec_detail("source_formation", texte(self.formation.source.as_str()));
        ev.responsable = Some(responsable.reference());
        self.reel.ecrire_jet(&ev, &x.meta())?;
        if let Some(a) = self
            .formation
            .derniere_version_jet
            .clone()
            .filter(|a| *a != self.cfg.version)
        {
            op::justifier_version(&mut self.formation, &x, &a)?;
        }
        self.mode = Mode::Formation;
        self.tickets_formation = 0;
        Ok(())
    }

    fn sortir_formation(&mut self) -> Result<(), ErreurNoyau> {
        let op_ref = self.exiger_operateur()?.reference();
        if self.mode != Mode::Formation {
            return Err(ErreurNoyau::Interdit("pas en mode formation".to_owned()));
        }
        self.sans_panier()?;
        let inst = self.maintenant()?;
        let tete = self.formation.tete()?;
        let x = ctx!(self, inst);
        let ev = self
            .reel
            .evenement(CodeJet::SortieEcole, &inst, &self.cfg.version, Some(op_ref))
            .avec_detail("source_formation", texte(self.formation.source.as_str()))
            .avec_detail("nb_tickets_formation", entier(self.tickets_formation))
            .avec_detail("tete_formation", texte(&tete.hash));
        self.reel.ecrire_jet(&ev, &x.meta())?;
        self.mode = Mode::Reel;
        Ok(())
    }

    fn arreter(&mut self) -> Result<(), ErreurNoyau> {
        let inst = self.maintenant()?;
        let duree = inst
            .horodatage
            .ms_unix()
            .saturating_sub(self.demarre_le.ms_unix())
            / 1000;
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: self.operateur.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        let details = vec![
            ("motif", texte("ARRET_PROPRE")),
            ("duree_service_s", ValeurCanonique::Entier(duree.max(0))),
        ];
        op::jet(&mut self.reel, &x, CodeJet::Arret, details)?;
        Ok(())
    }

    fn etat(&mut self) -> Result<EtatPoste, ErreurNoyau> {
        Ok(EtatPoste {
            paiements_sans_ticket: self.paiements_sans_ticket()?,
            mode: mode_poste(self.mode),
            marquages: marquages(self.mode),
            version: self.cfg.version.as_str().to_owned(),
            operateur: self.operateur.as_ref().map(|o| VueOperateur {
                id: o.id.clone(),
                nom_affiche: o.nom_affiche.clone(),
                role: o.role.code().to_owned(),
            }),
            lignes_panier: self.panier.as_ref().map_or(0, |p| p.panier.lignes().len()),
            reel: self.reel.etat()?,
            formation: self.formation.etat()?,
            en_ligne: self.sync.en_ligne,
            en_attente_sync: self.reel.en_attente()?,
            derniere_erreur_sync: self.sync.derniere_erreur.clone(),
            erreur_referentiel: self.sync.erreur_referentiel.clone(),
            bloque: self
                .reel
                .bloque
                .clone()
                .or_else(|| self.formation.bloque.clone()),
            journee_non_cloturee: self.journee_non_cloturee(),
            verrouille: self.verrouille,
            sync_suspendue: self.sync.suspendue.clone(),
        })
    }

    /// Première tentative d'envoi échouée : les tickets suivants sont scellés hors ligne sans
    /// attendre la fin des reprises. `HORS_LIGNE` n'est inscrit que si l'échec se confirme
    /// (INA § 6.4 : coupure durable) ; une reprise qui aboutit ne laisse aucun JET.
    pub(crate) fn signaler_coupure(&mut self, motif: &str) {
        if self.sync.hors_ligne_depuis.is_some() || self.sync.coupure_depuis.is_some() {
            return;
        }
        match self.maintenant() {
            Ok(i) => self.sync.coupure_depuis = Some(i.horodatage),
            Err(e) => tracing::warn!(erreur = %e, "horloge indisponible : coupure non datée"),
        }
        self.sync.en_ligne = false;
        self.sync.derniere_erreur = Some(motif.to_owned());
    }

    /// Consigne l'issue d'une synchronisation : état réseau et JET de transition
    /// (`HORS_LIGNE`, `EN_LIGNE`, `SYNC_ECHEC`) dans la chaîne réelle. Les transitions seules
    /// sont journalisées, pour ne pas créer à chaque cycle un enregistrement à synchroniser.
    pub(crate) fn consigner_sync(&mut self, resultat: &Result<BilanSync, ErreurSync>) {
        let inst = match self.maintenant() {
            Ok(i) => i,
            Err(e) => {
                tracing::warn!(erreur = %e, "horloge indisponible : issue de synchronisation non consignée");
                return;
            }
        };
        let attente = self.reel.en_attente().unwrap_or(0);
        let coupure = self.sync.coupure_depuis.take();
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: None,
            hors_ligne: !self.sync.en_ligne,
        };
        let ecrit = match resultat {
            Ok(_) => {
                let retour = self.sync.hors_ligne_depuis.take();
                self.sync.en_ligne = true;
                self.sync.derniere_erreur = None;
                retour.map(|depuis| {
                    let duree = inst.horodatage.ms_unix().saturating_sub(depuis.ms_unix()) / 1000;
                    op::jet(
                        &mut self.reel,
                        &x,
                        CodeJet::EnLigne,
                        vec![
                            ("duree_hors_ligne_s", ValeurCanonique::Entier(duree.max(0))),
                            ("nb_en_attente", entier(attente)),
                        ],
                    )
                })
            }
            Err(ErreurSync::Reseau { derniere, .. }) => {
                let transition = self.sync.hors_ligne_depuis.is_none();
                self.sync.en_ligne = false;
                self.sync.derniere_erreur = Some(derniere.clone());
                if transition {
                    let depuis = coupure.unwrap_or(inst.horodatage);
                    self.sync.hors_ligne_depuis = Some(depuis);
                    Some(op::jet(
                        &mut self.reel,
                        &x,
                        CodeJet::HorsLigne,
                        vec![
                            ("depuis", texte(&depuis.en_rfc3339())),
                            ("nb_en_attente", entier(attente)),
                        ],
                    ))
                } else {
                    None
                }
            }
            Err(e) => {
                if coupure.is_some() {
                    self.sync.en_ligne = true; // Le serveur a fini par répondre.
                }
                let motif = e.to_string();
                let affiche = crate::sync::message_operateur(e);
                let nouveau = self.sync.derniere_erreur.as_deref() != Some(affiche.as_str());
                self.sync.derniere_erreur = Some(affiche);
                let code = match e {
                    ErreurSync::LotRefuse { code, .. } => code.clone(),
                    ErreurSync::SourceBloquee => "SOURCE_BLOQUEE".to_owned(),
                    ErreurSync::SourceInconnue => "SOURCE_INCONNUE".to_owned(),
                    ErreurSync::IdentiteRefusee(_) => "IDENTITE_REFUSEE".to_owned(),
                    ErreurSync::AccuseInvalide(_) => "ACCUSE_INVALIDE".to_owned(),
                    _ => "PROTOCOLE".to_owned(),
                };
                nouveau.then(|| {
                    op::jet(
                        &mut self.reel,
                        &x,
                        CodeJet::SyncEchec,
                        vec![("code", texte(&code)), ("motif", texte(&motif))],
                    )
                })
            }
        };
        if let Some(Err(e)) = ecrit {
            tracing::warn!(erreur = %e, "JET de synchronisation non écrit");
        }
        self.journaliser_sync_ok(inst);
    }
}

/// Service applicatif du poste de caisse : **l'API appelée par l'IHM** (commandes Tauri).
/// Poignée légère, clonable, partageable entre fils d'exécution ; toutes les écritures sont
/// sérialisées par un verrou interne.
#[derive(Clone)]
pub struct PosteNoyau {
    coeur: Arc<Mutex<Coeur>>,
    source: tilo_fiscal::numerotation::SourceId,
    /// Imprimante et tiroir (simulés tant que [`PosteNoyau::brancher_peripheriques`] n'est pas
    /// appelé).
    peripheriques: Arc<crate::peripheriques::PeripheriquesPoste>,
}

impl core::fmt::Debug for PosteNoyau {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PosteNoyau")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl PosteNoyau {
    /// Démarre le poste : ouvre et **vérifie** les bases réelle et formation (refus de démarrer
    /// si l'une est altérée : [`ErreurNoyau::BaseAlteree`]), enrôle les sources au premier
    /// démarrage, reconstruit l'état (têtes, session ouverte, moteur de clôture) à partir des
    /// enregistrements stockés, puis journalise `DEMARRAGE` (et `VERSION_LOGICIEL` si la
    /// version a changé).
    pub fn demarrer(cfg: ConfigPoste, services: Services) -> Result<Self, ErreurNoyau> {
        Self::demarrer_avec(cfg, services, None)
    }

    /// Comme [`PosteNoyau::demarrer`], après confirmation de l'heure par un responsable quand
    /// le démarrage est refusé pour recul d'horloge (TECH-HORO-01) : `HEURE_CORRIGEE` est
    /// inscrit avant `DEMARRAGE` dans chaque chaîne en recul ; aucune date n'est réécrite.
    pub fn demarrer_avec_correction_heure(
        cfg: ConfigPoste,
        services: Services,
        responsable_id: &str,
        pin: &str,
    ) -> Result<Self, ErreurNoyau> {
        Self::demarrer_avec(cfg, services, Some((responsable_id, pin)))
    }

    fn demarrer_avec(
        cfg: ConfigPoste,
        services: Services,
        correction_heure: Option<(&str, &str)>,
    ) -> Result<Self, ErreurNoyau> {
        if cfg.source.mode() != Mode::Reel || cfg.source_formation.mode() != Mode::Formation {
            return Err(ErreurNoyau::Configuration(
                "source réelle P-… et source de formation F-… attendues".to_owned(),
            ));
        }
        let inst = services.horloge.maintenant()?;
        succession::controler_source_figee(&cfg.repertoire, &cfg.source)?;
        exploitation::controler_avant_ouverture(&cfg.repertoire, &cfg.source)?;
        exploitation::controler_avant_ouverture(&cfg.repertoire, &cfg.source_formation)?;
        let remplacee = succession::source_remplacee(&cfg.repertoire, &cfg.source)?;
        let reel = Chaine::<Reel>::ouvrir(
            &cfg,
            &cfg.source,
            services.signataires.clone(),
            &inst,
            remplacee.as_ref(),
        )?;
        exploitation::attester_source(&cfg.repertoire, &cfg.source)?;
        exploitation::controler_dernier_accuse(&cfg.repertoire, &reel)?;
        let formation = Chaine::<Formation>::ouvrir(
            &cfg,
            &cfg.source_formation,
            services.signataires_formation.clone(),
            &inst,
            None,
        )?;
        let source = cfg.source.clone();
        let source_formation = cfg.source_formation.clone();
        let cfg_rep = cfg.repertoire.clone();
        let mut coeur = Coeur {
            cfg,
            services,
            reel,
            formation,
            mode: Mode::Reel,
            operateur: None,
            panier: None,
            acces: crate::acces::RegistreAcces::ouvrir(&cfg_rep, source.as_str()),
            compteur_paniers: 0,
            tickets_formation: 0,
            demarre_le: inst.horodatage,
            sync: EtatSync::default(),
            demarre_jour: inst.date_metier,
            tiroir: None,
            tiroir_session: None,
            tpe: paiement_carte::EtatTpe::default(),
            regime_ticket: None,
            attente_reel: crate::attente::RegistreAttente::ouvrir(&cfg_rep, source.as_str()),
            attente_formation: crate::attente::RegistreAttente::ouvrir(
                &cfg_rep,
                source_formation.as_str(),
            ),
            tables: table::EtatTables::ouvrir(&cfg_rep, source.as_str()),
            retraits: retrait::EtatRetraits::ouvrir(&cfg_rep, source.as_str()),
            salle_reel: crate::salle::RegistreSalle::ouvrir(&cfg_rep, source.as_str()),
            salle_formation: crate::salle::RegistreSalle::ouvrir(
                &cfg_rep,
                source_formation.as_str(),
            ),
            salle_active: None,
            referentiel_refuse: None,
            verrouille: false,
        };
        if let Some((responsable_id, pin)) = correction_heure {
            coeur.corriger_heure(responsable_id, pin)?;
        }
        coeur.journaliser_demarrage(inst)?;
        coeur.reconcilier_etats_de_travail()?;
        coeur.reprendre_sync_ok()?;
        // Échecs de PIN survenus poste arrêté (restauration, correction de l'heure).
        coeur.journaliser_acces();
        // Restauration de sauvegarde effectuée poste arrêté : JET RESTAURATION (F-ADM-04).
        let inst = coeur.maintenant()?;
        coeur.journaliser_restaurations(inst)?;
        let (simules, _) = crate::peripheriques::Peripheriques::simules()?;
        Ok(PosteNoyau {
            coeur: Arc::new(Mutex::new(coeur)),
            source,
            peripheriques: Arc::new(crate::peripheriques::PeripheriquesPoste::nouveau(simules)),
        })
    }

    pub(crate) fn verrou(&self) -> Result<MutexGuard<'_, Coeur>, ErreurNoyau> {
        self.coeur.lock().map_err(|_| ErreurNoyau::Verrou)
    }

    /// Source réelle du poste.
    #[must_use]
    pub fn source(&self) -> &tilo_fiscal::numerotation::SourceId {
        &self.source
    }

    /// État du poste (mode, opérateur, sessions, têtes, clôtures, synchronisation).
    pub fn etat(&self) -> Result<EtatPoste, ErreurNoyau> {
        self.verrou()?.etat()
    }

    /// Connexion d'un opérateur par PIN (JET `CONNEXION`, ou `ECHEC_CONNEXION` avec le nombre
    /// d'échecs consécutifs ; le PIN n'est jamais journalisé).
    pub fn connecter(&self, operateur_id: &str, pin: &str) -> Result<VueOperateur, ErreurNoyau> {
        self.verrou()?.connecter(operateur_id, pin)
    }

    /// Déconnexion (JET `DECONNEXION`) ; refusée avec un panier en cours.
    pub fn deconnecter(&self) -> Result<(), ErreurNoyau> {
        self.verrou()?.deconnecter()
    }

    /// Ouvre une session de caisse avec son fond compté, dans le mode courant.
    pub fn ouvrir_session(&self, fond: ComptageDto) -> Result<VueSession, ErreurNoyau> {
        let mut g = self.verrou()?;
        let inst = g.maintenant()?;
        let coeur = &mut *g;
        let x = ctx!(coeur, inst);
        dans_chaine!(coeur, c => op::ouvrir_session(c, &x, comptage(fond)?))
    }

    /// Panier en cours.
    pub fn panier(&self) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.vue_panier()
    }

    /// Ajoute une ligne résolue par le catalogue (session ouverte exigée).
    pub fn ajouter_ligne(
        &self,
        code_article: &str,
        quantite_milli: i64,
    ) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.ajouter_ligne(code_article, quantite_milli)
    }

    /// Retire une ligne du panier (JET `LIGNE_SUPPRIMEE`).
    pub fn retirer_ligne(&self, num: u32, motif: Option<String>) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.retirer_ligne(num, motif)
    }

    /// Remise manuelle de ligne.
    pub fn remise_ligne(&self, num: u32, remise: RemiseDto) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.remise_ligne(num, remise)
    }

    /// Remise de ticket (répartie au plus fort reste par `tilo-domain`).
    pub fn remise_ticket(&self, remise: RemiseDto) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.remise_ticket(remise)
    }

    /// Abandonne le panier (JET `VENTE_ABANDONNEE`).
    pub fn abandonner_panier(&self, motif: &str) -> Result<(), ErreurNoyau> {
        self.verrou()?.abandonner_panier(motif)
    }

    /// Valide le panier avec ses règlements : `TicketValide` → scellement → stockage atomique
    /// → file d'envoi. Hors ligne, la vente est toujours possible (`hors_ligne` dans le canon).
    pub fn valider(&self, reglements: &[ReglementDto]) -> Result<VueTicket, ErreurNoyau> {
        self.valider_commande(reglements, None)
    }

    /// Comme [`PosteNoyau::valider`], avec l'identifiant du panier (`VuePanier.commande`) :
    /// une relance avec le même identifiant rend le ticket déjà scellé (F-ENC-16).
    pub fn valider_commande(
        &self,
        reglements: &[ReglementDto],
        commande: Option<&str>,
    ) -> Result<VueTicket, ErreurNoyau> {
        let (vue, deja_faite) = self.verrou()?.valider(reglements, commande)?;
        // Après la validation, hors verrou : tiroir (espèces) puis impression (INA § 9.1).
        // Une relance n'encaisse rien : elle n'ouvre pas le tiroir (INA § 10.4).
        if !deja_faite {
            self.apres_encaissement(&vue);
        }
        Ok(vue)
    }

    /// Annulation totale d'un ticket de la chaîne du mode courant.
    pub fn annuler(
        &self,
        numero: &str,
        motif_code: &str,
        motif: Option<String>,
    ) -> Result<VueTicket, ErreurNoyau> {
        self.corriger(
            numero,
            &DemandeCorrection {
                retour: None,
                motif_code: motif_code.to_owned(),
                motif,
            },
        )
    }

    /// Corrige un ticket. TPE intégré : la correction est d'abord éprouvée **à blanc** (lot
    /// abandonné), puis ses remboursements électroniques sont crédités au TPE, et seulement
    /// ensuite elle est scellée (F-PAI-04) ; un crédit déjà obtenu pour ce ticket et resté sans
    /// correction (coupure) est repris au lieu d'être refait.
    fn corriger(&self, numero: &str, d: &DemandeCorrection) -> Result<VueTicket, ErreurNoyau> {
        let (mode, a_crediter) = {
            let mut g = self.verrou()?;
            g.sans_panier()?;
            let a = if g.tpe_integre() {
                g.remboursements_a_crediter(numero, d)?
            } else {
                Vec::new() // TPE autonome (D-TPE-01) : crédit fait au TPE par l'opérateur.
            };
            (g.mode, a)
        };
        let mut credits = Vec::with_capacity(a_crediter.len());
        for (moyen, montant) in a_crediter {
            credits.push(self.crediter_carte(numero, &moyen, montant, &credits)?);
        }
        let mut g = self.verrou()?;
        if g.mode != mode {
            return Err(ErreurNoyau::Interdit(
                "mode du poste changé pendant le remboursement : reprendre la correction"
                    .to_owned(),
            ));
        }
        let vue = g.sceller_correction(numero, d, &credits)?;
        g.compter_formation();
        drop(g);
        self.apres_encaissement(&vue);
        Ok(vue)
    }

    /// Retour partiel (cumul des retours contrôlé).
    pub fn retourner(
        &self,
        numero: &str,
        lignes: &[LigneRetourDto],
        remboursements: &[ReglementDto],
        motif_code: &str,
        motif: Option<String>,
    ) -> Result<VueTicket, ErreurNoyau> {
        let demandes = lignes
            .iter()
            .map(|l| op::demande_retour(l.num, l.quantite_milli))
            .collect::<Result<Vec<_>, _>>()?;
        let rembs = reglements(remboursements)?;
        self.corriger(
            numero,
            &DemandeCorrection {
                retour: Some((demandes, rembs)),
                motif_code: motif_code.to_owned(),
                motif,
            },
        )
    }

    /// Mouvement d'espèces (apport, prélèvement, dépense) de la session ouverte.
    pub fn mouvement_especes(
        &self,
        nature: NatureMouvementDto,
        montant: i64,
        motif_code: &str,
        motif: Option<String>,
        justificatif: Option<String>,
    ) -> Result<VueSession, ErreurNoyau> {
        let nature = match nature {
            NatureMouvementDto::Apport => NatureMouvement::Apport,
            NatureMouvementDto::Prelevement => NatureMouvement::Prelevement,
            NatureMouvementDto::Depense => NatureMouvement::Depense,
        };
        let mut g = self.verrou()?;
        let inst = g.maintenant()?;
        let coeur = &mut *g;
        let x = ctx!(coeur, inst);
        let reel = coeur.mode == Mode::Reel;
        let vue = dans_chaine!(coeur, c => op::mouvement(c, &x, nature, montant, motif_code.to_owned(), motif, justificatif))?;
        drop(g);
        if reel {
            // Le mouvement est scellé avant l'impulsion (INA § 10.4), jamais en formation (D-12).
            self.tiroir_apres_especes();
        }
        Ok(vue)
    }

    /// Ferme la session avec comptage.
    pub fn fermer_session(
        &self,
        comptage_caisse: ComptageDto,
        motif_ecart: Option<String>,
    ) -> Result<VueFermeture, ErreurNoyau> {
        let mut g = self.verrou()?;
        let inst = g.maintenant()?;
        let coeur = &mut *g;
        let x = ctx!(coeur, inst);
        dans_chaine!(coeur, c => op::fermer_session(c, &x, comptage(comptage_caisse)?, motif_ecart))
    }

    /// Clôture Z de la journée courante (fermeture d'office de la session ouverte), puis M et A
    /// en cascade : M par défaut le dernier jour du mois (`cascade_mensuelle` force ou interdit).
    pub fn cloture_z(
        &self,
        cascade_mensuelle: Option<bool>,
    ) -> Result<Vec<VueCloture>, ErreurNoyau> {
        let mut g = self.verrou()?;
        g.sans_panier()?;
        let inst = g.maintenant()?;
        if g.operateur.is_some() {
            let mode = g.mode;
            g.exiger_paiements_resolus(mode, inst)?;
        }
        if g.mode == Mode::Reel && g.operateur.is_some() {
            // « Plus un SYNC_OK à chaque Z » (D-INA-09).
            g.vider_sync_ok(inst)?;
        }
        let coeur = &mut *g;
        let x = ctx!(coeur, inst);
        let clotures = dans_chaine!(coeur, c => op::cloture_z(c, &x, cascade_mensuelle))?;
        let reel = coeur.mode == Mode::Reel;
        drop(g);
        if reel {
            // Sauvegarde vérifiée après chaque Z, sans intervention (F-ADM-04) ; un échec est
            // journalisé (tracing) sans remettre en cause la clôture scellée.
            if let Err(e) = self.sauvegarder(None) {
                tracing::error!(erreur = %e, "sauvegarde après Z en échec");
            }
        }
        Ok(clotures.iter().map(vue_cloture).collect())
    }

    /// Duplicata d'un ticket : enregistrement `IMPRESSION {DUPLICATA}` et son miroir JET
    /// `DUPLICATA` dans une transaction, puis impression marquée « DUPLICATA n » (INA § 8).
    pub fn duplicata(&self, numero: &str, motif: &str) -> Result<VueTicket, ErreurNoyau> {
        self.imprimer_duplicata(numero, motif, None)
    }

    /// Entrée en mode formation autorisée par un responsable : JET `ENTREE_ECOLE` dans la
    /// chaîne réelle ; les opérations suivantes vont dans la base de formation, marquées.
    pub fn entrer_formation(
        &self,
        responsable_id: &str,
        pin: &str,
    ) -> Result<EtatPoste, ErreurNoyau> {
        let mut g = self.verrou()?;
        g.entrer_formation(responsable_id, pin)?;
        g.etat()
    }

    /// Sortie du mode formation : JET `SORTIE_ECOLE` dans la chaîne réelle.
    pub fn sortir_formation(&self) -> Result<EtatPoste, ErreurNoyau> {
        let mut g = self.verrou()?;
        g.sortir_formation()?;
        g.etat()
    }

    /// Arrêt propre (JET `ARRET`) ; sans lui, le prochain démarrage signale un arrêt anormal.
    pub fn arreter(&self) -> Result<(), ErreurNoyau> {
        self.verrou()?.arreter()
    }

    /// File d'envoi de la source réelle, pour `tilo_sync::ClientSync::synchroniser`.
    #[must_use]
    pub fn file_envoi(&self) -> FileOutbox {
        FileOutbox::nouvelle(self.coeur.clone(), self.source.clone())
    }

    /// Démarre la synchronisation en arrière-plan (tâche tokio : à appeler dans un runtime).
    /// Elle ne tient jamais le verrou pendant un échange réseau.
    #[must_use]
    pub fn demarrer_synchronisation(&self, client: ClientSync, periode: Duration) -> TacheSync {
        TacheSync::demarrer(self.coeur.clone(), self.file_envoi(), client, periode)
    }

    /// Point d'entrée IPC unique : exécute une [`Requete`] et rend une [`Reponse`] ou une
    /// [`ErreurIpc`] (code stable + message).
    pub fn traiter(&self, requete: Requete) -> Result<Reponse, ErreurIpc> {
        self.traiter_interne(requete).map_err(ErreurIpc::from)
    }

    fn traiter_interne(&self, requete: Requete) -> Result<Reponse, ErreurNoyau> {
        Ok(match requete {
            Requete::Etat => Reponse::Etat(Box::new(self.etat()?)),
            Requete::Connexion { operateur_id, pin } => {
                Reponse::Operateur(self.connecter(&operateur_id, &pin)?)
            }
            Requete::Deconnexion => {
                self.deconnecter()?;
                Reponse::Ok
            }
            Requete::Verrouiller { motif } => {
                self.verrouiller(motif)?;
                Reponse::Ok
            }
            Requete::ChangerOperateur { operateur_id, pin } => {
                Reponse::Operateur(self.changer_operateur(&operateur_id, &pin)?)
            }
            Requete::CorrigerHeure {
                responsable_id,
                pin,
            } => Reponse::HeureCorrigee(self.corriger_heure(&responsable_id, &pin)?),
            Requete::Sauvegarder => Reponse::Sauvegarde(self.sauvegarder(None)?),
            Requete::VerifierIntegrite => {
                Reponse::VerificationIntegrite(self.verifier_integrite()?)
            }
            Requete::OuvrirSession { fond } => Reponse::Session(self.ouvrir_session(fond)?),
            Requete::Panier => Reponse::Panier(self.panier()?),
            Requete::AjouterLigne {
                code_article,
                quantite_milli,
            } => Reponse::Panier(self.ajouter_ligne(&code_article, quantite_milli)?),
            Requete::RetirerLigne { num, motif } => {
                Reponse::Panier(self.retirer_ligne(num, motif)?)
            }
            Requete::RemiseLigne { num, remise } => {
                Reponse::Panier(self.remise_ligne(num, remise)?)
            }
            Requete::RemiseTicket { remise } => Reponse::Panier(self.remise_ticket(remise)?),
            Requete::AbandonnerPanier { motif } => {
                self.abandonner_panier(&motif)?;
                Reponse::Ok
            }
            Requete::Valider {
                reglements,
                commande,
            } => Reponse::Ticket(Box::new(
                self.valider_commande(&reglements, commande.as_deref())?,
            )),
            Requete::Annuler {
                numero,
                motif_code,
                motif,
            } => Reponse::Ticket(Box::new(self.annuler(&numero, &motif_code, motif)?)),
            Requete::Retourner {
                numero,
                lignes,
                remboursements,
                motif_code,
                motif,
            } => Reponse::Ticket(Box::new(self.retourner(
                &numero,
                &lignes,
                &remboursements,
                &motif_code,
                motif,
            )?)),
            Requete::MouvementEspeces {
                nature,
                montant,
                motif_code,
                motif,
                justificatif,
            } => Reponse::Session(self.mouvement_especes(
                nature,
                montant,
                &motif_code,
                motif,
                justificatif,
            )?),
            Requete::FermerSession {
                comptage,
                motif_ecart,
            } => Reponse::Fermeture(self.fermer_session(comptage, motif_ecart)?),
            Requete::ClotureZ { cascade_mensuelle } => {
                Reponse::Clotures(self.cloture_z(cascade_mensuelle)?)
            }
            Requete::Duplicata {
                numero,
                motif,
                responsable,
            } => Reponse::Ticket(Box::new(self.imprimer_duplicata(
                &numero,
                &motif,
                responsable,
            )?)),
            Requete::EntrerFormation {
                responsable_id,
                pin,
            } => Reponse::Etat(Box::new(self.entrer_formation(&responsable_id, &pin)?)),
            Requete::SortirFormation => Reponse::Etat(Box::new(self.sortir_formation()?)),
            Requete::Arret => {
                self.arreter()?;
                Reponse::Ok
            }
            Requete::Tickets { filtre } => Reponse::Tickets(self.tickets(&filtre)?),
            Requete::LireTicket { numero } => Reponse::Ticket(Box::new(self.lire_ticket(&numero)?)),
            Requete::OuvrirTiroir {
                motif,
                commentaire,
                responsable,
            } => Reponse::Tiroir(self.ouvrir_tiroir(motif, commentaire, responsable)?),
            Requete::RetirerRemiseLigne { num } => Reponse::Panier(self.retirer_remise_ligne(num)?),
            Requete::RetirerRemiseTicket { indice } => {
                Reponse::Panier(self.retirer_remise_ticket(indice)?)
            }
            Requete::EvaluerRetour { numero, lignes } => {
                Reponse::EvaluationRetour(self.evaluer_retour(&numero, &lignes)?)
            }
            Requete::Imprimer { numero } => Reponse::Impression(self.imprimer(&numero)?),
            Requete::Articles {
                categorie,
                recherche,
            } => Reponse::Articles(self.articles(categorie.as_deref(), recherche.as_deref())?),
            Requete::ChoisirRegime { regime } => Reponse::Panier(self.choisir_regime(&regime)?),
            Requete::RapportX { imprimer } => {
                Reponse::RapportX(Box::new(self.rapport_x(imprimer)?))
            }
            Requete::ListeClotures { limite } => Reponse::Clotures(self.clotures(limite)?),
            Requete::ImprimerCloture {
                seq,
                motif,
                responsable,
            } => Reponse::Impression(self.imprimer_cloture(seq, motif.as_deref(), responsable)?),
            Requete::ModifierPrix {
                num,
                pu,
                motif,
                responsable,
            } => Reponse::Panier(self.modifier_prix(num, pu, &motif, responsable)?),
            Requete::MettreEnAttente { nom } => {
                Reponse::PaniersAttente(self.mettre_en_attente(nom)?)
            }
            Requete::PaniersAttente => Reponse::PaniersAttente(self.paniers_attente()?),
            Requete::CommandesTable => Reponse::CommandesTable(self.commandes_table()?),
            Requete::CommandesRetrait => Reponse::CommandesRetrait(self.commandes_retrait()?),
            Requete::ReserverRetrait { commande_id } => {
                Reponse::CommandesRetrait(self.reserver_retrait(&commande_id)?)
            }
            Requete::LibererRetrait { commande_id } => {
                Reponse::CommandesRetrait(self.liberer_retrait(&commande_id)?)
            }
            Requete::EncaisserRetrait { commande_id } => {
                Reponse::Panier(self.encaisser_retrait(&commande_id)?)
            }
            Requete::RemettreRetrait { commande_id } => {
                Reponse::CommandesRetrait(self.remettre_retrait(&commande_id)?)
            }
            Requete::ReprendreCommandeTable { commande_id } => {
                Reponse::Panier(self.reprendre_commande_table(&commande_id)?)
            }
            Requete::MarquerCommandeTable { commande_id, etat } => {
                Reponse::CommandesTable(self.marquer_commande_table(&commande_id, &etat)?)
            }
            Requete::MasquerAvisTables => Reponse::CommandesTable(self.masquer_avis_tables()?),
            Requete::TraiterDemandeTable { demande_id } => {
                Reponse::CommandesTable(self.traiter_demande_table(demande_id)?)
            }
            Requete::ReprendrePanier { id } => Reponse::Panier(self.reprendre_panier(&id)?),
            Requete::AbandonnerAttente { id, motif } => {
                Reponse::PaniersAttente(self.abandonner_attente(&id, &motif)?)
            }
            Requete::SoldeAvoir { numero } => Reponse::SoldeAvoir(self.solde_avoir(&numero)?),
            Requete::Tpe { action } => Reponse::Tpe(Box::new(self.action_tpe(action)?)),
            Requete::PlanSalle => Reponse::PlanSalle(self.plan_salle()?),
            Requete::OuvrirTable { table, couverts } => {
                Reponse::Table(Box::new(self.ouvrir_table(&table, couverts)?))
            }
            Requete::PoserTable => Reponse::PlanSalle(self.poser_table()?),
            Requete::EnvoyerPreparation => Reponse::Envoi(self.envoyer_preparation()?),
            Requete::TransfererTable { de, vers } => {
                Reponse::PlanSalle(self.transferer_table(&de, &vers)?)
            }
            Requete::FusionnerTables { source, cible } => {
                Reponse::PlanSalle(self.fusionner_tables(&source, &cible)?)
            }
            Requete::AffecterCouvert { num, couvert } => {
                Reponse::Table(Box::new(self.affecter_couvert(num, couvert)?))
            }
            Requete::ScinderTable { lignes } => {
                Reponse::Table(Box::new(self.scinder_table(&lignes)?))
            }
            Requete::CalculerPartage { partage } => {
                Reponse::Partage(self.calculer_partage(&partage)?)
            }
        })
    }
}
