// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Paiement en ligne (F-WEB-04, D-FON-09) : interface du prestataire, prestataire simulé, et
//! conclusion d'un paiement.
//!
//! L'issue d'un paiement est **toujours lue auprès du prestataire** par le serveur. Une
//! notification, même authentifiée, ne fait que désigner la transaction à relire : elle peut être
//! répétée, perdue ou retardée sans conséquence.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aws_lc_rs::hmac;
use axum::http::{HeaderMap, StatusCode};
use tilo_api_types::commandes_table::{LigneDemandeeDto, RefTicketDto};
use tilo_api_types::web::{IssueSimuleeDto, PaiementAOuvrirDto, codes};
use tilo_carte::calcul::MOYEN_EN_LIGNE;
use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Montant};
use tilo_fiscal::jet::RefOperateur;
use tilo_fiscal::paiement::{PhaseTentative, SensPaiement};
use tilo_fiscal::temps::Horodatage;
use tilo_poste_virtuel::{DemandeAnnulation, ErreurPosteVirtuel, IssuePaiement, PaiementInitie};
use tilo_store_pg::administration_web::AnnulationAExecuter;
use tilo_store_pg::suivi_web::{AlerteWeb, NatureAlerte, SuiteAlerte};
use tilo_store_pg::vente_en_ligne::{CommandeWeb, EtatCommandeWeb};
use tilo_store_pg::{DepotPg, ErreurDepot};

use super::{ErreurWeb, SiteServi, VenteEnLigne};

/// Attente maximale d'une réponse du prestataire.
const DELAI_PRESTATAIRE: Duration = Duration::from_secs(10);
/// En-tête de signature des notifications du prestataire simulé.
pub const ENTETE_SIGNATURE: &str = "x-tilo-signature";

/// Réponse asynchrone d'un prestataire.
pub type Futur<'a, T> = Pin<Box<dyn Future<Output = Result<T, ErreurPrestataire>> + Send + 'a>>;

/// Erreurs d'un prestataire.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurPrestataire {
    /// Pas de réponse.
    #[error("prestataire de paiement injoignable : {0}")]
    Injoignable(String),
    /// Réponse sans issue utilisable.
    #[error("réponse du prestataire inexploitable : {0}")]
    Inexploitable(String),
    /// Notification non authentifiée.
    #[error("notification de paiement non authentifiée")]
    Notification,
    /// Prestataire simulé demandé en production.
    #[error("prestataire de paiement simulé refusé en production (D-FON-09)")]
    SimuleEnProduction,
}

/// Paiement à ouvrir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandePaiement {
    /// Identifiant de transaction : clé d'idempotence, une seconde ouverture rend la même page.
    pub transaction_id: String,
    /// Montant (centimes).
    pub montant: i64,
    /// Libellé montré au client.
    pub libelle: String,
}

/// Phase d'une transaction chez le prestataire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhasePrestataire {
    /// Pas encore d'issue.
    EnCours,
    /// Acceptée.
    Acceptee,
    /// Refusée.
    Refusee,
    /// Annulée par le client.
    Annulee,
    /// Page expirée ou abandonnée.
    Expiree,
}

/// État d'une transaction ou d'un remboursement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EtatPaiement {
    /// Phase.
    pub phase: PhasePrestataire,
    /// Montant réellement débité ou remboursé (centimes).
    pub montant: i64,
    /// Numéro d'autorisation, s'il est accepté.
    pub autorisation: Option<String>,
    /// Code réponse.
    pub code_reponse: Option<String>,
}

/// Prestataire de paiement. Une intégration réelle parle à l'API HTTP publique du prestataire,
/// sans SDK (D-FON-09), et ne reçoit jamais de numéro de carte (TECH-PAI-01).
pub trait PrestatairePaiement: Send + Sync {
    /// Code recopié dans chaque tentative scellée.
    fn code(&self) -> &str;
    /// Protocole recopié dans chaque tentative scellée.
    fn protocole(&self) -> &str;
    /// Aucun débit réel.
    fn mode_test(&self) -> bool;
    /// Ouvre la page de paiement et rend son adresse ; idempotent par transaction.
    fn ouvrir<'a>(&'a self, demande: &'a DemandePaiement) -> Futur<'a, String>;
    /// État courant d'une transaction.
    fn etat<'a>(&'a self, transaction_id: &'a str) -> Futur<'a, EtatPaiement>;
    /// Rembourse `montant` sur la transaction `debit` ; idempotent par `cle`.
    fn rembourser<'a>(
        &'a self,
        debit: &'a str,
        cle: &'a str,
        montant: i64,
    ) -> Futur<'a, EtatPaiement>;
    /// Authentifie une notification et rend la transaction qu'elle désigne.
    fn verifier_notification(
        &self,
        entetes: &HeaderMap,
        corps: &[u8],
    ) -> Result<String, ErreurPrestataire>;
}

/// Attend une réponse du prestataire, dans un délai borné.
async fn attendre<T>(f: Futur<'_, T>) -> Result<T, ErreurPrestataire> {
    tokio::time::timeout(DELAI_PRESTATAIRE, f)
        .await
        .unwrap_or_else(|_| {
            Err(ErreurPrestataire::Injoignable(
                "aucune réponse en 10 secondes".to_owned(),
            ))
        })
}

#[derive(Debug, Default)]
struct Simulation {
    transactions: BTreeMap<String, EtatPaiement>,
    remboursements: BTreeMap<String, i64>,
    en_panne: bool,
    refuse_remboursements: bool,
}

/// Prestataire **simulé** : développement et démonstration, refusé en production. Son état est en
/// mémoire ; après un redémarrage, les transactions ouvertes restent sans issue.
pub struct PrestataireSimule {
    cle: hmac::Key,
    etat: Mutex<Simulation>,
}

impl PrestataireSimule {
    /// Prestataire simulé ; `secret` authentifie ses notifications.
    pub fn nouveau(secret: &[u8], production: bool) -> Result<Self, ErreurPrestataire> {
        if production {
            return Err(ErreurPrestataire::SimuleEnProduction);
        }
        Ok(PrestataireSimule {
            cle: hmac::Key::new(hmac::HMAC_SHA512, secret),
            etat: Mutex::new(Simulation::default()),
        })
    }

    fn verrou(&self) -> MutexGuard<'_, Simulation> {
        self.etat.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn disponible(&self) -> Result<MutexGuard<'_, Simulation>, ErreurPrestataire> {
        let s = self.verrou();
        if s.en_panne {
            return Err(ErreurPrestataire::Injoignable("panne simulée".to_owned()));
        }
        Ok(s)
    }

    /// Coupe ou rétablit le prestataire.
    pub fn panne(&self, en_panne: bool) {
        self.verrou().en_panne = en_panne;
    }

    /// Refuse, ou accepte de nouveau, les remboursements.
    pub fn refuser_remboursements(&self, refuse: bool) {
        self.verrou().refuse_remboursements = refuse;
    }

    /// Décision du client sur la page de paiement ; `montant` : autre montant débité. `false` :
    /// transaction inconnue ou déjà décidée.
    pub fn decider(
        &self,
        transaction_id: &str,
        issue: IssueSimuleeDto,
        montant: Option<i64>,
    ) -> bool {
        let mut s = self.verrou();
        let Some(t) = s
            .transactions
            .get_mut(transaction_id)
            .filter(|t| t.phase == PhasePrestataire::EnCours)
        else {
            return false;
        };
        t.phase = match issue {
            IssueSimuleeDto::Accepter => PhasePrestataire::Acceptee,
            IssueSimuleeDto::Refuser => PhasePrestataire::Refusee,
            IssueSimuleeDto::Abandonner => PhasePrestataire::Expiree,
        };
        t.montant = montant.unwrap_or(t.montant);
        t.autorisation = (issue == IssueSimuleeDto::Accepter).then(|| "SIMULE".to_owned());
        true
    }

    /// Remboursements effectués : clé d'idempotence et montant.
    #[must_use]
    pub fn remboursements(&self) -> Vec<(String, i64)> {
        self.verrou()
            .remboursements
            .iter()
            .map(|(c, m)| (c.clone(), *m))
            .collect()
    }

    /// Signature d'une notification (HMAC-SHA-512, hexadécimal).
    #[must_use]
    pub fn signer(&self, corps: &[u8]) -> String {
        tilo_fiscal::hachage::en_hex(hmac::sign(&self.cle, corps).as_ref())
    }
}

fn octets_hex(texte: &str) -> Option<Vec<u8>> {
    if !texte.len().is_multiple_of(2) || !texte.is_ascii() {
        return None;
    }
    (0..texte.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(texte.get(i..i.checked_add(2)?)?, 16).ok())
        .collect()
}

impl PrestatairePaiement for PrestataireSimule {
    fn code(&self) -> &str {
        "SIMULE"
    }

    fn protocole(&self) -> &str {
        "SIMULE"
    }

    fn mode_test(&self) -> bool {
        true
    }

    fn ouvrir<'a>(&'a self, demande: &'a DemandePaiement) -> Futur<'a, String> {
        Box::pin(async move {
            self.disponible()?
                .transactions
                .entry(demande.transaction_id.clone())
                .or_insert(EtatPaiement {
                    phase: PhasePrestataire::EnCours,
                    montant: demande.montant,
                    autorisation: None,
                    code_reponse: None,
                });
            Ok(format!("simule:{}", demande.transaction_id))
        })
    }

    fn etat<'a>(&'a self, transaction_id: &'a str) -> Futur<'a, EtatPaiement> {
        Box::pin(async move {
            self.disponible()?
                .transactions
                .get(transaction_id)
                .cloned()
                .ok_or_else(|| {
                    ErreurPrestataire::Inexploitable(format!(
                        "transaction {transaction_id} inconnue"
                    ))
                })
        })
    }

    fn rembourser<'a>(
        &'a self,
        debit: &'a str,
        cle: &'a str,
        montant: i64,
    ) -> Futur<'a, EtatPaiement> {
        Box::pin(async move {
            let mut s = self.disponible()?;
            let paye = s
                .transactions
                .get(debit)
                .is_some_and(|t| t.phase == PhasePrestataire::Acceptee && montant <= t.montant);
            if !paye {
                return Err(ErreurPrestataire::Inexploitable(format!(
                    "transaction {debit} non remboursable"
                )));
            }
            if s.refuse_remboursements && !s.remboursements.contains_key(cle) {
                return Ok(EtatPaiement {
                    phase: PhasePrestataire::Refusee,
                    montant,
                    autorisation: None,
                    code_reponse: None,
                });
            }
            let rembourse = *s.remboursements.entry(cle.to_owned()).or_insert(montant);
            Ok(EtatPaiement {
                phase: PhasePrestataire::Acceptee,
                montant: rembourse,
                autorisation: Some("SIMULE".to_owned()),
                code_reponse: None,
            })
        })
    }

    /// Corps : l'identifiant de transaction, signé par [`ENTETE_SIGNATURE`].
    fn verifier_notification(
        &self,
        entetes: &HeaderMap,
        corps: &[u8],
    ) -> Result<String, ErreurPrestataire> {
        let signature = entetes
            .get(ENTETE_SIGNATURE)
            .and_then(|v| v.to_str().ok())
            .and_then(octets_hex)
            .ok_or(ErreurPrestataire::Notification)?;
        hmac::verify(&self.cle, corps, &signature).map_err(|_| ErreurPrestataire::Notification)?;
        String::from_utf8(corps.to_vec()).map_err(|_| ErreurPrestataire::Notification)
    }
}

/// Ce qu'une lecture du prestataire a permis de conclure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conclusion {
    /// Vente scellée, ou déjà scellée par ce paiement.
    Vendue(RefTicketDto),
    /// Pas encore d'issue.
    SansIssue,
    /// Issue sans vente scellée.
    Echec,
    /// Rien à vendre : alerte levée, remboursement à demander.
    Alerte,
}

/// Issue à sceller ; `None` tant que la transaction est en cours. Le numéro d'autorisation est
/// recopié dans le ticket : réduit à des caractères sans ambiguïté.
fn issue(p: &PaiementInitie, e: &EtatPaiement) -> Result<Option<IssuePaiement>, ErreurPrestataire> {
    let (phase, motif) = match e.phase {
        PhasePrestataire::EnCours => return Ok(None),
        PhasePrestataire::Acceptee => (PhaseTentative::Acceptee, None),
        PhasePrestataire::Refusee => (PhaseTentative::Refusee, None),
        PhasePrestataire::Annulee => (PhaseTentative::Annulee, None),
        PhasePrestataire::Expiree => (
            PhaseTentative::Abandonnee,
            Some("Page de paiement expirée ou abandonnée".to_owned()),
        ),
    };
    let simple = |t: &String| -> String {
        t.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(32)
            .collect()
    };
    let autorisation = e
        .autorisation
        .as_ref()
        .map(simple)
        .filter(|a| !a.is_empty());
    if phase == PhaseTentative::Acceptee && autorisation.is_none() {
        return Err(ErreurPrestataire::Inexploitable(
            "paiement accepté sans numéro d'autorisation".to_owned(),
        ));
    }
    Ok(Some(IssuePaiement {
        transaction_id: p.transaction_id.clone(),
        phase,
        montant: e.montant,
        autorisation: autorisation.filter(|_| phase == PhaseTentative::Acceptee),
        code_reponse: e
            .code_reponse
            .as_ref()
            .map(simple)
            .filter(|c| !c.is_empty()),
        motif,
        carte: None,
    }))
}

/// Paiements ouverts au plus pour une commande.
const PAIEMENTS_MAX: i64 = 5;

/// Panne passagère : la passe suivante, ou le prochain essai, a toutes les chances d'aboutir.
pub(super) fn passagere(e: &ErreurWeb) -> bool {
    matches!(
        e,
        ErreurWeb::Prestataire(ErreurPrestataire::Injoignable(_))
            | ErreurWeb::Depot(ErreurDepot::Sql(_) | ErreurDepot::VerrouOccupe)
            | ErreurWeb::Vente(
                ErreurPosteVirtuel::Depot(ErreurDepot::Sql(_) | ErreurDepot::VerrouOccupe)
                    | ErreurPosteVirtuel::ClotureDifferee { .. }
            )
    )
}

impl SiteServi {
    /// Paiement à présenter au client d'une commande : celui déjà ouvert s'il n'a pas d'issue,
    /// sinon un nouveau, dans la limite de [`PAIEMENTS_MAX`]. L'issue du précédent est relue
    /// d'abord : jamais deux paiements ouverts à la fois.
    pub(super) async fn reprendre_ou_ouvrir(
        &self,
        depot: &DepotPg,
        v: &VenteEnLigne,
        c: &CommandeWeb,
        maintenant: Horodatage,
    ) -> Result<PaiementAOuvrirDto, ErreurWeb> {
        let impossible = |motif: &str| {
            ErreurWeb::refus(
                StatusCode::CONFLICT,
                codes::PAIEMENT_REFUSE,
                motif.to_owned(),
            )
        };
        if c.etat != EtatCommandeWeb::EnPaiement {
            return Err(impossible("aucun paiement attendu pour cette commande"));
        }
        let en_cours = v
            .poste
            .paiements_en_attente()
            .await?
            .into_iter()
            .find(|p| p.commande_id == c.commande_id);
        let reprise = match &en_cours {
            None => false,
            Some(p) => match self.conclure(depot, v, p, maintenant).await {
                Ok(Conclusion::Vendue(_)) => return Err(impossible("commande déjà payée")),
                Ok(Conclusion::Alerte) => {
                    return Err(impossible(
                        "paiement à vérifier : contacter l'établissement",
                    ));
                }
                Ok(Conclusion::Echec) => false,
                // Page jamais ouverte chez le prestataire : la même transaction est reprise.
                Ok(Conclusion::SansIssue)
                | Err(ErreurWeb::Prestataire(ErreurPrestataire::Inexploitable(_))) => true,
                Err(e) => return Err(e),
            },
        };
        if !reprise && depot.nombre_paiements_web(&c.commande_id).await? >= PAIEMENTS_MAX {
            return Err(impossible("trop de tentatives de paiement"));
        }
        let (p, url) = self.ouvrir_paiement(v, c, maintenant).await?;
        Ok(PaiementAOuvrirDto {
            transaction_id: p.transaction_id,
            url,
        })
    }

    /// Scelle la tentative d'une commande, puis ouvre la page du prestataire.
    async fn ouvrir_paiement(
        &self,
        v: &VenteEnLigne,
        c: &CommandeWeb,
        maintenant: Horodatage,
    ) -> Result<(PaiementInitie, String), ErreurWeb> {
        let p = v.poste.initier_paiement(&c.commande_id, maintenant).await?;
        let url = attendre(v.prestataire.ouvrir(&DemandePaiement {
            transaction_id: p.transaction_id.clone(),
            montant: p.montant,
            libelle: format!("Commande n° {}", c.numero),
        }))
        .await?;
        Ok((p, url))
    }

    /// Lit l'état d'un paiement chez le prestataire et en tire les conséquences : vente scellée,
    /// échec scellé, ou alerte.
    pub(super) async fn conclure(
        &self,
        depot: &DepotPg,
        v: &VenteEnLigne,
        p: &PaiementInitie,
        maintenant: Horodatage,
    ) -> Result<Conclusion, ErreurWeb> {
        let etat = attendre(v.prestataire.etat(&p.transaction_id)).await?;
        let Some(issue) = issue(p, &etat)? else {
            return Ok(Conclusion::SansIssue);
        };
        if issue.phase != PhaseTentative::Acceptee {
            v.poste
                .sceller_echec_paiement(&p.commande_id, &issue, maintenant)
                .await?;
            return Ok(Conclusion::Echec);
        }
        let c = depot
            .commande_web(&self.site, &p.commande_id)
            .await?
            .ok_or_else(|| ErreurPosteVirtuel::CommandeInconnue(p.commande_id.clone()))?;
        if issue.montant != p.montant {
            depot
                .lever_alerte_web(
                    NatureAlerte::MontantDifferent,
                    &c,
                    &p.transaction_id,
                    issue.montant,
                    maintenant,
                )
                .await?;
            return Ok(Conclusion::Alerte);
        }
        if c.etat == EtatCommandeWeb::Expiree {
            // Place déjà rendue : la vente est honorée, le créneau peut être en surcharge.
            depot
                .lever_alerte_web(
                    NatureAlerte::PaiementApresExpiration,
                    &c,
                    &p.transaction_id,
                    issue.montant,
                    maintenant,
                )
                .await?;
        }
        let vendue = self.vendre(depot, v, &c, p, &issue, maintenant).await;
        if let Err(e) = &vendue
            && !passagere(e)
        {
            // Client débité sans ticket : l'exploitant doit intervenir. La vente est retentée à
            // chaque passe.
            tracing::error!(site = %self.site, transaction = %p.transaction_id, erreur = %e,
                "paiement accepté, vente impossible à sceller");
            depot
                .lever_alerte_web(
                    NatureAlerte::PaiementSansIssue,
                    &c,
                    &p.transaction_id,
                    issue.montant,
                    maintenant,
                )
                .await?;
        }
        vendue
    }

    /// Scelle la vente d'une commande dont le paiement est accepté.
    async fn vendre(
        &self,
        depot: &DepotPg,
        v: &VenteEnLigne,
        c: &CommandeWeb,
        p: &PaiementInitie,
        issue: &IssuePaiement,
        maintenant: Horodatage,
    ) -> Result<Conclusion, ErreurWeb> {
        let catalogue = self.catalogue_du_jeu(depot, &c.jeu_hash).await?;
        let demandes: Vec<LigneDemandeeDto> = c
            .lignes
            .iter()
            .map(|l| LigneDemandeeDto {
                code_article: l.code_article.clone(),
                quantite_milli: l.quantite_milli,
            })
            .collect();
        let reglement = ReglementSaisi {
            moyen: Code::nouveau(MOYEN_EN_LIGNE).map_err(ErreurWeb::interne)?,
            montant: Montant::depuis_centimes(c.total_ttc).map_err(ErreurWeb::interne)?,
            ref_externe: Some(
                p.reference_reglement(issue.autorisation.as_deref().unwrap_or_default()),
            ),
        };
        let ticket = catalogue.ticket(
            &demandes,
            &[reglement],
            tilo_carte::InstantVente {
                ms_unix: c.recue_le.ms_unix(),
                tz_min: c.tz_min,
            },
        )?;
        match v
            .poste
            .sceller_vente_payee(&c.commande_id, &ticket, issue, maintenant)
            .await
        {
            Ok(t) => Ok(Conclusion::Vendue(t)),
            Err(ErreurPosteVirtuel::PaiementEnDouble { transaction_id, .. }) => {
                depot
                    .lever_alerte_web(
                        NatureAlerte::PaiementEnDouble,
                        c,
                        &transaction_id,
                        issue.montant,
                        maintenant,
                    )
                    .await?;
                Ok(Conclusion::Alerte)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Demande le remboursement d'une alerte, avec toujours la même clé d'idempotence. Un second
    /// paiement accepté est scellé, son remboursement l'est donc aussi ; un paiement d'un autre
    /// montant n'a rien de scellé, son remboursement non plus.
    pub(super) async fn rembourser_alerte(
        &self,
        depot: &DepotPg,
        v: &VenteEnLigne,
        a: &AlerteWeb,
        maintenant: Horodatage,
    ) -> Result<(), ErreurWeb> {
        let acteur = format!("SITE:{}", self.site);
        let cle = format!("{}-R1", a.reference);
        let scelle = if a.nature == NatureAlerte::PaiementEnDouble {
            // Une demande déjà scellée est reprise, même sans issue connue : jamais une seconde.
            Some(match v.poste.paiement(&cle).await? {
                Some(p) => p,
                None => {
                    let auteur = RefOperateur {
                        id: v.source.as_str().to_owned(),
                        nom_affiche: "Remboursement automatique".to_owned(),
                    };
                    v.poste
                        .initier_remboursement(&a.commande_id, &a.reference, &auteur, maintenant)
                        .await?
                }
            })
        } else {
            None
        };
        depot
            .suivre_alerte_web(
                a.alerte_id,
                SuiteAlerte::RemboursementDemande,
                &acteur,
                None,
                maintenant,
            )
            .await?;
        let etat = attendre(v.prestataire.rembourser(&a.reference, &cle, a.montant_recu)).await?;
        let suite = match etat.phase {
            PhasePrestataire::EnCours => return Ok(()),
            PhasePrestataire::Acceptee if etat.montant == a.montant_recu => SuiteAlerte::Remboursee,
            _ => SuiteAlerte::RemboursementRefuse,
        };
        if let Some(p) = scelle
            && let Some(issue) = issue(&p, &etat)?
        {
            debug_assert_eq!(p.sens, SensPaiement::Remboursement);
            if issue.phase == PhaseTentative::Acceptee && issue.montant == p.montant {
                v.poste
                    .sceller_remboursement(&p.commande_id, &issue, maintenant)
                    .await?;
            } else if issue.phase != PhaseTentative::Acceptee {
                v.poste
                    .sceller_echec_paiement(&p.commande_id, &issue, maintenant)
                    .await?;
            }
        }
        depot
            .suivre_alerte_web(a.alerte_id, suite, &acteur, None, maintenant)
            .await?;
        Ok(())
    }

    /// Exécute une demande d'annulation : remboursement demandé, toujours avec la même clé
    /// d'idempotence, puis ticket d'annulation scellé au nom de l'auteur de la demande
    /// (LEG-INALT-02). Refus du prestataire : il est scellé et la vente reste. Une coupure à
    /// n'importe quelle étape est reprise à la passe suivante.
    pub(super) async fn executer_annulation(
        &self,
        v: &VenteEnLigne,
        a: &AnnulationAExecuter,
        maintenant: Horodatage,
    ) -> Result<(), ErreurWeb> {
        let [debit] = a.debits.as_slice() else {
            // Un second paiement vient d'être accepté : son alerte désignera celui de la vente.
            tracing::info!(site = %self.site, commande = %a.commande_id, "annulation reportée");
            return Ok(());
        };
        let cle = format!("{debit}-R{}", a.rang);
        let p = match v.poste.paiement(&cle).await? {
            Some(p) => p,
            None => {
                v.poste
                    .initier_remboursement(&a.commande_id, debit, &a.auteur, maintenant)
                    .await?
            }
        };
        if p.transaction_id != cle {
            return Err(ErreurWeb::interne(format!(
                "remboursement {} scellé, {cle} attendu",
                p.transaction_id
            )));
        }
        let etat = attendre(v.prestataire.rembourser(debit, &cle, p.montant)).await?;
        let Some(issue) = issue(&p, &etat)? else {
            return Ok(());
        };
        if issue.phase == PhaseTentative::Acceptee {
            let demande = DemandeAnnulation {
                motif_code: a.demande.motif_code.clone(),
                motif: a.demande.motif.clone(),
                auteur: a.auteur.clone(),
            };
            v.poste
                .annuler_vente(&a.commande_id, &issue, &demande, maintenant)
                .await?;
        } else {
            tracing::warn!(site = %self.site, commande = %a.commande_id, remboursement = %cle,
                "remboursement refusé : la vente n'est pas annulée");
            v.poste
                .sceller_echec_paiement(&a.commande_id, &issue, maintenant)
                .await?;
        }
        Ok(())
    }
}
