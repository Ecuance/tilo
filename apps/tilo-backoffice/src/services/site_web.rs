// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Site de vente en ligne (F-WEB-01 à F-WEB-04), commun au back-office et au serveur MCP :
//! réglages et textes obligatoires, commandes, alertes, annulation.
//!
//! Le back-office n'a pas les clés de signature du site : l'annulation d'une vente en ligne est
//! une **demande** inscrite au registre ; le serveur rembourse puis scelle le ticket d'annulation
//! (LEG-INALT-02). Les réglages sont inscrits au JET (`PARAM_MODIFIE`, TECH-JET-01). Aucun texte
//! juridique n'est proposé : tant qu'un texte manque, le serveur garde le site fermé.

use laravel::errors::Status;
use serde::Serialize;
use tilo_carte::Fuseau;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::temps::Horodatage;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::administration_web::{DemandeAnnulation, FiltreCommandes, IssueDemande};
use tilo_store_pg::suivi_web::{AlerteWeb, NatureAlerte, TextesSite};
use tilo_store_pg::vente_en_ligne::{
    CommandeWeb, DefinitionSite, EtatCommandeWeb, ModePaiementWeb, RegleCreneau, SiteWeb,
};

use crate::services::catalogue::MODIFIE_ENTRE_TEMPS;
use crate::services::cuisine::heure_texte;
use crate::services::format;
use crate::services::registre::{ErreurRegistre, Registre, maintenant};

/// Erreur d'une action sur le site.
#[derive(Debug, thiserror::Error, Status)]
pub enum ErreurSite {
    /// Saisie refusée : motif à montrer.
    #[error("{0}")]
    #[status(422)]
    Saisie(String),
    /// Site ou commande inconnu.
    #[error("site ou commande inconnu")]
    #[status(404)]
    Inconnu,
    /// Registre indisponible ou en erreur.
    #[error(transparent)]
    #[status(503)]
    Registre(#[from] ErreurRegistre),
}

impl From<ErreurDepot> for ErreurSite {
    fn from(e: ErreurDepot) -> Self {
        match e {
            ErreurDepot::VenteEnLigne(motif) => ErreurSite::Saisie(motif),
            ErreurDepot::VersionPerimee { .. } => refus(MODIFIE_ENTRE_TEMPS),
            autre => ErreurSite::Registre(autre.into()),
        }
    }
}

fn refus(motif: impl Into<String>) -> ErreurSite {
    ErreurSite::Saisie(motif.into())
}

// ---------------------------------------------------------------------------------------------
// Réglages
// ---------------------------------------------------------------------------------------------

/// Réglages courants d'un site.
#[derive(Clone, Debug)]
pub struct Reglages {
    /// Définition.
    pub site: SiteWeb,
    /// Textes ; `None` : jamais saisis, site fermé.
    pub textes: Option<TextesSite>,
    /// Version des textes ; 0 : jamais saisis.
    pub version_textes: u32,
}

impl Reglages {
    /// Le serveur prend des commandes : site actif et textes saisis.
    #[must_use]
    pub fn ouvert(&self) -> bool {
        self.site.definition.actif && self.textes.is_some()
    }
}

/// Réglages d'un site ; `None` : site inconnu.
pub async fn reglages(registre: &Registre, site: &str) -> Result<Option<Reglages>, ErreurSite> {
    let depot = registre.depot();
    let Some(s) = depot
        .sites_web()
        .await?
        .into_iter()
        .find(|s| s.definition.site == site)
    else {
        return Ok(None);
    };
    Ok(Some(Reglages {
        site: s,
        version_textes: depot.version_textes_site(site).await?,
        textes: depot.textes_site(site).await?,
    }))
}

/// Enregistre un site (nouvelle version). `version_vue` : version affichée à la saisie, 0 pour un
/// nouveau site ; refusé si elle a changé depuis (contrôle sous verrou).
pub async fn definir(
    registre: &Registre,
    definition: &DefinitionSite,
    version_vue: u32,
    auteur: &AuteurAction,
) -> Result<SiteWeb, ErreurSite> {
    let serveur = registre.serveur()?;
    let connus = registre.etablissements().await?;
    if !connus.contains(&definition.etablissement) {
        return Err(refus(format!(
            "établissement {} inconnu (connus : {})",
            definition.etablissement,
            connus.join(", ")
        )));
    }
    let depot = registre.depot();
    depot.enroler_serveur(serveur).await?;
    Ok(depot
        .definir_site_depuis(
            serveur,
            definition,
            Some(version_vue),
            auteur,
            maintenant()?,
        )
        .await?)
}

/// Enregistre les textes obligatoires d'un site (nouvelle version). Rend leur version.
pub async fn definir_textes(
    registre: &Registre,
    site: &str,
    textes: &TextesSite,
    version_vue: u32,
    auteur: &AuteurAction,
) -> Result<u32, ErreurSite> {
    let serveur = registre.serveur()?;
    let depot = registre.depot();
    depot.enroler_serveur(serveur).await?;
    Ok(depot
        .definir_textes_site_depuis(
            serveur,
            site,
            textes,
            Some(version_vue),
            auteur,
            maintenant()?,
        )
        .await?)
}

/// Heure saisie `HH:MM` (`24:00` admis comme fin de journée), en minutes.
pub fn heure(texte: &str) -> Result<u16, ErreurSite> {
    let texte = texte.trim();
    let deux = |t: &str| {
        (t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit()))
            .then(|| t.parse::<u16>().ok())
            .flatten()
    };
    texte
        .split_once(':')
        .and_then(|(h, m)| Some((deux(h)?, deux(m)?)))
        .filter(|(h, m)| (*h < 24 && *m < 60) || (*h == 24 && *m == 0))
        .and_then(|(h, m)| h.checked_mul(60)?.checked_add(m))
        .ok_or_else(|| refus(format!("heure « {texte} » : HH:MM attendu")))
}

// ---------------------------------------------------------------------------------------------
// Commandes et alertes
// ---------------------------------------------------------------------------------------------

/// Annule une commande à payer au retrait, ou demande au serveur d'annuler une vente en ligne.
pub async fn annuler(
    registre: &Registre,
    site: &str,
    commande_id: &str,
    demande: &DemandeAnnulation,
    auteur: &AuteurAction,
) -> Result<IssueDemande, ErreurSite> {
    registre
        .depot()
        .demander_annulation_web(site, commande_id, demande, auteur, maintenant()?)
        .await?
        .ok_or(ErreurSite::Inconnu)
}

/// Lève la réservation du poste `poste`. `risque_accepte` : l'avertissement a été lu.
pub async fn liberer(
    registre: &Registre,
    site: &str,
    commande_id: &str,
    poste: &str,
    risque_accepte: bool,
    auteur: &AuteurAction,
) -> Result<(), ErreurSite> {
    if !risque_accepte {
        return Err(refus(
            "confirmez avoir vérifié que ce poste n'a pas encaissé la commande",
        ));
    }
    let depot = registre.depot();
    let c = depot
        .commande_web(site, commande_id)
        .await?
        .ok_or(ErreurSite::Inconnu)?;
    if c.etat.est_close() {
        return Err(refus("commande déjà close"));
    }
    if depot
        .liberer_retrait(
            &c.etablissement,
            commande_id,
            poste,
            &auteur.libelle(),
            maintenant()?,
        )
        .await?
    {
        tracing::warn!(site, commande = commande_id, poste, auteur = %auteur.compte,
            "réservation d'un retrait levée par un responsable");
        Ok(())
    } else {
        Err(refus(
            "la réservation a changé entre-temps : rechargez la page",
        ))
    }
}

/// Marque une alerte traitée.
pub async fn traiter_alerte(
    registre: &Registre,
    site: &str,
    alerte_id: i64,
    detail: &str,
    auteur: &AuteurAction,
) -> Result<(), ErreurSite> {
    if registre
        .depot()
        .traiter_alerte_web(site, alerte_id, auteur, detail, maintenant()?)
        .await?
    {
        Ok(())
    } else {
        Err(ErreurSite::Inconnu)
    }
}

// ---------------------------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------------------------

/// Instant à l'heure de Paris : `04/01/2027 12:00`.
fn local(h: Horodatage) -> String {
    let decalage = i64::from(Fuseau::Paris.decalage_min(h.ms_unix())).saturating_mul(60_000);
    let texte = Horodatage::depuis_ms_unix(h.ms_unix().saturating_add(decalage))
        .unwrap_or(h)
        .en_rfc3339();
    let champ = |de: usize, a: usize| texte.get(de..a).unwrap_or_default().to_owned();
    format!(
        "{}/{}/{} {}",
        champ(8, 10),
        champ(5, 7),
        champ(0, 4),
        champ(11, 16)
    )
}

fn libelle_etat(e: EtatCommandeWeb) -> &'static str {
    match e {
        EtatCommandeWeb::EnPaiement => "Paiement en cours",
        EtatCommandeWeb::Payee => "Payée",
        EtatCommandeWeb::PayeeARetirer => "À payer au retrait",
        EtatCommandeWeb::EnPreparation => "En préparation",
        EtatCommandeWeb::Prete => "Prête",
        EtatCommandeWeb::Retiree => "Retirée",
        EtatCommandeWeb::Expiree => "Expirée",
        EtatCommandeWeb::Annulee => "Annulée",
    }
}

/// Commande listée.
#[derive(Debug, Serialize)]
pub struct VueCommande {
    /// Identifiant.
    pub id: String,
    /// Numéro d'affichage.
    pub numero: i64,
    /// Reçue le.
    pub recue_le: String,
    /// Créneau de retrait.
    pub creneau: String,
    /// Mode de paiement.
    pub mode: &'static str,
    /// État.
    pub etat: &'static str,
    /// Total TTC.
    pub total: String,
    /// Annulation demandée : `EN_COURS`, `REFUSEE`.
    pub annulation: Option<&'static str>,
}

/// Alerte affichée.
#[derive(Debug, Serialize)]
pub struct VueAlerte {
    /// Identifiant.
    pub id: i64,
    /// Commande.
    pub commande_id: String,
    /// Ce qui s'est passé.
    pub libelle: &'static str,
    /// Ce qui reste à faire.
    pub conseil: &'static str,
    /// Transaction ou ticket.
    pub reference: String,
    /// Montant attendu.
    pub attendu: String,
    /// Montant reçu.
    pub recu: String,
    /// Suites déjà données.
    pub suites: Vec<&'static str>,
    /// Peut être marquée traitée (aucun remboursement en attente).
    pub traitable: bool,
}

/// Ticket cité, avec le lien vers sa consultation.
#[derive(Debug, Serialize)]
pub struct VueTicketCite {
    /// Numéro.
    pub numero: String,
    /// Chaîne.
    pub source: String,
    /// Position.
    pub seq: u64,
}

/// Commande détaillée.
#[derive(Debug, Serialize)]
pub struct VueDetail {
    /// Résumé.
    #[serde(flatten)]
    pub resume: VueCommande,
    /// Lignes : libellé, quantité, total.
    pub lignes: Vec<(String, String, String)>,
    /// Client, si le compte peut agir et si ses coordonnées existent encore.
    pub client: Option<String>,
    /// Ticket de la vente.
    pub ticket: Option<VueTicketCite>,
    /// Ticket d'annulation.
    pub ticket_annulation: Option<VueTicketCite>,
    /// Historique : instant, fait, auteur, motif.
    pub historique: Vec<(String, String, String, Option<String>)>,
    /// Paiements : transaction, sens, phase, montant, instant.
    pub paiements: Vec<(String, &'static str, String, String, String)>,
    /// Poste qui a réservé l'encaissement.
    pub reservee_par: Option<String>,
    /// Commande annulable maintenant.
    pub annulable: bool,
    /// L'annulation passe par un remboursement.
    pub remboursement: bool,
}

fn vue_commande(c: &CommandeWeb, annulation: Option<bool>) -> VueCommande {
    let fin = local(c.creneau.fin);
    VueCommande {
        id: c.commande_id.clone(),
        numero: c.numero,
        recue_le: local(c.recue_le),
        creneau: format!(
            "{}-{}",
            local(c.creneau.debut),
            fin.get(11..).unwrap_or_default()
        ),
        mode: match c.mode {
            ModePaiementWeb::EnLigne => "En ligne",
            ModePaiementWeb::AuRetrait => "Au retrait",
        },
        etat: libelle_etat(c.etat),
        total: format::montant(c.total_ttc),
        annulation: annulation.map(|refusee| if refusee { "REFUSEE" } else { "EN_COURS" }),
    }
}

fn vue_alerte(a: AlerteWeb) -> VueAlerte {
    let (libelle, conseil) = match a.nature {
        NatureAlerte::MontantDifferent => (
            "Montant accepté différent de la commande",
            "Rien n'est vendu. Le remboursement est demandé automatiquement ; prévenir le client.",
        ),
        NatureAlerte::PaiementEnDouble => (
            "Commande payée deux fois",
            "Le second paiement est remboursé automatiquement ; prévenir le client.",
        ),
        NatureAlerte::PaiementApresExpiration => (
            "Paiement accepté après l'expiration",
            "La vente est honorée : vérifier que le créneau tient, sinon annuler la commande.",
        ),
        NatureAlerte::DoubleEncaissement => (
            "Commande encaissée par deux postes",
            "Annuler le ticket cité sur le poste qui l'a émis, et rembourser le client s'il a payé deux fois.",
        ),
        NatureAlerte::TicketSansCommande => (
            "Ticket d'un poste pour une commande close ou payée en ligne",
            "Si le client a payé et reçu sa commande, le ticket est juste. Sinon, l'annuler sur le poste.",
        ),
        NatureAlerte::PaiementSansIssue if a.montant_recu > 0 => (
            "Payé, vente impossible à enregistrer",
            "Le client a payé, mais Tilo n'a pas pu enregistrer la vente : souvent, l'exercice comptable en cours manque aux réglages du site. Prévenir l'exploitant ; la vente est retentée automatiquement et la commande passe alors à « Payée ». Ne pas rembourser avant d'avoir vérifié son état.",
        ),
        NatureAlerte::PaiementSansIssue => (
            "Paiement sans réponse du prestataire",
            "Tilo ne relit plus ce paiement : regarder son état chez le prestataire. Refusé ou absent : rien à rembourser. Accepté : il peut encore être annoncé ici, et la commande passe alors à « Payée ». Ne rembourser chez le prestataire que si elle n'y passe pas.",
        ),
    };
    let a_rembourser = matches!(
        a.nature,
        NatureAlerte::MontantDifferent | NatureAlerte::PaiementEnDouble
    );
    let conclue = a
        .suites
        .iter()
        .any(|s| s == "REMBOURSEE" || s == "REMBOURSEMENT_REFUSE");
    VueAlerte {
        id: a.alerte_id,
        commande_id: a.commande_id,
        libelle,
        conseil,
        reference: a.reference,
        attendu: format::montant(a.montant_attendu),
        recu: format::montant(a.montant_recu),
        suites: a
            .suites
            .iter()
            .filter_map(|s| match s.as_str() {
                "REMBOURSEMENT_DEMANDE" if !conclue => Some("Remboursement demandé"),
                "REMBOURSEE" => Some("Remboursée"),
                "REMBOURSEMENT_REFUSE" => Some("Remboursement refusé : à faire à la main"),
                _ => None,
            })
            .collect(),
        traitable: !a_rembourser || conclue,
    }
}

/// Commandes payées en ligne et jamais remises, dont le créneau est passé depuis 24 heures ou
/// plus, et présence d'autres non rendues. Rien ne les clôt d'office : elles restent dues.
pub async fn payees_non_retirees(
    registre: &Registre,
    site: &str,
) -> Result<(Vec<VueCommande>, bool), ErreurSite> {
    let depot = registre.depot();
    let Some(etablissement) = depot
        .sites_web()
        .await?
        .into_iter()
        .find(|s| s.definition.site == site)
        .map(|s| s.definition.etablissement)
    else {
        return Ok((Vec::new(), false));
    };
    let ouvertes = depot.annulations_web_ouvertes(site).await?;
    let file = depot
        .retraits_anciens(&etablissement, maintenant()?)
        .await?;
    let vues = file
        .commandes
        .iter()
        .map(|r| &r.commande)
        .filter(|c| c.site == site && c.mode == ModePaiementWeb::EnLigne)
        .map(|c| {
            let a = ouvertes.iter().find(|(id, ..)| *id == c.commande_id);
            vue_commande(c, a.map(|(_, _, refusee)| *refusee))
        })
        .collect();
    Ok((vues, file.tronquee))
}

/// Alertes à traiter d'un site.
pub async fn alertes(registre: &Registre, site: &str) -> Result<Vec<VueAlerte>, ErreurSite> {
    let lues = registre.depot().alertes_web(site).await?;
    Ok(lues.into_iter().map(vue_alerte).collect())
}

/// Commandes dont le remboursement a été refusé : identifiant et numéro.
pub async fn annulations_refusees(
    registre: &Registre,
    site: &str,
) -> Result<Vec<(String, i64)>, ErreurSite> {
    Ok(registre
        .depot()
        .annulations_web_ouvertes(site)
        .await?
        .into_iter()
        .filter_map(|(id, numero, refusee)| refusee.then_some((id, numero)))
        .collect())
}

/// Page de commandes et présence d'une page suivante. `bornes` : limite, décalage.
pub async fn commandes(
    registre: &Registre,
    site: &str,
    filtre: FiltreCommandes,
    (limite, decalage): (u32, u32),
) -> Result<(Vec<VueCommande>, bool), ErreurSite> {
    let depot = registre.depot();
    let ouvertes = depot.annulations_web_ouvertes(site).await?;
    let mut lues = depot
        .commandes_web_page(site, filtre, decalage, limite.saturating_add(1))
        .await?;
    let max = usize::try_from(limite).unwrap_or(usize::MAX);
    let suite = lues.len() > max;
    lues.truncate(max);
    let vues = lues
        .iter()
        .map(|c| {
            let a = ouvertes.iter().find(|(id, ..)| *id == c.commande_id);
            vue_commande(c, a.map(|(_, _, refusee)| *refusee))
        })
        .collect();
    Ok((vues, suite))
}

/// Détail d'une commande ; coordonnées du client seulement si `coordonnees`.
pub async fn detail(
    registre: &Registre,
    site: &str,
    commande_id: &str,
    coordonnees: bool,
) -> Result<Option<VueDetail>, ErreurSite> {
    let depot = registre.depot();
    let Some(c) = depot.commande_web(site, commande_id).await? else {
        return Ok(None);
    };
    let suivi = depot.suivi_commande_web(&c.commande_id).await?;
    let annulation = suivi
        .demandes
        .last()
        .filter(|_| c.etat != EtatCommandeWeb::Annulee)
        .map(|d| d.refusee);
    let mut historique: Vec<(Horodatage, String, String, Option<String>)> = suivi
        .etats
        .into_iter()
        .map(|e| {
            (
                e.horodatage,
                libelle_etat(e.etat).to_owned(),
                e.acteur,
                e.motif,
            )
        })
        .collect();
    historique.extend(suivi.demandes.into_iter().map(|d| {
        let fait = if d.refusee {
            "Annulation demandée, remboursement refusé"
        } else {
            "Annulation demandée"
        };
        (
            d.horodatage,
            fait.to_owned(),
            d.auteur,
            Some(d.demande.motif),
        )
    }));
    historique.sort_by_key(|(quand, ..)| quand.ms_unix());
    let ticket = |r: &Option<tilo_domain::commandes_table::RefTicketDto>| {
        r.as_ref().map(|t| VueTicketCite {
            numero: t.numero.clone(),
            source: t.source_id.clone(),
            seq: t.seq,
        })
    };
    let annulable = annulation != Some(false)
        && c.etat != EtatCommandeWeb::Annulee
        && match c.mode {
            ModePaiementWeb::EnLigne => c.ticket.is_some(),
            ModePaiementWeb::AuRetrait => !c.etat.est_close() && suivi.reservee_par.is_none(),
        };
    Ok(Some(VueDetail {
        resume: vue_commande(&c, annulation),
        lignes: c
            .lignes
            .iter()
            .map(|l| {
                (
                    l.libelle.clone(),
                    format::quantite(l.quantite_milli),
                    format::montant(l.total_ttc),
                )
            })
            .collect(),
        client: c
            .client
            .as_ref()
            .filter(|_| coordonnees)
            .map(|k| format!("{} — {}", k.nom, k.telephone)),
        ticket: ticket(&c.ticket),
        ticket_annulation: ticket(&c.annulation),
        historique: historique
            .into_iter()
            .map(|(quand, fait, acteur, motif)| (local(quand), fait, acteur, motif))
            .collect(),
        paiements: suivi
            .paiements
            .into_iter()
            .map(|p| {
                let sens = if p.sens == "DEBIT" {
                    "Paiement"
                } else {
                    "Remboursement"
                };
                (
                    p.transaction_id,
                    sens,
                    p.phase,
                    format::montant(p.montant),
                    local(p.horodatage),
                )
            })
            .collect(),
        reservee_par: suivi.reservee_par.filter(|_| !c.etat.est_close()),
        annulable,
        remboursement: c.mode == ModePaiementWeb::EnLigne,
    }))
}

/// Règle de créneaux affichée et saisie.
#[derive(Debug, Serialize)]
pub struct VueCreneau {
    /// Jour ISO (1 : lundi).
    pub jour: u8,
    /// Ouverture `HH:MM`.
    pub debut: String,
    /// Fermeture `HH:MM`.
    pub fin: String,
    /// Durée d'un créneau (minutes).
    pub duree: String,
    /// Commandes par créneau.
    pub capacite: String,
    /// Délai minimal avant le créneau (minutes).
    pub delai: String,
}

/// Réglages affichés.
#[derive(Debug, Serialize)]
pub struct VueReglages {
    /// Site.
    pub site: String,
    /// Établissement de retrait.
    pub etablissement: String,
    /// Libellé.
    pub libelle: String,
    /// Site actif.
    pub actif: bool,
    /// Le site prend des commandes.
    pub ouvert: bool,
    /// Version des réglages.
    pub version: u32,
    /// Créneaux.
    pub creneaux: Vec<VueCreneau>,
    /// Version des textes (0 : jamais saisis).
    pub version_textes: u32,
    /// Mentions légales.
    pub mentions_legales: String,
    /// Conditions de vente.
    pub conditions_vente: String,
    /// Allergènes.
    pub information_allergenes: String,
}

fn vue_creneau(r: &RegleCreneau) -> VueCreneau {
    VueCreneau {
        jour: r.jour_semaine,
        debut: heure_texte(r.debut_min),
        fin: heure_texte(r.fin_min),
        duree: r.duree_min.to_string(),
        capacite: r.capacite.to_string(),
        delai: r.delai_min.to_string(),
    }
}

/// Page des réglages.
#[must_use]
pub fn vue_reglages(r: Reglages) -> VueReglages {
    let ouvert = r.ouvert();
    let textes = r.textes.unwrap_or(TextesSite {
        mentions_legales: String::new(),
        conditions_vente: String::new(),
        information_allergenes: String::new(),
    });
    let d = r.site.definition;
    VueReglages {
        ouvert,
        creneaux: d.creneaux.iter().map(vue_creneau).collect(),
        site: d.site,
        etablissement: d.etablissement,
        libelle: d.libelle,
        actif: d.actif,
        version: r.site.version,
        version_textes: r.version_textes,
        mentions_legales: textes.mentions_legales,
        conditions_vente: textes.conditions_vente,
        information_allergenes: textes.information_allergenes,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn heures_saisies() {
        assert_eq!(heure("00:00").unwrap(), 0);
        assert_eq!(heure(" 11:45 ").unwrap(), 705);
        assert_eq!(heure("24:00").unwrap(), 1440);
        for faux in ["", "9:00", "24:01", "12:60", "12h00", "+1:00", "1200"] {
            assert!(heure(faux).is_err(), "{faux}");
        }
    }

    #[test]
    fn instants_a_l_heure_de_paris() {
        let h = |t: &str| Horodatage::depuis_rfc3339(t).unwrap();
        assert_eq!(local(h("2027-01-04T23:30:00.000Z")), "05/01/2027 00:30");
        assert_eq!(local(h("2027-07-05T10:00:00.000Z")), "05/07/2027 12:00");
    }
}
