// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ce que la chaîne `WEB-<site>` dit de la situation courante : totaux et clôtures, paiements,
//! jeu de catalogue appliqué, version logicielle. Tout est **dérivé de la chaîne** ; la copie
//! gardée entre deux écritures n'est qu'un cache, confronté à la tête verrouillée avant usage.

use std::collections::BTreeMap;
use std::sync::Arc;

use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::chaine::chronologie::horodatage_canon;
use tilo_fiscal::cloture::{ClotureScellee, Exercice, Niveau};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::impression::ImpressionCanonV1;
use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::paiement::{PaiementTentativeCanonV1, PhaseTentative, reference_tentative};
use tilo_fiscal::referentiel::ApplicationJeu;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_scellement::moteur::{MoteurCloture, ParametresMoteur, Reel};
use tilo_store_pg::source_serveur::EcritureSource;
use tilo_version::VersionPrecedente;

use crate::ErreurPosteVirtuel;
use crate::types::PaiementInitie;

pub(crate) fn donnee(e: impl ToString) -> ErreurPosteVirtuel {
    ErreurPosteVirtuel::Donnee(e.to_string())
}

/// Paiement et journée de sa tentative.
#[derive(Clone, Debug)]
pub(crate) struct Suivi {
    pub(crate) paiement: PaiementInitie,
    pub(crate) date_metier: DateMetier,
}

#[derive(Clone, Debug)]
pub(crate) struct Memoire {
    pub(crate) moteur: MoteurCloture<Reel>,
    exercices_suivants: Vec<Exercice>,
    /// Dernier enregistrement observé.
    tete: Option<(u64, Empreinte512)>,
    pub(crate) dernier_horodatage: Option<Horodatage>,
    /// Paiements par identifiant de transaction. Partagés entre copies de la mémoire : une lecture
    /// ne recopie pas l'historique.
    pub(crate) paiements: Arc<BTreeMap<String, Suivi>>,
    pub(crate) jeu: Option<Empreinte512>,
    /// Version portée par le dernier JET.
    pub(crate) version: Option<VersionLogicielle>,
    pub(crate) version_precedente: Option<VersionPrecedente>,
    /// Dernière journée dont la clôture a été différée.
    pub(crate) differee: Option<String>,
    /// Remises réussies de chaque ticket de la chaîne, par position (INA § 8).
    pub(crate) remises: Arc<BTreeMap<u64, u32>>,
}

impl Memoire {
    pub(crate) fn nouvelle(
        source: SourceId,
        parametres: ParametresMoteur,
        exercices_suivants: Vec<Exercice>,
    ) -> Result<Self, ErreurPosteVirtuel> {
        Ok(Memoire {
            moteur: MoteurCloture::nouveau(source, parametres)?,
            exercices_suivants,
            tete: None,
            dernier_horodatage: None,
            paiements: Arc::default(),
            jeu: None,
            version: None,
            version_precedente: None,
            differee: None,
            remises: Arc::default(),
        })
    }

    /// Le cache est-il un préfixe exact de la chaîne verrouillée ?
    pub(crate) async fn est_a_jour_possible(
        &self,
        e: &mut EcritureSource<'_>,
    ) -> Result<bool, ErreurPosteVirtuel> {
        Ok(match self.tete {
            None => true,
            Some((seq, hash)) => e.hash_a(seq).await? == Some(hash),
        })
    }

    /// Observe les enregistrements que la chaîne contient en plus.
    pub(crate) async fn rattraper_chaine(
        &mut self,
        e: &mut EcritureSource<'_>,
    ) -> Result<(), ErreurPosteVirtuel> {
        loop {
            let page = e.lire_apres(self.tete.map_or(0, |(s, _)| s)).await?;
            if page.is_empty() {
                return Ok(());
            }
            for enr in &page {
                self.observer(enr)?;
            }
        }
    }

    pub(crate) fn observer(
        &mut self,
        enr: &EnregistrementScelle,
    ) -> Result<(), ErreurPosteVirtuel> {
        self.moteur.observer(enr)?;
        let t = &enr.en_tete.type_enr;
        if *t == TypeEnr::CLOTURE {
            self.ouvrir_exercice_suivant(enr)?;
        } else if *t == TypeEnr::PAIEMENT_TENTATIVE {
            self.observer_paiement(enr)?;
        } else if *t == TypeEnr::IMPRESSION {
            let i = ImpressionCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
            if i.nature.est_remise() && i.type_document == TypeEnr::TICKET.as_str() {
                let n = Arc::make_mut(&mut self.remises)
                    .entry(i.document.seq.get())
                    .or_default();
                *n = n.saturating_add(1);
            }
        } else if *t == TypeEnr::JET {
            self.observer_jet(enr)?;
        }
        if let Some(h) = horodatage_canon(enr) {
            self.dernier_horodatage = Some(h);
        }
        self.tete = Some((enr.en_tete.seq.get(), enr.hash));
        Ok(())
    }

    /// Après une clôture d'exercice, ouvre le suivant s'il est réglé (D-CLO-08).
    fn ouvrir_exercice_suivant(
        &mut self,
        enr: &EnregistrementScelle,
    ) -> Result<(), ErreurPosteVirtuel> {
        let c = ClotureScellee::depuis_enregistrement(enr).map_err(donnee)?;
        if c.cloture.niveau == Niveau::A {
            let lendemain = c.cloture.exercice.fin.lendemain().map_err(donnee)?;
            if let Some(suivant) = self
                .exercices_suivants
                .iter()
                .find(|e| e.debut == lendemain)
            {
                self.moteur.ouvrir_exercice(suivant.clone())?;
            }
        }
        Ok(())
    }

    /// Dernier jour de l'exercice en cours si l'exercice suivant n'est pas réglé.
    pub(crate) fn fin_sans_suite(&self) -> Result<Option<DateMetier>, ErreurPosteVirtuel> {
        let fin = self.moteur.exercice().fin;
        let lendemain = fin.lendemain().map_err(donnee)?;
        let suivi = self.exercices_suivants.iter().any(|e| e.debut == lendemain);
        Ok((!suivi).then_some(fin))
    }

    fn observer_paiement(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurPosteVirtuel> {
        let t = PaiementTentativeCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
        if t.phase.est_issue() {
            let suivi = Arc::make_mut(&mut self.paiements)
                .get_mut(&t.transaction_id)
                .ok_or_else(|| donnee(format!("issue sans tentative : {}", t.transaction_id)))?;
            suivi.paiement.phase = t.phase;
            return Ok(());
        }
        let paiement = PaiementInitie {
            commande_id: t
                .commande
                .ok_or_else(|| donnee("tentative de paiement en ligne sans commande"))?,
            sens: t.sens,
            montant: t.montant,
            tentative: reference_tentative(enr),
            phase: t.phase,
            transaction_id: t.transaction_id.clone(),
            journee: t.date_metier,
        };
        Arc::make_mut(&mut self.paiements).insert(
            t.transaction_id,
            Suivi {
                paiement,
                date_metier: t.date_metier,
            },
        );
        Ok(())
    }

    fn observer_jet(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurPosteVirtuel> {
        let ev = EvenementJet::depuis_canon(&enr.canon).map_err(donnee)?;
        match ev.code {
            CodeJet::ReferentielApplique => {
                self.jeu = Some(ApplicationJeu::depuis_evenement(&ev)?.hash_jeu);
            }
            CodeJet::VersionLogiciel => {
                self.version_precedente = Some(VersionPrecedente::depuis_details(&ev.details));
            }
            CodeJet::ClotureDifferee => self.differee = Some(ev.date_metier.en_texte()),
            _ => {}
        }
        self.version = Some(ev.version_logicielle);
        Ok(())
    }

    /// Paiements sans issue, dans l'ordre de la chaîne.
    pub(crate) fn sans_issue(&self) -> Vec<&Suivi> {
        let mut v: Vec<_> = self
            .paiements
            .values()
            .filter(|s| s.paiement.phase == PhaseTentative::Initiee)
            .collect();
        v.sort_by_key(|s| s.paiement.tentative.seq);
        v
    }
}
