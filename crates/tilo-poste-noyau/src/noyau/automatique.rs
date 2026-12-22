// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Z automatique** et Z de **secours** de la chaîne réelle (CL § 5.1 à 5.3, LEG-CLOT-01).
//!
//! La journée commerciale change à l'heure de coupure (`heure_coupure`, portée par l'horloge :
//! `HorlogeSysteme::coupure_min`) ; l'heure du Z automatique est celle de la coupure
//! (D-CLO-01). Au démarrage et périodiquement, si une journée **antérieure** à la journée
//! courante a de l'activité non couverte par un Z, le noyau produit ce Z dans le lot atomique
//! habituel (fermeture d'office de la session, Z, cascades M / A, miroirs) :
//!
//! | Situation | Déclenchement | Session ouverte |
//! |---|---|---|
//! | poste allumé au passage de la coupure (contrôle périodique) | `AUTO_HEURE_FIXE` | fermée d'office (`forcee_par_z`, sans comptage) |
//! | démarrage, ou poste démarré après la coupure | `SECOURS` | aucune : Z produit automatiquement (D-CLO-03) |
//! | démarrage avec une session ouverte | — | Z **non** produit : confirmation par un opérateur habilité (`CLOTURE_Z`), encaissement bloqué par le moteur |
//!
//! Un panier en cours dans la chaîne réelle reporte le Z au contrôle suivant (commande ouverte,
//! CL § 5.3 ; `delai_report_z_auto`). Un paiement par carte sans issue le diffère de même, avec un
//! JET `CLOTURE_DIFFEREE` par journée (INV-11). L'opérateur des clôtures automatiques est absent
//! (« système »). Le mode formation n'est pas concerné.

use std::sync::Arc;
use std::time::Duration;

use tilo_fiscal::cloture::{ClotureScellee, Declenchement};
use tilo_fiscal::domaine::Mode;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::{Coeur, PosteNoyau};
use crate::erreurs::ErreurNoyau;
use crate::ipc::VueCloture;
use crate::operations::{self as op, Ctx};
use crate::vues::vue_cloture;

/// Journées en retard closes au plus en un appel (poste éteint plusieurs jours).
const JOURNEES_MAX: usize = 62;

/// Origine d'un contrôle de clôture automatique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrigineClotureAuto {
    /// Contrôle au démarrage du poste (Z de secours, CL § 5.3 « poste éteint »).
    Demarrage,
    /// Contrôle périodique pendant le fonctionnement (Z automatique à l'heure de coupure).
    Periodique,
}

impl Coeur {
    /// Journée réelle antérieure à aujourd'hui dont le Z reste à faire.
    pub(crate) fn journee_non_cloturee(&self) -> Option<String> {
        let aujourd_hui = self.maintenant().ok()?.date_metier;
        self.reel
            .moteur
            .journee_a_clore()
            .ok()
            .flatten()
            .filter(|j| *j < aujourd_hui)
            .map(|j| j.en_texte())
    }

    // F-SES-11 : Z de secours au démarrage.
    fn cloture_automatique(
        &mut self,
        origine: OrigineClotureAuto,
        faites: &mut Vec<ClotureScellee>,
    ) -> Result<(), ErreurNoyau> {
        for _ in 0..JOURNEES_MAX {
            let inst = self.maintenant()?;
            let aujourd_hui = inst.date_metier;
            let Some(jour) = self
                .reel
                .moteur
                .journee_a_clore()?
                .filter(|j| *j < aujourd_hui)
            else {
                break;
            };
            if self.mode == Mode::Reel && self.panier.is_some() {
                tracing::info!(journee = %jour.en_texte(), "Z automatique reporté : panier en cours");
                break;
            }
            let a_l_heure =
                origine == OrigineClotureAuto::Periodique && self.demarre_jour < aujourd_hui;
            if self.reel.moteur.session_ouverte().is_some() && !a_l_heure {
                tracing::warn!(
                    journee = %jour.en_texte(),
                    "journée non clôturée avec une session ouverte : Z de secours à confirmer"
                );
                break;
            }
            let declenchement = if a_l_heure {
                Declenchement::AutoHeureFixe
            } else {
                Declenchement::Secours
            };
            // Paiement sans issue : Z différé et tracé, repris au contrôle suivant.
            match self.exiger_paiements_resolus(Mode::Reel, inst) {
                Ok(()) => {}
                Err(ErreurNoyau::Interdit(motif)) => {
                    tracing::warn!(journee = %jour.en_texte(), %motif, "Z automatique différé");
                    break;
                }
                Err(e) => return Err(e),
            }
            // « Plus un SYNC_OK à chaque Z » (D-INA-09).
            self.vider_sync_ok(inst)?;
            let x = Ctx {
                cfg: &self.cfg,
                inst,
                operateur: None,
                hors_ligne: !self.sync.en_ligne,
            };
            let clotures = op::cloturer_journee(&mut self.reel, &x, None, declenchement)?;
            tracing::info!(
                journee = %jour.en_texte(),
                declenchement = declenchement.code(),
                nb = clotures.len(),
                "Z automatique produit"
            );
            faites.extend(clotures);
        }
        Ok(())
    }
}

impl PosteNoyau {
    /// Contrôle de clôture automatique de la chaîne réelle (voir le module) : produit les Z des
    /// journées antérieures non clôturées quand les conditions sont réunies, et rend les
    /// clôtures scellées (vide si rien n'était dû ou si le Z est reporté). Comme le Z manuel, il
    /// est suivi d'une sauvegarde vérifiée, faite hors du verrou (F-ADM-04) : appel bloquant.
    pub fn cloture_automatique(
        &self,
        origine: OrigineClotureAuto,
    ) -> Result<Vec<VueCloture>, ErreurNoyau> {
        let mut faites = Vec::new();
        let issue = self.verrou()?.cloture_automatique(origine, &mut faites);
        if !faites.is_empty()
            && let Err(e) = self.sauvegarder(None)
        {
            tracing::error!(erreur = %e, "sauvegarde après Z automatique en échec");
        }
        issue?;
        Ok(faites.iter().map(vue_cloture).collect())
    }

    /// Démarre le contrôle périodique des clôtures automatiques (tâche tokio : à appeler dans
    /// un runtime). La période fixe la précision du Z automatique après la coupure.
    #[must_use]
    pub fn demarrer_clotures_automatiques(&self, periode: Duration) -> TacheClotureAuto {
        TacheClotureAuto::demarrer(self.clone(), periode)
    }
}

/// Tâche de contrôle périodique des clôtures automatiques.
#[derive(Debug)]
pub struct TacheClotureAuto {
    arret: Arc<Notify>,
    tache: JoinHandle<()>,
}

impl TacheClotureAuto {
    fn demarrer(poste: PosteNoyau, periode: Duration) -> Self {
        let arret = Arc::new(Notify::new());
        let a = arret.clone();
        let tache = tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = a.notified() => break,
                    () = tokio::time::sleep(periode) => {}
                }
                // Signatures et sauvegarde vérifiée : hors des fils de l'exécuteur asynchrone.
                let p = poste.clone();
                let resultat = tokio::task::spawn_blocking(move || {
                    p.cloture_automatique(OrigineClotureAuto::Periodique)
                })
                .await;
                match resultat {
                    Ok(Ok(_)) => {}
                    Ok(Err(ErreurNoyau::Verrou)) => {
                        tracing::error!(
                            "verrou du noyau empoisonné : arrêt des clôtures automatiques"
                        );
                        break;
                    }
                    Ok(Err(e)) => tracing::error!(erreur = %e, "Z automatique en échec"),
                    Err(e) => tracing::error!(erreur = %e, "Z automatique interrompu"),
                }
            }
        });
        TacheClotureAuto { arret, tache }
    }

    /// Arrête la tâche et attend sa fin.
    pub async fn arreter(self) {
        self.arret.notify_one();
        if let Err(e) = self.tache.await {
            tracing::warn!(erreur = %e, "tâche des clôtures automatiques interrompue");
        }
    }
}
