// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Compléments du panier et des corrections, **sans écriture fiscale** :
//! - retrait d'une remise du panier (avant validation : le panier n'est pas fiscal, aucun JET,
//!   INA § 4.1 ne vise que les lignes supprimées) ;
//! - évaluation d'un retour partiel : quantités restantes retournables et remboursement exact,
//!   calculés au prorata par `tilo-domain` (`TicketValide::montants_retour`, même calcul que la
//!   validation), après reconstruction vérifiée de l'original et rejeu des retours antérieurs
//!   (cumul contrôlé, INV-INALT-06). L'IHM n'a aucun montant à calculer (ADR 0004).

use tilo_domain::catalogue::RoleLigne;
use tilo_domain::reglement::MoyensPaiement;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::ticket::NatureTicket;
use tilo_scellement::moteur::ModeCloture;

use super::{Coeur, PosteNoyau};
use crate::chaine::Chaine;
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{
    LigneRetourDto, MontantsDto, VueEvaluationRetour, VueLigneRetournable, VuePanier,
};
use crate::operations as op;
use tilo_scellement::reconstruction::{cumul_retours, reconstruire_vente};

fn evaluer<M: ModeCloture>(
    c: &Chaine<M>,
    moyens: &MoyensPaiement,
    numero: &str,
    lignes: &[LigneRetourDto],
) -> Result<VueEvaluationRetour, ErreurNoyau> {
    let entree = c
        .tickets
        .get(numero)
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(numero.to_owned()))?;
    if entree.canon.nature != NatureTicket::Vente {
        return Err(ErreurNoyau::Metier(
            "seul un ticket de vente peut faire l'objet d'un retour".to_owned(),
        ));
    }
    let anterieures: Vec<_> = c
        .corrections
        .get(numero)
        .map(|v| {
            v.iter()
                .filter_map(|n| c.tickets.get(n).map(|e| &e.canon))
                .collect()
        })
        .unwrap_or_default();
    if anterieures
        .iter()
        .any(|t| t.nature == NatureTicket::Annulation)
    {
        return Err(ErreurNoyau::Metier(format!(
            "le ticket {numero} est annulé : aucun retour possible"
        )));
    }
    let original = reconstruire_vente(&entree.canon, moyens)?;
    let cumul = cumul_retours(&original, numero, &anterieures, moyens)?;
    let retournables = original
        .lignes()
        .iter()
        .filter(|l| {
            l.parent_num.is_none()
                && matches!(
                    l.description.role,
                    RoleLigne::Article | RoleLigne::Composition
                )
        })
        .map(|l| {
            let deja = cumul.ligne(l.num).quantite.milliemes();
            let vendue = l.quantite.milliemes();
            VueLigneRetournable {
                num: l.num,
                code_article: l.description.code_article.as_str().to_owned(),
                libelle: l.description.libelle.as_str().to_owned(),
                quantite_vendue: vendue,
                deja_retournee: deja,
                retournable: vendue.saturating_sub(deja).max(0),
            }
        })
        .collect();
    let montants = if lignes.is_empty() {
        MontantsDto::default()
    } else {
        let demandes = lignes
            .iter()
            .map(|l| op::demande_retour(l.num, l.quantite_milli))
            .collect::<Result<Vec<_>, _>>()?;
        let m = original
            .montants_retour(&demandes, &cumul)
            .map_err(metier)?;
        MontantsDto {
            ht: m.ht.centimes(),
            tva: m.tva.centimes(),
            ttc: m.ttc.centimes(),
        }
    };
    Ok(VueEvaluationRetour {
        numero: numero.to_owned(),
        lignes: retournables,
        remboursement: montants.ttc,
        montants,
    })
}

impl Coeur {
    fn retirer_remise_ligne(&mut self, num: u32) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        pc.panier.retirer_remise_ligne(num).map_err(metier)?;
        self.vue_panier()
    }

    fn retirer_remise_ticket(&mut self, indice: u32) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        let pc = self.panier.as_mut().ok_or(ErreurNoyau::PanierVide)?;
        let i = usize::try_from(indice).map_err(metier)?;
        pc.panier.retirer_remise_ticket(i).map_err(metier)?;
        self.vue_panier()
    }

    fn evaluer_retour(
        &self,
        numero: &str,
        lignes: &[LigneRetourDto],
    ) -> Result<VueEvaluationRetour, ErreurNoyau> {
        self.exiger_operateur()?;
        match self.mode {
            Mode::Reel => evaluer(&self.reel, &self.cfg.moyens, numero, lignes),
            Mode::Formation => evaluer(&self.formation, &self.cfg.moyens, numero, lignes),
        }
    }
}

impl PosteNoyau {
    /// Retire la remise manuelle d'une ligne du panier (avant validation, sans effet fiscal).
    pub fn retirer_remise_ligne(&self, num: u32) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.retirer_remise_ligne(num)
    }

    /// Retire la remise de ticket d'indice `indice` du panier (avant validation, sans effet
    /// fiscal).
    pub fn retirer_remise_ticket(&self, indice: u32) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.retirer_remise_ticket(indice)
    }

    /// Évalue un retour (quantités retournables, remboursement exact au prorata, cumul des
    /// retours antérieurs contrôlé), sans rien écrire.
    pub fn evaluer_retour(
        &self,
        numero: &str,
        lignes: &[LigneRetourDto],
    ) -> Result<VueEvaluationRetour, ErreurNoyau> {
        self.verrou()?.evaluer_retour(numero, lignes)
    }
}
