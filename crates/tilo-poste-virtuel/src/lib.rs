// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Poste virtuel d'un site de vente en ligne (LEG-CHAMP-04, MS § 7.6) : la vente payée en ligne
//! est scellée par le serveur dans la chaîne `WEB-<site>`, avec ses propres clés, comme celle
//! d'un poste de caisse.
//!
//! - **Un paiement, un ticket.** Chaque opération tient le verrou de tête de la chaîne de la
//!   lecture à l'insertion : notifications répétées, processus concurrents et reprises se
//!   succèdent, et une commande déjà vendue rend la référence de son ticket.
//! - **Tout ou rien.** Le ticket et l'état `PAYEE` sont inscrits par la même transaction ; une
//!   coupure ne laisse ni trou ni numéro perdu (INV-INALT-02).
//! - **Paiement.** La tentative est scellée avant l'envoi du client chez le prestataire ; un
//!   montant payé différent de la commande ne scelle rien. Le prestataire est interrogé par
//!   l'appelant : cette crate ne fait pas de réseau.
//! - **Clôtures** (LEG-CLOT-01) : Z à la coupure (minuit au fuseau du site), M et A en cascade ;
//!   toute clôture due est faite avant une écriture datée. Un paiement sans issue diffère le Z de
//!   sa journée ([`ErreurPosteVirtuel::ClotureDifferee`]).
//! - **Annulation** : inverse exact, avec motif et auteur, après un remboursement accepté.
//! - **Remise du ticket** (INA § 8) : rendu depuis le canon, tracé par un enregistrement
//!   `IMPRESSION` scellé avant la réponse ; original, puis un seul duplicata sans responsable.

mod ecriture;
mod memoire;
mod remise;
mod types;

use std::sync::{Arc, Mutex, PoisonError};

use tilo_carte::calcul::moyens_en_ligne;
use tilo_domain::commandes_table::RefTicketDto;
use tilo_domain::vente::{ReferenceDocument, TicketValide};
use tilo_fiscal::cloture::ClotureScellee;
use tilo_fiscal::jet::RefOperateur;
use tilo_fiscal::paiement::{PhaseTentative, SensPaiement};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::Signataire;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Correction, NatureTicket, RefDocument, TicketCanonV1, TypeCorrection};
use tilo_fiscal::trousseau::Trousseau;
use tilo_scellement::moteur::ParametresMoteur;
use tilo_scellement::reconstruction::reconstruire_vente;
use tilo_store_pg::vente_en_ligne::{CommandeWeb, EtatCommandeWeb, ModePaiementWeb};
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement};

use crate::ecriture::{Ecriture, Rattrapage};
use crate::memoire::{Memoire, Suivi, donnee};
pub use crate::types::{
    ClesPosteVirtuel, DemandeAnnulation, ErreurPosteVirtuel, IssuePaiement, PaiementInitie,
    ReglagesPosteVirtuel, TicketRemis,
};

/// Moyen de paiement des ventes en ligne.
const MOYEN: &str = tilo_carte::calcul::MOYEN_EN_LIGNE;
/// Périmètre de publication du catalogue.
const PERIMETRE: &str = "SITE";

fn metier(detail: impl ToString) -> ErreurPosteVirtuel {
    ErreurPosteVirtuel::Metier(detail.to_string())
}

/// Poste virtuel d'un site.
pub struct PosteVirtuel {
    depot: Arc<DepotPg>,
    cles: ClesPosteVirtuel,
    parametres: ParametresMoteur,
    reglages: ReglagesPosteVirtuel,
    politique: PolitiqueVerification,
    politiques: RegistrePolitiques,
    trousseau_serveur: Trousseau,
    cache: Mutex<Memoire>,
}

impl core::fmt::Debug for PosteVirtuel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PosteVirtuel")
            .field("source", &self.cles.source)
            .finish_non_exhaustive()
    }
}

impl PosteVirtuel {
    /// Ouvre le poste virtuel : enrôle sa source à la première ouverture (genèse, JET de la chaîne
    /// serveur), vérifie ensuite que les clés sont celles enrôlées, relit la chaîne et y inscrit
    /// un changement de version logicielle.
    pub async fn ouvrir(
        depot: Arc<DepotPg>,
        serveur: &ChaineServeur,
        cles: ClesPosteVirtuel,
        parametres: ParametresMoteur,
        reglages: ReglagesPosteVirtuel,
        maintenant: Horodatage,
    ) -> Result<Self, ErreurPosteVirtuel> {
        // La journée commerciale est la date locale : une autre coupure daterait mal les ventes.
        if parametres.parametres.heure_coupure != "00:00" {
            return Err(metier(
                "coupure d'un site de vente en ligne : 00:00 seulement",
            ));
        }
        depot
            .enroler_source_serveur(
                serveur,
                &Enrolement {
                    siren: parametres.etablissement.siren.clone(),
                    source_id: cles.source.clone(),
                    libelle: reglages.libelle.clone(),
                    spki_pq: cles.pq.spki_der().to_vec(),
                    spki_cl: cles.cl.spki_der().to_vec(),
                    source_precedente: None,
                },
                maintenant,
            )
            .await?;
        let vide = Memoire::nouvelle(
            cles.source.clone(),
            parametres.clone(),
            reglages.exercices_suivants.clone(),
        )?;
        let pv = PosteVirtuel {
            depot,
            cles,
            parametres,
            reglages,
            politique: PolitiqueVerification::pol_fr_2027_1(),
            politiques: RegistrePolitiques::par_defaut(),
            trousseau_serveur: serveur.trousseau()?,
            cache: Mutex::new(vide),
        };
        pv.ecrire(maintenant).await?.valider().await?;
        Ok(pv)
    }

    fn memoire(&self) -> Memoire {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn memoire_vide(&self) -> Result<Memoire, ErreurPosteVirtuel> {
        Memoire::nouvelle(
            self.cles.source.clone(),
            self.parametres.clone(),
            self.reglages.exercices_suivants.clone(),
        )
    }

    fn retenir(&self, m: Memoire) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = m;
    }

    /// Auteur des écritures sans intervention humaine.
    fn operateur_systeme(&self) -> RefOperateur {
        RefOperateur {
            id: self.cles.source.as_str().to_owned(),
            nom_affiche: self.reglages.libelle.clone(),
        }
    }

    /// Scelle la tentative de paiement d'une commande, **avant** l'envoi du client chez le
    /// prestataire. Rappelée tant que la tentative n'a pas d'issue, rend la même.
    pub async fn initier_paiement(
        &self,
        commande_id: &str,
        maintenant: Horodatage,
    ) -> Result<PaiementInitie, ErreurPosteVirtuel> {
        let mut e = self.ecrire(maintenant).await?;
        let c = e.commande_en_ligne(commande_id).await?;
        if c.etat != EtatCommandeWeb::EnPaiement {
            return Err(metier(format!(
                "commande {commande_id} {} : aucun paiement attendu",
                c.etat.code()
            )));
        }
        let e = e.cloturer_ou_differer().await?;
        let mut e = e.0;
        // Avant tout envoi chez le prestataire : la vente payée ne pourrait pas être scellée.
        if let Err(refus) = e.exiger_exercice() {
            e.valider().await?;
            return Err(refus);
        }
        e.appliquer_jeu(&c.etablissement, &c.jeu_hash).await?;
        let p = e
            .initier(
                commande_id,
                SensPaiement::Debit,
                c.total_ttc,
                &format!("{commande_id}-P"),
                self.operateur_systeme(),
            )
            .await?;
        e.valider().await?;
        Ok(p)
    }

    /// Scelle la vente d'une commande dont le paiement est accepté : issue du paiement, clôtures
    /// dues, ticket et état `PAYEE`, en une transaction. Une commande déjà vendue rend la
    /// référence de son ticket.
    ///
    /// Si la clôture d'une journée passée est différée par un autre paiement sans issue,
    /// l'acceptation est scellée seule et l'erreur [`ErreurPosteVirtuel::ClotureDifferee`] demande
    /// de recommencer. De même si l'exercice de la journée n'est pas réglé
    /// ([`ErreurPosteVirtuel::ExerciceNonRegle`]) : la vente se scelle une fois le réglage fait.
    pub async fn sceller_vente_payee(
        &self,
        commande_id: &str,
        ticket: &TicketValide,
        issue: &IssuePaiement,
        maintenant: Horodatage,
    ) -> Result<RefTicketDto, ErreurPosteVirtuel> {
        let mut e = self.ecrire(maintenant).await?;
        let c = e.commande_en_ligne(commande_id).await?;
        let suivi = e.paiement(commande_id, &issue.transaction_id)?;
        exiger_acceptee(&suivi, SensPaiement::Debit, issue)?;
        if let Some(vente) = &c.ticket {
            return e.deja_vendue(vente, &suivi, issue).await;
        }
        let r = e.sceller_issue(&suivi, issue).await?;
        let mut e = e.conclure(r).await?.0;
        if let Err(refus) = e.exiger_exercice() {
            e.valider().await?;
            return Err(refus);
        }
        e.appliquer_jeu(&c.etablissement, &c.jeu_hash).await?;
        let (canon, enr) = e.sceller_ticket(ticket, None, None).await?;
        let autorisation = issue.autorisation.as_deref().unwrap_or_default();
        controler_ticket(
            &canon,
            &c,
            &suivi.paiement.reference_reglement(autorisation),
        )?;
        let r = e
            .base
            .changer_etat_vente(
                &c,
                EtatCommandeWeb::Payee,
                &RefDocument::depuis_enregistrement(&enr),
                self.cles.source.as_str(),
                None,
                e.inst.horodatage,
            )
            .await?;
        e.valider().await?;
        tracing::info!(ticket = %r.numero, "vente en ligne scellée");
        Ok(r)
    }

    /// Scelle l'issue d'un paiement ou d'un remboursement qui n'a pas abouti (refusé, annulé,
    /// abandonné, issue inconnue), puis émet les clôtures qu'il différait. Sans effet si une issue acceptée est déjà scellée.
    pub async fn sceller_echec_paiement(
        &self,
        commande_id: &str,
        issue: &IssuePaiement,
        maintenant: Horodatage,
    ) -> Result<(), ErreurPosteVirtuel> {
        if matches!(
            issue.phase,
            PhaseTentative::Initiee | PhaseTentative::Acceptee
        ) {
            return Err(metier("issue d'échec attendue"));
        }
        let mut e = self.ecrire(maintenant).await?;
        let suivi = e.paiement(commande_id, &issue.transaction_id)?;
        // Clôture encore différée par un autre paiement : cette issue est tout de même acquise.
        e.sceller_issue(&suivi, issue).await?;
        e.valider().await
    }

    /// Scelle la demande de remboursement d'un paiement accepté (`debit`), avant son envoi au
    /// prestataire : celui de la vente, pour l'annuler, ou un paiement en double.
    pub async fn initier_remboursement(
        &self,
        commande_id: &str,
        debit: &str,
        auteur: &RefOperateur,
        maintenant: Horodatage,
    ) -> Result<PaiementInitie, ErreurPosteVirtuel> {
        let mut e = self
            .ecrire(maintenant)
            .await?
            .cloturer_ou_differer()
            .await?
            .0;
        let d = e.paiement(commande_id, debit)?.paiement;
        if d.sens != SensPaiement::Debit || d.phase != PhaseTentative::Acceptee {
            return Err(metier(format!("{debit} n'est pas un paiement accepté")));
        }
        let p = e
            .initier(
                commande_id,
                SensPaiement::Remboursement,
                d.montant,
                &format!("{debit}-R"),
                auteur.clone(),
            )
            .await?;
        e.valider().await?;
        Ok(p)
    }

    /// Scelle le remboursement accepté d'un **second paiement** : celui de la vente ne se rembourse
    /// que par [`Self::annuler_vente`]. Sans effet s'il est déjà scellé.
    pub async fn sceller_remboursement(
        &self,
        commande_id: &str,
        issue: &IssuePaiement,
        maintenant: Horodatage,
    ) -> Result<(), ErreurPosteVirtuel> {
        let mut e = self.ecrire(maintenant).await?;
        let c = e.commande_en_ligne(commande_id).await?;
        let suivi = e.paiement(commande_id, &issue.transaction_id)?;
        exiger_acceptee(&suivi, SensPaiement::Remboursement, issue)?;
        let debit = issue
            .transaction_id
            .rsplit_once("-R")
            .and_then(|(d, _)| e.m.paiements.get(d))
            .map(|s| s.paiement.tentative.numero.clone())
            .ok_or_else(|| donnee("remboursement sans paiement d'origine"))?;
        let vente = c
            .ticket
            .as_ref()
            .ok_or_else(|| metier("commande sans vente : rien à rembourser ici"))?;
        let enr = e.base.enregistrement(vente.seq).await?;
        let canon = TicketCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
        if cite(&canon, &debit) {
            return Err(metier(
                "paiement de la vente : son remboursement passe par l'annulation",
            ));
        }
        e.sceller_issue(&suivi, issue).await?;
        e.valider().await
    }

    /// Annule une vente en ligne remboursée : issue du remboursement, ticket d'annulation (inverse
    /// exact), son miroir au JET et état `ANNULEE`, en une transaction. L'original n'est pas
    /// touché. Une vente déjà annulée rend la référence de son annulation.
    pub async fn annuler_vente(
        &self,
        commande_id: &str,
        remboursement: &IssuePaiement,
        demande: &DemandeAnnulation,
        maintenant: Horodatage,
    ) -> Result<RefTicketDto, ErreurPosteVirtuel> {
        let mut e = self.ecrire(maintenant).await?;
        let c = e.commande_en_ligne(commande_id).await?;
        if let Some(a) = c.annulation {
            return Ok(a);
        }
        let vente = c
            .ticket
            .as_ref()
            .ok_or_else(|| metier("commande sans vente à annuler"))?;
        let original = e.base.enregistrement(vente.seq).await?;
        let canon = TicketCanonV1::depuis_enregistrement(&original).map_err(donnee)?;
        let suivi = e.paiement(commande_id, &remboursement.transaction_id)?;
        exiger_acceptee(&suivi, SensPaiement::Remboursement, remboursement)?;
        // Le remboursement doit être celui du paiement cité par le ticket.
        let paye = canon.reglements.iter().any(|r| {
            let cite = r.ref_externe.as_deref().unwrap_or_default();
            e.m.paiements.values().any(|s| {
                suivi
                    .paiement
                    .transaction_id
                    .starts_with(&format!("{}-R", s.paiement.transaction_id))
                    && cite
                        .split_whitespace()
                        .any(|m| m.strip_prefix("TENT:") == Some(&s.paiement.tentative.numero))
            })
        });
        if !paye {
            return Err(metier(
                "remboursement d'un autre paiement que celui de la vente",
            ));
        }
        let r = e.sceller_issue(&suivi, remboursement).await?;
        let mut e = e.conclure(r).await?.0;
        let corr = Correction {
            type_correction: TypeCorrection::AnnulationTotale,
            origine: RefDocument::depuis_enregistrement(&original),
            motif_code: demande.motif_code.clone(),
            motif: Some(demande.motif.clone()),
            responsable: Some(demande.auteur.clone()),
            origine_periode_close: e
                .m
                .moteur
                .date_close()
                .is_some_and(|d| canon.date_metier <= d),
        };
        let annulation = reconstruire_vente(&canon, &moyens_en_ligne().map_err(metier)?)?
            .annulation(ReferenceDocument(corr.origine.numero.clone()))
            .map_err(metier)?;
        let (canon, enr) = e
            .sceller_ticket(
                &annulation,
                Some(demande.auteur.clone()),
                Some(corr.clone()),
            )
            .await?;
        e.miroir_annulation(&canon, &enr, &corr, demande.auteur.clone())
            .await?;
        let r = e
            .base
            .changer_etat_vente(
                &c,
                EtatCommandeWeb::Annulee,
                &RefDocument::depuis_enregistrement(&enr),
                &demande.auteur.id,
                Some(&demande.motif),
                e.inst.horodatage,
            )
            .await?;
        e.valider().await?;
        tracing::info!(annulation = %r.numero, "vente en ligne annulée");
        Ok(r)
    }

    /// Émet les clôtures dues à `maintenant` : à appeler à la coupure, au démarrage, puis
    /// régulièrement. Si rien n'est dû, n'écrit rien, pas même un changement de version : une passe
    /// ne fait pas grossir la chaîne (INV-INALT-14 vaut avant une écriture).
    pub async fn cloturer_echeances(
        &self,
        maintenant: Horodatage,
    ) -> Result<Vec<ClotureScellee>, ErreurPosteVirtuel> {
        let mut e = self.preparer(maintenant).await?;
        if let Some(r) = e.rien_a_ecrire()? {
            let (e, faites) = e.conclure(r).await?;
            e.valider().await?;
            return Ok(faites);
        }
        e.justifier_version().await?;
        let (e, faites) = e.cloturer_ou_differer().await?;
        e.valider().await?;
        Ok(faites)
    }

    /// Dernier jour de l'exercice en cours si le suivant n'est pas réglé : au-delà, le site
    /// n'encaisse plus (D-CLO-08). Lu dans la dernière mémoire connue, sans base.
    pub fn fin_sans_suite(&self) -> Result<Option<DateMetier>, ErreurPosteVirtuel> {
        self.memoire().fin_sans_suite()
    }

    /// Paiement scellé, par identifiant de transaction (notification du prestataire).
    pub async fn paiement(
        &self,
        transaction_id: &str,
    ) -> Result<Option<PaiementInitie>, ErreurPosteVirtuel> {
        let (_, m) = self.relire().await?;
        Ok(m.paiements.get(transaction_id).map(|s| s.paiement.clone()))
    }

    /// Paiements et remboursements sans issue, du plus ancien au plus récent : leur état est à
    /// demander au prestataire.
    pub async fn paiements_en_attente(&self) -> Result<Vec<PaiementInitie>, ErreurPosteVirtuel> {
        let (_, m) = self.relire().await?;
        Ok(m.sans_issue().iter().map(|s| s.paiement.clone()).collect())
    }
}

impl Ecriture<'_> {
    async fn commande_en_ligne(
        &mut self,
        commande_id: &str,
    ) -> Result<CommandeWeb, ErreurPosteVirtuel> {
        let c = self
            .base
            .commande(commande_id)
            .await?
            .ok_or_else(|| ErreurPosteVirtuel::CommandeInconnue(commande_id.to_owned()))?;
        if c.mode != ModePaiementWeb::EnLigne {
            return Err(metier(format!(
                "commande {commande_id} payée au retrait : encaissée par un poste de caisse"
            )));
        }
        Ok(c)
    }

    /// Clôtures dues, ou report tracé : dans ce cas, ce qui est scellé est validé et l'opération
    /// s'arrête.
    async fn cloturer_ou_differer(
        mut self,
    ) -> Result<(Self, Vec<ClotureScellee>), ErreurPosteVirtuel> {
        let r = self.rattraper().await?;
        self.conclure(r).await
    }

    async fn conclure(
        self,
        r: Rattrapage,
    ) -> Result<(Self, Vec<ClotureScellee>), ErreurPosteVirtuel> {
        match r {
            Rattrapage::Fait(faites) => Ok((self, faites)),
            Rattrapage::Differe {
                journee,
                transactions,
            } => {
                self.valider().await?;
                Err(ErreurPosteVirtuel::ClotureDifferee {
                    journee: journee.en_texte(),
                    transactions,
                })
            }
        }
    }

    /// Paiement accepté d'une commande déjà vendue : le sien, ou un second à rembourser.
    async fn deja_vendue(
        mut self,
        vente: &RefTicketDto,
        suivi: &Suivi,
        issue: &IssuePaiement,
    ) -> Result<RefTicketDto, ErreurPosteVirtuel> {
        let enr = self.base.enregistrement(vente.seq).await?;
        let canon = TicketCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
        if cite(&canon, &suivi.paiement.tentative.numero) {
            return Ok(vente.clone());
        }
        self.sceller_issue(suivi, issue).await?;
        self.valider().await?;
        Err(ErreurPosteVirtuel::PaiementEnDouble {
            ticket: Box::new(vente.clone()),
            transaction_id: suivi.paiement.transaction_id.clone(),
        })
    }
}

/// Le ticket est-il réglé par cette tentative ?
fn cite(ticket: &TicketCanonV1, tentative: &str) -> bool {
    let marque = format!("TENT:{tentative}");
    ticket.reglements.iter().any(|r| {
        r.ref_externe
            .as_deref()
            .is_some_and(|x| x.split_whitespace().any(|m| m == marque))
    })
}

/// Issue acceptée, du bon sens et du montant exact de la tentative.
fn exiger_acceptee(
    suivi: &Suivi,
    sens: SensPaiement,
    issue: &IssuePaiement,
) -> Result<(), ErreurPosteVirtuel> {
    let p = &suivi.paiement;
    if issue.phase != PhaseTentative::Acceptee || p.sens != sens {
        return Err(metier(format!(
            "{} : {} accepté attendu",
            p.transaction_id,
            sens.code()
        )));
    }
    if issue.montant != p.montant {
        return Err(ErreurPosteVirtuel::MontantDifferent {
            attendu: p.montant,
            recu: issue.montant,
        });
    }
    Ok(())
}

/// Le ticket scellé est exactement celui de la commande figée, réglé par ce paiement. Appelé avant
/// le `COMMIT` : un écart annule toute la transaction.
fn controler_ticket(
    t: &TicketCanonV1,
    c: &CommandeWeb,
    reference: &str,
) -> Result<(), ErreurPosteVirtuel> {
    let lignes = t.lignes.len() == c.lignes.len()
        && t.lignes.iter().zip(&c.lignes).all(|(a, b)| {
            a.code_article == b.code_article
                && a.quantite_milli == b.quantite_milli
                && a.net.ttc == b.total_ttc
        });
    if t.nature != NatureTicket::Vente || !lignes || t.totaux.ttc != c.total_ttc {
        return Err(metier("ticket différent de la commande"));
    }
    match t.reglements.as_slice() {
        [r] if r.moyen == MOYEN
            && r.montant == c.total_ttc
            && r.ref_externe.as_deref() == Some(reference) =>
        {
            Ok(())
        }
        _ => Err(metier("règlement différent du paiement accepté")),
    }
}
