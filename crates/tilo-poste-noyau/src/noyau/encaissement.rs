// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Compléments de l'encaissement (lot MVP du poste) :
//! - **prix modifié à la volée** (F-ENC-07) : accord d'un responsable pour un caissier
//!   (F-SEC-04) ; le JET `PRIX_MODIFIE` est scellé dans la transaction du ticket
//!   ([`crate::operations::vendre`], TECH-JET-01) ;
//! - **paniers en attente** (F-ENC-09) : mise de côté, liste, reprise, abandon tracé (JET
//!   `VENTE_ABANDONNEE`, LEG-INALT-03) ; voir [`crate::attente`] ;
//! - **idempotence de la validation** (F-ENC-16) : une relance avec le même identifiant de panier
//!   rend le ticket déjà scellé ;
//! - **bons d'avoir** (F-COR-03, F-PAI-08) : un retour remboursé par `AVOIR_EMIS` émet un bon
//!   identifié par le numéro du ticket de retour ; `AVOIR_UTILISE` (référence = ce numéro) le
//!   consomme sur une vente. Le solde n'est jamais stocké : il se **déduit** des enregistrements
//!   scellés de la chaîne (LEG-INALT-02, TECH-STO-02). Un bon émis par une autre source est
//!   refusé au poste (D-FON-12 a : contrôle du solde au serveur, hors périmètre du poste).

use std::collections::BTreeMap;

use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Montant};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::ticket::NatureTicket;
use tilo_scellement::moteur::ModeCloture;

use super::{Coeur, PanierEnCours, PosteNoyau};
use crate::attente::{EnteteAttente, MAX_PANIERS_ATTENTE, RegistreAttente, figer, rejouer};
use crate::chaine::Chaine;
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{AutorisationDto, VuePanier, VuePanierAttente, VueSoldeAvoir, VueTicket};
use crate::operations::{self as op, Ctx, entier};
use crate::vues::{code_regime, regime_depuis_code, vue_ticket};

/// Moyen de paiement qui **émet** un bon d'avoir (montant négatif sur un retour).
pub const MOYEN_AVOIR_EMIS: &str = "AVOIR_EMIS";
/// Moyen de paiement qui **utilise** un bon d'avoir (référence externe : numéro du retour).
pub const MOYEN_AVOIR_UTILISE: &str = "AVOIR_UTILISE";

/// Longueur maximale d'un nom de panier en attente.
const NOM_MAX: usize = 60;

/// Montant émis (positif) et montant utilisé (net des annulations) d'un bon de la chaîne.
fn bilan_bon<M: ModeCloture>(c: &Chaine<M>, numero: &str) -> Result<(i64, i64), ErreurNoyau> {
    let entree = c.tickets.get(numero).ok_or_else(|| {
        ErreurNoyau::Metier(format!(
            "bon d'avoir {numero} inconnu sur ce poste : un bon émis par une autre source n'est              pas accepté au poste (D-FON-12 a)"
        ))
    })?;
    if entree.canon.nature != NatureTicket::Retour {
        return Err(ErreurNoyau::Metier(format!(
            "le document {numero} n'est pas un retour : ce n'est pas un bon d'avoir"
        )));
    }
    let emis = entree
        .canon
        .reglements
        .iter()
        .filter(|r| r.moyen == MOYEN_AVOIR_EMIS)
        .try_fold(0i64, |acc, r| acc.checked_sub(r.montant))
        .ok_or_else(|| ErreurNoyau::Donnee("montant du bon hors plage".to_owned()))?;
    if emis <= 0 {
        return Err(ErreurNoyau::Metier(format!(
            "le retour {numero} n'a pas été remboursé par un bon d'avoir"
        )));
    }
    let utilise = c
        .tickets
        .values()
        .flat_map(|e| e.canon.reglements.iter())
        .filter(|r| {
            r.moyen == MOYEN_AVOIR_UTILISE
                && r.ref_externe.as_deref().map(str::trim) == Some(numero)
        })
        .try_fold(0i64, |acc, r| acc.checked_add(r.montant))
        .ok_or_else(|| ErreurNoyau::Donnee("utilisations du bon hors plage".to_owned()))?;
    Ok((emis, utilise))
}

/// Solde d'un bon d'avoir de la chaîne.
pub(crate) fn solde<M: ModeCloture>(
    c: &Chaine<M>,
    numero: &str,
) -> Result<VueSoldeAvoir, ErreurNoyau> {
    let (emis, utilise) = bilan_bon(c, numero)?;
    Ok(VueSoldeAvoir {
        numero: numero.to_owned(),
        emis,
        utilise,
        solde: emis.saturating_sub(utilise),
    })
}

/// Contrôle des bons d'avoir d'un encaissement (`vente`) ou d'un remboursement de retour :
/// `AVOIR_EMIS` seulement en remboursement d'un retour ; `AVOIR_UTILISE` seulement en
/// paiement d'une vente, référencé par le numéro du retour, sans dépasser le solde restant
/// (F-PAI-08 : « un bon ne peut pas être utilisé au-delà de son montant restant »).
pub(crate) fn controler_bons<M: ModeCloture>(
    c: &Chaine<M>,
    vente: bool,
    reglements: &[ReglementSaisi],
) -> Result<(), ErreurNoyau> {
    let mut demandes: BTreeMap<&str, i64> = BTreeMap::new();
    for r in reglements {
        match r.moyen.as_str() {
            MOYEN_AVOIR_EMIS if vente => {
                return Err(ErreurNoyau::Metier(
                    "un bon d'avoir s'émet en remboursement d'un retour, pas sur une vente"
                        .to_owned(),
                ));
            }
            MOYEN_AVOIR_UTILISE if !vente => {
                return Err(ErreurNoyau::Metier(
                    "un retour ne se rembourse pas par un bon déjà émis".to_owned(),
                ));
            }
            MOYEN_AVOIR_UTILISE => {
                let numero = r.ref_externe.as_deref().map(str::trim).unwrap_or_default();
                if numero.is_empty() {
                    return Err(ErreurNoyau::Metier(
                        "AVOIR_UTILISE : le numéro du bon (ticket de retour) est exigé en                          référence"
                            .to_owned(),
                    ));
                }
                let cumul = demandes.entry(numero).or_insert(0);
                *cumul = cumul
                    .checked_add(r.montant.centimes())
                    .ok_or_else(|| ErreurNoyau::Metier("montant hors plage".to_owned()))?;
            }
            _ => {}
        }
    }
    for (numero, demande) in demandes {
        let (emis, utilise) = bilan_bon(c, numero)?;
        let reste = emis.saturating_sub(utilise);
        if demande <= 0 || demande > reste {
            return Err(ErreurNoyau::Metier(format!(
                "bon d'avoir {numero} : {demande} centimes demandés, {reste} centimes restants"
            )));
        }
    }
    Ok(())
}

impl Coeur {
    /// Registre des paniers en attente du mode courant.
    pub(super) fn attente(&self) -> &RegistreAttente {
        match self.mode {
            Mode::Reel => &self.attente_reel,
            Mode::Formation => &self.attente_formation,
        }
    }

    fn attente_mut(&mut self) -> &mut RegistreAttente {
        match self.mode {
            Mode::Reel => &mut self.attente_reel,
            Mode::Formation => &mut self.attente_formation,
        }
    }

    /// Ticket déjà scellé pour cette `commande` (relance d'une validation réussie), ou
    /// `None` s'il faut valider le panier en cours.
    pub(super) fn validation_deja_faite(
        &self,
        commande: Option<&str>,
    ) -> Result<Option<VueTicket>, ErreurNoyau> {
        let Some(commande) = commande else {
            return Ok(None);
        };
        if self.panier.as_ref().is_some_and(|p| p.commande == commande) {
            return Ok(None);
        }
        // Le lien écrit dans la transaction du ticket fait foi, même après un redémarrage.
        let lien = op::lien_panier(commande);
        let entree = match self.mode {
            Mode::Reel => self.reel.ticket_encaisse(&lien)?,
            Mode::Formation => self.formation.ticket_encaisse(&lien)?,
        }
        .ok_or_else(|| {
            ErreurNoyau::Interdit(format!(
                "le panier {commande} n'est pas le panier en cours et n'a pas été validé"
            ))
        })?;
        Ok(Some(vue_ticket(&entree.enr, &entree.canon, &[])))
    }

    /// Retire de l'attente un panier soldé ou abandonné. Un échec d'écriture est rattrapé au
    /// démarrage pour un panier encaissé ([`Coeur::reconcilier_etats_de_travail`]).
    pub(super) fn oublier_attente(&mut self, id: &str) {
        if let Err(e) = self.attente_mut().retirer(id) {
            tracing::warn!(erreur = %e, "fichier des paniers en attente non réécrit");
        }
    }

    /// Avant de remplacer le panier en cours : un panier repris puis vidé ligne à ligne (chaque
    /// retrait est au JET) quitte aussi l'attente.
    pub(super) fn oublier_panier_vide(&mut self) {
        if let Some(id) = self
            .panier
            .as_ref()
            .filter(|p| p.panier.lignes().is_empty())
            .map(|p| p.commande.clone())
        {
            self.oublier_attente(&id);
            self.apres_abandon_table(&id);
        }
    }

    /// Abandonne l'identifiant d'un panier vide : le lien d'une commande (table, site) est levé et
    /// la vente suivante reçoit un identifiant neuf, donc jamais citée pour cette commande
    /// (TECH-RES-02). Le panier d'une table ouverte en salle garde le sien.
    pub(super) fn abandonner_panier_vide(&mut self) {
        let vide = self
            .panier
            .as_ref()
            .filter(|p| p.panier.lignes().is_empty())
            .map(|p| p.commande.clone());
        let Some(id) = vide.filter(|_| self.salle_active.is_none()) else {
            return;
        };
        // Le régime « à emporter » venait de la commande du site, pas de l'opérateur.
        if self.lien_retrait(&id).is_some() {
            self.regime_ticket = None;
        }
        self.oublier_panier_vide();
        self.panier = None;
    }

    /// Au démarrage : met les états de travail (attente, tables, commandes de borne) en accord
    /// avec la chaîne, qui fait foi. Ce qui est encaissé en est retiré ; une part de table non
    /// encaissée est rendue à sa table.
    pub(super) fn reconcilier_etats_de_travail(&mut self) -> Result<(), ErreurNoyau> {
        fn reconcilier<M: ModeCloture>(
            c: &Chaine<M>,
            attente: &mut RegistreAttente,
            salle: &mut crate::salle::RegistreSalle,
        ) -> Result<(), ErreurNoyau> {
            let mut soldes = Vec::new();
            for p in &attente.paniers {
                if c.encaisse(&op::lien_panier(&p.id))? {
                    soldes.push(p.id.clone());
                }
            }
            for id in &soldes {
                attente.retirer(id)?;
            }
            let mut change = false;
            let mut restantes = Vec::with_capacity(salle.commandes.len());
            for mut t in std::mem::take(&mut salle.commandes) {
                if let Some(part) = &t.part_en_cours {
                    change = true;
                    if c.encaisse(&op::lien_panier(&part.id))? {
                        t.part_en_cours = None;
                    } else {
                        t.annuler_part();
                    }
                }
                if c.encaisse(&op::lien_panier(&t.id))? {
                    change = true;
                } else {
                    restantes.push(t);
                }
            }
            salle.commandes = restantes;
            if change {
                salle.enregistrer()?;
            }
            Ok(())
        }
        reconcilier(&self.reel, &mut self.attente_reel, &mut self.salle_reel)?;
        reconcilier(
            &self.formation,
            &mut self.attente_formation,
            &mut self.salle_formation,
        )?;
        self.reconcilier_commandes_table()
    }

    fn modifier_prix(
        &mut self,
        num: u32,
        pu: i64,
        motif: &str,
        responsable: Option<AutorisationDto>,
    ) -> Result<VuePanier, ErreurNoyau> {
        let motif = Code::nouveau(motif.trim()).map_err(metier)?;
        let pu = Montant::depuis_centimes(pu).map_err(metier)?;
        if self.panier.is_none() {
            return Err(ErreurNoyau::PanierVide);
        }
        self.exiger_responsable("modification de prix", responsable)?;
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        pc.panier.modifier_prix(num, pu, motif).map_err(metier)?;
        self.vue_panier()
    }

    fn vues_attente(&self) -> Vec<VuePanierAttente> {
        self.attente()
            .visibles()
            .map(|p| VuePanierAttente {
                id: p.id.clone(),
                nom: p.nom.clone(),
                mis_en_attente: p.mis_en_attente.clone(),
                operateur: p.operateur.clone(),
                nb_lignes: u32::try_from(p.nb_lignes()).unwrap_or(u32::MAX),
                ttc: p.ttc,
                regime: p.regime.clone(),
            })
            .collect()
    }

    fn mettre_en_attente(
        &mut self,
        nom: Option<String>,
    ) -> Result<Vec<VuePanierAttente>, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        self.sans_table_active()?;
        if self.attente().visibles().count() >= MAX_PANIERS_ATTENTE {
            return Err(ErreurNoyau::Interdit(format!(
                "{MAX_PANIERS_ATTENTE} paniers déjà en attente : en reprendre ou en abandonner un"
            )));
        }
        let nom = nom
            .map(|n| n.trim().chars().take(NOM_MAX).collect::<String>())
            .filter(|n| !n.is_empty());
        let inst = self.maintenant()?;
        let regime = self.regime_ticket.map(|r| code_regime(r).to_owned());
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        let fige = figer(
            &pc.panier,
            EnteteAttente {
                id: pc.commande.clone(),
                nom,
                mis_en_attente: inst.horodatage.en_rfc3339(),
                operateur,
                regime,
            },
        )?;
        let registre = self.attente_mut();
        registre.deposer(fige)?;
        self.panier = None;
        self.regime_ticket = None;
        Ok(self.vues_attente())
    }

    fn position_attente(&self, id: &str) -> Result<usize, ErreurNoyau> {
        self.attente()
            .position_visible(id)
            .ok_or_else(|| ErreurNoyau::Metier(format!("panier en attente {id} inconnu")))
    }

    fn reprendre_panier(&mut self, id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        if self
            .panier
            .as_ref()
            .is_some_and(|p| !p.panier.lignes().is_empty())
        {
            return Err(ErreurNoyau::Interdit(
                "panier en cours : le valider, le mettre en attente ou l'abandonner d'abord"
                    .to_owned(),
            ));
        }
        self.sans_table_active()?;
        let i = self.position_attente(id)?;
        let attente = self
            .attente()
            .paniers
            .get(i)
            .cloned()
            .ok_or_else(|| ErreurNoyau::Metier(format!("panier en attente {id} inconnu")))?;
        let panier = rejouer(&attente)?;
        let regime = match attente.regime.as_deref() {
            None => None,
            Some(code) => Some(regime_depuis_code(code).ok_or_else(|| {
                ErreurNoyau::Donnee(format!("régime {code} du panier en attente"))
            })?),
        };
        self.oublier_panier_vide();
        // Le panier reste dans le fichier jusqu'à son encaissement ou son abandon : une coupure
        // ne le perd pas. Il est seulement masqué tant qu'il est repris.
        self.attente_mut().repris = Some(id.to_owned());
        self.panier = Some(PanierEnCours {
            panier,
            commande: attente.id,
        });
        self.regime_ticket = regime;
        self.vue_panier()
    }

    fn abandonner_attente(
        &mut self,
        id: &str,
        motif: &str,
    ) -> Result<Vec<VuePanierAttente>, ErreurNoyau> {
        self.exiger_operateur()?;
        let motif = motif.trim();
        if motif.is_empty() {
            return Err(ErreurNoyau::Metier(
                "motif d'abandon obligatoire".to_owned(),
            ));
        }
        let i = self.position_attente(id)?;
        let (commande, nb_lignes, ttc) = self
            .attente()
            .paniers
            .get(i)
            .map(|p| (p.id.clone(), p.nb_lignes(), p.ttc))
            .ok_or_else(|| ErreurNoyau::Metier(format!("panier en attente {id} inconnu")))?;
        let inst = self.maintenant()?;
        let x = ctx!(self, inst);
        let details = vec![
            ("commande", ValeurCanonique::chaine(&commande)),
            (
                "nb_lignes",
                entier(u64::try_from(nb_lignes).unwrap_or(u64::MAX)),
            ),
            ("montant_ttc", ValeurCanonique::Entier(ttc)),
            ("motif", ValeurCanonique::chaine(motif)),
        ];
        // LEG-INALT-03 : l'abandon d'un panier non vide laisse une trace scellée.
        dans_chaine!(self, c => op::jet(c, &x, CodeJet::VenteAbandonnee, details))?;
        self.oublier_attente(&commande);
        self.apres_abandon_table(&commande);
        Ok(self.vues_attente())
    }

    fn solde_avoir(&self, numero: &str) -> Result<VueSoldeAvoir, ErreurNoyau> {
        self.exiger_operateur()?;
        let numero = numero.trim();
        match self.mode {
            Mode::Reel => solde(&self.reel, numero),
            Mode::Formation => solde(&self.formation, numero),
        }
    }
}

impl PosteNoyau {
    /// Modifie le prix unitaire d'une ligne du panier (F-ENC-07) ; accord d'un responsable exigé
    /// pour un caissier. Le JET `PRIX_MODIFIE` est scellé avec le ticket.
    pub fn modifier_prix(
        &self,
        num: u32,
        pu: i64,
        motif: &str,
        responsable: Option<AutorisationDto>,
    ) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.modifier_prix(num, pu, motif, responsable)
    }

    /// Met le panier en cours en attente (F-ENC-09, non fiscal, persistant).
    pub fn mettre_en_attente(
        &self,
        nom: Option<String>,
    ) -> Result<Vec<VuePanierAttente>, ErreurNoyau> {
        self.verrou()?.mettre_en_attente(nom)
    }

    /// Paniers en attente du mode courant.
    pub fn paniers_attente(&self) -> Result<Vec<VuePanierAttente>, ErreurNoyau> {
        let g = self.verrou()?;
        g.exiger_operateur()?;
        Ok(g.vues_attente())
    }

    /// Reprend un panier en attente (rejoué et vérifié à l'identique).
    pub fn reprendre_panier(&self, id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.reprendre_panier(id)
    }

    /// Abandonne un panier en attente (JET `VENTE_ABANDONNEE`).
    pub fn abandonner_attente(
        &self,
        id: &str,
        motif: &str,
    ) -> Result<Vec<VuePanierAttente>, ErreurNoyau> {
        self.verrou()?.abandonner_attente(id, motif)
    }

    /// Solde d'un bon d'avoir émis par un retour de la chaîne du mode courant (F-PAI-08).
    pub fn solde_avoir(&self, numero: &str) -> Result<VueSoldeAvoir, ErreurNoyau> {
        self.verrou()?.solde_avoir(numero)
    }
}
