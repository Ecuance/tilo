// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Commandes à table** reçues des bornes (F-RES-12, ADR 0005) : file de l'établissement lue par
//! la synchronisation (`tilo-sync`, mTLS), reprise d'une commande dans le panier, puis
//! encaissement **normal** par le poste (ticket chaîné et doublement signé).
//!
//! Une commande à table n'est pas fiscale (TECH-RES-01) : la reprise ne fait que **rejouer** ses
//! lignes par le catalogue du poste (prix et taux résolus à l'instant par `tilo-domain`, jamais
//! repris de la borne) ; le ticket validé est ensuite **cité** dans la commande (état
//! `ENCAISSEE`, référence `{source_id, seq, numero, hash}`, TECH-RES-02). Les changements
//! d'état sont mis en file et envoyés au cycle de synchronisation suivant : la vente n'attend
//! jamais le réseau. Reprise interdite en mode formation (CLAUDE.md règle 4).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::{
    ChangementEtatDto, CommandeTableDto, EtatCommandeTable, FileCommandesTableDto, RefTicketDto,
};
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::domaine::Mode;
use tilo_sync::ClientSync;

use super::{Coeur, PosteNoyau};
use crate::chaine::EntreeTicket;
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{
    VueCommandeTable, VueCommandesTable, VueDemandeTable, VueLigneCommandeTable, VuePanier,
    VueTicket,
};
use crate::operations as op;
use crate::sync::{message_operateur, operation_refusee};

/// Opération à transmettre au serveur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum OperationTable {
    Etat {
        commande_id: String,
        changement: ChangementEtatDto,
    },
    DemandeTraitee {
        demande_id: i64,
    },
}

/// Partie persistante de l'état (`commandes-table-<source>.json`, non fiscal) : sans elle, une
/// coupure ferait oublier qu'une commande est reprise ou encaissée, et elle pourrait l'être une
/// seconde fois.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Suivi {
    /// Commandes reprises et non soldées : identifiant du panier → commande à table. Le lien suit
    /// le panier mis en attente.
    reprises: BTreeMap<String, String>,
    /// Opérations en attente d'envoi.
    a_envoyer: VecDeque<OperationTable>,
    /// Refus du serveur à montrer à l'opérateur, jusqu'à ce qu'il les masque.
    #[serde(default)]
    avis: Vec<String>,
}

/// Avis conservés au plus (les plus récents).
const AVIS_MAX: usize = 20;

/// État local des commandes à table (non fiscal).
#[derive(Debug)]
pub(crate) struct EtatTables {
    chemin: PathBuf,
    source: String,
    suivi: Suivi,
    /// Dernière file reçue.
    file: FileCommandesTableDto,
    /// Dernière lecture réussie (RFC 3339).
    lue_le: Option<String>,
    /// Dernière erreur de synchronisation.
    pub(super) erreur: Option<String>,
}

impl EtatTables {
    /// Relit l'état persistant de la source réelle ; un fichier illisible est mis de côté.
    pub(super) fn ouvrir(repertoire: &Path, source: &str) -> Self {
        let chemin = repertoire.join(format!("commandes-table-{source}.json"));
        let suivi = match std::fs::read(&chemin) {
            Err(_) => Suivi::default(),
            Ok(o) => serde_json::from_slice(&o).unwrap_or_else(|e| {
                tracing::warn!(erreur = %e, "suivi des commandes à table illisible, mis de côté");
                let _ = std::fs::rename(&chemin, chemin.with_extension("json.illisible"));
                Suivi::default()
            }),
        };
        EtatTables {
            chemin,
            source: source.to_owned(),
            suivi,
            file: FileCommandesTableDto::default(),
            lue_le: None,
            erreur: None,
        }
    }

    fn enregistrer(&self) -> Result<(), ErreurNoyau> {
        serde_json::to_vec_pretty(&self.suivi)
            .map_err(std::io::Error::other)
            .and_then(|o| tilo_store_local::ecrire_durable(&self.chemin, &o))
            .map_err(|e| ErreurNoyau::Donnee(format!("commandes à table non enregistrées : {e}")))
    }

    /// Enregistre sans faire échouer l'opération déjà faite : au démarrage, la chaîne permet de
    /// retrouver une commande encaissée.
    fn enregistrer_ou_signaler(&self) {
        if let Err(e) = self.enregistrer() {
            tracing::error!(erreur = %e, "suivi des commandes à table");
        }
    }

    /// Applique à la file affichée une opération pas encore reçue par le serveur.
    fn appliquer(&mut self, op: &OperationTable) {
        match op {
            OperationTable::Etat {
                commande_id,
                changement,
            } => {
                if changement.etat.est_final() {
                    self.file
                        .commandes
                        .retain(|c| c.commande_id != *commande_id);
                } else if let Some(c) = self
                    .file
                    .commandes
                    .iter_mut()
                    .find(|c| c.commande_id == *commande_id)
                {
                    match changement.etat {
                        // La prise ne fait pas reculer la préparation (comme au serveur).
                        EtatCommandeTable::PriseEnCharge => {
                            c.etat = c.etat.max(EtatCommandeTable::PriseEnCharge);
                            c.prise_par = Some(self.source.clone());
                        }
                        EtatCommandeTable::Recue => {
                            c.prise_par = None;
                            if c.etat == EtatCommandeTable::PriseEnCharge {
                                c.etat = EtatCommandeTable::Recue;
                            }
                        }
                        autre => c.etat = autre,
                    }
                }
            }
            OperationTable::DemandeTraitee { demande_id } => {
                self.file.demandes.retain(|d| d.demande_id != *demande_id);
            }
        }
    }

    /// Retient une opération à transmettre (à enregistrer ensuite).
    fn mettre_en_file(&mut self, op: OperationTable) {
        self.appliquer(&op);
        self.suivi.a_envoyer.push_back(op);
    }

    fn changer_etat(&mut self, commande_id: &str, etat: EtatCommandeTable) {
        self.mettre_en_file(OperationTable::Etat {
            commande_id: commande_id.to_owned(),
            changement: ChangementEtatDto { etat, ticket: None },
        });
    }

    /// Le serveur a confirmé que ce poste tient la commande.
    fn prise_confirmee(&self, commande_id: &str) -> bool {
        let en_attente = self.suivi.a_envoyer.iter().any(|o| {
            matches!(o, OperationTable::Etat { commande_id: c, changement }
                if c == commande_id && changement.etat == EtatCommandeTable::PriseEnCharge)
        });
        !en_attente
            && self.file.commandes.iter().any(|c| {
                c.commande_id == commande_id && c.prise_par.as_deref() == Some(&self.source)
            })
    }

    /// Retient un refus du serveur pour l'opérateur (à enregistrer ensuite).
    fn avertir_refus(&mut self, op: &OperationTable, message: &str) {
        let avis = match op {
            // Libération d'une commande que ce poste ne tient pas : rien à faire.
            OperationTable::Etat { changement, .. }
                if changement.etat == EtatCommandeTable::Recue =>
            {
                return;
            }
            OperationTable::Etat {
                changement:
                    ChangementEtatDto {
                        ticket: Some(t), ..
                    },
                ..
            } => format!(
                "Ticket {} : le serveur refuse de le rattacher à sa commande à table ({message}). \
                 La commande a pu être encaissée deux fois : prévenir un responsable, qui \
                 vérifie et, s'il y a lieu, annule l'un des deux tickets.",
                t.numero
            ),
            _ => message.to_owned(),
        };
        self.suivi.avis.retain(|a| *a != avis);
        self.suivi.avis.push(avis);
        let trop = self.suivi.avis.len().saturating_sub(AVIS_MAX);
        self.suivi.avis.drain(..trop);
    }

    /// Plan de salle reçu avec la dernière file (F-RES-01).
    pub(super) fn plan_salle(&self) -> Option<&tilo_api_types::restauration::PlanSalleVersionDto> {
        self.file.plan_salle.as_ref()
    }
}

fn vue_commande(c: &CommandeTableDto) -> VueCommandeTable {
    VueCommandeTable {
        commande_id: c.commande_id.clone(),
        numero: c.numero,
        table: c.table.clone(),
        etat: c.etat.code().to_owned(),
        recue_le: c.recue_le.clone(),
        total_ttc: c.total_ttc,
        prise_par: c.prise_par.clone(),
        lignes: c
            .lignes
            .iter()
            .map(|l| VueLigneCommandeTable {
                code_article: l.code_article.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: l.quantite_milli,
                total_ttc: l.total_ttc,
            })
            .collect(),
    }
}

pub(super) fn reference_ticket(t: &EntreeTicket) -> RefTicketDto {
    let r = tilo_fiscal::ticket::RefDocument::depuis_enregistrement(&t.enr);
    RefTicketDto {
        source_id: r.source_id.as_str().to_owned(),
        seq: r.seq.get(),
        numero: r.numero,
        hash: r.hash.en_hex(),
    }
}

/// Établissement d'une source `P-<etab>-<poste>`.
pub(super) fn etablissement(source: &str) -> Result<String, ErreurNoyau> {
    source
        .split('-')
        .nth(1)
        .map(str::to_owned)
        .ok_or_else(|| ErreurNoyau::Configuration(format!("source {source} sans établissement")))
}

impl Coeur {
    fn vue_commandes_table(&self) -> VueCommandesTable {
        let t = &self.tables;
        let reprise = self
            .panier
            .as_ref()
            .and_then(|p| t.suivi.reprises.get(&p.commande).cloned());
        VueCommandesTable {
            commandes: t.file.commandes.iter().map(vue_commande).collect(),
            demandes: t
                .file
                .demandes
                .iter()
                .map(|d| VueDemandeTable {
                    demande_id: d.demande_id,
                    table: d.table.clone(),
                    nature: d.nature.code().to_owned(),
                    emise_le: d.emise_le.clone(),
                })
                .collect(),
            en_attente_envoi: u32::try_from(t.suivi.a_envoyer.len()).unwrap_or(u32::MAX),
            lue_le: t.lue_le.clone(),
            erreur: t.erreur.clone(),
            avis: t.suivi.avis.clone(),
            reprise_non_confirmee: reprise.as_ref().is_some_and(|c| !t.prise_confirmee(c)),
            reprise,
        }
    }

    fn commande_connue(&self, commande_id: &str) -> Result<CommandeTableDto, ErreurNoyau> {
        self.tables
            .file
            .commandes
            .iter()
            .find(|c| c.commande_id == commande_id)
            .cloned()
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("commande à table {commande_id}")))
    }

    fn reprendre_commande_table(&mut self, commande_id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_operateur()?;
        if self.mode != Mode::Reel {
            return Err(ErreurNoyau::Interdit(
                "une commande à table réelle ne s'encaisse pas en mode formation".to_owned(),
            ));
        }
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        if self
            .panier
            .as_ref()
            .is_some_and(|p| !p.panier.lignes().is_empty())
        {
            return Err(ErreurNoyau::Interdit(
                "panier en cours : le valider, le mettre en attente ou l'abandonner avant de \
                 reprendre une commande à table"
                    .to_owned(),
            ));
        }
        self.sans_table_active()?;
        if self
            .tables
            .suivi
            .reprises
            .values()
            .any(|c| c == commande_id)
        {
            return Err(ErreurNoyau::Interdit(
                "commande à table déjà reprise dans un panier en attente : reprendre ce panier"
                    .to_owned(),
            ));
        }
        if self.reel.encaisse(&op::lien_commande_table(commande_id))? {
            return Err(ErreurNoyau::Interdit(
                "commande à table déjà encaissée sur ce poste".to_owned(),
            ));
        }
        let commande = self.commande_connue(commande_id)?;
        if commande.etat.est_final() {
            return Err(ErreurNoyau::Interdit(format!(
                "commande à table n° {} déjà close",
                commande.numero
            )));
        }
        // Un seul poste encaisse une commande (F-RES-12). Hors ligne, la prise par un autre poste
        // peut être inconnue ici : la reprise est admise, avec un avertissement
        // (`reprise_non_confirmee`) jusqu'à l'accord du serveur.
        if let Some(autre) = commande
            .prise_par
            .as_ref()
            .filter(|p| **p != self.tables.source)
        {
            return Err(ErreurNoyau::Interdit(format!(
                "commande à table n° {} déjà prise par le poste {autre} : l'y encaisser ou l'y \
                 abandonner ; si ce poste est hors service, annuler la commande ici et la \
                 ressaisir",
                commande.numero
            )));
        }
        self.abandonner_panier_vide();
        // Toutes les lignes doivent être vendables avant d'en ajouter une seule (aucun panier
        // partiel) : résolution par le catalogue du poste, à l'instant.
        let inst = self.maintenant()?;
        let mut resolues = Vec::with_capacity(commande.lignes.len());
        for l in &commande.lignes {
            let q = Quantite::depuis_milliemes(l.quantite_milli).map_err(metier)?;
            resolues.push(self.services.catalogue.resoudre_regime(
                &l.code_article,
                q,
                &inst,
                self.regime_ticket,
            )?);
        }
        let id_panier = self.panier_mut()?.commande.clone();
        // Lien durable avant la première ligne : jamais de panier de commande sans son lien.
        self.tables
            .suivi
            .reprises
            .insert(id_panier.clone(), commande_id.to_owned());
        if let Err(e) = self.tables.enregistrer() {
            self.tables.suivi.reprises.remove(&id_panier);
            return Err(e);
        }
        let pc = self.panier_mut()?;
        for r in resolues {
            pc.panier.ajouter(r).map_err(metier)?;
        }
        // Toujours demandée, même si la commande est déjà en préparation ou servie : c'est elle qui
        // écarte les autres postes.
        self.tables
            .changer_etat(commande_id, EtatCommandeTable::PriseEnCharge);
        self.tables.enregistrer_ou_signaler();
        tracing::info!(commande = commande.numero, table = %commande.table,
            "commande à table reprise dans le panier");
        self.vue_panier()
    }

    /// Lien à écrire avec le ticket si le panier vient d'une commande à table.
    pub(super) fn lien_commande_table(&self, id_panier: &str) -> Option<String> {
        (self.mode == Mode::Reel)
            .then(|| self.tables.suivi.reprises.get(id_panier))
            .flatten()
            .map(|c| op::lien_commande_table(c))
    }

    /// Après la validation d'un panier : la commande à table, ou du site, qu'il reprenait est
    /// encaissée avec la référence du ticket scellé (TECH-RES-02).
    pub(super) fn apres_validation_table(&mut self, id_panier: &str, vue: &VueTicket) {
        let ticket = RefTicketDto {
            source_id: vue.source_id.clone(),
            seq: vue.seq,
            numero: vue.numero.clone(),
            hash: vue.hash.clone(),
        };
        self.solder_retrait(id_panier, &ticket);
        self.solder_commande_table(id_panier, ticket);
    }

    fn solder_commande_table(&mut self, id_panier: &str, ticket: RefTicketDto) {
        let Some(commande_id) = self.tables.suivi.reprises.remove(id_panier) else {
            return;
        };
        self.tables.mettre_en_file(OperationTable::Etat {
            commande_id,
            changement: ChangementEtatDto {
                etat: EtatCommandeTable::Encaissee,
                ticket: Some(ticket),
            },
        });
        // Retrait du lien et mise en file dans la même écriture : une coupure avant elle laisse le
        // lien, et le démarrage reconstitue l'envoi.
        self.tables.enregistrer_ou_signaler();
    }

    /// Abandon du panier : la commande est rendue, reprenable par tout poste.
    pub(super) fn apres_abandon_table(&mut self, id_panier: &str) {
        self.apres_abandon_retrait(id_panier);
        if let Some(commande) = self.tables.suivi.reprises.remove(id_panier) {
            self.tables
                .changer_etat(&commande, EtatCommandeTable::Recue);
            self.tables.enregistrer_ou_signaler();
        }
    }

    /// Au démarrage : une commande dont le panier a été encaissé est marquée `ENCAISSEE` ; le
    /// lien d'un panier perdu par la coupure est levé (la commande redevient reprenable).
    pub(super) fn reconcilier_commandes_table(&mut self) -> Result<(), ErreurNoyau> {
        for id_panier in self
            .tables
            .suivi
            .reprises
            .keys()
            .cloned()
            .collect::<Vec<_>>()
        {
            let ticket = self
                .reel
                .ticket_encaisse(&op::lien_panier(&id_panier))?
                .map(reference_ticket);
            if let Some(t) = ticket {
                self.solder_commande_table(&id_panier, t);
            } else if !self.attente_reel.paniers.iter().any(|p| p.id == id_panier) {
                self.apres_abandon_table(&id_panier);
            }
        }
        self.reconcilier_retraits()
    }

    fn marquer_commande_table(
        &mut self,
        commande_id: &str,
        etat: &str,
    ) -> Result<VueCommandesTable, ErreurNoyau> {
        self.exiger_operateur()?;
        let etat = EtatCommandeTable::depuis_code(etat)
            .filter(|e| {
                matches!(
                    e,
                    EtatCommandeTable::EnPreparation
                        | EtatCommandeTable::Servie
                        | EtatCommandeTable::Annulee
                )
            })
            .ok_or_else(|| {
                ErreurNoyau::Metier(format!(
                    "état {etat} non saisissable (EN_PREPARATION, SERVIE ou ANNULEE ; \
                     l'encaissement passe par la validation du ticket)"
                ))
            })?;
        let commande = self.commande_connue(commande_id)?;
        if !commande.etat.transition_permise(etat) {
            return Err(ErreurNoyau::Interdit(format!(
                "transition {} → {} refusée",
                commande.etat.code(),
                etat.code()
            )));
        }
        if etat == EtatCommandeTable::Annulee
            && self
                .tables
                .suivi
                .reprises
                .values()
                .any(|c| c == commande_id)
        {
            return Err(ErreurNoyau::Interdit(
                "commande reprise dans un panier : abandonner ce panier d'abord".to_owned(),
            ));
        }
        self.tables.changer_etat(commande_id, etat);
        self.tables.enregistrer_ou_signaler();
        Ok(self.vue_commandes_table())
    }

    fn masquer_avis_tables(&mut self) -> Result<VueCommandesTable, ErreurNoyau> {
        self.exiger_operateur()?;
        self.tables.suivi.avis.clear();
        self.tables.enregistrer_ou_signaler();
        Ok(self.vue_commandes_table())
    }

    fn traiter_demande_table(&mut self, demande_id: i64) -> Result<VueCommandesTable, ErreurNoyau> {
        self.exiger_operateur()?;
        self.tables
            .mettre_en_file(OperationTable::DemandeTraitee { demande_id });
        self.tables.enregistrer_ou_signaler();
        Ok(self.vue_commandes_table())
    }
}

impl PosteNoyau {
    /// Dernière file de commandes à table connue du poste (sans réseau).
    pub fn commandes_table(&self) -> Result<VueCommandesTable, ErreurNoyau> {
        Ok(self.verrou()?.vue_commandes_table())
    }

    /// Reprend une commande à table dans le panier (panier vide, session ouverte, mode réel).
    pub fn reprendre_commande_table(&self, commande_id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.reprendre_commande_table(commande_id)
    }

    /// Marque une commande en préparation, servie ou annulée (transmis au serveur ensuite).
    pub fn marquer_commande_table(
        &self,
        commande_id: &str,
        etat: &str,
    ) -> Result<VueCommandesTable, ErreurNoyau> {
        self.verrou()?.marquer_commande_table(commande_id, etat)
    }

    /// Masque les refus du serveur déjà lus par l'opérateur.
    pub fn masquer_avis_tables(&self) -> Result<VueCommandesTable, ErreurNoyau> {
        let mut c = self.verrou()?;
        c.masquer_avis_tables()
    }

    /// Inscrit le traitement d'un appel ou d'une demande d'addition.
    pub fn traiter_demande_table(&self, demande_id: i64) -> Result<VueCommandesTable, ErreurNoyau> {
        self.verrou()?.traiter_demande_table(demande_id)
    }

    /// Cycle de synchronisation des commandes à table : envoie les changements en attente, dans
    /// l'ordre, puis relit la file de l'établissement. Le verrou n'est jamais tenu pendant un
    /// échange réseau. Les commandes du site (F-WEB-03) suivent. Rend le nombre de commandes à
    /// table ouvertes.
    pub async fn synchroniser_commandes_table(
        &self,
        client: &ClientSync,
    ) -> Result<usize, ErreurNoyau> {
        let etab = etablissement(self.source().as_str())?;
        let n = self.synchroniser_tables(client, &etab).await?;
        self.synchroniser_retraits(client, &etab).await?;
        Ok(n)
    }

    async fn synchroniser_tables(
        &self,
        client: &ClientSync,
        etab: &str,
    ) -> Result<usize, ErreurNoyau> {
        // Bons de préparation pour l'écran de cuisine (F-RES-07), avant la relecture de la file.
        self.synchroniser_bons_preparation(client).await?;
        loop {
            let Some(op) = self.verrou()?.tables.suivi.a_envoyer.front().cloned() else {
                break;
            };
            let resultat = match &op {
                OperationTable::Etat {
                    commande_id,
                    changement,
                } => client
                    .changer_etat_commande_table(etab, commande_id, changement)
                    .await
                    .map(|_| ()),
                OperationTable::DemandeTraitee { demande_id } => {
                    client.traiter_demande_table(etab, *demande_id).await
                }
            };
            let refus = match resultat {
                Ok(()) => None,
                // Refus définitif du serveur (commande prise ou encaissée par un autre poste,
                // commande inconnue) : l'opération est abandonnée, montrée à l'opérateur, et la
                // file relue fait foi.
                Err(e) if operation_refusee(&e) => {
                    tracing::warn!(motif = %e, "changement de commande à table refusé par le serveur");
                    Some(message_operateur(&e))
                }
                Err(e) => {
                    let message = message_operateur(&e);
                    self.verrou()?.tables.erreur = Some(message.clone());
                    return Err(ErreurNoyau::Metier(format!(
                        "commandes à table : {message}"
                    )));
                }
            };
            let mut c = self.verrou()?;
            if let Some(m) = refus {
                c.tables.avertir_refus(&op, &m);
            }
            if c.tables.suivi.a_envoyer.front() == Some(&op) {
                c.tables.suivi.a_envoyer.pop_front();
                c.tables.enregistrer_ou_signaler();
            }
        }
        let file = match client.file_commandes_table(etab).await {
            Ok(f) => f,
            Err(e) => {
                let message = message_operateur(&e);
                self.verrou()?.tables.erreur = Some(message.clone());
                return Err(ErreurNoyau::Metier(format!(
                    "commandes à table : {message}"
                )));
            }
        };
        let mut c = self.verrou()?;
        let lue_le = c.maintenant()?.horodatage.en_rfc3339();
        c.tables.file = file;
        // La file a pu être lue avant une opération faite ici entre-temps : la réappliquer, et ne
        // jamais reproposer une commande encaissée sur ce poste.
        for op in c.tables.suivi.a_envoyer.clone() {
            c.tables.appliquer(&op);
        }
        let mut ouvertes = Vec::new();
        for t in std::mem::take(&mut c.tables.file.commandes) {
            if !c.reel.encaisse(&op::lien_commande_table(&t.commande_id))? {
                ouvertes.push(t);
            }
        }
        let n = ouvertes.len();
        c.tables.file.commandes = ouvertes;
        c.tables.lue_le = Some(lue_le);
        c.tables.erreur = None;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::etablissement;

    #[test]
    fn etablissement_de_la_source() {
        assert_eq!(etablissement("P-E01-P01").unwrap(), "E01");
        assert!(etablissement("P").is_err());
    }
}
