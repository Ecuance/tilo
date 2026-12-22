// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Moteur de clôture d'une source (CL § 4.2, § 4.4 ; MS § 8.3) : Z journalier, M mensuelle,
//! A d'exercice, grand total perpétuel jamais remis à zéro (LEG-CLOT-03).
//!
//! Le moteur **observe** chaque enregistrement scellé et validé durablement de la chaîne de sa
//! source ([`MoteurCloture::observer`]) ; il prépare les clôtures par le moteur unique de
//! `tilo-fiscal` (`agreger`, `Agregats::fusionner`, `Perpetuel::avancer`) et les
//! **auto-vérifie** avec le code de `tilo-verify` avant de les rendre (CL § 15).
//!
//! Règles appliquées :
//! - LEG-CLOT-05, INV-CLO-12 : aucune vente datée d'une journée ou d'un mois clos ;
//! - LEG-CLOT-01 : clôtures cumulatives et impératives (Z avant la journée suivante, M de chaque
//!   mois civil depuis la mise en service, M « vides » comprises, A après la M du dernier mois) ;
//! - INV-CLO-02 : un Z couvre **tous** les enregistrements depuis le Z précédent, y compris les
//!   clôtures M / A et leurs miroirs JET émis après lui (CL § 6.3 : « ils appartiennent à
//!   l'intervalle du Z suivant ») ;
//! - clôture différée (CL § 4.4, § 6.3) : la M d'un mois (et la A d'un exercice) peut être émise
//!   **plus tard** que le dernier Z de la période, même si son dernier jour n'a pas de Z (jour
//!   sans activité), pourvu qu'aucune opération ne reste hors Z ; seuls des événements JET ou des
//!   impressions peuvent la précéder. [`MoteurCloture::cloture_due`] dit au déclencheur ce qui
//!   reste à clore avant une écriture datée (rattrapage de plusieurs mois, exercice clos tard) ;
//! - CLAUDE.md règle 4, INV-CLO-13 : le mode est un paramètre de type ; un moteur réel refuse une
//!   source `F-*` et réciproquement ;
//! - INV-CLO-14, CL § 3.4 : sessions de caisse et espèces suivies par le suivi pur de
//!   `tilo-fiscal` (`SuiviEspeces`) ; le Z refuse une session encore ouverte (la fermeture
//!   forcée, motif `Z`, est scellée **avant** lui) et porte la rubrique `especes` ;
//! - INV-INALT-06 : cumul des corrections sur l'original (`RegistreCorrections`) contrôlé avant
//!   le scellement d'une correction visant un ticket de la même source.

use std::marker::PhantomData;

use tilo_domain::vente::TicketValide;
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::cloture::{
    Agregats, Cible, ClotureCanonV1, ClotureScellee, Couverture, CumulsADate, Declenchement,
    Exercice, MOTEUR_V, Niveau, ParametresCloture, Perimetre, Perpetuel, agreger, sceller_cloture,
    verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::cumul::RegistreCorrections;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{RefOperateur, VersionLogicielle};
use tilo_fiscal::merkle;
use tilo_fiscal::numerotation::{Seq, SourceId, TypeEnr};
use tilo_fiscal::paiement::PaiementTentativeCanonV1;
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::session::{
    Comptage, ComptageCanonV1, ContexteSession, ErreurSession, EspecesCloture, MotifFermeture,
    MouvementEspecesCanonV1, SessionCloture, SessionEnCours, SessionFermetureCanonV1,
    SessionOuvertureCanonV1, SuiviEspeces,
};
use tilo_fiscal::signature::Signataire;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Etablissement, TicketCanonV1, sceller_ticket};

use crate::Erreur;
use crate::conversion::{ContexteTicket, ticket_canon};
use crate::erreurs::periode_close;

mod scelle {
    pub trait Scelle {}
}

/// Mode d'exploitation porté par le type du moteur (CL § 15 : impossible d'additionner un total
/// de formation à un total réel).
pub trait ModeCloture: scelle::Scelle + 'static {
    /// Mode correspondant.
    const MODE: Mode;
}

/// Exploitation réelle.
#[derive(Debug)]
pub enum Reel {}

/// Mode formation, strictement isolé (sources `F-*`, étiquettes `FR-TILO-ECOLE/…`).
#[derive(Debug)]
pub enum Formation {}

impl scelle::Scelle for Reel {}
impl scelle::Scelle for Formation {}
impl ModeCloture for Reel {
    const MODE: Mode = Mode::Reel;
}
impl ModeCloture for Formation {
    const MODE: Mode = Mode::Formation;
}

/// Paramètres fiscaux du moteur (versionnés par l'appelant, JET `PARAM_FISCAL_MODIFIE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParametresMoteur {
    /// Établissement recopié dans chaque clôture.
    pub etablissement: Etablissement,
    /// Exercice en cours.
    pub exercice: Exercice,
    /// Mise en service de la source (genèse).
    pub mise_en_service: DateMetier,
    /// Paramètres recopiés dans les Z.
    pub parametres: ParametresCloture,
}

/// Contexte d'émission d'une clôture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContexteCloture {
    /// Déclenchement.
    pub declenchement: Declenchement,
    /// Opérateur (déclenchement manuel ou secours confirmé).
    pub operateur: Option<RefOperateur>,
    /// Instant d'émission.
    pub horodatage: Horodatage,
    /// Décalage local en minutes.
    pub tz_min: i16,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
    /// Jeu de référentiel en vigueur (Z journalier).
    pub referentiel_hash: Option<Empreinte512>,
}

/// Moteur de clôture d'une source, pour le mode `M`.
#[derive(Debug)]
pub struct MoteurCloture<M: ModeCloture> {
    source_id: SourceId,
    params: ParametresMoteur,
    dernier_seq: Option<Seq>,
    en_cours: Vec<EnregistrementScelle>,
    dernier_z: Option<ClotureScellee>,
    derniere_m: Option<ClotureScellee>,
    derniere_a: Option<ClotureScellee>,
    z_non_inclus: Vec<ClotureScellee>,
    m_non_incluses: Vec<ClotureScellee>,
    date_close: Option<DateMetier>,
    especes: SuiviEspeces,
    corrections: RegistreCorrections,
    _mode: PhantomData<M>,
}

// Copie de travail (lot d'écriture en cours) : sans borne `M: Clone` sur le marqueur de mode.
impl<M: ModeCloture> Clone for MoteurCloture<M> {
    fn clone(&self) -> Self {
        MoteurCloture {
            source_id: self.source_id.clone(),
            params: self.params.clone(),
            dernier_seq: self.dernier_seq,
            en_cours: self.en_cours.clone(),
            dernier_z: self.dernier_z.clone(),
            derniere_m: self.derniere_m.clone(),
            derniere_a: self.derniere_a.clone(),
            z_non_inclus: self.z_non_inclus.clone(),
            m_non_incluses: self.m_non_incluses.clone(),
            date_close: self.date_close,
            especes: self.especes.clone(),
            corrections: self.corrections.clone(),
            _mode: PhantomData,
        }
    }
}

/// Types d'enregistrement qui ne sont pas une « activité » au sens de CL § 4.2 : ils peuvent
/// précéder une clôture M / A différée et sont couverts par le Z suivant.
fn hors_activite(t: &TypeEnr) -> bool {
    *t == TypeEnr::JET || *t == TypeEnr::CLOTURE || *t == TypeEnr::IMPRESSION
}

impl<M: ModeCloture> MoteurCloture<M> {
    /// Moteur d'une source mise en service (aucune clôture antérieure).
    pub fn nouveau(source_id: SourceId, params: ParametresMoteur) -> Result<Self, Erreur> {
        if source_id.mode() != M::MODE {
            return Err(Erreur::ModeIncompatible(source_id.as_str().to_owned()));
        }
        let ex = &params.exercice;
        if ex.debut > ex.fin
            || ex.fin != ex.fin.dernier_du_mois()
            || params.mise_en_service > ex.fin
            || params.mise_en_service < ex.debut
        {
            return Err(Erreur::Conversion {
                invariant: "D-CLO-08",
                detail: "exercice invalide (fin de mois exigée, mise en service incluse)"
                    .to_owned(),
            });
        }
        Ok(MoteurCloture {
            source_id,
            params,
            dernier_seq: None,
            en_cours: Vec::new(),
            dernier_z: None,
            derniere_m: None,
            derniere_a: None,
            z_non_inclus: Vec::new(),
            m_non_incluses: Vec::new(),
            date_close: None,
            especes: SuiviEspeces::nouveau(),
            corrections: RegistreCorrections::nouveau(),
            _mode: PhantomData,
        })
    }

    /// Source du moteur.
    #[must_use]
    pub fn source_id(&self) -> &SourceId {
        &self.source_id
    }

    /// Exercice en cours.
    #[must_use]
    pub fn exercice(&self) -> &Exercice {
        &self.params.exercice
    }

    /// Dernier jour clos (Z, M ou A), au-delà duquel seules des écritures postérieures sont admises.
    #[must_use]
    pub fn date_close(&self) -> Option<DateMetier> {
        self.date_close
    }

    /// Dernière clôture de chaque niveau.
    #[must_use]
    pub fn derniere(&self, niveau: Niveau) -> Option<&ClotureScellee> {
        match niveau {
            Niveau::J => self.dernier_z.as_ref(),
            Niveau::M => self.derniere_m.as_ref(),
            Niveau::A => self.derniere_a.as_ref(),
        }
    }

    /// Une écriture datée de `date` est-elle encore admise ? (LEG-CLOT-05, INV-CLO-12).
    pub fn controler_date(&self, date: DateMetier) -> Result<(), Erreur> {
        if let Some(close) = self.date_close.filter(|c| date <= *c) {
            return Err(periode_close(date, close));
        }
        let ex = &self.params.exercice;
        if date < self.params.mise_en_service || date > ex.fin {
            return Err(Erreur::InferieureManquante(format!(
                "journée {} hors de l'exercice {} (clôture d'exercice ou changement d'exercice requis)",
                date.en_texte(),
                ex.id
            )));
        }
        // Une vente d'un nouveau mois exige la M des mois précédents (LEG-CLOT-01).
        if date.premier_du_mois() > self.prochain_mois()? {
            return Err(Erreur::InferieureManquante(format!(
                "clôture mensuelle de {} à émettre avant le {}",
                self.prochain_mois()?.en_texte(),
                date.en_texte()
            )));
        }
        Ok(())
    }

    /// Premier jour du prochain mois à clôturer.
    fn prochain_mois(&self) -> Result<DateMetier, Erreur> {
        match &self.derniere_m {
            Some(m) => Ok(m.cloture.date_fin.lendemain()?),
            None => Ok(self.params.mise_en_service.premier_du_mois()),
        }
    }

    /// Période (premier et dernier jour) de la prochaine clôture mensuelle à émettre.
    pub fn mois_a_clore(&self) -> Result<(DateMetier, DateMetier), Erreur> {
        let debut = self.prochain_mois()?;
        Ok((debut, debut.dernier_du_mois()))
    }

    /// Vrai si des opérations (tickets, sessions, mouvements, comptages…) postérieures au dernier
    /// Z ne sont encore couvertes par aucun Z : aucune M / A ne peut alors être émise.
    #[must_use]
    pub fn activite_non_couverte(&self) -> bool {
        self.en_cours
            .iter()
            .any(|e| !hors_activite(&e.en_tete.type_enr))
    }

    /// Journée commerciale de la plus ancienne opération non encore couverte par un Z (journée
    /// « en retard » si elle précède la journée courante, CL § 6.1), s'il y en a une.
    pub fn journee_a_clore(&self) -> Result<Option<DateMetier>, Erreur> {
        let mut plus_ancienne: Option<DateMetier> = None;
        for e in &self.en_cours {
            let t = &e.en_tete.type_enr;
            let date = if *t == TypeEnr::TICKET {
                TicketCanonV1::depuis_enregistrement(e)?.date_metier
            } else if *t == TypeEnr::SESSION_OUVERTURE {
                SessionOuvertureCanonV1::depuis_enregistrement(e)?
                    .contexte
                    .date_metier
            } else if *t == TypeEnr::SESSION_FERMETURE {
                SessionFermetureCanonV1::depuis_enregistrement(e)?
                    .contexte
                    .date_metier
            } else if *t == TypeEnr::MOUVEMENT_ESPECES {
                MouvementEspecesCanonV1::depuis_enregistrement(e)?
                    .contexte
                    .date_metier
            } else if *t == TypeEnr::COMPTAGE {
                ComptageCanonV1::depuis_enregistrement(e)?
                    .contexte
                    .date_metier
            } else if *t == TypeEnr::PAIEMENT_TENTATIVE {
                // Journée dont tous les paiements ont échoué : son Z reste dû (LEG-CLOT-01).
                PaiementTentativeCanonV1::depuis_enregistrement(e)?.date_metier
            } else {
                continue;
            };
            plus_ancienne = Some(plus_ancienne.map_or(date, |p| p.min(date)));
        }
        Ok(plus_ancienne)
    }

    /// Clôture due **avant** une écriture datée de `date` (clôture différée, CL § 4.4 et § 6.3) :
    /// - `Some(Niveau::M)` si le prochain mois à clore est entièrement écoulé (son dernier jour
    ///   précède `date`), même si ce dernier jour n'a pas de Z (jour sans activité) ;
    /// - `Some(Niveau::A)` si toutes les M de l'exercice sont émises, que l'exercice n'est pas
    ///   clos et que `date` lui est postérieure (exercice clôturé tard) ;
    /// - `None` sinon, ou si des opérations restent hors Z (le Z de leur journée d'abord).
    ///
    /// Le déclencheur émet la clôture rendue, la fait observer, puis rappelle cette fonction
    /// jusqu'à `None` (rattrapage de plusieurs mois, sans limite).
    pub fn cloture_due(&self, date: DateMetier) -> Result<Option<Niveau>, Erreur> {
        if self.activite_non_couverte() {
            return Ok(None);
        }
        let ex = &self.params.exercice;
        let dernier_mois_clos = self
            .derniere_m
            .as_ref()
            .is_some_and(|m| m.cloture.date_fin == ex.fin);
        if dernier_mois_clos {
            let exercice_clos = self
                .derniere_a
                .as_ref()
                .is_some_and(|a| a.cloture.exercice.id == ex.id);
            return Ok((!exercice_clos && date > ex.fin).then_some(Niveau::A));
        }
        let (_, fin) = self.mois_a_clore()?;
        Ok((fin < date && fin <= ex.fin).then_some(Niveau::M))
    }

    /// Prend en compte un enregistrement de la source, **après** sa validation durable.
    pub fn observer(&mut self, enr: &EnregistrementScelle) -> Result<(), Erreur> {
        let h = &enr.en_tete;
        if h.source_id != self.source_id
            || self
                .dernier_seq
                .is_some_and(|s| s.succ().ok() != Some(h.seq))
        {
            return Err(Erreur::HorsSequence(format!(
                "{} seq {}",
                h.source_id, h.seq
            )));
        }
        if h.type_enr == TypeEnr::CLOTURE {
            let c = ClotureScellee::depuis_enregistrement(enr)?;
            if c.cloture.mode != M::MODE {
                return Err(Erreur::ModeIncompatible(self.source_id.as_str().to_owned()));
            }
            let fin = c.cloture.date_fin;
            match c.cloture.niveau {
                Niveau::J => {
                    self.en_cours.clear();
                    self.especes = SuiviEspeces::nouveau();
                    self.z_non_inclus.push(c.clone());
                    self.dernier_z = Some(c);
                }
                Niveau::M => {
                    if self.activite_non_couverte() {
                        return Err(Erreur::CascadeNonImmediate);
                    }
                    self.z_non_inclus.retain(|z| z.cloture.date_fin > fin);
                    self.m_non_incluses.push(c.clone());
                    self.derniere_m = Some(c);
                    // Couverte par le Z suivant (INV-CLO-02, CL § 6.3).
                    self.en_cours.push(enr.clone());
                }
                Niveau::A => {
                    if self.activite_non_couverte() {
                        return Err(Erreur::CascadeNonImmediate);
                    }
                    self.m_non_incluses.clear();
                    self.derniere_a = Some(c);
                    self.en_cours.push(enr.clone());
                }
            }
            self.date_close = Some(self.date_close.map_or(fin, |d| d.max(fin)));
        } else {
            if h.type_enr == TypeEnr::TICKET {
                let t = TicketCanonV1::depuis_enregistrement(enr)?;
                self.controler_date(t.date_metier)?;
                self.enregistrer_correction(enr, &t)?;
            }
            self.especes.observer(enr)?;
            self.en_cours.push(enr.clone());
        }
        self.dernier_seq = Some(h.seq);
        Ok(())
    }

    /// Session de caisse ouverte (reconstruite à partir de la chaîne), s'il y en a une.
    #[must_use]
    pub fn session_ouverte(&self) -> Option<&SessionEnCours> {
        self.especes.session_ouverte()
    }

    /// Une correction vise-t-elle un original de cette source ? (le cumul inter-sources est
    /// recalculé par le serveur, IN § 4.4).
    fn correction_locale(&self, t: &TicketCanonV1) -> bool {
        t.correction
            .as_ref()
            .is_some_and(|c| c.origine.source_id == self.source_id)
    }

    fn enregistrer_correction(
        &mut self,
        enr: &EnregistrementScelle,
        t: &TicketCanonV1,
    ) -> Result<(), Erreur> {
        if self.correction_locale(t) || t.correction.is_none() {
            self.corrections.enregistrer(&enr.reference(), t)?;
        } else {
            let mut sans = t.clone();
            sans.correction = None;
            self.corrections.enregistrer(&enr.reference(), &sans)?;
        }
        Ok(())
    }

    fn verifier_tete(&self, etat: &EtatChaine) -> Result<(), Erreur> {
        if etat.source_id() != &self.source_id || etat.tete().map(|(s, _)| s) != self.dernier_seq {
            return Err(Erreur::ChaineDesynchronisee);
        }
        Ok(())
    }

    /// Convertit et scelle une vente (ou une correction) après contrôle de la période.
    /// Ne modifie rien : valider durablement, puis `EtatChaine::avancer` et [`Self::observer`].
    pub fn sceller_vente(
        &self,
        etat: &EtatChaine,
        ticket: &TicketValide,
        ctx: &ContexteTicket,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<(TicketCanonV1, EnregistrementScelle), Erreur> {
        self.verifier_tete(etat)?;
        self.controler_date(ctx.date_metier)?;
        let canon = ticket_canon(ticket, ctx)?;
        self.especes.controler_ticket(&canon)?;
        if self.correction_locale(&canon) {
            self.corrections.controler(&canon)?;
        }
        let enr = sceller_ticket(etat, &canon, politique, signataires)?;
        Ok((canon, enr))
    }

    /// Contrôles communs aux enregistrements de session : tête, période, puis rejeu de
    /// l'enregistrement scellé dans une copie du suivi des espèces (INV-CLO-14).
    fn sceller_session(
        &self,
        etat: &EtatChaine,
        date: DateMetier,
        sceller: impl FnOnce() -> Result<EnregistrementScelle, ErreurSession>,
    ) -> Result<EnregistrementScelle, Erreur> {
        self.verifier_tete(etat)?;
        self.controler_date(date)?;
        let enr = sceller()?;
        let mut essai = self.especes.clone();
        essai.observer(&enr)?;
        Ok(enr)
    }

    /// Scelle l'ouverture d'une session (fond de caisse compté). Ne modifie rien.
    pub fn sceller_ouverture(
        &self,
        etat: &EtatChaine,
        canon: &SessionOuvertureCanonV1,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, Erreur> {
        self.sceller_session(etat, canon.contexte.date_metier, || {
            canon.sceller(etat, politique, signataires)
        })
    }

    /// Scelle un mouvement d'espèces de la session ouverte. Ne modifie rien.
    pub fn sceller_mouvement(
        &self,
        etat: &EtatChaine,
        canon: &MouvementEspecesCanonV1,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, Erreur> {
        self.sceller_session(etat, canon.contexte.date_metier, || {
            canon.sceller(etat, politique, signataires)
        })
    }

    /// Scelle un comptage intermédiaire de la session ouverte. Ne modifie rien.
    pub fn sceller_comptage(
        &self,
        etat: &EtatChaine,
        canon: &ComptageCanonV1,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, Erreur> {
        self.sceller_session(etat, canon.contexte.date_metier, || {
            canon.sceller(etat, politique, signataires)
        })
    }

    /// Prépare la fermeture de la session ouverte : attendus par le moteur unique, compté et
    /// écarts si `comptage` (fermeture par l'opérateur) ; `motif = Z` et pas de comptage pour la
    /// fermeture d'office qui précède le Z.
    pub fn preparer_fermeture(
        &self,
        contexte: ContexteSession,
        motif: MotifFermeture,
        comptage: Option<Comptage>,
        seuil_ecart: i64,
        motif_ecart: Option<String>,
    ) -> Result<SessionFermetureCanonV1, Erreur> {
        let s = self
            .especes
            .session_ouverte()
            .ok_or(Erreur::AucuneSessionOuverte)?;
        Ok(SessionFermetureCanonV1::preparer(
            contexte,
            s,
            motif,
            comptage,
            seuil_ecart,
            motif_ecart,
        )?)
    }

    /// Scelle la fermeture de la session ouverte. Ne modifie rien.
    pub fn sceller_fermeture(
        &self,
        etat: &EtatChaine,
        canon: &SessionFermetureCanonV1,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, Erreur> {
        self.sceller_session(etat, canon.contexte.date_metier, || {
            canon.sceller(etat, politique, signataires)
        })
    }

    fn cible(&self) -> Cible {
        Cible {
            siren: self.params.etablissement.siren.clone(),
            siret: Some(self.params.etablissement.siret.clone()),
            source_id: Some(self.source_id.clone()),
        }
    }

    // F-SES-09 : Grand total perpétuel.
    fn perpetuel(
        &self,
        precedente: Option<&ClotureScellee>,
        agregats: &Agregats,
    ) -> Result<Perpetuel, Erreur> {
        let depart = precedente.map_or_else(
            || Perpetuel::initial(self.params.mise_en_service),
            |p| p.cloture.perpetuel.clone(),
        );
        Ok(depart.avancer(agregats)?)
    }

    #[allow(clippy::too_many_arguments)]
    fn assembler(
        &self,
        niveau: Niveau,
        dates: (DateMetier, DateMetier),
        agregats: Agregats,
        especes: (Option<EspecesCloture>, Option<Vec<SessionCloture>>),
        couverture: Option<Couverture>,
        inclus: Option<&[ClotureScellee]>,
        precedente: Option<&ClotureScellee>,
        ctx: &ContexteCloture,
    ) -> Result<ClotureCanonV1, Erreur> {
        let perpetuel = self.perpetuel(precedente, &agregats)?;
        let cumuls_a_date = CumulsADate::calculer(
            niveau,
            dates.1,
            &self.params.exercice,
            precedente.map(|p| &p.cloture),
            &agregats.ca,
        )?;
        let inclusions = inclus.map(|l| {
            let hashes: Vec<Empreinte512> = l.iter().map(|c| c.reference.hash).collect();
            (
                l.iter().map(ClotureScellee::inclusion).collect(),
                merkle::racine(M::MODE, &hashes),
            )
        });
        Ok(ClotureCanonV1 {
            mode: M::MODE,
            niveau,
            perimetre: Perimetre::Source,
            cible: self.cible(),
            etablissement: self.params.etablissement.clone(),
            numero_niveau: precedente
                .map_or(Some(1), |p| p.cloture.numero_niveau.checked_add(1))
                .unwrap_or(u64::MAX),
            date_debut: dates.0,
            date_fin: dates.1,
            exercice: self.params.exercice.clone(),
            parametres: (niveau == Niveau::J).then(|| self.params.parametres.clone()),
            declenchement: ctx.declenchement,
            operateur: ctx.operateur.clone(),
            horodatage: ctx.horodatage,
            tz_min: ctx.tz_min,
            moteur_v: MOTEUR_V,
            couverture,
            inclusions,
            gt_periode: agregats.ca,
            agregats,
            especes: especes.0,
            sessions: especes.1,
            cumuls_a_date,
            perpetuel,
            precedente: precedente.map(ClotureScellee::comme_precedente),
            referentiel_hash: if niveau == Niveau::J {
                ctx.referentiel_hash
            } else {
                None
            },
            version_logicielle: ctx.version_logicielle.clone(),
        })
    }

    /// Prépare le Z de la journée `date` : couvre tous les enregistrements depuis la dernière
    /// clôture (INV-CLO-02), agrège leurs tickets (INV-CLO-01), avance le perpétuel (INV-CLO-04).
    pub fn preparer_z(
        &self,
        etat: &EtatChaine,
        date: DateMetier,
        ctx: &ContexteCloture,
    ) -> Result<ClotureCanonV1, Erreur> {
        self.verifier_tete(etat)?;
        self.controler_date(date)?;
        if self.en_cours.is_empty() {
            return Err(Erreur::AucuneActivite);
        }
        if self.especes.session_ouverte().is_some() {
            return Err(Erreur::SessionOuverte);
        }
        let especes = self.especes.terminer()?;
        let mut tickets = Vec::new();
        for e in self
            .en_cours
            .iter()
            .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        {
            let t = TicketCanonV1::depuis_enregistrement(e)?;
            if t.date_metier != date {
                return Err(Erreur::JourneeEnRetard {
                    ticket: t.date_metier.en_texte(),
                    z: date.en_texte(),
                });
            }
            tickets.push(t);
        }
        let agregats = agreger(MOTEUR_V, &tickets)?;
        let couverture = Couverture::depuis_enregistrements(&self.en_cours)?;
        self.assembler(
            Niveau::J,
            (date, date),
            agregats,
            especes,
            Some(couverture),
            None,
            self.dernier_z.as_ref(),
            ctx,
        )
    }

    /// Prépare la M du prochain mois à clôturer (M « vide » admise), à partir des Z de ce mois.
    pub fn preparer_m(
        &self,
        etat: &EtatChaine,
        ctx: &ContexteCloture,
    ) -> Result<ClotureCanonV1, Erreur> {
        self.verifier_tete(etat)?;
        if self.activite_non_couverte() {
            return Err(Erreur::CascadeNonImmediate);
        }
        let debut = self.prochain_mois()?;
        let fin = debut.dernier_du_mois();
        if fin > self.params.exercice.fin {
            return Err(Erreur::InferieureManquante(
                "tous les mois de l'exercice sont clos : clôture d'exercice attendue".to_owned(),
            ));
        }
        let inclus: Vec<ClotureScellee> = self
            .z_non_inclus
            .iter()
            .filter(|z| z.cloture.date_fin <= fin)
            .cloned()
            .collect();
        let mut agregats = Agregats::vide();
        for z in &inclus {
            agregats = agregats.fusionner(&z.cloture.agregats)?;
        }
        let especes =
            EspecesCloture::fusionner_toutes(inclus.iter().map(|z| z.cloture.especes.as_ref()))?;
        self.assembler(
            Niveau::M,
            (debut, fin),
            agregats,
            (especes, None),
            None,
            Some(&inclus),
            self.derniere_m.as_ref(),
            ctx,
        )
    }

    /// Prépare la clôture de l'exercice, à partir de toutes ses M (LEG-CLOT-01).
    // F-SES-08 : Clôtures mensuelles et d'exercice.
    pub fn preparer_a(
        &self,
        etat: &EtatChaine,
        ctx: &ContexteCloture,
    ) -> Result<ClotureCanonV1, Erreur> {
        self.verifier_tete(etat)?;
        if self.activite_non_couverte() {
            return Err(Erreur::CascadeNonImmediate);
        }
        let ex = &self.params.exercice;
        if self.derniere_m.as_ref().map(|m| m.cloture.date_fin) != Some(ex.fin) {
            return Err(Erreur::InferieureManquante(format!(
                "clôture mensuelle de {} manquante",
                ex.fin.premier_du_mois().en_texte()
            )));
        }
        if self
            .derniere_a
            .as_ref()
            .is_some_and(|a| a.cloture.exercice.id == ex.id)
        {
            return Err(periode_close(ex.fin, ex.fin));
        }
        let mut agregats = Agregats::vide();
        for m in &self.m_non_incluses {
            agregats = agregats.fusionner(&m.cloture.agregats)?;
        }
        let especes = EspecesCloture::fusionner_toutes(
            self.m_non_incluses
                .iter()
                .map(|m| m.cloture.especes.as_ref()),
        )?;
        self.assembler(
            Niveau::A,
            (ex.debut, ex.fin),
            agregats,
            (especes, None),
            None,
            Some(&self.m_non_incluses),
            self.derniere_a.as_ref(),
            ctx,
        )
    }

    /// Scelle une clôture préparée et l'auto-vérifie avec le code de `tilo-verify` ; ne rend
    /// rien si un invariant est violé. Ne modifie rien (ADR 0002).
    pub fn sceller(
        &self,
        etat: &EtatChaine,
        cloture: &ClotureCanonV1,
        politique: &PolitiqueVerification,
        signataires: &[&dyn Signataire],
    ) -> Result<EnregistrementScelle, Erreur> {
        self.verifier_tete(etat)?;
        let enr = sceller_cloture(etat, cloture, politique, signataires)?;
        let scellee = ClotureScellee::depuis_enregistrement(&enr)?;
        let incoherences = match cloture.niveau {
            Niveau::J => verifier_z(&scellee, &self.en_cours, self.dernier_z.as_ref()),
            Niveau::M => {
                let fin = cloture.date_fin;
                let inclus: Vec<ClotureScellee> = self
                    .z_non_inclus
                    .iter()
                    .filter(|z| z.cloture.date_fin <= fin)
                    .cloned()
                    .collect();
                verifier_cloture_superieure(&scellee, &inclus, self.derniere_m.as_ref())
            }
            Niveau::A => verifier_cloture_superieure(
                &scellee,
                &self.m_non_incluses,
                self.derniere_a.as_ref(),
            ),
        };
        if incoherences.is_empty() {
            Ok(enr)
        } else {
            Err(Erreur::Invariant(incoherences))
        }
    }

    /// Ouvre l'exercice suivant, après la clôture d'exercice (D-CLO-08 : fin de mois exigée).
    pub fn ouvrir_exercice(&mut self, suivant: Exercice) -> Result<(), Erreur> {
        let courant = &self.params.exercice;
        let cloture_faite = self
            .derniere_a
            .as_ref()
            .is_some_and(|a| a.cloture.exercice.id == courant.id);
        if !cloture_faite {
            return Err(Erreur::InferieureManquante(format!(
                "clôture de l'exercice {}",
                courant.id
            )));
        }
        if suivant.debut != courant.fin.lendemain()?
            || suivant.fin < suivant.debut
            || suivant.fin != suivant.fin.dernier_du_mois()
            || suivant.id == courant.id
        {
            return Err(Erreur::Conversion {
                invariant: "D-CLO-08",
                detail: "exercice suivant non contigu ou fin hors fin de mois".to_owned(),
            });
        }
        self.params.exercice = suivant;
        Ok(())
    }
}
