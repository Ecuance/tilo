// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paiement par carte au **TPE intégré** (F-PAI-04 ; MS § 3.4.4, § 6.4 ; D-INT-01, D-INT-02).
//!
//! Déroulé d'un paiement ([`PosteNoyau::payer_carte`]) :
//! 1. sous verrou : contrôles (opérateur, session, panier, reste dû, un seul paiement à la fois),
//!    puis tentative `PAIEMENT_TENTATIVE {INITIEE}` **scellée avant** tout envoi au TPE ;
//! 2. **hors verrou** : dialogue avec le TPE par [`tilo_tpe::payer_avec_reprise`] (coupure ⇒
//!    interrogation de la même transaction, jamais de nouvel envoi : aucun double débit) ;
//! 3. sous verrou : issue scellée (`ACCEPTEE` avec numéro d'autorisation, `REFUSEE`,
//!    `ANNULEE`, `ABANDONNEE`) ; issue incertaine ⇒ aucune issue scellée, JET
//!    `PERIPHERIQUE_ERREUR {TPE}` et **reprise obligatoire** ([`PosteNoyau::reconcilier_paiements`] :
//!    interrogation du TPE, issue + JET `RECONCILIATION_PAIEMENT` dans la même transaction).
//!
//! Le règlement CB du ticket porte `ref_externe = "AUT:<autorisation> TENT:<tentative>"` ; à la
//! validation, quand un TPE intégré est branché, tout règlement d'un moyen électronique doit
//! citer une tentative **acceptée**, non annulée, non déjà utilisée, du même montant
//! ([`Coeur::controler_reglements_tpe`]). Sans TPE branché, le poste reste en TPE autonome
//! (D-TPE-01) : le règlement CB est saisi avec sa référence facultative.
//!
//! Tant qu'une tentative n'a pas d'issue, **aucun nouvel envoi** n'est fait et son panier n'est pas
//! encaissable. Un **crédit** n'est jamais libre : il est demandé par l'annulation ou le retour
//! d'un ticket, avant le scellement de la correction, et relié à elle dans la même transaction.
//!
//! Mode formation : le TPE réel n'est **jamais** sollicité ; un TPE simulé de test répond
//! (aucun débit réel), les tentatives sont scellées dans la chaîne de formation (CLAUDE.md
//! règle 4). Aucune donnée de carte sensible n'est conservée (TECH-PAI-01).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tilo_domain::reglement::{FamilleMoyen, ReglementSaisi};
use tilo_domain::valeurs::Code;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, RefEnregistrement};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{CodeJet, RefOperateur, RoleRef};
use tilo_fiscal::numerotation::{Seq, TypeEnr};
use tilo_fiscal::paiement::{
    PaiementTentativeCanonV1, PhaseTentative, SensPaiement, TerminalRef, reference_tentative,
};
use tilo_fiscal::ticket::RefDocument;
use tilo_scellement::moteur::ModeCloture;
use tilo_tpe::{
    DemandeTpe, Issue, ReglagesReprise, ReponseTpe, SensTpe, TerminalPaiement, TpeSimule,
};

use super::{Coeur, PosteNoyau};
use crate::chaine::Chaine;
use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::AutorisationDto;
use crate::ipc_tpe::{
    ActionTpe, StatutPaiementCarte, VuePaiementCarte, VueTentativeCarte, VueTerminal, VueTpe,
};
use crate::operations::{self as op, Ctx};
use crate::services::InstantPoste;
use crate::services::Operateur;

/// Moyen électronique par défaut.
pub const MOYEN_CB: &str = "CB";

/// Préfixe de la tentative citée dans la référence du règlement.
const PREFIXE_TENTATIVE: &str = "TENT:";

/// Référence de règlement d'une tentative acceptée.
#[must_use]
pub fn reference_reglement(autorisation: &str, tentative: &str) -> String {
    format!("AUT:{autorisation} {PREFIXE_TENTATIVE}{tentative}")
}

/// Tentative citée par une référence de règlement.
pub(crate) fn tentative_citee(ref_externe: &str) -> Option<&str> {
    ref_externe
        .split_whitespace()
        .find_map(|m| m.strip_prefix(PREFIXE_TENTATIVE))
}

/// Suivi d'une transaction : tentative initiale et issues scellées, dans l'ordre de la chaîne.
#[derive(Clone, Debug)]
pub(crate) struct Suivi {
    initiale: RefDocument,
    canon: PaiementTentativeCanonV1,
    issues: Vec<PaiementTentativeCanonV1>,
}

impl Suivi {
    fn phase(&self) -> PhaseTentative {
        self.issues
            .last()
            .map_or(PhaseTentative::Initiee, |c| c.phase)
    }

    fn autorisation(&self) -> Option<&str> {
        self.issues
            .last()
            .filter(|c| c.phase == PhaseTentative::Acceptee)
            .and_then(|c| c.autorisation.as_deref())
    }

    fn reference(&self) -> Option<String> {
        self.autorisation()
            .map(|a| reference_reglement(a, &self.initiale.numero))
    }

    fn ref_enregistrement(&self) -> RefEnregistrement {
        RefEnregistrement {
            source_id: self.initiale.source_id.clone(),
            seq: self.initiale.seq,
            hash: self.initiale.hash,
        }
    }
}

/// Objet d'une présentation au TPE.
enum ObjetPaiement<'a> {
    /// Débit pour le panier en cours.
    Vente,
    /// Crédit pour la correction du ticket cité (jamais de crédit libre).
    Remboursement { ticket: &'a str },
}

/// Crédit obtenu au TPE pour une correction.
#[derive(Clone, Debug)]
pub(super) struct CreditCarte {
    /// Numéro de la tentative.
    pub(super) tentative: String,
    /// Référence à porter par le règlement.
    pub(super) reference: String,
    moyen: String,
    montant: i64,
}

impl CreditCarte {
    /// Vrai pour le règlement négatif de même moyen et de même montant.
    pub(super) fn correspond(&self, moyen: &str, montant: i64) -> bool {
        self.moyen == moyen && self.montant.checked_neg() == Some(montant)
    }
}

type Index = BTreeMap<String, Suivi>;

/// Tentatives sans issue d'un mode (transaction, montant) et terminal qui les interrogera.
type EnSuspens = (Mode, Arc<dyn TerminalPaiement>, Vec<(String, i64)>);

/// État du TPE intégré tenu par le cœur du poste.
pub(crate) struct EtatTpe {
    terminal: Option<Arc<dyn TerminalPaiement>>,
    formation: Arc<TpeSimule>,
    reprise: ReglagesReprise,
    en_cours: bool,
    index_reel: Option<Index>,
    index_formation: Option<Index>,
}

impl Default for EtatTpe {
    fn default() -> Self {
        EtatTpe {
            terminal: None,
            formation: Arc::new(TpeSimule::nouveau("FORMATION")),
            reprise: ReglagesReprise::default(),
            en_cours: false,
            index_reel: None,
            index_formation: None,
        }
    }
}

/// Préparation d'un paiement (tentative `INITIEE` scellée), remise au dialogue hors verrou.
struct Preparation {
    mode: Mode,
    terminal: Arc<dyn TerminalPaiement>,
    demande: DemandeTpe,
    reprise: ReglagesReprise,
}

fn observer(idx: &mut Index, e: &EnregistrementScelle) -> Result<(), ErreurNoyau> {
    let canon = PaiementTentativeCanonV1::depuis_enregistrement(e).map_err(donnee)?;
    if canon.phase == PhaseTentative::Initiee {
        idx.insert(
            canon.transaction_id.clone(),
            Suivi {
                initiale: reference_tentative(e),
                canon,
                issues: Vec::new(),
            },
        );
    } else if let Some(s) = idx.get_mut(&canon.transaction_id) {
        s.issues.push(canon);
    }
    Ok(())
}

/// Index des tentatives d'une chaîne (relu une fois, puis tenu à jour à chaque écriture).
fn index_pret<'i, M: ModeCloture>(
    c: &Chaine<M>,
    idx: &'i mut Option<Index>,
) -> Result<&'i mut Index, ErreurNoyau> {
    if idx.is_none() {
        let enrs = c
            .store
            .lire_chaine(&c.source, Seq::PREMIER, usize::MAX)
            .map_err(ErreurNoyau::depuis_store)?;
        let mut nouveau = Index::new();
        for e in enrs
            .iter()
            .filter(|e| e.en_tete.type_enr == TypeEnr::PAIEMENT_TENTATIVE)
        {
            observer(&mut nouveau, e)?;
        }
        *idx = Some(nouveau);
    }
    idx.as_mut()
        .ok_or_else(|| ErreurNoyau::Donnee("index des tentatives indisponible".to_owned()))
}

/// Vrai si le crédit accepté `s` est déjà relié à une correction scellée.
fn credit_utilise<M: ModeCloture>(c: &Chaine<M>, s: &Suivi) -> Result<bool, ErreurNoyau> {
    Ok(s.canon.sens == SensPaiement::Remboursement
        && c.encaisse(&op::lien_remboursement(&s.initiale.numero))?)
}

/// Une réponse acceptée pour un autre montant que celui demandé n'est pas une issue : le débit
/// réel est inconnu, la tentative reste à réconcilier (F-PAI-04).
fn controler_montant(issue: Issue, demande: i64) -> Issue {
    match issue {
        Issue::Reponse(ReponseTpe::Acceptee { ticket }) if ticket.montant != demande => {
            Issue::Incertaine {
                motif: format!(
                    "le TPE annonce {} centimes au lieu de {demande} demandés",
                    ticket.montant
                ),
            }
        }
        autre => autre,
    }
}

/// Élément unique d'un identifiant de transaction, tiré à chaque tentative.
fn alea_transaction() -> Result<String, ErreurNoyau> {
    let mut a = [0u8; 8];
    aws_lc_rs::rand::fill(&mut a)
        .map_err(|_| ErreurNoyau::Peripherique("aléa indisponible".to_owned()))?;
    Ok(tilo_fiscal::hachage::en_hex(&a))
}

/// Réconciliation à inscrire au JET avec l'issue.
struct Reconciliation<'a> {
    suivi: &'a Suivi,
    source_information: &'static str,
    /// Responsable qui a accordé la clôture d'une issue inconnue.
    responsable: Option<RefOperateur>,
}

/// Scelle une tentative (et, pour une réconciliation, le JET `RECONCILIATION_PAIEMENT` dans la
/// même transaction : INA § 6.3 règle 1), puis met l'index à jour.
fn sceller<M: ModeCloture>(
    c: &mut Chaine<M>,
    idx: &mut Option<Index>,
    x: &Ctx<'_>,
    canon: &PaiementTentativeCanonV1,
    reconciliation: Option<Reconciliation<'_>>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    index_pret(c, idx)?;
    let enr = c.lot(|lot| {
        let enr = lot.ajouter(&x.meta(), |_, etat, p, s| {
            canon.sceller(etat, p, s).map_err(donnee)
        })?;
        if let Some(Reconciliation {
            suivi,
            source_information,
            responsable,
        }) = reconciliation
        {
            let session = lot.moteur()?.session_ouverte().map(|s| s.reference.clone());
            let mut ev = lot
                .evenement(
                    CodeJet::ReconciliationPaiement,
                    &x.inst,
                    &x.cfg.version,
                    Some(canon.operateur.clone()),
                    session,
                )
                .avec_ref(suivi.ref_enregistrement(), RoleRef::Origine)
                .avec_ref(enr.reference(), RoleRef::Document)
                .avec_detail(
                    "tentative_ref",
                    ValeurCanonique::chaine(&suivi.initiale.numero),
                )
                .avec_detail("issue", ValeurCanonique::chaine(canon.phase.code()))
                .avec_detail(
                    "source_information",
                    ValeurCanonique::chaine(source_information),
                );
            ev.responsable = responsable;
            lot.ecrire_jet(&ev, &x.meta())?;
        }
        Ok(enr)
    })?;
    if let Some(i) = idx.as_mut() {
        observer(i, &enr)?;
    }
    Ok(enr)
}

/// Issue scellable à partir de la tentative initiale.
fn issue_de(
    suivi: &Suivi,
    x: &Ctx<'_>,
    operateur: RefOperateur,
    phase: PhaseTentative,
) -> PaiementTentativeCanonV1 {
    PaiementTentativeCanonV1 {
        operateur,
        horodatage: x.inst.horodatage,
        tz_min: x.inst.tz_min,
        date_metier: x.inst.date_metier,
        phase,
        initiale: Some(suivi.initiale.clone()),
        autorisation: None,
        code_reponse: None,
        carte: None,
        motif: None,
        version_logicielle: x.cfg.version.clone(),
        ..suivi.canon.clone()
    }
}

/// Canon d'issue et vue correspondante pour une issue du dialogue.
fn traduire(
    suivi: &Suivi,
    x: &Ctx<'_>,
    operateur: RefOperateur,
    issue: &Issue,
) -> Option<(
    PaiementTentativeCanonV1,
    StatutPaiementCarte,
    String,
    Vec<String>,
)> {
    let (phase, statut) = match issue {
        Issue::Reponse(ReponseTpe::Acceptee { .. }) => {
            (PhaseTentative::Acceptee, StatutPaiementCarte::Accepte)
        }
        Issue::Reponse(ReponseTpe::Refusee { .. }) => {
            (PhaseTentative::Refusee, StatutPaiementCarte::Refuse)
        }
        Issue::Reponse(ReponseTpe::Annulee { .. }) => {
            (PhaseTentative::Annulee, StatutPaiementCarte::Annule)
        }
        Issue::Abandonnee { .. } => (PhaseTentative::Abandonnee, StatutPaiementCarte::Abandonne),
        Issue::Incertaine { .. } => return None,
    };
    let mut c = issue_de(suivi, x, operateur, phase);
    let (message, lignes) = match issue {
        Issue::Reponse(ReponseTpe::Acceptee { ticket }) => {
            c.autorisation = Some(ticket.autorisation.clone());
            c.code_reponse = Some(ticket.code_reponse.clone());
            c.carte = Some(ticket.carte.masquee());
            (
                format!("Paiement accepté, autorisation {}", ticket.autorisation),
                ticket.lignes.clone(),
            )
        }
        Issue::Reponse(ReponseTpe::Refusee {
            code,
            libelle,
            carte,
        }) => {
            c.code_reponse = Some(code.clone());
            c.carte = carte.as_ref().map(tilo_tpe::CarteTpe::masquee);
            c.motif = Some(libelle.clone());
            (format!("Paiement refusé : {libelle} ({code})"), Vec::new())
        }
        Issue::Reponse(ReponseTpe::Annulee { motif }) => {
            c.motif = Some(motif.clone());
            (format!("Paiement annulé : {motif}"), Vec::new())
        }
        Issue::Abandonnee { motif } | Issue::Incertaine { motif } => {
            c.motif = Some(nettoyer(motif));
            (
                format!("Paiement abandonné, aucun débit : {motif}"),
                Vec::new(),
            )
        }
    };
    Some((c, statut, message, lignes))
}

/// Texte borné, sans retour à la ligne (motif scellé).
fn nettoyer(t: &str) -> String {
    let t: String = t.chars().filter(|c| !c.is_control()).take(200).collect();
    if t.trim().is_empty() {
        "INCONNU".to_owned()
    } else {
        t
    }
}

fn vue_suivi(s: &Suivi) -> VueTentativeCarte {
    VueTentativeCarte {
        transaction_id: s.canon.transaction_id.clone(),
        tentative: s.initiale.numero.clone(),
        phase: s.phase().code().to_owned(),
        montant: s.canon.montant,
        moyen: s.canon.moyen.clone(),
        sens: s.canon.sens.code().to_owned(),
        commande: s.canon.commande.clone(),
        autorisation: s.autorisation().map(str::to_owned),
        reference_reglement: s.reference(),
    }
}

/// Exécute `$corps` avec la chaîne et l'index des tentatives du mode `$mode`.
macro_rules! chaine_et_index {
    ($coeur:expr, $mode:expr, $c:ident, $idx:ident => $corps:expr) => {
        match $mode {
            Mode::Reel => {
                let $c = &mut $coeur.reel;
                let $idx = &mut $coeur.tpe.index_reel;
                $corps
            }
            Mode::Formation => {
                let $c = &mut $coeur.formation;
                let $idx = &mut $coeur.tpe.index_formation;
                $corps
            }
        }
    };
}

impl Coeur {
    /// Terminal utilisé dans `mode` : TPE simulé de test en formation (jamais le TPE réel).
    fn terminal_tpe(&self, mode: Mode) -> Option<Arc<dyn TerminalPaiement>> {
        match mode {
            Mode::Formation => self
                .tpe
                .terminal
                .as_ref()
                .map(|_| Arc::clone(&self.tpe.formation) as Arc<dyn TerminalPaiement>),
            Mode::Reel => self.tpe.terminal.clone(),
        }
    }

    fn vue_terminal(&self) -> VueTerminal {
        match self.terminal_tpe(self.mode) {
            None => VueTerminal {
                integre: false,
                code: None,
                protocole: None,
                mode_test: false,
            },
            Some(t) => {
                let d = t.description();
                VueTerminal {
                    integre: true,
                    code: Some(d.code),
                    protocole: Some(d.protocole),
                    mode_test: d.mode_test,
                }
            }
        }
    }

    /// Tentatives à traiter du mode courant : sans issue, ou acceptées et non utilisées.
    fn tentatives_a_traiter(&mut self) -> Result<Vec<VueTentativeCarte>, ErreurNoyau> {
        let mode = self.mode;
        chaine_et_index!(self, mode, c, idx => {
            if !c.a_des_tentatives {
                return Ok(Vec::new()); // Chaîne sans paiement au TPE : rien à relire.
            }
            let deja = &c.tentatives_citees;
            let i = index_pret(c, idx)?;
            let mut vues = Vec::new();
            for s in i.values() {
                let a_traiter = match s.phase() {
                    PhaseTentative::Initiee => true,
                    PhaseTentative::Acceptee => {
                        !deja.contains(&s.initiale.numero) && !credit_utilise(c, s)?
                    }
                    _ => false,
                };
                if a_traiter {
                    vues.push(vue_suivi(s));
                }
            }
            Ok(vues)
        })
    }

    fn vue_tpe(
        &mut self,
        paiement: Option<VuePaiementCarte>,
        reconciliations: Vec<VuePaiementCarte>,
    ) -> Result<VueTpe, ErreurNoyau> {
        Ok(VueTpe {
            terminal: self.vue_terminal(),
            paiement,
            reconciliations,
            tentatives: self.tentatives_a_traiter()?,
        })
    }

    fn preparer_paiement(
        &mut self,
        montant: i64,
        moyen: Option<String>,
        objet: &ObjetPaiement<'_>,
    ) -> Result<Preparation, ErreurNoyau> {
        let remboursement = matches!(objet, ObjetPaiement::Remboursement { .. });
        let operateur = self.exiger_operateur()?.clone();
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        if self.tpe.en_cours {
            return Err(ErreurNoyau::Interdit(
                "un paiement par carte est déjà en cours".to_owned(),
            ));
        }
        let mode = self.mode;
        let terminal = self.terminal_tpe(mode).ok_or_else(|| {
            ErreurNoyau::Configuration(
                "aucun TPE intégré branché : TPE autonome (D-TPE-01), saisir le règlement CB \
                 avec sa référence"
                    .to_owned(),
            )
        })?;
        let moyen = moyen.unwrap_or_else(|| MOYEN_CB.to_owned());
        let code = Code::nouveau(&moyen).map_err(crate::erreurs::metier)?;
        let m = self
            .cfg
            .moyens
            .actif(&code)
            .map_err(crate::erreurs::metier)?;
        if m.famille != FamilleMoyen::Electronique {
            return Err(ErreurNoyau::Metier(format!(
                "le moyen {moyen} n'est pas un paiement électronique"
            )));
        }
        if montant <= 0 {
            return Err(ErreurNoyau::Metier(
                "montant du paiement par carte strictement positif".to_owned(),
            ));
        }
        if remboursement && !m.remboursement_autorise {
            return Err(ErreurNoyau::Metier(format!(
                "le moyen {moyen} n'autorise pas le remboursement"
            )));
        }
        // Une tentative sans issue a peut-être débité le client : aucun nouvel envoi avant sa
        // réconciliation, sinon le même achat serait payé deux fois (MS § 6.4).
        if let Some(t) = self
            .tentatives_a_traiter()?
            .iter()
            .find(|t| t.autorisation.is_none())
        {
            return Err(ErreurNoyau::Interdit(format!(
                "la tentative {} n'a pas d'issue connue : interroger le TPE (réconciliation) \
                 avant tout nouvel envoi",
                t.tentative
            )));
        }
        let commande = match objet {
            ObjetPaiement::Vente => self.panier.as_ref().map(|p| p.commande.clone()),
            ObjetPaiement::Remboursement { ticket } => Some((*ticket).to_owned()),
        };
        if !remboursement {
            let commande = commande.as_deref().ok_or(ErreurNoyau::PanierVide)?;
            // Reste dû : total du panier moins les paiements carte déjà acceptés pour lui.
            let total = self.vue_panier()?.totaux.ttc;
            let deja: i64 = self
                .tentatives_a_traiter()?
                .iter()
                .filter(|t| t.commande.as_deref() == Some(commande) && t.autorisation.is_some())
                .map(|t| t.montant)
                .sum();
            let reste = total.saturating_sub(deja);
            if montant > reste {
                return Err(ErreurNoyau::Metier(format!(
                    "montant carte {montant} centimes supérieur au reste dû {reste} centimes \
                     (pas de rendu sur un paiement électronique, F-PAI-01)"
                )));
            }
        }
        let d = terminal.description();
        let inst = self.maintenant()?;
        let reprise = self.tpe.reprise;
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: Some(&operateur),
            hors_ligne: !self.sync.en_ligne,
        };
        let demande = chaine_et_index!(self, mode, c, idx => {
            let n = index_pret(c, idx)?.len().saturating_add(1);
            // Le TPE garde ses transactions : un numéro repris (base restaurée, source
            // réinstallée) rendrait une ancienne acceptation sans aucun débit.
            let transaction_id = format!("{}-TX{n:06}-{}", c.source, alea_transaction()?);
            let canon = PaiementTentativeCanonV1 {
                mode,
                etablissement: x.cfg.etablissement.clone(),
                poste: c.source.clone(),
                libelle_poste: x.cfg.libelle_poste.clone(),
                operateur: operateur.reference(),
                horodatage: inst.horodatage,
                tz_min: inst.tz_min,
                date_metier: inst.date_metier,
                phase: PhaseTentative::Initiee,
                sens: if remboursement { SensPaiement::Remboursement } else { SensPaiement::Debit },
                moyen: moyen.clone(),
                montant,
                terminal: TerminalRef {
                    code: d.code.clone(),
                    protocole: d.protocole.clone(),
                    mode_test: d.mode_test,
                },
                transaction_id: transaction_id.clone(),
                commande: commande.clone(),
                initiale: None,
                autorisation: None,
                code_reponse: None,
                carte: None,
                motif: None,
                version_logicielle: x.cfg.version.clone(),
            };
            // MS § 6.4 étape 1 : la tentative est scellée AVANT l'envoi au TPE.
            sceller(c, idx, &x, &canon, None)?;
            DemandeTpe {
                transaction_id,
                sens: if remboursement { SensTpe::Remboursement } else { SensTpe::Debit },
                montant,
                devise: tilo_tpe::terminal::DEVISE.to_owned(),
                caisse: c.source.as_str().to_owned(),
            }
        });
        self.tpe.en_cours = true;
        Ok(Preparation {
            mode,
            terminal,
            demande,
            reprise,
        })
    }

    /// Scelle l'issue d'un dialogue (ou trace l'incident si elle reste incertaine).
    fn conclure(
        &mut self,
        mode: Mode,
        transaction_id: &str,
        issue: &Issue,
        reconciliation: bool,
    ) -> Result<VuePaiementCarte, ErreurNoyau> {
        let inst = self.maintenant()?;
        let operateur_courant = self.operateur.clone();
        let suivi = chaine_et_index!(self, mode, c, idx => {
            index_pret(c, idx)?.get(transaction_id).cloned()
        })
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(transaction_id.to_owned()))?;
        let operateur = operateur_courant
            .as_ref()
            .map_or_else(|| suivi.canon.operateur.clone(), Operateur::reference);
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: operateur_courant.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        let mut vue = VuePaiementCarte {
            statut: StatutPaiementCarte::Incertain,
            transaction_id: transaction_id.to_owned(),
            tentative: suivi.initiale.numero.clone(),
            montant: suivi.canon.montant,
            moyen: suivi.canon.moyen.clone(),
            autorisation: None,
            reference_reglement: None,
            message: String::new(),
            ticket_cb: Vec::new(),
        };
        match traduire(&suivi, &x, operateur, issue) {
            Some((canon, statut, message, lignes)) => {
                let rec = reconciliation.then_some(Reconciliation {
                    suivi: &suivi,
                    source_information: "TPE",
                    responsable: None,
                });
                chaine_et_index!(self, mode, c, idx => sceller(c, idx, &x, &canon, rec))?;
                vue.statut = statut;
                vue.message = message;
                vue.ticket_cb = lignes;
                vue.autorisation = canon.autorisation.clone();
                vue.reference_reglement = canon
                    .autorisation
                    .as_deref()
                    .map(|a| reference_reglement(a, &suivi.initiale.numero));
                if let Issue::Abandonnee { motif } = issue {
                    self.journaliser_peripherique(mode, "TPE", motif);
                }
            }
            None => {
                let motif = match issue {
                    Issue::Incertaine { motif } => motif.as_str(),
                    _ => "issue incertaine",
                };
                vue.message = format!(
                    "Issue du paiement incertaine ({motif}) : reprendre (interroger le TPE) avant \
                     tout nouvel essai, ne pas représenter la carte"
                );
                self.journaliser_peripherique(
                    mode,
                    "TPE",
                    &format!("issue incertaine, transaction {transaction_id} : {motif}"),
                );
            }
        }
        Ok(vue)
    }

    /// Tentatives sans issue du mode courant, et terminal pour les interroger.
    fn en_suspens(&mut self) -> Result<EnSuspens, ErreurNoyau> {
        if self.tpe.en_cours {
            return Err(ErreurNoyau::Interdit(
                "un paiement par carte est en cours".to_owned(),
            ));
        }
        self.exiger_operateur()?;
        let mode = self.mode;
        let terminal = self
            .terminal_tpe(mode)
            .ok_or_else(|| ErreurNoyau::Configuration("aucun TPE intégré branché".to_owned()))?;
        let ids = chaine_et_index!(self, mode, c, idx => {
            index_pret(c, idx)?
                .values()
                .filter(|s| s.phase() == PhaseTentative::Initiee)
                .map(|s| (s.canon.transaction_id.clone(), s.canon.montant))
                .collect::<Vec<_>>()
        });
        // Un seul dialogue avec le TPE à la fois, interrogations comprises.
        self.tpe.en_cours = true;
        Ok((mode, terminal, ids))
    }

    fn forcer_inconnue(
        &mut self,
        transaction_id: &str,
        motif: &str,
        responsable: Option<AutorisationDto>,
    ) -> Result<VuePaiementCarte, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.clone();
        let motif = motif.trim();
        if motif.is_empty() {
            return Err(ErreurNoyau::Metier(
                "motif obligatoire pour clore une tentative en issue inconnue".to_owned(),
            ));
        }
        if self.tpe.en_cours {
            return Err(ErreurNoyau::Interdit(
                "un paiement par carte est en cours".to_owned(),
            ));
        }
        // Le débit reste possible et le panier redevient encaissable autrement : un responsable
        // en répond (F-SEC-04), cité par RECONCILIATION_PAIEMENT.
        let responsable = self
            .exiger_responsable("paiement par carte d'issue inconnue", responsable)?
            .map(|r| r.reference());
        let mode = self.mode;
        let inst = self.maintenant()?;
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: Some(&operateur),
            hors_ligne: !self.sync.en_ligne,
        };
        chaine_et_index!(self, mode, c, idx => {
            let suivi = index_pret(c, idx)?
                .get(transaction_id)
                .cloned()
                .ok_or_else(|| ErreurNoyau::DocumentInconnu(transaction_id.to_owned()))?;
            if suivi.phase() != PhaseTentative::Initiee {
                return Err(ErreurNoyau::Interdit(format!(
                    "la tentative {} a déjà une issue",
                    suivi.initiale.numero
                )));
            }
            let mut canon = issue_de(&suivi, &x, operateur.reference(), PhaseTentative::Inconnue);
            canon.motif = Some(nettoyer(motif));
            let rec = Reconciliation {
                suivi: &suivi,
                source_information: "OPERATEUR",
                responsable,
            };
            sceller(c, idx, &x, &canon, Some(rec))?;
            Ok(VuePaiementCarte {
                statut: StatutPaiementCarte::Incertain,
                transaction_id: transaction_id.to_owned(),
                tentative: suivi.initiale.numero.clone(),
                montant: suivi.canon.montant,
                moyen: suivi.canon.moyen.clone(),
                autorisation: None,
                reference_reglement: None,
                message: format!(
                    "Tentative {} close en issue inconnue : contrôler le relevé du TPE et \
                     régulariser par une écriture nouvelle si un débit apparaît",
                    suivi.initiale.numero
                ),
                ticket_cb: Vec::new(),
            })
        })
    }

    /// Transaction acceptée, non annulée et non utilisée : terminal pour l'annuler.
    fn preparer_annulation(
        &mut self,
        transaction_id: &str,
    ) -> Result<(Mode, Arc<dyn TerminalPaiement>), ErreurNoyau> {
        self.exiger_operateur()?;
        if self.tpe.en_cours {
            return Err(ErreurNoyau::Interdit(
                "un paiement par carte est en cours".to_owned(),
            ));
        }
        let mode = self.mode;
        let terminal = self
            .terminal_tpe(mode)
            .ok_or_else(|| ErreurNoyau::Configuration("aucun TPE intégré branché".to_owned()))?;
        chaine_et_index!(self, mode, c, idx => {
            let deja = &c.tentatives_citees;
            let suivi = index_pret(c, idx)?
                .get(transaction_id)
                .ok_or_else(|| ErreurNoyau::DocumentInconnu(transaction_id.to_owned()))?;
            if suivi.phase() != PhaseTentative::Acceptee {
                return Err(ErreurNoyau::Interdit(format!(
                    "la tentative {} n'est pas un paiement accepté",
                    suivi.initiale.numero
                )));
            }
            if deja.contains(&suivi.initiale.numero) || credit_utilise(c, suivi)? {
                return Err(ErreurNoyau::Interdit(format!(
                    "le paiement {} est déjà utilisé dans un ticket : rembourser par une \
                     correction (LEG-INALT-02)",
                    suivi.initiale.numero
                )));
            }
            Ok::<(), ErreurNoyau>(())
        })?;
        self.tpe.en_cours = true;
        Ok((mode, terminal))
    }

    /// Paiements et remboursements par carte acceptés que ne cite aucun ticket, hors panier en
    /// cours (panier abandonné, règlement retiré, coupure) : à utiliser ou à annuler au TPE.
    pub(super) fn paiements_sans_ticket(&mut self) -> Result<Vec<VueTentativeCarte>, ErreurNoyau> {
        let en_cours = self.panier.as_ref().map(|p| p.commande.clone());
        Ok(self
            .tentatives_a_traiter()?
            .into_iter()
            .filter(|t| t.autorisation.is_some())
            .filter(|t| en_cours.is_none() || t.commande != en_cours)
            .collect())
    }

    /// Refuse de clore une journée tant qu'un paiement du mode courant est sans issue (INV-11,
    /// CL § 5.3) : l'argent pris par carte tomberait dans la journée suivante. Le refus est
    /// inscrit au JET `CLOTURE_DIFFEREE`, une fois par journée. Issues, TPE branché ou non : la
    /// réconciliation, ou la clôture de la tentative en issue inconnue par un responsable.
    // F-SES-13 : Z différé par un paiement sans issue.
    pub(super) fn exiger_paiements_resolus(
        &mut self,
        mode: Mode,
        inst: InstantPoste,
    ) -> Result<(), ErreurNoyau> {
        let suspens = chaine_et_index!(self, mode, c, idx => {
            if !c.a_des_tentatives {
                return Ok(());
            }
            index_pret(c, idx)?
                .values()
                .find(|s| s.phase() == PhaseTentative::Initiee)
                .map(|s| s.initiale.numero.clone())
        });
        let Some(tentative) = suspens else {
            return Ok(());
        };
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: self.operateur.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        chaine_et_index!(self, mode, c, _idx => {
            let journee = c
                .moteur
                .journee_a_clore()?
                .unwrap_or(inst.date_metier)
                .en_texte();
            if c.derniere_differee.as_deref() != Some(journee.as_str()) {
                crate::operations::jet(
                    c,
                    &x,
                    CodeJet::ClotureDifferee,
                    vec![
                        ("niveau", ValeurCanonique::chaine("J")),
                        ("date_metier", ValeurCanonique::chaine(&journee)),
                        ("motif", ValeurCanonique::chaine("TENTATIVE_NON_RESOLUE")),
                        ("tentative_n", ValeurCanonique::Entier(1)),
                    ],
                )?;
            }
        });
        Err(ErreurNoyau::Interdit(format!(
            "clôture différée : le paiement par carte {tentative} n'a pas d'issue connue ; \
             interroger le TPE, ou faire clore la tentative par un responsable, puis refaire le Z"
        )))
    }

    /// Vrai si un TPE intégré est branché.
    pub(super) fn tpe_integre(&self) -> bool {
        self.tpe.terminal.is_some()
    }

    /// Refuse l'encaissement d'un panier dont un paiement par carte n'a pas d'issue connue : le
    /// client a peut-être déjà payé. Issues : la réconciliation, ou la clôture en issue inconnue
    /// avec l'accord d'un responsable, puis un autre moyen de paiement.
    pub(super) fn sans_tentative_en_suspens(&mut self, commande: &str) -> Result<(), ErreurNoyau> {
        let mode = self.mode;
        let suspens = chaine_et_index!(self, mode, c, idx => {
            index_pret(c, idx)?
                .values()
                .find(|s| {
                    s.phase() == PhaseTentative::Initiee
                        && s.canon.commande.as_deref() == Some(commande)
                })
                .map(|s| s.initiale.numero.clone())
        });
        match suspens {
            None => Ok(()),
            Some(t) => Err(ErreurNoyau::Interdit(format!(
                "le paiement par carte {t} n'a pas d'issue connue : interroger le TPE, ou faire \
                 clore la tentative par un responsable, avant d'encaisser"
            ))),
        }
    }

    /// Crédit accepté pour ce ticket et sans correction scellée (coupure entre les deux).
    fn credit_disponible(
        &mut self,
        ticket: &str,
        moyen: &str,
        montant: i64,
        deja: &[CreditCarte],
    ) -> Result<Option<CreditCarte>, ErreurNoyau> {
        Ok(self
            .tentatives_a_traiter()?
            .into_iter()
            .filter(|t| {
                t.sens == SensPaiement::Remboursement.code()
                    && t.commande.as_deref() == Some(ticket)
                    && t.moyen == moyen
                    && t.montant == montant
                    && deja.iter().all(|c| c.tentative != t.tentative)
            })
            .find_map(|t| {
                t.reference_reglement.map(|reference| CreditCarte {
                    tentative: t.tentative,
                    reference,
                    moyen: t.moyen,
                    montant: t.montant,
                })
            }))
    }

    /// Contrôle des règlements électroniques d'une vente quand un TPE intégré est branché
    /// (F-PAI-04, MS § 6.4) : chaque règlement cite une tentative acceptée, non annulée, non
    /// utilisée, du même montant, et une tentative n'est citée qu'une fois.
    pub(super) fn controler_reglements_tpe(
        &mut self,
        saisis: &[ReglementSaisi],
    ) -> Result<(), ErreurNoyau> {
        if self.tpe.terminal.is_none() {
            return Ok(()); // TPE autonome (D-TPE-01).
        }
        let electroniques: Vec<&ReglementSaisi> = saisis
            .iter()
            .filter(|r| {
                self.cfg
                    .moyens
                    .actif(&r.moyen)
                    .is_ok_and(|m| m.famille == FamilleMoyen::Electronique)
            })
            .collect();
        if electroniques.is_empty() {
            return Ok(());
        }
        let mode = self.mode;
        chaine_et_index!(self, mode, c, idx => {
            let deja = &c.tentatives_citees;
            let i = index_pret(c, idx)?;
            let mut citees = BTreeSet::new();
            for r in electroniques {
                let numero = r
                    .ref_externe
                    .as_deref()
                    .and_then(tentative_citee)
                    .ok_or_else(|| {
                        ErreurNoyau::Metier(format!(
                            "règlement {} sans paiement accepté par le TPE (F-PAI-04) : utiliser \
                             le paiement par carte",
                            r.moyen
                        ))
                    })?;
                let suivi = i
                    .values()
                    .find(|s| s.initiale.numero == numero)
                    .ok_or_else(|| ErreurNoyau::Metier(format!("tentative {numero} inconnue")))?;
                let valide = suivi.phase() == PhaseTentative::Acceptee
                    && suivi.canon.sens == SensPaiement::Debit
                    && suivi.canon.montant == r.montant.centimes()
                    && suivi.canon.moyen == r.moyen.as_str()
                    && !deja.contains(numero)
                    && citees.insert(numero.to_owned());
                if !valide {
                    return Err(ErreurNoyau::Metier(format!(
                        "le paiement {numero} n'est pas un paiement accepté disponible de ce \
                         montant et de ce moyen (déjà utilisé, annulé ou différent)"
                    )));
                }
            }
            Ok(())
        })
    }
}

impl PosteNoyau {
    /// Branche le TPE intégré (remplace le précédent). Sans TPE : TPE autonome (D-TPE-01).
    pub fn brancher_tpe(&self, terminal: Arc<dyn TerminalPaiement>) -> Result<(), ErreurNoyau> {
        self.verrou()?.tpe.terminal = Some(terminal);
        Ok(())
    }

    /// Réglages de la reprise après coupure (nombre d'interrogations, pause).
    pub fn regler_reprise_tpe(&self, reprise: ReglagesReprise) -> Result<(), ErreurNoyau> {
        self.verrou()?.tpe.reprise = reprise;
        Ok(())
    }

    /// Point d'entrée IPC `TPE`.
    pub fn action_tpe(&self, action: ActionTpe) -> Result<VueTpe, ErreurNoyau> {
        let (paiement, reconciliations) = match action {
            ActionTpe::Etat => (None, Vec::new()),
            ActionTpe::Payer {
                montant,
                moyen,
                remboursement,
            } => (
                Some(self.payer_carte(montant, moyen, remboursement)?),
                Vec::new(),
            ),
            ActionTpe::Reconcilier => (None, self.reconcilier_paiements()?),
            ActionTpe::ForcerInconnue {
                transaction_id,
                motif,
                responsable,
            } => (
                Some(
                    self.verrou()?
                        .forcer_inconnue(&transaction_id, &motif, responsable)?,
                ),
                Vec::new(),
            ),
            ActionTpe::Annuler { transaction_id } => (
                Some(self.annuler_paiement_carte(&transaction_id)?),
                Vec::new(),
            ),
        };
        self.verrou()?.vue_tpe(paiement, reconciliations)
    }

    /// Paiement par carte : tentative `INITIEE` scellée, dialogue hors verrou avec reprise,
    /// issue scellée (voir le module).
    pub fn payer_carte(
        &self,
        montant: i64,
        moyen: Option<String>,
        remboursement: bool,
    ) -> Result<VuePaiementCarte, ErreurNoyau> {
        if remboursement {
            return Err(ErreurNoyau::Interdit(
                "remboursement par carte sans ticket : annuler le ticket ou faire un retour, le \
                 crédit est alors demandé au TPE (LEG-INALT-02)"
                    .to_owned(),
            ));
        }
        let prep = self
            .verrou()?
            .preparer_paiement(montant, moyen, &ObjetPaiement::Vente)?;
        self.dialoguer(&prep)
    }

    /// Crédit du client au TPE pour la correction de `ticket` (jamais refait s'il est déjà
    /// obtenu).
    pub(super) fn crediter_carte(
        &self,
        ticket: &str,
        moyen: &str,
        montant: i64,
        deja: &[CreditCarte],
    ) -> Result<CreditCarte, ErreurNoyau> {
        let prep = {
            let mut g = self.verrou()?;
            if let Some(c) = g.credit_disponible(ticket, moyen, montant, deja)? {
                return Ok(c);
            }
            g.preparer_paiement(
                montant,
                Some(moyen.to_owned()),
                &ObjetPaiement::Remboursement { ticket },
            )?
        };
        let vue = self.dialoguer(&prep)?;
        match vue.reference_reglement {
            Some(reference) if vue.statut == StatutPaiementCarte::Accepte => Ok(CreditCarte {
                tentative: vue.tentative,
                reference,
                moyen: vue.moyen,
                montant: vue.montant,
            }),
            _ => Err(ErreurNoyau::Peripherique(format!(
                "remboursement par carte non obtenu, aucune correction enregistrée : {}",
                vue.message
            ))),
        }
    }

    /// Dialogue hors verrou, puis issue scellée.
    fn dialoguer(&self, prep: &Preparation) -> Result<VuePaiementCarte, ErreurNoyau> {
        let issue = controler_montant(
            tilo_tpe::payer_avec_reprise(&*prep.terminal, &prep.demande, prep.reprise),
            prep.demande.montant,
        );
        let mut g = self.verrou()?;
        g.tpe.en_cours = false;
        g.conclure(prep.mode, &prep.demande.transaction_id, &issue, false)
    }

    /// Réconciliation (MS § 6.4 étape 4) : interroge le TPE pour chaque tentative sans issue du
    /// mode courant ; issue retrouvée ⇒ scellée avec le JET `RECONCILIATION_PAIEMENT`.
    pub fn reconcilier_paiements(&self) -> Result<Vec<VuePaiementCarte>, ErreurNoyau> {
        let (mode, terminal, ids) = self.verrou()?.en_suspens()?;
        let r = self.interroger_suspens(mode, &*terminal, ids);
        self.verrou()?.tpe.en_cours = false;
        r
    }

    fn interroger_suspens(
        &self,
        mode: Mode,
        terminal: &dyn TerminalPaiement,
        ids: Vec<(String, i64)>,
    ) -> Result<Vec<VuePaiementCarte>, ErreurNoyau> {
        let mut vues = Vec::new();
        for (id, montant) in ids {
            let r = tilo_tpe::reconcilier(terminal, &id);
            let mut g = self.verrou()?;
            let vue = match r {
                Ok(Some(issue)) => {
                    g.conclure(mode, &id, &controler_montant(issue, montant), true)?
                }
                Ok(None) => g.conclure(
                    mode,
                    &id,
                    &Issue::Incertaine {
                        motif: "transaction encore en cours sur le TPE".to_owned(),
                    },
                    true,
                )?,
                Err(e) => g.conclure(
                    mode,
                    &id,
                    &Issue::Incertaine {
                        motif: e.to_string(),
                    },
                    true,
                )?,
            };
            vues.push(vue);
        }
        Ok(vues)
    }

    /// Annule au TPE un paiement accepté non utilisé (panier abandonné, erreur de montant) :
    /// issue `ANNULEE` scellée après la réponse du TPE ; en cas d'échec, rien n'est scellé et
    /// l'incident est inscrit au JET.
    pub fn annuler_paiement_carte(
        &self,
        transaction_id: &str,
    ) -> Result<VuePaiementCarte, ErreurNoyau> {
        let (mode, terminal) = self.verrou()?.preparer_annulation(transaction_id)?;
        let r = terminal
            .annuler(transaction_id)
            .and_then(ReponseTpe::assainir);
        let mut g = self.verrou()?;
        g.tpe.en_cours = false;
        match r {
            Ok(ReponseTpe::Annulee { motif }) => g.conclure(
                mode,
                transaction_id,
                &Issue::Reponse(ReponseTpe::Annulee { motif }),
                false,
            ),
            Ok(autre) => Err(ErreurNoyau::Peripherique(format!(
                "réponse inattendue du TPE à l'annulation : {autre:?}"
            ))),
            Err(e) => {
                g.journaliser_peripherique(
                    mode,
                    "TPE",
                    &format!("annulation de {transaction_id} impossible : {e}"),
                );
                Err(ErreurNoyau::Peripherique(e.to_string()))
            }
        }
    }
}
