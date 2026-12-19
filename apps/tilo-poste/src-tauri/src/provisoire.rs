//! **Adaptateur PROVISOIRE en mémoire** du contrat [`ServicePoste`].
//!
//! ⚠ À REMPLACER par la crate `tilo-poste-noyau` (service applicatif réel : stockage SQLite en
//! ajout seul via `tilo-store-local`, scellement `tilo-scellement` / `tilo-fiscal`, JET chaîné,
//! file d'envoi `tilo-sync`). Cet adaptateur sert uniquement à faire tourner les écrans :
//!
//! - rien n'est persisté, chaîné ni signé : aucune valeur probante (`provisoire = true` dans
//!   l'état renvoyé au front, empreintes à `None`) ;
//! - les montants sont toutefois calculés par les fonctions normatives de `tilo-domain`
//!   (arrondi unique, brut de ligne, pourcentage, TVA base TTC, plus fort reste) : le front ne
//!   calcule rien ;
//! - les événements qui iraient au JET sont seulement **simulés** dans [`AdaptateurMemoire::journal`] ;
//! - catalogue et opérateurs de démonstration codés en dur (PIN en clair : démonstration
//!   seulement, le noyau réel stockera une dérivation conforme à l'ADR 0001).
//!
//! Le mode formation dispose d'un espace complètement séparé (tickets, sessions, numérotation
//! `F-…`, grand total) : il n'a aucun effet sur les totaux réels (CLAUDE.md règle 4).

use std::collections::{BTreeMap, BTreeSet};

use tilo_domain::calcul::{MontantsLigne, brut, montants_depuis_ttc, pourcentage, repartir};
use tilo_domain::erreurs::{ErreurCalcul, ErreurValeur};
use tilo_domain::valeurs::{Montant, Quantite, TauxTva};

use crate::contrat::{
    ArticleVue, CibleRemise, ClotureZVue, CodeErreur, DemandeCorrection, DemandeMouvement,
    DemandeReglement, DemandeRemise, ErreurContrat, EtatPosteVue, EtatSynchro,
    EvaluationReglementsVue, LigneComptage, LigneVue, ModeVue, MouvementVue, MoyenPaiement,
    NatureCorrection, NatureMouvement, NatureRemise, NatureTicket, OperateurVue, PanierVue,
    RapportFermetureVue, ReglementVue, RoleVue, ServicePoste, SessionVue, SynchroVue,
    TicketResumeVue, TicketVue, TotalMoyenVue, VERSION_CONTRAT, VentilationTvaVue,
};

/// Fournit l'horodatage courant (RFC 3339). Injectée pour des tests déterministes.
pub type Horloge = Box<dyn Fn() -> String + Send>;

/// Nombre maximal de tickets renvoyés par `lister_tickets`.
const TICKETS_LISTES: usize = 50;

fn erreur(code: CodeErreur, message: impl Into<String>) -> ErreurContrat {
    ErreurContrat::nouvelle(code, message)
}

impl From<ErreurCalcul> for ErreurContrat {
    fn from(e: ErreurCalcul) -> Self {
        match e {
            ErreurCalcul::RemiseSuperieureAuBrut => {
                erreur(CodeErreur::RemiseInvalide, "remise supérieure au montant")
            }
            autre => erreur(CodeErreur::Interne, format!("calcul impossible : {autre}")),
        }
    }
}

impl From<ErreurValeur> for ErreurContrat {
    fn from(e: ErreurValeur) -> Self {
        erreur(
            CodeErreur::MontantInvalide,
            format!("valeur invalide : {e}"),
        )
    }
}

/// Horloge système (UTC, RFC 3339).
pub fn horloge_systeme() -> Horloge {
    Box::new(|| {
        time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_else(|_| String::from("horodatage-indisponible"))
    })
}

/// Version logicielle : semver de la crate + hash de build (TECH-VERS-01), `dev` hors CI.
pub fn version_logicielle() -> String {
    format!(
        "{}+{}",
        env!("CARGO_PKG_VERSION"),
        option_env!("TILO_BUILD_HASH").unwrap_or("dev")
    )
}

struct Article {
    id: &'static str,
    libelle: &'static str,
    categorie: &'static str,
    prix: Montant,
    taux: TauxTva,
}

struct Operateur {
    id: &'static str,
    nom: &'static str,
    role: RoleVue,
    pin: &'static str,
}

struct LignePanier {
    id: u32,
    article: usize,
    quantite: Quantite,
    remise: NatureRemise,
}

struct Panier {
    lignes: Vec<LignePanier>,
    prochain_id: u32,
    remise_ticket: NatureRemise,
}

impl Default for Panier {
    fn default() -> Self {
        Self {
            lignes: Vec::new(),
            prochain_id: 1,
            remise_ticket: NatureRemise::Aucune,
        }
    }
}

struct Session {
    id: String,
    ouverte_le: String,
    fond: Montant,
    nb_tickets: u32,
    total_ttc: Montant,
    par_moyen: BTreeMap<MoyenPaiement, Montant>,
    apports: Montant,
    retraits: Montant,
}

struct TicketEnr {
    vue: TicketVue,
    lignes_corrigees: BTreeSet<u32>,
    nb_duplicatas: u32,
}

/// Espace de travail d'un mode (réel ou formation), totalement séparé de l'autre.
struct EspaceMode {
    source: &'static str,
    session: Option<Session>,
    panier: Panier,
    tickets: Vec<TicketEnr>,
    seq_ticket: u64,
    seq_session: u64,
    seq_mouvement: u64,
    seq_z: u64,
    debut_periode: usize,
    grand_total: Montant,
}

impl EspaceMode {
    fn nouveau(source: &'static str) -> Self {
        Self {
            source,
            session: None,
            panier: Panier::default(),
            tickets: Vec::new(),
            seq_ticket: 0,
            seq_session: 0,
            seq_mouvement: 0,
            seq_z: 0,
            debut_periode: 0,
            grand_total: Montant::ZERO,
        }
    }
}

/// Événement qui serait inscrit au JET par le noyau réel (ici simplement mémorisé).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EvenementSimule {
    /// Code de l'événement (catalogue JET, INA).
    pub code: &'static str,
    /// Horodatage.
    pub horodatage: String,
    /// Mode concerné.
    pub mode: ModeVue,
    /// Détail libre.
    pub detail: String,
}

/// Résultat du calcul d'un panier.
struct Calcul {
    lignes: Vec<LigneVue>,
    remise_ticket: Montant,
    totaux: MontantsLigne,
    ventilation: BTreeMap<u16, MontantsLigne>,
}

/// Adaptateur provisoire en mémoire (voir la documentation du module).
pub struct AdaptateurMemoire {
    etablissement: &'static str,
    articles: Vec<Article>,
    operateurs: Vec<Operateur>,
    operateur: Option<usize>,
    mode: ModeVue,
    reel: EspaceMode,
    formation: EspaceMode,
    horloge: Horloge,
    journal: Vec<EvenementSimule>,
}

fn article(
    id: &'static str,
    libelle: &'static str,
    categorie: &'static str,
    prix: i64,
    taux_pb: u16,
) -> Result<Article, ErreurContrat> {
    Ok(Article {
        id,
        libelle,
        categorie,
        prix: Montant::depuis_centimes(prix)?,
        taux: TauxTva::depuis_points_de_base(taux_pb)?,
    })
}

fn ventilation_vue(v: &BTreeMap<u16, MontantsLigne>) -> Vec<VentilationTvaVue> {
    v.iter()
        .map(|(taux, m)| VentilationTvaVue {
            taux_tva_pb: *taux,
            ht_centimes: m.ht.centimes(),
            tva_centimes: m.tva.centimes(),
            ttc_centimes: m.ttc.centimes(),
        })
        .collect()
}

fn ajouter_au_moyen(
    carte: &mut BTreeMap<MoyenPaiement, Montant>,
    moyen: MoyenPaiement,
    montant: Montant,
) -> Result<(), ErreurContrat> {
    let actuel = carte.get(&moyen).copied().unwrap_or(Montant::ZERO);
    carte.insert(moyen, actuel.checked_add(montant)?);
    Ok(())
}

fn par_moyen_vue(carte: &BTreeMap<MoyenPaiement, Montant>) -> Vec<TotalMoyenVue> {
    carte
        .iter()
        .map(|(moyen, m)| TotalMoyenVue {
            moyen: *moyen,
            montant_centimes: m.centimes(),
        })
        .collect()
}

fn montant_remise(nature: NatureRemise, base: Montant) -> Result<Montant, ErreurContrat> {
    match nature {
        NatureRemise::Aucune => Ok(Montant::ZERO),
        NatureRemise::Pourcentage { points_de_base } => {
            if points_de_base == 0 || points_de_base > 10_000 {
                return Err(erreur(
                    CodeErreur::RemiseInvalide,
                    "le pourcentage de remise doit être compris entre 0,01 % et 100 %",
                ));
            }
            Ok(pourcentage(base, points_de_base)?)
        }
        NatureRemise::Montant { centimes } => {
            let m = Montant::depuis_centimes(centimes)?;
            if !m.est_positif() {
                return Err(erreur(
                    CodeErreur::RemiseInvalide,
                    "le montant de la remise doit être positif",
                ));
            }
            if m.checked_sub(base)?.est_positif() {
                return Err(erreur(
                    CodeErreur::RemiseInvalide,
                    "la remise dépasse le montant concerné",
                ));
            }
            Ok(m)
        }
    }
}

fn exiger_motif(motif: &str) -> Result<String, ErreurContrat> {
    let m = motif.trim();
    if m.is_empty() {
        return Err(erreur(
            CodeErreur::OperationRefusee,
            "un motif est obligatoire",
        ));
    }
    Ok(m.to_owned())
}

impl AdaptateurMemoire {
    /// Adaptateur de démonstration : catalogue et opérateurs codés en dur, horloge système.
    pub fn demonstration() -> Result<Self, ErreurContrat> {
        Self::avec_horloge(horloge_systeme())
    }

    /// Adaptateur de démonstration avec une horloge donnée.
    pub fn avec_horloge(horloge: Horloge) -> Result<Self, ErreurContrat> {
        let articles = vec![
            article("cafe", "Café", "Boissons", 180, 1000)?,
            article("the", "Thé", "Boissons", 250, 1000)?,
            article("jus", "Jus d'orange", "Boissons", 350, 1000)?,
            article("eau", "Eau 50 cl à emporter", "Boissons", 150, 550)?,
            article("croissant", "Croissant", "Viennoiseries", 130, 550)?,
            article("pain-choc", "Pain au chocolat", "Viennoiseries", 140, 550)?,
            article("cookie", "Cookie", "Viennoiseries", 220, 550)?,
            article("baguette", "Baguette", "Boulangerie", 110, 550)?,
            article("sandwich", "Sandwich jambon-beurre", "Snacking", 550, 1000)?,
            article("salade", "Salade composée", "Snacking", 890, 1000)?,
            article("mug", "Mug Tilo", "Boutique", 1200, 2000)?,
            article("cabas", "Sac cabas", "Boutique", 350, 2000)?,
        ];
        let operateurs = vec![
            Operateur {
                id: "op-1",
                nom: "Camille Martin",
                role: RoleVue::Caissier,
                pin: "1234",
            },
            Operateur {
                id: "op-2",
                nom: "Dominique Durand",
                role: RoleVue::Responsable,
                pin: "9876",
            },
        ];
        Ok(Self {
            etablissement: "E001",
            articles,
            operateurs,
            operateur: None,
            mode: ModeVue::Reel,
            reel: EspaceMode::nouveau("P01"),
            formation: EspaceMode::nouveau("F01"),
            horloge,
            journal: Vec::new(),
        })
    }

    /// Événements simulés (ce que le noyau réel inscrirait au JET).
    pub fn journal(&self) -> &[EvenementSimule] {
        &self.journal
    }

    fn espace(&self) -> &EspaceMode {
        match self.mode {
            ModeVue::Reel => &self.reel,
            ModeVue::Formation => &self.formation,
        }
    }

    fn espace_mut(&mut self) -> &mut EspaceMode {
        match self.mode {
            ModeVue::Reel => &mut self.reel,
            ModeVue::Formation => &mut self.formation,
        }
    }

    fn tracer(&mut self, code: &'static str, detail: impl Into<String>) {
        let horodatage = (self.horloge)();
        self.journal.push(EvenementSimule {
            code,
            horodatage,
            mode: self.mode,
            detail: detail.into(),
        });
    }

    fn operateur(&self) -> Result<&Operateur, ErreurContrat> {
        self.operateur
            .and_then(|i| self.operateurs.get(i))
            .ok_or_else(|| erreur(CodeErreur::NonConnecte, "aucun opérateur connecté"))
    }

    fn exiger_responsable(&self) -> Result<(), ErreurContrat> {
        if self.operateur()?.role != RoleVue::Responsable {
            return Err(erreur(
                CodeErreur::DroitsInsuffisants,
                "opération réservée à un responsable",
            ));
        }
        Ok(())
    }

    fn exiger_session(&self) -> Result<(), ErreurContrat> {
        self.operateur()?;
        if self.espace().session.is_none() {
            return Err(erreur(CodeErreur::SessionAbsente, "aucune session ouverte"));
        }
        Ok(())
    }

    fn session_mut(&mut self) -> Result<&mut Session, ErreurContrat> {
        self.espace_mut()
            .session
            .as_mut()
            .ok_or_else(|| erreur(CodeErreur::SessionAbsente, "aucune session ouverte"))
    }

    fn calculer(&self, panier: &Panier) -> Result<Calcul, ErreurContrat> {
        let mut bruts = Vec::with_capacity(panier.lignes.len());
        for l in &panier.lignes {
            let art = self
                .articles
                .get(l.article)
                .ok_or_else(|| erreur(CodeErreur::Interne, "article de ligne introuvable"))?;
            let b = brut(art.prix, l.quantite)?;
            let r = montant_remise(l.remise, b)?;
            bruts.push((l, art, b, r, b.checked_sub(r)?));
        }
        let total_net = Montant::somme(bruts.iter().map(|x| x.4))?;
        let remise_ticket = montant_remise(panier.remise_ticket, total_net)?;
        let parts = if remise_ticket.est_nul() {
            vec![Montant::ZERO; bruts.len()]
        } else {
            let poids: Vec<i64> = bruts.iter().map(|x| x.4.centimes()).collect();
            repartir(remise_ticket, &poids)?
        };
        let mut lignes = Vec::with_capacity(bruts.len());
        let mut totaux = MontantsLigne::ZERO;
        let mut ventilation: BTreeMap<u16, MontantsLigne> = BTreeMap::new();
        for ((l, art, b, r, net), part) in bruts.into_iter().zip(parts) {
            let final_ttc = net.checked_sub(part)?;
            let m = montants_depuis_ttc(final_ttc, art.taux)?;
            totaux = totaux.checked_add(m)?;
            let taux = art.taux.points_de_base();
            let cumul = ventilation
                .get(&taux)
                .copied()
                .unwrap_or(MontantsLigne::ZERO);
            ventilation.insert(taux, cumul.checked_add(m)?);
            lignes.push(LigneVue {
                id: l.id,
                article_id: art.id.to_owned(),
                libelle: art.libelle.to_owned(),
                quantite_milliemes: l.quantite.milliemes(),
                prix_unitaire_centimes: art.prix.centimes(),
                brut_centimes: b.centimes(),
                remise_centimes: r.centimes(),
                montant_ttc_centimes: final_ttc.centimes(),
                taux_tva_pb: taux,
            });
        }
        Ok(Calcul {
            lignes,
            remise_ticket,
            totaux,
            ventilation,
        })
    }

    fn panier_vue(&self) -> Result<PanierVue, ErreurContrat> {
        let c = self.calculer(&self.espace().panier)?;
        Ok(PanierVue {
            lignes: c.lignes,
            remise_ticket_centimes: c.remise_ticket.centimes(),
            total_ht_centimes: c.totaux.ht.centimes(),
            total_tva_centimes: c.totaux.tva.centimes(),
            total_ttc_centimes: c.totaux.ttc.centimes(),
            ventilation_tva: ventilation_vue(&c.ventilation),
        })
    }

    fn session_vue(&self) -> Option<SessionVue> {
        self.espace().session.as_ref().map(|s| SessionVue {
            id: s.id.clone(),
            ouverte_le: s.ouverte_le.clone(),
            fond_centimes: s.fond.centimes(),
            nb_tickets: s.nb_tickets,
            total_ttc_centimes: s.total_ttc.centimes(),
        })
    }

    fn evaluer(
        total: Montant,
        reglements: &[DemandeReglement],
    ) -> Result<EvaluationReglementsVue, ErreurContrat> {
        let mut regle = Montant::ZERO;
        let mut hors_especes = Montant::ZERO;
        let mut especes = Montant::ZERO;
        let mut message = None;
        for r in reglements {
            let m = Montant::depuis_centimes(r.montant_centimes)?;
            if !m.est_positif() {
                message = Some(String::from(
                    "chaque règlement doit être strictement positif",
                ));
            }
            regle = regle.checked_add(m)?;
            if r.moyen == MoyenPaiement::Especes {
                especes = especes.checked_add(m)?;
            } else {
                hors_especes = hors_especes.checked_add(m)?;
            }
        }
        if message.is_none() && hors_especes.checked_sub(total)?.est_positif() {
            message = Some(String::from(
                "les règlements hors espèces dépassent le total : seules les espèces donnent lieu à un rendu",
            ));
        }
        let ecart = regle.checked_sub(total)?;
        let reste = if ecart.est_negatif() {
            -ecart
        } else {
            Montant::ZERO
        };
        let rendu = if ecart.est_positif() {
            ecart
        } else {
            Montant::ZERO
        };
        if message.is_none() && rendu.checked_sub(especes)?.est_positif() {
            message = Some(String::from("le rendu dépasse les espèces remises"));
        }
        if message.is_none() && reste.est_positif() {
            message = Some(String::from("le total n'est pas entièrement réglé"));
        }
        Ok(EvaluationReglementsVue {
            total_du_centimes: total.centimes(),
            total_regle_centimes: regle.centimes(),
            reste_du_centimes: reste.centimes(),
            rendu_centimes: rendu.centimes(),
            validable: message.is_none(),
            message,
        })
    }

    fn prochain_numero(&mut self) -> String {
        let etab = self.etablissement;
        let esp = self.espace_mut();
        esp.seq_ticket += 1;
        format!("{etab}-{}-{:06}", esp.source, esp.seq_ticket)
    }

    fn ticket(&self, numero: &str) -> Result<&TicketEnr, ErreurContrat> {
        self.espace()
            .tickets
            .iter()
            .find(|t| t.vue.numero == numero)
            .ok_or_else(|| {
                erreur(
                    CodeErreur::TicketInconnu,
                    format!("ticket {numero} inconnu"),
                )
            })
    }

    fn enregistrer_ticket(&mut self, vue: TicketVue) -> Result<(), ErreurContrat> {
        let total = Montant::depuis_centimes(vue.total_ttc_centimes)?;
        let rendu = Montant::depuis_centimes(vue.rendu_centimes)?;
        let session = self.session_mut()?;
        session.nb_tickets += 1;
        session.total_ttc = session.total_ttc.checked_add(total)?;
        for r in &vue.reglements {
            ajouter_au_moyen(
                &mut session.par_moyen,
                r.moyen,
                Montant::depuis_centimes(r.montant_centimes)?,
            )?;
        }
        if rendu.est_positif() {
            ajouter_au_moyen(&mut session.par_moyen, MoyenPaiement::Especes, -rendu)?;
        }
        self.espace_mut().tickets.push(TicketEnr {
            vue,
            lignes_corrigees: BTreeSet::new(),
            nb_duplicatas: 0,
        });
        Ok(())
    }
}

impl ServicePoste for AdaptateurMemoire {
    fn etat_poste(&self) -> Result<EtatPosteVue, ErreurContrat> {
        Ok(EtatPosteVue {
            version_contrat: VERSION_CONTRAT,
            version_logicielle: version_logicielle(),
            etablissement: self.etablissement.to_owned(),
            poste: self.espace().source.to_owned(),
            mode: self.mode,
            operateur: self.operateur().ok().map(|o| OperateurVue {
                id: o.id.to_owned(),
                nom: o.nom.to_owned(),
                role: o.role,
            }),
            session: self.session_vue(),
            panier: self.panier_vue()?,
            synchro: self.etat_synchronisation()?,
            provisoire: true,
        })
    }

    fn lister_articles(&self) -> Result<Vec<ArticleVue>, ErreurContrat> {
        Ok(self
            .articles
            .iter()
            .map(|a| ArticleVue {
                id: a.id.to_owned(),
                libelle: a.libelle.to_owned(),
                categorie: a.categorie.to_owned(),
                prix_ttc_centimes: a.prix.centimes(),
                taux_tva_pb: a.taux.points_de_base(),
            })
            .collect())
    }

    fn connexion_pin(&mut self, pin: &str) -> Result<OperateurVue, ErreurContrat> {
        let valide = (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit());
        let trouve = if valide {
            self.operateurs.iter().position(|o| o.pin == pin)
        } else {
            None
        };
        let Some(i) = trouve else {
            self.tracer("CONNEXION_ECHEC", "code PIN refusé");
            return Err(erreur(CodeErreur::PinInvalide, "code PIN incorrect"));
        };
        self.operateur = Some(i);
        let o = self.operateur()?;
        let vue = OperateurVue {
            id: o.id.to_owned(),
            nom: o.nom.to_owned(),
            role: o.role,
        };
        self.tracer("CONNEXION", vue.id.clone());
        Ok(vue)
    }

    fn deconnexion(&mut self) -> Result<(), ErreurContrat> {
        let id = self.operateur()?.id;
        self.tracer("DECONNEXION", id);
        self.operateur = None;
        Ok(())
    }

    fn ouvrir_session(&mut self, fond_centimes: i64) -> Result<SessionVue, ErreurContrat> {
        self.operateur()?;
        let fond = Montant::depuis_centimes(fond_centimes)?;
        if fond.est_negatif() {
            return Err(erreur(
                CodeErreur::MontantInvalide,
                "fond de caisse négatif",
            ));
        }
        if self.espace().session.is_some() {
            return Err(erreur(
                CodeErreur::SessionDejaOuverte,
                "une session est déjà ouverte",
            ));
        }
        let ouverte_le = (self.horloge)();
        let esp = self.espace_mut();
        esp.seq_session += 1;
        let id = format!("{}-S{:04}", esp.source, esp.seq_session);
        esp.session = Some(Session {
            id: id.clone(),
            ouverte_le,
            fond,
            nb_tickets: 0,
            total_ttc: Montant::ZERO,
            par_moyen: BTreeMap::new(),
            apports: Montant::ZERO,
            retraits: Montant::ZERO,
        });
        self.tracer("OUVERTURE_SESSION", format!("{id} fond {fond}"));
        self.session_vue()
            .ok_or_else(|| erreur(CodeErreur::Interne, "session introuvable"))
    }

    fn ajouter_ligne(
        &mut self,
        article_id: &str,
        quantite_milliemes: i64,
    ) -> Result<PanierVue, ErreurContrat> {
        self.exiger_session()?;
        let quantite = Quantite::depuis_milliemes(quantite_milliemes)?;
        if !quantite.est_positive() {
            return Err(erreur(
                CodeErreur::MontantInvalide,
                "quantité nulle ou négative",
            ));
        }
        let idx = self
            .articles
            .iter()
            .position(|a| a.id == article_id)
            .ok_or_else(|| {
                erreur(
                    CodeErreur::ArticleInconnu,
                    format!("article {article_id} inconnu"),
                )
            })?;
        let panier = &mut self.espace_mut().panier;
        if let Some(l) = panier
            .lignes
            .iter_mut()
            .find(|l| l.article == idx && l.remise == NatureRemise::Aucune)
        {
            l.quantite = l.quantite.checked_add(quantite)?;
        } else {
            let id = panier.prochain_id;
            panier.prochain_id += 1;
            panier.lignes.push(LignePanier {
                id,
                article: idx,
                quantite,
                remise: NatureRemise::Aucune,
            });
        }
        self.panier_vue()
    }

    fn retirer_ligne(&mut self, ligne_id: u32) -> Result<PanierVue, ErreurContrat> {
        self.exiger_session()?;
        let panier = &mut self.espace_mut().panier;
        let avant = panier.lignes.len();
        panier.lignes.retain(|l| l.id != ligne_id);
        if panier.lignes.len() == avant {
            return Err(erreur(CodeErreur::LigneInconnue, "ligne inconnue"));
        }
        if panier.lignes.is_empty() {
            panier.remise_ticket = NatureRemise::Aucune;
        }
        if self.calculer(&self.espace().panier).is_err() {
            // Une remise de ticket en montant peut dépasser le nouveau total : elle est retirée.
            self.espace_mut().panier.remise_ticket = NatureRemise::Aucune;
        }
        self.panier_vue()
    }

    fn appliquer_remise(&mut self, demande: &DemandeRemise) -> Result<PanierVue, ErreurContrat> {
        self.exiger_session()?;
        let panier = &mut self.espace_mut().panier;
        let precedente = match demande.cible {
            CibleRemise::Ticket => {
                if panier.lignes.is_empty() {
                    return Err(erreur(CodeErreur::PanierVide, "le panier est vide"));
                }
                std::mem::replace(&mut panier.remise_ticket, demande.nature)
            }
            CibleRemise::Ligne { ligne_id } => {
                let l = panier
                    .lignes
                    .iter_mut()
                    .find(|l| l.id == ligne_id)
                    .ok_or_else(|| erreur(CodeErreur::LigneInconnue, "ligne inconnue"))?;
                std::mem::replace(&mut l.remise, demande.nature)
            }
        };
        match self.calculer(&self.espace().panier) {
            Ok(_) => self.panier_vue(),
            Err(e) => {
                let panier = &mut self.espace_mut().panier;
                match demande.cible {
                    CibleRemise::Ticket => panier.remise_ticket = precedente,
                    CibleRemise::Ligne { ligne_id } => {
                        if let Some(l) = panier.lignes.iter_mut().find(|l| l.id == ligne_id) {
                            l.remise = precedente;
                        }
                    }
                }
                Err(e)
            }
        }
    }

    fn vider_panier(&mut self) -> Result<PanierVue, ErreurContrat> {
        self.operateur()?;
        let nb = self.espace().panier.lignes.len();
        self.espace_mut().panier = Panier::default();
        if nb > 0 {
            self.tracer("PANIER_ABANDONNE", format!("{nb} ligne(s)"));
        }
        self.panier_vue()
    }

    fn evaluer_reglements(
        &self,
        reglements: &[DemandeReglement],
    ) -> Result<EvaluationReglementsVue, ErreurContrat> {
        let c = self.calculer(&self.espace().panier)?;
        Self::evaluer(c.totaux.ttc, reglements)
    }

    fn valider_vente(
        &mut self,
        reglements: &[DemandeReglement],
    ) -> Result<TicketVue, ErreurContrat> {
        self.exiger_session()?;
        if self.espace().panier.lignes.is_empty() {
            return Err(erreur(CodeErreur::PanierVide, "le panier est vide"));
        }
        let c = self.calculer(&self.espace().panier)?;
        let eval = Self::evaluer(c.totaux.ttc, reglements)?;
        if !eval.validable {
            let code = if eval.reste_du_centimes > 0 {
                CodeErreur::ReglementInsuffisant
            } else {
                CodeErreur::ReglementInvalide
            };
            return Err(erreur(code, eval.message.unwrap_or_default()));
        }
        let operateur = self.operateur()?.nom.to_owned();
        let numero = self.prochain_numero();
        let vue = TicketVue {
            numero,
            nature: NatureTicket::Vente,
            horodatage: (self.horloge)(),
            operateur,
            lignes: c.lignes,
            remise_ticket_centimes: c.remise_ticket.centimes(),
            total_ht_centimes: c.totaux.ht.centimes(),
            total_tva_centimes: c.totaux.tva.centimes(),
            total_ttc_centimes: c.totaux.ttc.centimes(),
            ventilation_tva: ventilation_vue(&c.ventilation),
            reglements: reglements
                .iter()
                .map(|r| ReglementVue {
                    moyen: r.moyen,
                    montant_centimes: r.montant_centimes,
                })
                .collect(),
            rendu_centimes: eval.rendu_centimes,
            reference_origine: None,
            motif: None,
            mention_duplicata: None,
            formation: self.mode == ModeVue::Formation,
            empreinte_courte: None,
        };
        self.enregistrer_ticket(vue.clone())?;
        self.espace_mut().panier = Panier::default();
        Ok(vue)
    }

    fn corriger_ticket(&mut self, demande: &DemandeCorrection) -> Result<TicketVue, ErreurContrat> {
        self.exiger_session()?;
        let motif = exiger_motif(&demande.motif)?;
        let origine = self.ticket(&demande.numero_ticket)?;
        if origine.vue.nature != NatureTicket::Vente {
            return Err(erreur(
                CodeErreur::OperationRefusee,
                "seul un ticket de vente peut être annulé ou retourné",
            ));
        }
        let (nature, choisies): (NatureTicket, Vec<&LigneVue>) = match &demande.nature {
            NatureCorrection::Annulation => {
                if !origine.lignes_corrigees.is_empty() {
                    return Err(erreur(
                        CodeErreur::OperationRefusee,
                        "ticket déjà annulé ou retourné en partie",
                    ));
                }
                (
                    NatureTicket::Annulation,
                    origine.vue.lignes.iter().collect(),
                )
            }
            NatureCorrection::Retour { ligne_ids } => {
                let uniques: BTreeSet<u32> = ligne_ids.iter().copied().collect();
                if uniques.is_empty() || uniques.len() != ligne_ids.len() {
                    return Err(erreur(
                        CodeErreur::OperationRefusee,
                        "lignes de retour invalides",
                    ));
                }
                let mut lignes = Vec::new();
                for id in &uniques {
                    if origine.lignes_corrigees.contains(id) {
                        return Err(erreur(CodeErreur::OperationRefusee, "ligne déjà retournée"));
                    }
                    let l = origine
                        .vue
                        .lignes
                        .iter()
                        .find(|l| l.id == *id)
                        .ok_or_else(|| erreur(CodeErreur::LigneInconnue, "ligne inconnue"))?;
                    lignes.push(l);
                }
                (NatureTicket::Retour, lignes)
            }
        };
        let mut totaux = MontantsLigne::ZERO;
        let mut ventilation: BTreeMap<u16, MontantsLigne> = BTreeMap::new();
        let mut lignes = Vec::with_capacity(choisies.len());
        for l in &choisies {
            let ttc = -Montant::depuis_centimes(l.montant_ttc_centimes)?;
            // Arrondi symétrique : l'inverse exact de la ligne d'origine (I-VEN-12).
            let m = montants_depuis_ttc(ttc, TauxTva::depuis_points_de_base(l.taux_tva_pb)?)?;
            totaux = totaux.checked_add(m)?;
            let cumul = ventilation
                .get(&l.taux_tva_pb)
                .copied()
                .unwrap_or(MontantsLigne::ZERO);
            ventilation.insert(l.taux_tva_pb, cumul.checked_add(m)?);
            lignes.push(LigneVue {
                quantite_milliemes: -l.quantite_milliemes,
                brut_centimes: -l.brut_centimes,
                remise_centimes: -l.remise_centimes,
                montant_ttc_centimes: ttc.centimes(),
                ..(*l).clone()
            });
        }
        let remise_ticket = if nature == NatureTicket::Annulation {
            -origine.vue.remise_ticket_centimes
        } else {
            0
        };
        let ids: Vec<u32> = choisies.iter().map(|l| l.id).collect();
        let origine_numero = origine.vue.numero.clone();
        let operateur = self.operateur()?.nom.to_owned();
        let numero = self.prochain_numero();
        let vue = TicketVue {
            numero: numero.clone(),
            nature,
            horodatage: (self.horloge)(),
            operateur,
            lignes,
            remise_ticket_centimes: remise_ticket,
            total_ht_centimes: totaux.ht.centimes(),
            total_tva_centimes: totaux.tva.centimes(),
            total_ttc_centimes: totaux.ttc.centimes(),
            ventilation_tva: ventilation_vue(&ventilation),
            reglements: vec![ReglementVue {
                moyen: demande.moyen_remboursement,
                montant_centimes: totaux.ttc.centimes(),
            }],
            rendu_centimes: 0,
            reference_origine: Some(origine_numero.clone()),
            motif: Some(motif.clone()),
            mention_duplicata: None,
            formation: self.mode == ModeVue::Formation,
            empreinte_courte: None,
        };
        self.enregistrer_ticket(vue.clone())?;
        if let Some(t) = self
            .espace_mut()
            .tickets
            .iter_mut()
            .find(|t| t.vue.numero == origine_numero)
        {
            t.lignes_corrigees.extend(ids);
        }
        let code = if nature == NatureTicket::Annulation {
            "ANNULATION"
        } else {
            "RETOUR"
        };
        self.tracer(code, format!("{numero} corrige {origine_numero} : {motif}"));
        Ok(vue)
    }

    fn lister_tickets(&self) -> Result<Vec<TicketResumeVue>, ErreurContrat> {
        Ok(self
            .espace()
            .tickets
            .iter()
            .rev()
            .take(TICKETS_LISTES)
            .map(|t| TicketResumeVue {
                numero: t.vue.numero.clone(),
                nature: t.vue.nature,
                horodatage: t.vue.horodatage.clone(),
                total_ttc_centimes: t.vue.total_ttc_centimes,
                corrige: !t.lignes_corrigees.is_empty(),
            })
            .collect())
    }

    fn consulter_ticket(&self, numero: &str) -> Result<TicketVue, ErreurContrat> {
        self.operateur()?;
        Ok(self.ticket(numero)?.vue.clone())
    }

    fn duplicata(&mut self, numero: &str) -> Result<TicketVue, ErreurContrat> {
        self.operateur()?;
        self.ticket(numero)?;
        let t = self
            .espace_mut()
            .tickets
            .iter_mut()
            .find(|t| t.vue.numero == numero)
            .ok_or_else(|| erreur(CodeErreur::TicketInconnu, "ticket inconnu"))?;
        t.nb_duplicatas += 1;
        let mut vue = t.vue.clone();
        let n = t.nb_duplicatas;
        vue.mention_duplicata = Some(format!("DUPLICATA n° {n}"));
        self.tracer("DUPLICATA", format!("{numero} n° {n}"));
        Ok(vue)
    }

    fn mouvement_especes(
        &mut self,
        demande: &DemandeMouvement,
    ) -> Result<MouvementVue, ErreurContrat> {
        self.exiger_session()?;
        let motif = exiger_motif(&demande.motif)?;
        let montant = Montant::depuis_centimes(demande.montant_centimes)?;
        match demande.nature {
            NatureMouvement::OuvertureTiroir if !montant.est_nul() => {
                return Err(erreur(
                    CodeErreur::MontantInvalide,
                    "une ouverture de tiroir sans vente n'a pas de montant",
                ));
            }
            NatureMouvement::Apport | NatureMouvement::Retrait if !montant.est_positif() => {
                return Err(erreur(
                    CodeErreur::MontantInvalide,
                    "le montant doit être positif",
                ));
            }
            _ => {}
        }
        let horodatage = (self.horloge)();
        let session = self.session_mut()?;
        match demande.nature {
            NatureMouvement::Apport => session.apports = session.apports.checked_add(montant)?,
            NatureMouvement::Retrait => session.retraits = session.retraits.checked_add(montant)?,
            NatureMouvement::OuvertureTiroir => {}
        }
        let esp = self.espace_mut();
        esp.seq_mouvement += 1;
        let id = format!("{}-M{:05}", esp.source, esp.seq_mouvement);
        let code = match demande.nature {
            NatureMouvement::OuvertureTiroir => "OUVERTURE_TIROIR",
            _ => "MOUVEMENT_ESPECES",
        };
        self.tracer(code, format!("{id} {montant} : {motif}"));
        Ok(MouvementVue {
            id,
            nature: demande.nature,
            montant_centimes: montant.centimes(),
            motif,
            horodatage,
        })
    }

    fn evaluer_comptage(&self, lignes: &[LigneComptage]) -> Result<i64, ErreurContrat> {
        let mut total = Montant::ZERO;
        for l in lignes {
            if l.valeur_centimes <= 0 {
                return Err(erreur(
                    CodeErreur::MontantInvalide,
                    "valeur faciale invalide",
                ));
            }
            let produit = l
                .valeur_centimes
                .checked_mul(i64::from(l.quantite))
                .ok_or_else(|| erreur(CodeErreur::MontantInvalide, "comptage trop élevé"))?;
            total = total.checked_add(Montant::depuis_centimes(produit)?)?;
        }
        Ok(total.centimes())
    }

    fn fermer_session(
        &mut self,
        comptage: &[LigneComptage],
    ) -> Result<RapportFermetureVue, ErreurContrat> {
        self.exiger_session()?;
        if !self.espace().panier.lignes.is_empty() {
            return Err(erreur(CodeErreur::PanierNonVide, "un panier est en cours"));
        }
        let compte = Montant::depuis_centimes(self.evaluer_comptage(comptage)?)?;
        let session = self
            .espace_mut()
            .session
            .take()
            .ok_or_else(|| erreur(CodeErreur::SessionAbsente, "aucune session ouverte"))?;
        let especes = session
            .par_moyen
            .get(&MoyenPaiement::Especes)
            .copied()
            .unwrap_or(Montant::ZERO);
        let attendu = session
            .fond
            .checked_add(especes)?
            .checked_add(session.apports)?
            .checked_sub(session.retraits)?;
        let ecart = compte.checked_sub(attendu)?;
        self.tracer(
            "FERMETURE_SESSION",
            format!(
                "{} attendu {attendu} compté {compte} écart {ecart}",
                session.id
            ),
        );
        Ok(RapportFermetureVue {
            session_id: session.id,
            fond_centimes: session.fond.centimes(),
            especes_ventes_centimes: especes.centimes(),
            apports_centimes: session.apports.centimes(),
            retraits_centimes: session.retraits.centimes(),
            attendu_centimes: attendu.centimes(),
            compte_centimes: compte.centimes(),
            ecart_centimes: ecart.centimes(),
            par_moyen: par_moyen_vue(&session.par_moyen),
        })
    }

    fn cloture_z(&mut self) -> Result<ClotureZVue, ErreurContrat> {
        self.exiger_responsable()?;
        if self.espace().session.is_some() {
            return Err(erreur(
                CodeErreur::OperationRefusee,
                "fermez la session avant la clôture Z",
            ));
        }
        let mut nb_ventes = 0_u32;
        let mut nb_corrections = 0_u32;
        let mut totaux = MontantsLigne::ZERO;
        let mut ventilation: BTreeMap<u16, MontantsLigne> = BTreeMap::new();
        let mut par_moyen: BTreeMap<MoyenPaiement, Montant> = BTreeMap::new();
        let esp = self.espace();
        for t in esp.tickets.iter().skip(esp.debut_periode) {
            match t.vue.nature {
                NatureTicket::Vente => nb_ventes += 1,
                NatureTicket::Annulation | NatureTicket::Retour => nb_corrections += 1,
            }
            for v in &t.vue.ventilation_tva {
                let m = MontantsLigne {
                    ht: Montant::depuis_centimes(v.ht_centimes)?,
                    tva: Montant::depuis_centimes(v.tva_centimes)?,
                    ttc: Montant::depuis_centimes(v.ttc_centimes)?,
                };
                totaux = totaux.checked_add(m)?;
                let cumul = ventilation
                    .get(&v.taux_tva_pb)
                    .copied()
                    .unwrap_or(MontantsLigne::ZERO);
                ventilation.insert(v.taux_tva_pb, cumul.checked_add(m)?);
            }
            for r in &t.vue.reglements {
                ajouter_au_moyen(
                    &mut par_moyen,
                    r.moyen,
                    Montant::depuis_centimes(r.montant_centimes)?,
                )?;
            }
            let rendu = Montant::depuis_centimes(t.vue.rendu_centimes)?;
            if rendu.est_positif() {
                ajouter_au_moyen(&mut par_moyen, MoyenPaiement::Especes, -rendu)?;
            }
        }
        let horodatage = (self.horloge)();
        let etab = self.etablissement;
        let formation = self.mode == ModeVue::Formation;
        let esp = self.espace_mut();
        // Grand total perpétuel : cumulé, jamais remis à zéro (CLAUDE.md règle 5).
        esp.grand_total = esp.grand_total.checked_add(totaux.ttc)?;
        esp.seq_z += 1;
        esp.debut_periode = esp.tickets.len();
        let numero = format!("{etab}-{}-Z{:06}", esp.source, esp.seq_z);
        let gt = esp.grand_total;
        self.tracer(
            "CLOTURE_Z",
            format!("{numero} total {} GT {gt}", totaux.ttc),
        );
        Ok(ClotureZVue {
            numero,
            horodatage,
            nb_ventes,
            nb_corrections,
            total_ht_centimes: totaux.ht.centimes(),
            total_tva_centimes: totaux.tva.centimes(),
            total_ttc_centimes: totaux.ttc.centimes(),
            ventilation_tva: ventilation_vue(&ventilation),
            par_moyen: par_moyen_vue(&par_moyen),
            grand_total_perpetuel_centimes: gt.centimes(),
            formation,
            empreinte_courte: None,
        })
    }

    fn definir_mode_formation(&mut self, actif: bool) -> Result<EtatPosteVue, ErreurContrat> {
        self.exiger_responsable()?;
        if !self.espace().panier.lignes.is_empty() {
            return Err(erreur(
                CodeErreur::PanierNonVide,
                "terminez ou abandonnez le panier avant de changer de mode",
            ));
        }
        let cible = if actif {
            ModeVue::Formation
        } else {
            ModeVue::Reel
        };
        if cible != self.mode {
            // L'événement est tracé dans le journal du mode réel (CLAUDE.md règle 3).
            self.mode = ModeVue::Reel;
            let code = if actif {
                "MODE_FORMATION_ACTIVE"
            } else {
                "MODE_FORMATION_DESACTIVE"
            };
            self.tracer(code, "");
            self.mode = cible;
        }
        self.etat_poste()
    }

    fn etat_synchronisation(&self) -> Result<SynchroVue, ErreurContrat> {
        let en_attente = u32::try_from(self.reel.tickets.len()).unwrap_or(u32::MAX);
        Ok(SynchroVue {
            etat: EtatSynchro::HorsLigne,
            en_attente,
            derniere_synchro: None,
            message: format!(
                "Synchronisation non branchée (adaptateur provisoire) : {en_attente} ticket(s) réel(s) en attente"
            ),
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;

    fn adaptateur() -> AdaptateurMemoire {
        AdaptateurMemoire::avec_horloge(Box::new(|| String::from("2026-12-19T10:00:00Z"))).unwrap()
    }

    fn especes(c: i64) -> DemandeReglement {
        DemandeReglement {
            moyen: MoyenPaiement::Especes,
            montant_centimes: c,
        }
    }

    fn carte(c: i64) -> DemandeReglement {
        DemandeReglement {
            moyen: MoyenPaiement::CarteBancaire,
            montant_centimes: c,
        }
    }

    fn pret(a: &mut AdaptateurMemoire, pin: &str) {
        a.connexion_pin(pin).unwrap();
        a.ouvrir_session(10_000).unwrap();
    }

    #[test]
    fn pin_invalide_refuse_et_trace() {
        let mut a = adaptateur();
        assert_eq!(
            a.connexion_pin("0000").unwrap_err().code,
            CodeErreur::PinInvalide
        );
        assert_eq!(
            a.connexion_pin("12a4").unwrap_err().code,
            CodeErreur::PinInvalide
        );
        assert_eq!(a.journal()[0].code, "CONNEXION_ECHEC");
        assert_eq!(
            a.ajouter_ligne("cafe", 1000).unwrap_err().code,
            CodeErreur::NonConnecte
        );
    }

    #[test]
    fn vente_remise_rendu_et_ventilation() {
        let mut a = adaptateur();
        pret(&mut a, "1234");
        a.ajouter_ligne("cafe", 1000).unwrap();
        a.ajouter_ligne("cafe", 1000).unwrap(); // fusion : 2 cafés
        let p = a.ajouter_ligne("croissant", 3000).unwrap();
        assert_eq!(p.lignes.len(), 2);
        assert_eq!(p.total_ttc_centimes, 360 + 390);
        // Remise de ticket de 10 % répartie au plus fort reste.
        let p = a
            .appliquer_remise(&DemandeRemise {
                cible: CibleRemise::Ticket,
                nature: NatureRemise::Pourcentage {
                    points_de_base: 1000,
                },
            })
            .unwrap();
        assert_eq!(p.remise_ticket_centimes, 75);
        assert_eq!(p.total_ttc_centimes, 675);
        assert_eq!(
            p.total_ht_centimes + p.total_tva_centimes,
            p.total_ttc_centimes
        );
        let somme: i64 = p.ventilation_tva.iter().map(|v| v.ttc_centimes).sum();
        assert_eq!(somme, 675);
        // Carte au-delà du total : refusée ; espèces : rendu.
        let e = a.evaluer_reglements(&[carte(1000)]).unwrap();
        assert!(!e.validable);
        let e = a.evaluer_reglements(&[carte(175), especes(1000)]).unwrap();
        assert!(e.validable);
        assert_eq!(e.rendu_centimes, 500);
        let t = a.valider_vente(&[carte(175), especes(1000)]).unwrap();
        assert_eq!(t.numero, "E001-P01-000001");
        assert_eq!(t.rendu_centimes, 500);
        assert!(a.etat_poste().unwrap().panier.lignes.is_empty());
    }

    #[test]
    fn remise_superieure_refusee_sans_effet() {
        let mut a = adaptateur();
        pret(&mut a, "1234");
        a.ajouter_ligne("cafe", 1000).unwrap();
        let e = a
            .appliquer_remise(&DemandeRemise {
                cible: CibleRemise::Ticket,
                nature: NatureRemise::Montant { centimes: 500 },
            })
            .unwrap_err();
        assert_eq!(e.code, CodeErreur::RemiseInvalide);
        assert_eq!(a.etat_poste().unwrap().panier.total_ttc_centimes, 180);
    }

    #[test]
    fn insuffisant_refuse() {
        let mut a = adaptateur();
        pret(&mut a, "1234");
        a.ajouter_ligne("salade", 1000).unwrap();
        let e = a.valider_vente(&[especes(500)]).unwrap_err();
        assert_eq!(e.code, CodeErreur::ReglementInsuffisant);
    }

    #[test]
    fn annulation_duplicata_fermeture_et_z() {
        let mut a = adaptateur();
        pret(&mut a, "9876");
        a.ajouter_ligne("mug", 1000).unwrap();
        a.ajouter_ligne("cafe", 1000).unwrap();
        let t = a.valider_vente(&[especes(2000)]).unwrap();
        assert_eq!(t.total_ttc_centimes, 1380);
        let d = a.duplicata(&t.numero).unwrap();
        assert_eq!(d.mention_duplicata.as_deref(), Some("DUPLICATA n° 1"));
        let d2 = a.duplicata(&t.numero).unwrap();
        assert_eq!(d2.mention_duplicata.as_deref(), Some("DUPLICATA n° 2"));
        // Retour d'une ligne, puis annulation totale refusée.
        let mug = t.lignes.iter().find(|l| l.article_id == "mug").unwrap().id;
        let r = a
            .corriger_ticket(&DemandeCorrection {
                numero_ticket: t.numero.clone(),
                nature: NatureCorrection::Retour {
                    ligne_ids: vec![mug],
                },
                motif: String::from("article défectueux"),
                moyen_remboursement: MoyenPaiement::Especes,
            })
            .unwrap();
        assert_eq!(r.total_ttc_centimes, -1200);
        assert_eq!(r.reference_origine.as_deref(), Some(t.numero.as_str()));
        let e = a
            .corriger_ticket(&DemandeCorrection {
                numero_ticket: t.numero.clone(),
                nature: NatureCorrection::Annulation,
                motif: String::from("erreur"),
                moyen_remboursement: MoyenPaiement::Especes,
            })
            .unwrap_err();
        assert_eq!(e.code, CodeErreur::OperationRefusee);
        // Le ticket d'origine reste inchangé (LEG-INALT-02).
        assert_eq!(a.consulter_ticket(&t.numero).unwrap(), t);
        a.mouvement_especes(&DemandeMouvement {
            nature: NatureMouvement::Retrait,
            montant_centimes: 3000,
            motif: String::from("dépôt banque"),
        })
        .unwrap();
        a.mouvement_especes(&DemandeMouvement {
            nature: NatureMouvement::OuvertureTiroir,
            montant_centimes: 0,
            motif: String::from("monnaie"),
        })
        .unwrap();
        assert_eq!(
            a.cloture_z().unwrap_err().code,
            CodeErreur::OperationRefusee
        );
        // Attendu : 100 € de fond + 13,80 − 12,00 − 30,00 = 71,80 €.
        let comptage = [
            LigneComptage {
                valeur_centimes: 5000,
                quantite: 1,
            },
            LigneComptage {
                valeur_centimes: 1000,
                quantite: 2,
            },
            LigneComptage {
                valeur_centimes: 100,
                quantite: 1,
            },
            LigneComptage {
                valeur_centimes: 50,
                quantite: 1,
            },
        ];
        assert_eq!(a.evaluer_comptage(&comptage).unwrap(), 7150);
        let f = a.fermer_session(&comptage).unwrap();
        assert_eq!(f.attendu_centimes, 7180);
        assert_eq!(f.ecart_centimes, -30);
        let z = a.cloture_z().unwrap();
        assert_eq!(z.nb_ventes, 1);
        assert_eq!(z.nb_corrections, 1);
        assert_eq!(z.total_ttc_centimes, 180);
        assert_eq!(z.grand_total_perpetuel_centimes, 180);
        let codes: Vec<&str> = a.journal().iter().map(|e| e.code).collect();
        for attendu in [
            "DUPLICATA",
            "RETOUR",
            "OUVERTURE_TIROIR",
            "FERMETURE_SESSION",
            "CLOTURE_Z",
        ] {
            assert!(
                codes.contains(&attendu),
                "{attendu} absent du journal simulé"
            );
        }
    }

    #[test]
    fn mode_formation_isole() {
        let mut a = adaptateur();
        a.connexion_pin("1234").unwrap();
        assert_eq!(
            a.definir_mode_formation(true).unwrap_err().code,
            CodeErreur::DroitsInsuffisants
        );
        a.connexion_pin("9876").unwrap();
        let etat = a.definir_mode_formation(true).unwrap();
        assert_eq!(etat.mode, ModeVue::Formation);
        assert_eq!(etat.poste, "F01");
        a.ouvrir_session(0).unwrap();
        a.ajouter_ligne("salade", 1000).unwrap();
        let t = a.valider_vente(&[especes(890)]).unwrap();
        assert!(t.formation);
        assert_eq!(t.numero, "E001-F01-000001");
        a.fermer_session(&[]).unwrap();
        assert_eq!(a.cloture_z().unwrap().grand_total_perpetuel_centimes, 890);
        // Retour au réel : aucun ticket, aucune session, rien en attente de synchronisation.
        let etat = a.definir_mode_formation(false).unwrap();
        assert_eq!(etat.mode, ModeVue::Reel);
        assert!(etat.session.is_none());
        assert_eq!(etat.synchro.en_attente, 0);
        assert!(a.lister_tickets().unwrap().is_empty());
        a.ouvrir_session(0).unwrap();
        a.fermer_session(&[]).unwrap();
        assert_eq!(a.cloture_z().unwrap().grand_total_perpetuel_centimes, 0);
    }

    #[test]
    fn serialisation_camel_case() {
        let mut a = adaptateur();
        pret(&mut a, "1234");
        let p = a.ajouter_ligne("cafe", 1000).unwrap();
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["totalTtcCentimes"], 180);
        assert_eq!(json["lignes"][0]["quantiteMilliemes"], 1000);
        let d: DemandeRemise = serde_json::from_str(
            r#"{"cible":{"type":"ligne","ligneId":1},"nature":{"type":"pourcentage","pointsDeBase":500}}"#,
        )
        .unwrap();
        assert_eq!(d.cible, CibleRemise::Ligne { ligne_id: 1 });
        let e =
            serde_json::to_value(ErreurContrat::nouvelle(CodeErreur::PinInvalide, "x")).unwrap();
        assert_eq!(e["code"], "pin_invalide");
    }
}
