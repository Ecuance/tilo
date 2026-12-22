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

use std::collections::VecDeque;

use tilo_api_types::commandes_table::{
    ChangementEtatDto, CommandeTableDto, EtatCommandeTable, FileCommandesTableDto, RefTicketDto,
};
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::domaine::Mode;
use tilo_sync::{ClientSync, ErreurSync};

use super::{Coeur, PosteNoyau};
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{
    VueCommandeTable, VueCommandesTable, VueDemandeTable, VueLigneCommandeTable, VuePanier,
    VueTicket,
};

/// Opération à transmettre au serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OperationTable {
    Etat {
        commande_id: String,
        changement: ChangementEtatDto,
    },
    DemandeTraitee {
        demande_id: i64,
    },
}

/// État local des commandes à table (non fiscal, en mémoire).
#[derive(Debug, Default)]
pub(crate) struct EtatTables {
    /// Dernière file reçue.
    file: FileCommandesTableDto,
    /// Dernière lecture réussie (RFC 3339).
    lue_le: Option<String>,
    /// Panier en cours issu d'une commande : (identifiant du panier, commande à table).
    reprise: Option<(String, String)>,
    /// Opérations en attente d'envoi.
    a_envoyer: VecDeque<OperationTable>,
    /// Dernière erreur de synchronisation.
    erreur: Option<String>,
}

impl EtatTables {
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
            en_attente_envoi: u32::try_from(t.a_envoyer.len()).unwrap_or(u32::MAX),
            lue_le: t.lue_le.clone(),
            erreur: t.erreur.clone(),
            reprise: t.reprise.as_ref().map(|(_, c)| c.clone()),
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

    fn mettre_en_file(&mut self, commande_id: &str, changement: ChangementEtatDto) {
        if let Some(c) = self
            .tables
            .file
            .commandes
            .iter_mut()
            .find(|c| c.commande_id == commande_id)
        {
            c.etat = changement.etat;
        }
        if changement.etat.est_final() {
            self.tables
                .file
                .commandes
                .retain(|c| c.commande_id != commande_id);
        }
        self.tables.a_envoyer.push_back(OperationTable::Etat {
            commande_id: commande_id.to_owned(),
            changement,
        });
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
        let commande = self.commande_connue(commande_id)?;
        if commande.etat.est_final() {
            return Err(ErreurNoyau::Interdit(format!(
                "commande à table n° {} déjà close",
                commande.numero
            )));
        }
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
        let pc = self.panier_mut()?;
        for r in resolues {
            pc.panier.ajouter(r).map_err(metier)?;
        }
        let id_panier = pc.commande.clone();
        self.tables.reprise = Some((id_panier, commande_id.to_owned()));
        if commande.etat < EtatCommandeTable::PriseEnCharge {
            self.mettre_en_file(
                commande_id,
                ChangementEtatDto {
                    etat: EtatCommandeTable::PriseEnCharge,
                    ticket: None,
                },
            );
        }
        tracing::info!(commande = commande.numero, table = %commande.table,
            "commande à table reprise dans le panier");
        self.vue_panier()
    }

    /// Après la validation d'un panier : la commande à table reprise est marquée `ENCAISSEE`
    /// avec la référence du ticket scellé (TECH-RES-02).
    pub(super) fn apres_validation_table(&mut self, id_panier: &str, vue: &VueTicket) {
        let Some((panier, commande_id)) = self.tables.reprise.clone() else {
            return;
        };
        if panier != id_panier {
            return;
        }
        self.tables.reprise = None;
        self.mettre_en_file(
            &commande_id,
            ChangementEtatDto {
                etat: EtatCommandeTable::Encaissee,
                ticket: Some(RefTicketDto {
                    source_id: vue.source_id.clone(),
                    seq: vue.seq,
                    numero: vue.numero.clone(),
                    hash: vue.hash.clone(),
                }),
            },
        );
    }

    /// Abandon du panier : la commande reste prise en charge, reprenable.
    pub(super) fn apres_abandon_table(&mut self) {
        self.tables.reprise = None;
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
                .reprise
                .as_ref()
                .is_some_and(|(_, c)| c == commande_id)
        {
            return Err(ErreurNoyau::Interdit(
                "commande reprise dans le panier en cours : abandonner le panier d'abord"
                    .to_owned(),
            ));
        }
        self.mettre_en_file(commande_id, ChangementEtatDto { etat, ticket: None });
        Ok(self.vue_commandes_table())
    }

    fn traiter_demande_table(&mut self, demande_id: i64) -> Result<VueCommandesTable, ErreurNoyau> {
        self.exiger_operateur()?;
        self.tables
            .file
            .demandes
            .retain(|d| d.demande_id != demande_id);
        self.tables
            .a_envoyer
            .push_back(OperationTable::DemandeTraitee { demande_id });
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

    /// Inscrit le traitement d'un appel ou d'une demande d'addition.
    pub fn traiter_demande_table(&self, demande_id: i64) -> Result<VueCommandesTable, ErreurNoyau> {
        self.verrou()?.traiter_demande_table(demande_id)
    }

    /// Cycle de synchronisation des commandes à table : envoie les changements en attente, dans
    /// l'ordre, puis relit la file de l'établissement. Le verrou n'est jamais tenu pendant un
    /// échange réseau. Rend le nombre de commandes ouvertes.
    pub async fn synchroniser_commandes_table(
        &self,
        client: &ClientSync,
    ) -> Result<usize, ErreurNoyau> {
        let etab = etablissement(self.source().as_str())?;
        // Bons de préparation pour l'écran de cuisine (F-RES-07), avant la relecture de la file.
        self.synchroniser_bons_preparation(client).await?;
        loop {
            let Some(op) = self.verrou()?.tables.a_envoyer.front().cloned() else {
                break;
            };
            let resultat = match &op {
                OperationTable::Etat {
                    commande_id,
                    changement,
                } => client
                    .changer_etat_commande_table(&etab, commande_id, changement)
                    .await
                    .map(|_| ()),
                OperationTable::DemandeTraitee { demande_id } => {
                    client.traiter_demande_table(&etab, *demande_id).await
                }
            };
            match resultat {
                Ok(()) => {}
                // Refus définitif du serveur (transition déjà faite par un autre poste,
                // commande inconnue) : l'opération est abandonnée, la file relue fait foi.
                Err(ErreurSync::Protocole(motif)) => {
                    tracing::warn!(%motif, "changement de commande à table refusé par le serveur");
                }
                Err(e) => {
                    let message = e.to_string();
                    self.verrou()?.tables.erreur = Some(message.clone());
                    return Err(ErreurNoyau::Metier(format!(
                        "commandes à table : {message}"
                    )));
                }
            }
            let mut c = self.verrou()?;
            if c.tables.a_envoyer.front() == Some(&op) {
                c.tables.a_envoyer.pop_front();
            }
        }
        let file = match client.file_commandes_table(&etab).await {
            Ok(f) => f,
            Err(e) => {
                let message = e.to_string();
                self.verrou()?.tables.erreur = Some(message.clone());
                return Err(ErreurNoyau::Metier(format!(
                    "commandes à table : {message}"
                )));
            }
        };
        let mut c = self.verrou()?;
        let lue_le = c.maintenant()?.horodatage.en_rfc3339();
        let n = file.commandes.len();
        c.tables.file = file;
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
