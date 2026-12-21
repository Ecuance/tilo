// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ouverture du tiroir-caisse **sans vente** (F-SES-03, F-PER-02 ; INA § 6.4.3, § 10.4) :
//! opération motivée (liste fermée), JET `TIROIR_SANS_VENTE` scellé **avant** toute commande
//! physique ; la commande n'est émise qu'avec un [`PermisTiroir`], qui ne s'obtient qu'après la
//! validation de l'enregistrement qui justifie l'ouverture.
//!
//! - Droit : opérateur connecté, session réelle ouverte ; au-delà de [`SEUIL_TIROIR_SESSION`]
//!   ouvertures dans la session (D-INA-06), l'autorisation d'un responsable est exigée et le JET
//!   passe en gravité ALERTE.
//! - Mode formation : tiroir désactivé (F-PER-02, D-STO-12), aucune écriture.
//! - Point d'extension : le pilote physique (impulsion via l'imprimante ESC/POS) implémente
//!   [`CommandeTiroir`] et se branche par [`PosteNoyau::brancher_tiroir`] ; sans pilote,
//!   l'ouverture est journalisée et signalée `AUCUN_PILOTE`.

use std::sync::Arc;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::RefEnregistrement;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{CodeJet, EvenementJet, Gravite};
use tilo_fiscal::numerotation::{Seq, TypeEnr};

use super::{Coeur, PosteNoyau};
use crate::erreurs::ErreurNoyau;
use crate::ipc::{AutorisationDto, MotifTiroirDto, VueTiroir};
use crate::operations::Ctx;
use crate::services::RoleOperateur;

/// Ouvertures sans vente par session au-delà desquelles un responsable est exigé (défaut
/// D-INA-06 : 5).
pub const SEUIL_TIROIR_SESSION: u32 = 5;

/// Jeton remis au pilote du tiroir : il cite l'enregistrement **déjà validé** qui justifie
/// l'ouverture (INA § 10.4). Il ne se construit que dans le noyau.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermisTiroir {
    justifie_par: RefEnregistrement,
}

impl PermisTiroir {
    /// Enregistrement scellé qui justifie l'ouverture (JET `TIROIR_SANS_VENTE`).
    #[must_use]
    pub fn justifie_par(&self) -> &RefEnregistrement {
        &self.justifie_par
    }
}

/// Pilote physique du tiroir (point d'extension : impulsion ESC/POS via l'imprimante, à
/// brancher par le chantier des périphériques). Appelé **après** la validation du JET.
pub trait CommandeTiroir: Send + Sync {
    /// Commande l'ouverture ; l'erreur est un message en français (le JET reste écrit).
    fn ouvrir(&self, permis: &PermisTiroir) -> Result<(), String>;
}

fn code_motif(m: MotifTiroirDto) -> &'static str {
    match m {
        MotifTiroirDto::Monnaie => "MONNAIE",
        MotifTiroirDto::Controle => "CONTROLE",
        MotifTiroirDto::Fond => "FOND",
        MotifTiroirDto::Autre => "AUTRE",
    }
}

impl Coeur {
    /// Ouvertures sans vente déjà journalisées dans la session réelle `session_seq` (relues une
    /// fois dans la chaîne, puis tenues en mémoire).
    fn ouvertures_tiroir(&mut self, session_seq: Seq) -> Result<u32, ErreurNoyau> {
        if let Some((s, n)) = self.tiroir_session
            && s == session_seq.get()
        {
            return Ok(n);
        }
        let enrs = self
            .reel
            .store
            .lire_chaine(&self.reel.source, session_seq, usize::MAX)
            .map_err(ErreurNoyau::depuis_store)?;
        let mut n = 0u32;
        for e in enrs.iter().filter(|e| e.en_tete.type_enr == TypeEnr::JET) {
            let ev = EvenementJet::depuis_canon(&e.canon)?;
            if ev.code == CodeJet::TiroirSansVente {
                n = n.saturating_add(1);
            }
        }
        self.tiroir_session = Some((session_seq.get(), n));
        Ok(n)
    }

    fn ouvrir_tiroir(
        &mut self,
        motif: MotifTiroirDto,
        commentaire: Option<String>,
        responsable: Option<AutorisationDto>,
    ) -> Result<VueTiroir, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.clone();
        if self.mode == Mode::Formation {
            return Err(ErreurNoyau::Interdit(
                "le tiroir est désactivé en mode formation (D-STO-12)".to_owned(),
            ));
        }
        let session_seq = self
            .reel
            .moteur
            .session_ouverte()
            .map(|s| s.reference.seq)
            .ok_or(ErreurNoyau::SessionRequise)?;
        let rang = self.ouvertures_tiroir(session_seq)?.saturating_add(1);
        let au_dela = rang > SEUIL_TIROIR_SESSION;
        let autorisant = if au_dela && operateur.role != RoleOperateur::Responsable {
            let a = responsable.ok_or_else(|| {
                ErreurNoyau::Habilitation(format!(
                    "plus de {SEUIL_TIROIR_SESSION} ouvertures du tiroir sans vente dans la \
                     session : l'autorisation d'un responsable est exigée"
                ))
            })?;
            let r = self
                .services
                .authentificateur
                .verifier(&a.responsable_id, &a.pin)
                .ok_or(ErreurNoyau::AuthentificationRefusee)?;
            if r.role != RoleOperateur::Responsable {
                return Err(ErreurNoyau::Habilitation(
                    "l'ouverture du tiroir au-delà du seuil exige un responsable".to_owned(),
                ));
            }
            Some(r)
        } else {
            None
        };
        let commentaire = commentaire
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty());
        let inst = self.maintenant()?;
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: Some(&operateur),
            hors_ligne: !self.sync.en_ligne,
        };
        let mut ev = self
            .reel
            .evenement(
                CodeJet::TiroirSansVente,
                &inst,
                &self.cfg.version,
                Some(operateur.reference()),
            )
            .avec_detail("motif", ValeurCanonique::chaine(code_motif(motif)))
            .avec_detail(
                "commentaire",
                ValeurCanonique::chaine(commentaire.as_deref().unwrap_or("AUCUN")),
            );
        ev.responsable = autorisant.as_ref().map(|r| r.reference());
        if au_dela {
            ev.gravite = Gravite::Alerte;
        }
        let enr = self.reel.ecrire_jet(&ev, &x.meta())?;
        self.tiroir_session = Some((session_seq.get(), rang));
        // Commande physique seulement après la validation du JET (INA § 10.4).
        let permis = PermisTiroir {
            justifie_par: enr.reference(),
        };
        let (commande, erreur_commande) = match &self.tiroir {
            None => ("AUCUN_PILOTE", None),
            Some(pilote) => match pilote.ouvrir(&permis) {
                Ok(()) => ("COMMANDEE", None),
                Err(e) => {
                    tracing::warn!(erreur = %e, "commande du tiroir en échec");
                    ("ECHEC", Some(e))
                }
            },
        };
        if let Some(e) = &erreur_commande {
            // Panne tracée au JET sans annuler l'ouverture journalisée (TECH-JET-01).
            self.journaliser_peripherique(Mode::Reel, "TIROIR", e);
        }
        Ok(VueTiroir {
            seq: enr.en_tete.seq.get(),
            hash: enr.hash.en_hex(),
            rang_session: rang,
            seuil_session: SEUIL_TIROIR_SESSION,
            alerte: au_dela,
            commande: commande.to_owned(),
            erreur_commande,
        })
    }
}

impl PosteNoyau {
    /// Ouverture du tiroir sans vente : JET `TIROIR_SANS_VENTE` (motif, commentaire) dans la
    /// chaîne réelle, puis commande du pilote branché. Session réelle ouverte exigée ; refusée en
    /// formation ; responsable exigé au-delà de [`SEUIL_TIROIR_SESSION`] ouvertures par session.
    pub fn ouvrir_tiroir(
        &self,
        motif: MotifTiroirDto,
        commentaire: Option<String>,
        responsable: Option<AutorisationDto>,
    ) -> Result<VueTiroir, ErreurNoyau> {
        self.verrou()?
            .ouvrir_tiroir(motif, commentaire, responsable)
    }

    /// Branche le pilote physique du tiroir (remplace le précédent).
    pub fn brancher_tiroir(&self, pilote: Arc<dyn CommandeTiroir>) -> Result<(), ErreurNoyau> {
        self.verrou()?.tiroir = Some(pilote);
        Ok(())
    }
}
