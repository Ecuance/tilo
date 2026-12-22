// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Commandes du site** remises au comptoir (F-WEB-03, D-FON-03 b) : file lue par la
//! synchronisation, réservation, encaissement **normal** par le poste, remise.
//!
//! - Une commande à payer au retrait ne s'encaisse que si le **serveur** l'a réservée à ce poste :
//!   hors ligne, aucune réservation ne s'obtient, donc deux postes ne peuvent pas encaisser la même
//!   commande. Une fois réservée, elle s'encaisse sans réseau.
//! - La commande n'est pas fiscale : ses lignes sont rejouées par le catalogue du poste au régime
//!   « à emporter », et le ticket scellé est ensuite cité au serveur (TECH-RES-02).
//! - Rendre une réservation la retire **aussitôt** ici, avant même l'envoi au serveur.
//! - Rien de tout cela en mode formation (CLAUDE.md règle 4).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_api_types::commandes_table::RefTicketDto;
use tilo_api_types::web::{ActionRetraitDto, CommandeRetraitDto, FileRetraitsDto, ModePaiementDto};
use tilo_domain::catalogue::RegimeConsommation;
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::domaine::Mode;
use tilo_sync::ClientSync;

use super::{Coeur, PosteNoyau, table};
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{VueCommandeRetrait, VueCommandesRetrait, VueLigneCommandeTable, VuePanier};
use crate::operations as op;
use crate::sync::{message_operateur, operation_refusee, route_absente};

/// Action à transmettre au serveur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Envoi {
    commande_id: String,
    action: ActionRetraitDto,
}

/// Partie persistante (`commandes-retrait-<source>.json`, non fiscale) : sans elle, une coupure
/// ferait oublier qu'une commande est reprise ou encaissée.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Suivi {
    /// Commandes reprises et non soldées : identifiant du panier → commande.
    reprises: BTreeMap<String, String>,
    /// Actions en attente d'envoi.
    a_envoyer: VecDeque<Envoi>,
    /// Dernier refus du serveur, à montrer à l'opérateur.
    #[serde(default)]
    avis: Option<String>,
}

/// État local des commandes du site.
#[derive(Debug)]
pub(crate) struct EtatRetraits {
    chemin: PathBuf,
    source: String,
    suivi: Suivi,
    file: FileRetraitsDto,
    lue_le: Option<String>,
    erreur: Option<String>,
}

impl EtatRetraits {
    /// Relit l'état persistant de la source réelle ; un fichier illisible est mis de côté.
    pub(super) fn ouvrir(repertoire: &Path, source: &str) -> Self {
        let chemin = repertoire.join(format!("commandes-retrait-{source}.json"));
        let suivi = match std::fs::read(&chemin) {
            Err(_) => Suivi::default(),
            Ok(o) => serde_json::from_slice(&o).unwrap_or_else(|e| {
                tracing::warn!(erreur = %e, "suivi des commandes du site illisible, mis de côté");
                let _ = std::fs::rename(&chemin, chemin.with_extension("json.illisible"));
                Suivi::default()
            }),
        };
        EtatRetraits {
            chemin,
            source: source.to_owned(),
            suivi,
            file: FileRetraitsDto::default(),
            lue_le: None,
            erreur: None,
        }
    }

    fn enregistrer(&self) -> Result<(), ErreurNoyau> {
        serde_json::to_vec_pretty(&self.suivi)
            .map_err(std::io::Error::other)
            .and_then(|o| tilo_store_local::ecrire_durable(&self.chemin, &o))
            .map_err(|e| ErreurNoyau::Donnee(format!("commandes du site non enregistrées : {e}")))
    }

    /// Enregistre sans faire échouer l'opération déjà faite : au démarrage, la chaîne permet de
    /// retrouver une commande encaissée.
    fn enregistrer_ou_signaler(&self) {
        if let Err(e) = self.enregistrer() {
            tracing::error!(erreur = %e, "suivi des commandes du site");
        }
    }

    /// Applique à la file affichée une action pas encore reçue par le serveur. Une réservation ne
    /// s'applique jamais d'avance : le serveur seul l'accorde.
    fn appliquer(&mut self, e: &Envoi) {
        match e.action {
            ActionRetraitDto::Reserver => {}
            ActionRetraitDto::Liberer => {
                if let Some(c) = self
                    .file
                    .commandes
                    .iter_mut()
                    .find(|c| c.commande_id == e.commande_id)
                {
                    c.reservee_par = None;
                }
            }
            ActionRetraitDto::Encaisser { .. } | ActionRetraitDto::Remettre => {
                self.file
                    .commandes
                    .retain(|c| c.commande_id != e.commande_id);
            }
        }
    }

    /// Retient une action à transmettre (à enregistrer ensuite).
    fn mettre_en_file(&mut self, commande_id: &str, action: ActionRetraitDto) {
        let e = Envoi {
            commande_id: commande_id.to_owned(),
            action,
        };
        self.appliquer(&e);
        // Doublon d'un appui répété seulement : réserver, rendre, puis réserver de nouveau sont
        // trois demandes à transmettre dans l'ordre.
        let derniere = self
            .suivi
            .a_envoyer
            .iter()
            .rev()
            .find(|x| x.commande_id == e.commande_id);
        if derniere != Some(&e) {
            self.suivi.a_envoyer.push_back(e);
        }
    }

    fn commande(&self, commande_id: &str) -> Result<&CommandeRetraitDto, ErreurNoyau> {
        self.file
            .commandes
            .iter()
            .find(|c| c.commande_id == commande_id)
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("commande du site {commande_id}")))
    }

    fn reprise(&self, commande_id: &str) -> bool {
        self.suivi.reprises.values().any(|c| c == commande_id)
    }

    fn demande_en_cours(&self, commande_id: &str) -> bool {
        self.suivi
            .a_envoyer
            .iter()
            .any(|e| e.commande_id == commande_id && e.action == ActionRetraitDto::Reserver)
    }
}

fn code<T: Serialize>(valeur: T) -> String {
    match serde_json::to_value(valeur) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

fn a_encaisser(c: &CommandeRetraitDto) -> Result<(), ErreurNoyau> {
    if c.mode == ModePaiementDto::AuRetrait {
        return Ok(());
    }
    Err(ErreurNoyau::Interdit(format!(
        "commande n° {} déjà payée en ligne : à remettre, rien à encaisser",
        c.numero
    )))
}

impl Coeur {
    fn vue_commandes_retrait(&self) -> VueCommandesRetrait {
        let r = &self.retraits;
        let reprise = self
            .panier
            .as_ref()
            .and_then(|p| r.suivi.reprises.get(&p.commande).map(|c| (p, c)));
        let ecart = reprise.and_then(|(p, id)| {
            let annonce = r.commande(id).ok()?.total_ttc;
            p.panier.totaux().ok()?.ttc.centimes().checked_sub(annonce)
        });
        VueCommandesRetrait {
            commandes: r
                .file
                .commandes
                .iter()
                .map(|c| VueCommandeRetrait {
                    commande_id: c.commande_id.clone(),
                    numero: c.numero,
                    etat: code(c.etat),
                    mode: code(c.mode),
                    nom: c.nom.clone(),
                    creneau_debut: c.creneau.debut.clone(),
                    creneau_fin: c.creneau.fin.clone(),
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
                    reservee_ici: c.reservee_par.as_deref() == Some(r.source.as_str()),
                    reservation_demandee: r.demande_en_cours(&c.commande_id),
                    reservee_par: c.reservee_par.clone(),
                })
                .collect(),
            en_attente_envoi: u32::try_from(r.suivi.a_envoyer.len()).unwrap_or(u32::MAX),
            lue_le: r.lue_le.clone(),
            erreur: r.erreur.clone(),
            avis: r.suivi.avis.clone(),
            reprise: reprise.map(|(_, c)| c.clone()),
            ecart,
        }
    }

    fn exiger_reel(&self) -> Result<(), ErreurNoyau> {
        self.exiger_operateur()?;
        if self.mode != Mode::Reel {
            return Err(ErreurNoyau::Interdit(
                "une commande réelle du site ne se traite pas en mode formation".to_owned(),
            ));
        }
        Ok(())
    }

    fn demander(
        &mut self,
        commande_id: &str,
        action: ActionRetraitDto,
    ) -> Result<VueCommandesRetrait, ErreurNoyau> {
        self.exiger_reel()?;
        let c = self.retraits.commande(commande_id)?;
        match action {
            ActionRetraitDto::Reserver => {
                a_encaisser(c)?;
                if let Some(autre) = c
                    .reservee_par
                    .as_ref()
                    .filter(|p| **p != self.retraits.source)
                {
                    return Err(ErreurNoyau::Interdit(format!(
                        "commande n° {} déjà réservée par le poste {autre}",
                        c.numero
                    )));
                }
            }
            ActionRetraitDto::Remettre if c.mode != ModePaiementDto::EnLigne => {
                return Err(ErreurNoyau::Interdit(format!(
                    "commande n° {} à encaisser avant la remise",
                    c.numero
                )));
            }
            ActionRetraitDto::Liberer if self.retraits.reprise(commande_id) => {
                return Err(ErreurNoyau::Interdit(
                    "commande reprise dans un panier : abandonner ce panier d'abord".to_owned(),
                ));
            }
            _ => {}
        }
        self.retraits.suivi.avis = None;
        self.retraits.mettre_en_file(commande_id, action);
        self.retraits.enregistrer_ou_signaler();
        Ok(self.vue_commandes_retrait())
    }

    fn encaisser_retrait(&mut self, commande_id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.exiger_reel()?;
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        if self
            .panier
            .as_ref()
            .is_some_and(|p| !p.panier.lignes().is_empty())
        {
            return Err(ErreurNoyau::Interdit(
                "panier en cours : le valider, le mettre en attente ou l'abandonner avant \
                 d'encaisser une commande du site"
                    .to_owned(),
            ));
        }
        self.sans_table_active()?;
        if self.retraits.reprise(commande_id) {
            return Err(ErreurNoyau::Interdit(
                "commande déjà reprise dans un panier en attente : reprendre ce panier".to_owned(),
            ));
        }
        if self.reel.encaisse(&op::lien_commande_web(commande_id))? {
            return Err(ErreurNoyau::Interdit(
                "commande du site déjà encaissée sur ce poste".to_owned(),
            ));
        }
        let commande = self.retraits.commande(commande_id)?.clone();
        a_encaisser(&commande)?;
        if commande.reservee_par.as_deref() != Some(self.retraits.source.as_str()) {
            return Err(ErreurNoyau::Interdit(format!(
                "commande n° {} non réservée par ce poste : la réserver auprès du serveur d'abord",
                commande.numero
            )));
        }
        self.abandonner_panier_vide();
        // Toutes les lignes doivent être vendables avant d'en ajouter une seule.
        let regime = Some(RegimeConsommation::AEmporter);
        let inst = self.maintenant()?;
        let mut resolues = Vec::with_capacity(commande.lignes.len());
        for l in &commande.lignes {
            let q = Quantite::depuis_milliemes(l.quantite_milli).map_err(metier)?;
            resolues.push(self.services.catalogue.resoudre_regime(
                &l.code_article,
                q,
                &inst,
                regime,
            )?);
        }
        let id_panier = self.panier_mut()?.commande.clone();
        // Lien durable avant la première ligne : jamais de panier de commande sans son lien.
        self.retraits
            .suivi
            .reprises
            .insert(id_panier.clone(), commande_id.to_owned());
        self.retraits.suivi.avis = None;
        if let Err(e) = self.retraits.enregistrer() {
            self.retraits.suivi.reprises.remove(&id_panier);
            return Err(e);
        }
        self.regime_ticket = regime;
        let pc = self.panier_mut()?;
        for r in resolues {
            pc.panier.ajouter(r).map_err(metier)?;
        }
        tracing::info!(
            commande = commande.numero,
            "commande du site reprise dans le panier"
        );
        self.vue_panier()
    }

    /// Lien à écrire avec le ticket si le panier vient d'une commande du site.
    pub(super) fn lien_retrait(&self, id_panier: &str) -> Option<String> {
        (self.mode == Mode::Reel)
            .then(|| self.retraits.suivi.reprises.get(id_panier))
            .flatten()
            .map(|c| op::lien_commande_web(c))
    }

    /// Panier encaissé : le ticket est cité au serveur. Retrait du lien et mise en file sont dans
    /// la même écriture ; une coupure avant elle laisse le lien, et le démarrage refait l'envoi.
    pub(super) fn solder_retrait(&mut self, id_panier: &str, ticket: &RefTicketDto) {
        let Some(commande_id) = self.retraits.suivi.reprises.remove(id_panier) else {
            return;
        };
        self.retraits.mettre_en_file(
            &commande_id,
            ActionRetraitDto::Encaisser {
                ticket: ticket.clone(),
            },
        );
        self.retraits.enregistrer_ou_signaler();
    }

    /// Abandon du panier : la commande reste réservée à ce poste.
    pub(super) fn apres_abandon_retrait(&mut self, id_panier: &str) {
        if self.retraits.suivi.reprises.remove(id_panier).is_some() {
            self.retraits.enregistrer_ou_signaler();
        }
    }

    /// Au démarrage, comme pour les commandes à table : la chaîne fait foi.
    pub(super) fn reconcilier_retraits(&mut self) -> Result<(), ErreurNoyau> {
        let paniers: Vec<String> = self.retraits.suivi.reprises.keys().cloned().collect();
        for id in paniers {
            let ticket = self
                .reel
                .ticket_encaisse(&op::lien_panier(&id))?
                .map(table::reference_ticket);
            if let Some(t) = ticket {
                self.solder_retrait(&id, &t);
            } else if !self.attente_reel.paniers.iter().any(|p| p.id == id) {
                self.apres_abandon_retrait(&id);
            }
        }
        Ok(())
    }
}

impl PosteNoyau {
    /// Dernière file connue des commandes du site (sans réseau).
    pub fn commandes_retrait(&self) -> Result<VueCommandesRetrait, ErreurNoyau> {
        Ok(self.verrou()?.vue_commandes_retrait())
    }

    /// Demande au serveur la réservation d'une commande à payer au retrait.
    pub fn reserver_retrait(&self, commande_id: &str) -> Result<VueCommandesRetrait, ErreurNoyau> {
        self.verrou()?
            .demander(commande_id, ActionRetraitDto::Reserver)
    }

    /// Rend la réservation : la commande n'est plus encaissable ici.
    pub fn liberer_retrait(&self, commande_id: &str) -> Result<VueCommandesRetrait, ErreurNoyau> {
        self.verrou()?
            .demander(commande_id, ActionRetraitDto::Liberer)
    }

    /// Remet au client une commande payée en ligne.
    pub fn remettre_retrait(&self, commande_id: &str) -> Result<VueCommandesRetrait, ErreurNoyau> {
        self.verrou()?
            .demander(commande_id, ActionRetraitDto::Remettre)
    }

    /// Reprend dans le panier une commande réservée par ce poste (panier vide, session ouverte).
    pub fn encaisser_retrait(&self, commande_id: &str) -> Result<VuePanier, ErreurNoyau> {
        self.verrou()?.encaisser_retrait(commande_id)
    }

    /// Une action attend l'opérateur : la synchronisation suivante est à avancer.
    #[must_use]
    pub fn retraits_a_envoyer(&self) -> bool {
        self.verrou()
            .is_ok_and(|c| !c.retraits.suivi.a_envoyer.is_empty())
    }

    /// Envoie les actions en attente, dans l'ordre, puis relit la file. Le verrou n'est jamais tenu
    /// pendant un échange réseau.
    pub(super) async fn synchroniser_retraits(
        &self,
        client: &ClientSync,
        etab: &str,
    ) -> Result<(), ErreurNoyau> {
        loop {
            let Some(e) = self.verrou()?.retraits.suivi.a_envoyer.front().cloned() else {
                break;
            };
            let refus = match client
                .agir_sur_retrait(etab, &e.commande_id, &e.action)
                .await
            {
                Ok(()) => None,
                // Refus définitif (réservée par un autre poste, déjà encaissée) : montré à
                // l'opérateur, la file relue fait foi. Un double encaissement est aussi une alerte
                // durable côté serveur.
                Err(x) if operation_refusee(&x) => Some(message_operateur(&x)),
                Err(x) => return Err(self.echec_retraits(&message_operateur(&x))?),
            };
            let mut c = self.verrou()?;
            if let Some(m) = refus {
                tracing::warn!(motif = %m, "action sur une commande du site refusée");
                c.retraits.suivi.avis = Some(m);
            }
            if c.retraits.suivi.a_envoyer.front() == Some(&e) {
                c.retraits.suivi.a_envoyer.pop_front();
            }
            c.retraits.enregistrer_ou_signaler();
        }
        let file = match client.file_retraits(etab).await {
            Ok(f) => f,
            // Serveur d'une version antérieure : pas de vente en ligne.
            Err(x) if route_absente(&x) => FileRetraitsDto::default(),
            Err(x) => return Err(self.echec_retraits(&message_operateur(&x))?),
        };
        let mut c = self.verrou()?;
        let lue_le = c.maintenant()?.horodatage.en_rfc3339();
        c.retraits.file = file;
        // La file a pu être lue avant une action faite ici entre-temps.
        for e in c.retraits.suivi.a_envoyer.clone() {
            c.retraits.appliquer(&e);
        }
        let mut ouvertes = Vec::new();
        for r in std::mem::take(&mut c.retraits.file.commandes) {
            if !c.reel.encaisse(&op::lien_commande_web(&r.commande_id))? {
                ouvertes.push(r);
            }
        }
        c.retraits.file.commandes = ouvertes;
        c.retraits.lue_le = Some(lue_le);
        c.retraits.erreur = None;
        Ok(())
    }

    fn echec_retraits(&self, message: &str) -> Result<ErreurNoyau, ErreurNoyau> {
        self.verrou()?.retraits.erreur = Some(message.to_owned());
        Ok(ErreurNoyau::Metier(format!(
            "commandes du site : {message}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hors ligne, réserver, rendre, puis réserver de nouveau : la dernière demande compte.
    #[test]
    fn seconde_reservation_transmise_apres_une_liberation() {
        use ActionRetraitDto::{Liberer, Reserver};
        let mut e = EtatRetraits::ouvrir(Path::new("/nonexistent"), "P-E01-P01");
        for a in [Reserver, Reserver, Liberer, Reserver] {
            e.mettre_en_file("c1", a);
        }
        let file: Vec<_> = e.suivi.a_envoyer.iter().map(|x| x.action.clone()).collect();
        assert_eq!(file, [Reserver, Liberer, Reserver]);
    }
}
