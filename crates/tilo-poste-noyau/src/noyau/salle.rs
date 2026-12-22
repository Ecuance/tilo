// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Service à table** au poste (F-RES-01, F-RES-02, F-RES-04, F-RES-05) : ouverture d'une
//! table dans le panier, envoi différentiel en préparation (bons par poste de préparation,
//! imprimés hors verrou et transmis à l'écran de cuisine), transfert et fusion de tables,
//! partage de l'addition.
//!
//! Rien ici n'est fiscal (TECH-RES-01) : la commande d'une table est un panier figé conservé
//! dans [`RegistreSalle`](crate::salle::RegistreSalle). Le partage suit la conception (MET
//! § 2.12.5, D-RES-01) : **par article**, les lignes choisies forment une part validée seule
//! (un ticket chaîné et doublement signé par part) ; **parts égales, par montants ou par
//! couvert**, un seul ticket et N règlements dont les montants sont calculés par `tilo-domain`
//! au centime (D-RES-02). Le mode formation a son propre registre et n'envoie rien au serveur
//! (CLAUDE.md règle 4).

use std::collections::{BTreeMap, BTreeSet};

use tilo_domain::calcul::brut;
use tilo_domain::restauration::{
    BonPreparationDto, COUVERTS_MAX, LigneAEnvoyer, LigneCouvert, NatureBon, PartScission,
    PlanSalle, SortiePreparation, bons_differentiels, code_valide, etat_envoye, parts_egales,
    parts_par_couvert, parts_par_montants,
};
use tilo_domain::valeurs::{BasePrix, Montant};
use tilo_domain::vente::Panier;
use tilo_fiscal::domaine::Mode;
use tilo_peripheriques::rendu::preparation::{
    BonImprimable, LigneBonImprimable, rendre_bon_preparation,
};
use tilo_peripheriques::transport::{DELAI_DEFAUT, Transport, TransportTcp};
use tilo_sync::ClientSync;

use super::{Coeur, PanierEnCours, PosteNoyau, table};
use crate::attente::{
    EnteteAttente, PanierAttente, figer, fusionner, lignes_a_envoyer, quantites, rejouer, scinder,
};
use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{
    ModePartageDto, PartScissionDto, VueBon, VueCouvertLigne, VueEnvoi, VueEvenementService,
    VueLigneBon, VuePartage, VuePlanSalle, VueTable, VueTableOuverte, VueTableSalle, VueZone,
};
use crate::salle::{CommandeSalle, MAX_COMMANDES_SALLE, RegistreSalle};
use crate::sync::{message_operateur, operation_refusee};
use crate::vues::{code_regime, regime_depuis_code};

/// Bons transmis au serveur par requête.
const BONS_PAR_ENVOI: usize = 100;

/// Entrées du journal de service rendues à l'écran.
const JOURNAL_VUE: usize = 20;

/// Table chargée dans le panier en cours.
#[derive(Clone, Debug)]
pub(crate) enum TableActive {
    /// La commande de la table entière.
    Table { table: String, panier: String },
    /// Une part en cours de partage par article ; la commande d'origine est conservée dans le
    /// registre ([`CommandeSalle::annuler_part`]).
    Part { table: String, panier: String },
}

impl TableActive {
    fn table(&self) -> &str {
        match self {
            TableActive::Table { table, .. } | TableActive::Part { table, .. } => table,
        }
    }

    fn panier(&self) -> &str {
        match self {
            TableActive::Table { panier, .. } | TableActive::Part { panier, .. } => panier,
        }
    }

    fn renommer(&mut self, vers: &str) {
        match self {
            TableActive::Table { table, .. } | TableActive::Part { table, .. } => {
                vers.clone_into(table);
            }
        }
    }
}

/// Bon à imprimer hors verrou.
pub(crate) struct TravailBon {
    indice: usize,
    sortie: SortiePreparation,
    bon: BonImprimable,
}

fn code_sortie(s: &SortiePreparation) -> &'static str {
    match s {
        SortiePreparation::Ecran => "ECRAN",
        SortiePreparation::ImprimantePoste => "IMPRIMANTE_POSTE",
        SortiePreparation::ImprimanteReseau { .. } => "IMPRIMANTE_RESEAU",
    }
}

/// Lignes d'un panier vues par l'envoi en préparation.
fn lignes_panier(p: &Panier) -> Vec<LigneAEnvoyer> {
    p.lignes()
        .iter()
        .map(|l| LigneAEnvoyer {
            num: l.num,
            code_article: l.ligne.code_article.as_str().to_owned(),
            libelle: l.ligne.libelle.as_str().to_owned(),
            categorie: l.ligne.categorie.as_str().to_owned(),
            quantite_milli: l.ligne.quantite.milliemes(),
            poste: None,
        })
        .collect()
}

/// Numéros des lignes dont l'état diffère du dernier envoi.
fn non_envoyees(lignes: &[LigneAEnvoyer], envoye: &BTreeMap<u32, LigneAEnvoyer>) -> Vec<u32> {
    let mut nums: BTreeSet<u32> = lignes
        .iter()
        .filter(|l| envoye.get(&l.num).map(|e| e.quantite_milli) != Some(l.quantite_milli))
        .map(|l| l.num)
        .collect();
    let courantes: BTreeSet<u32> = lignes.iter().map(|l| l.num).collect();
    nums.extend(envoye.keys().filter(|n| !courantes.contains(n)));
    nums.into_iter().collect()
}

fn refus(detail: impl Into<String>) -> ErreurNoyau {
    ErreurNoyau::Interdit(detail.into())
}

impl Coeur {
    /// Registre des commandes de table du mode courant.
    fn salle(&self) -> &RegistreSalle {
        match self.mode {
            Mode::Reel => &self.salle_reel,
            Mode::Formation => &self.salle_formation,
        }
    }

    fn salle_mut(&mut self) -> &mut RegistreSalle {
        match self.mode {
            Mode::Reel => &mut self.salle_reel,
            Mode::Formation => &mut self.salle_formation,
        }
    }

    /// Plan de salle reçu du serveur avec la file des commandes à table.
    fn plan(&self) -> Option<&PlanSalle> {
        self.tables.plan_salle().map(|p| &p.plan)
    }

    fn source_courante(&self) -> String {
        match self.mode {
            Mode::Reel => self.reel.source.as_str().to_owned(),
            Mode::Formation => self.formation.source.as_str().to_owned(),
        }
    }

    /// Refuse une opération de panier pendant qu'une table est chargée.
    pub(super) fn sans_table_active(&self) -> Result<(), ErreurNoyau> {
        match &self.salle_active {
            None => Ok(()),
            Some(a) => Err(refus(format!(
                "table {} ouverte dans le panier : la poser ou l'encaisser d'abord",
                a.table()
            ))),
        }
    }

    fn vue_table_salle(
        &self,
        code: &str,
        zone: &str,
        couverts: u16,
        x: u16,
        y: u16,
        forme: &str,
    ) -> VueTableSalle {
        let active = self.salle_active.as_ref().map(TableActive::table);
        let ouverte = self.salle().commande(code).map(|c| {
            let (nb, ttc, a_envoyer) = match &c.panier {
                None => (0, 0, !c.envoye.is_empty()),
                Some(p) => (
                    u32::try_from(p.nb_lignes()).unwrap_or(u32::MAX),
                    p.ttc,
                    !non_envoyees(&lignes_a_envoyer(p), &c.envoye).is_empty(),
                ),
            };
            VueTableOuverte {
                commande: c.id.clone(),
                couverts: c.couverts,
                ouverte_le: c.ouverte_le.clone(),
                serveur: c.serveur.clone(),
                nb_lignes: nb,
                ttc,
                a_envoyer,
                active: active == Some(code),
            }
        });
        VueTableSalle {
            code: code.to_owned(),
            zone: zone.to_owned(),
            couverts_max: couverts,
            x,
            y,
            forme: forme.to_owned(),
            ouverte,
        }
    }

    pub(super) fn vue_plan_salle(&self) -> VuePlanSalle {
        let plan = self.plan();
        let mut zones = Vec::new();
        let mut dans_plan = BTreeSet::new();
        if let Some(p) = plan {
            let mut ordonnees: Vec<_> = p.zones.iter().collect();
            ordonnees.sort_by_key(|z| (z.ordre, z.code.clone()));
            for z in ordonnees {
                let tables = p
                    .tables
                    .iter()
                    .filter(|t| t.zone == z.code)
                    .map(|t| {
                        dans_plan.insert(t.code.clone());
                        self.vue_table_salle(&t.code, &t.zone, t.couverts, t.x, t.y, t.forme.code())
                    })
                    .collect();
                zones.push(VueZone {
                    code: z.code.clone(),
                    libelle: z.libelle.clone(),
                    tables,
                });
            }
        }
        let hors_plan = self
            .salle()
            .commandes
            .iter()
            .filter(|c| !dans_plan.contains(&c.table))
            .map(|c| self.vue_table_salle(&c.table, "", c.couverts, 0, 0, "CARREE"))
            .collect();
        VuePlanSalle {
            version: self.tables.plan_salle().map(|p| p.version),
            zones,
            hors_plan,
            active: self.salle_active.as_ref().map(|a| a.table().to_owned()),
            bons_en_attente: u32::try_from(self.salle().bons_a_envoyer.len()).unwrap_or(u32::MAX),
            journal: self
                .salle()
                .journal
                .iter()
                .rev()
                .take(JOURNAL_VUE)
                .map(|e| VueEvenementService {
                    le: e.le.clone(),
                    operateur: e.operateur.clone(),
                    nature: e.nature.clone(),
                    detail: e.detail.clone(),
                })
                .collect(),
        }
    }

    fn vue_table(&self) -> Result<VueTable, ErreurNoyau> {
        let a = self
            .salle_active
            .as_ref()
            .ok_or_else(|| ErreurNoyau::Metier("aucune table ouverte dans le panier".to_owned()))?;
        let c = self
            .salle()
            .commande(a.table())
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {}", a.table())))?;
        let partage = matches!(a, TableActive::Part { .. });
        let non_env = match (&self.panier, partage) {
            (Some(pc), false) => non_envoyees(&lignes_panier(&pc.panier), &c.envoye),
            _ => Vec::new(),
        };
        Ok(VueTable {
            table: c.table.clone(),
            commande: c.id.clone(),
            couverts: c.couverts,
            ouverte_le: c.ouverte_le.clone(),
            serveur: c.serveur.clone(),
            panier: self.vue_panier()?,
            couverts_lignes: c
                .couverts_lignes
                .iter()
                .map(|(num, couvert)| VueCouvertLigne {
                    num: *num,
                    couvert: *couvert,
                })
                .collect(),
            non_envoyees: non_env,
            rang_bons: c.rang_bons,
            partage_en_cours: partage,
        })
    }

    /// Fige le panier en cours (`None` s'il est vide).
    fn figer_courant(&self, table: &str) -> Result<Option<PanierAttente>, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        if pc.panier.lignes().is_empty() {
            return Ok(None);
        }
        let inst = self.maintenant()?;
        figer(
            &pc.panier,
            EnteteAttente {
                id: pc.commande.clone(),
                nom: Some(format!("Table {table}")),
                mis_en_attente: inst.horodatage.en_rfc3339(),
                operateur,
                regime: self.regime_ticket.map(|r| code_regime(r).to_owned()),
            },
        )
        .map(Some)
    }

    fn table_valide(&self, table: &str) -> Result<u16, ErreurNoyau> {
        if !code_valide(table) {
            return Err(ErreurNoyau::Metier(format!(
                "code de table « {table} » invalide"
            )));
        }
        match self.plan() {
            None => Ok(2),
            Some(p) => p.table(table).map(|t| t.couverts).ok_or_else(|| {
                ErreurNoyau::Metier(format!("table {table} absente du plan de salle"))
            }),
        }
    }

    fn ouvrir_table(
        &mut self,
        table: &str,
        couverts: Option<u16>,
    ) -> Result<VueTable, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        if !self.session_ouverte() {
            return Err(ErreurNoyau::SessionRequise);
        }
        let table = table.trim();
        if let Some(a) = &self.salle_active {
            if a.table() == table && couverts.is_none() {
                return self.vue_table();
            }
            return Err(refus(format!(
                "table {} ouverte dans le panier : la poser d'abord",
                a.table()
            )));
        }
        if self
            .panier
            .as_ref()
            .is_some_and(|p| !p.panier.lignes().is_empty())
        {
            return Err(refus(
                "panier en cours : le valider, le mettre en attente ou l'abandonner avant d'ouvrir \
                 une table",
            ));
        }
        if let Some(n) = couverts
            && !(1..=COUVERTS_MAX).contains(&n)
        {
            return Err(ErreurNoyau::Metier(format!(
                "de 1 à {COUVERTS_MAX} couverts"
            )));
        }
        let couverts_plan = self.table_valide(table)?;
        let inst = self.maintenant()?;
        let le = inst.horodatage.en_rfc3339();
        let existante = self.salle().commande(table).cloned();
        let (id, panier, regime) = match existante {
            Some(c) => {
                let panier = match &c.panier {
                    Some(a) => rejouer(a)?,
                    None => Panier::nouveau(BasePrix::Ttc),
                };
                let regime = match c.panier.as_ref().and_then(|a| a.regime.as_deref()) {
                    None => None,
                    Some(code) => Some(regime_depuis_code(code).ok_or_else(|| {
                        ErreurNoyau::Donnee(format!("régime {code} de la table {table}"))
                    })?),
                };
                if let Some(n) = couverts {
                    let reg = self.salle_mut();
                    if let Some(m) = reg.commande_mut(table) {
                        m.couverts = n;
                    }
                    reg.tracer(
                        &le,
                        &operateur,
                        "COUVERTS",
                        format!("table {table} : {n} couverts"),
                    );
                    reg.enregistrer()?;
                }
                (c.id, panier, regime)
            }
            None => {
                if self.salle().commandes.len() >= MAX_COMMANDES_SALLE {
                    return Err(refus(format!("{MAX_COMMANDES_SALLE} tables déjà ouvertes")));
                }
                let source = self.source_courante();
                let demarre = self.demarre_le.ms_unix();
                let reg = self.salle_mut();
                reg.compteur = reg.compteur.saturating_add(1);
                let id = format!("{source}-TABLE-{demarre}-{}", reg.compteur);
                let n = couverts.unwrap_or(couverts_plan).clamp(1, COUVERTS_MAX);
                reg.commandes.push(CommandeSalle {
                    id: id.clone(),
                    table: table.to_owned(),
                    couverts: n,
                    ouverte_le: le.clone(),
                    serveur: operateur.clone(),
                    panier: None,
                    envoye: BTreeMap::new(),
                    rang_bons: 0,
                    couverts_lignes: BTreeMap::new(),
                    parts: 0,
                    part_en_cours: None,
                });
                reg.tracer(
                    &le,
                    &operateur,
                    "OUVERTURE",
                    format!("table {table}, {n} couverts"),
                );
                if let Err(e) = reg.enregistrer() {
                    reg.commandes.pop();
                    return Err(e);
                }
                (id, Panier::nouveau(BasePrix::Ttc), None)
            }
        };
        self.oublier_panier_vide();
        self.panier = Some(PanierEnCours {
            panier,
            commande: id.clone(),
        });
        self.regime_ticket = regime;
        self.salle_active = Some(TableActive::Table {
            table: table.to_owned(),
            panier: id,
        });
        self.vue_table()
    }

    fn poser_table(&mut self) -> Result<VuePlanSalle, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        let active = self
            .salle_active
            .clone()
            .ok_or_else(|| ErreurNoyau::Metier("aucune table ouverte dans le panier".to_owned()))?;
        let le = self.maintenant()?.horodatage.en_rfc3339();
        match active {
            TableActive::Part { table, .. } => {
                let reg = self.salle_mut();
                let avant = reg.commandes.clone();
                if let Some(c) = reg.commande_mut(&table) {
                    c.annuler_part();
                }
                reg.tracer(
                    &le,
                    &operateur,
                    "PARTAGE",
                    format!("table {table} : partage annulé"),
                );
                if let Err(e) = reg.enregistrer() {
                    reg.commandes = avant;
                    return Err(e);
                }
            }
            TableActive::Table { table, .. } => {
                let fige = self.figer_courant(&table)?;
                let reg = self.salle_mut();
                let c = reg
                    .commande_mut(&table)
                    .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {table}")))?;
                c.panier = fige;
                reg.enregistrer()?;
            }
        }
        self.panier = None;
        self.regime_ticket = None;
        self.salle_active = None;
        Ok(self.vue_plan_salle())
    }

    fn envoyer_preparation(&mut self) -> Result<(VueEnvoi, Vec<TravailBon>), ErreurNoyau> {
        let (op_id, op_nom) = {
            let o = self.exiger_operateur()?;
            (o.id.clone(), o.nom_affiche.clone())
        };
        let Some(TableActive::Table { table, .. }) = self.salle_active.clone() else {
            return Err(refus(
                "ouvrir une table (hors partage en cours) avant d'envoyer en préparation",
            ));
        };
        let inst = self.maintenant()?;
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        let lignes = lignes_panier(&pc.panier);
        let commande = pc.commande.clone();
        let fige = self.figer_courant(&table)?;
        let plan = self.plan().cloned();
        let source = self.source_courante();
        let formation = self.mode == Mode::Formation;
        let emis = inst.horodatage.en_rfc3339();
        let reg = self.salle_mut();
        // Rendu tel quel si l'écriture échoue : un bon non imprimé ne doit pas passer pour envoyé.
        let avant = reg.clone();
        let c = reg
            .commande_mut(&table)
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {table}")))?;
        let bons = bons_differentiels(&lignes, &c.envoye, plan.as_ref());
        if bons.is_empty() {
            return Err(ErreurNoyau::Metier(
                "rien de nouveau à envoyer en préparation".to_owned(),
            ));
        }
        let mut dtos = Vec::with_capacity(bons.len());
        let mut vues = Vec::with_capacity(bons.len());
        let mut travaux = Vec::new();
        for (indice, b) in bons.into_iter().enumerate() {
            c.rang_bons = c.rang_bons.saturating_add(1);
            let rang = c.rang_bons;
            if b.sortie != SortiePreparation::Ecran {
                travaux.push(TravailBon {
                    indice,
                    sortie: b.sortie.clone(),
                    bon: BonImprimable {
                        poste_preparation: b.libelle_poste.clone(),
                        table: Some(table.clone()),
                        couverts: Some(c.couverts),
                        rang,
                        annulation: b.nature == NatureBon::Annulation,
                        emis_le: inst.horodatage,
                        tz_min: inst.tz_min,
                        serveur: Some(op_nom.clone()),
                        lignes: b
                            .lignes
                            .iter()
                            .map(|l| LigneBonImprimable {
                                libelle: l.libelle.clone(),
                                quantite_milli: l.quantite_milli,
                            })
                            .collect(),
                        formation,
                    },
                });
            }
            vues.push(VueBon {
                bon_id: format!("{source}:{commande}:{rang}:{}", b.poste),
                poste: b.poste.clone(),
                libelle_poste: b.libelle_poste.clone(),
                nature: b.nature.code().to_owned(),
                rang,
                sortie: code_sortie(&b.sortie).to_owned(),
                imprime: false,
                erreur_impression: None,
                lignes: b
                    .lignes
                    .iter()
                    .map(|l| VueLigneBon {
                        num: l.num,
                        libelle: l.libelle.clone(),
                        quantite_milli: l.quantite_milli,
                    })
                    .collect(),
            });
            dtos.push(BonPreparationDto {
                bon_id: format!("{source}:{commande}:{rang}:{}", b.poste),
                commande: commande.clone(),
                table: Some(table.clone()),
                couverts: Some(c.couverts),
                poste_preparation: b.poste,
                libelle_poste: b.libelle_poste,
                nature: b.nature,
                rang,
                lignes: b.lignes,
                serveur: Some(op_nom.clone()),
                emis_le: emis.clone(),
            });
        }
        c.envoye = etat_envoye(&lignes, &c.envoye, plan.as_ref());
        c.panier = fige;
        let n = dtos.len();
        reg.tracer(
            &emis,
            &op_id,
            "ENVOI",
            format!("table {table} : {n} bon(s)"),
        );
        if !formation {
            reg.mettre_bons_en_file(dtos);
        }
        if let Err(e) = reg.enregistrer() {
            *reg = avant;
            return Err(e);
        }
        let vue = VueEnvoi {
            table,
            bons: vues,
            bons_en_attente: u32::try_from(reg.bons_a_envoyer.len()).unwrap_or(u32::MAX),
        };
        Ok((vue, travaux))
    }

    fn transferer_table(&mut self, de: &str, vers: &str) -> Result<VuePlanSalle, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        let (de, vers) = (de.trim(), vers.trim());
        if de == vers {
            return Err(ErreurNoyau::Metier(
                "tables d'origine et de destination identiques".to_owned(),
            ));
        }
        self.table_valide(vers)?;
        if self.salle().commande(vers).is_some() {
            return Err(refus(format!(
                "table {vers} déjà occupée : fusionner les tables plutôt"
            )));
        }
        let le = self.maintenant()?.horodatage.en_rfc3339();
        let reg = self.salle_mut();
        let c = reg
            .commande_mut(de)
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {de} sans commande")))?;
        vers.clone_into(&mut c.table);
        reg.tracer(
            &le,
            &operateur,
            "TRANSFERT",
            format!("table {de} → table {vers}"),
        );
        if let Err(e) = reg.enregistrer() {
            if let Some(c) = reg.commande_mut(vers) {
                de.clone_into(&mut c.table);
            }
            return Err(e);
        }
        if let Some(a) = self.salle_active.as_mut()
            && a.table() == de
        {
            a.renommer(vers);
        }
        Ok(self.vue_plan_salle())
    }

    fn fusionner_tables(&mut self, source: &str, cible: &str) -> Result<VuePlanSalle, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        let (source, cible) = (source.trim(), cible.trim());
        if source == cible {
            return Err(ErreurNoyau::Metier(
                "une table ne se fusionne pas avec elle-même".to_owned(),
            ));
        }
        if let Some(a) = &self.salle_active
            && (a.table() == source || a.table() == cible)
        {
            return Err(refus(format!(
                "table {} ouverte dans le panier : la poser avant la fusion",
                a.table()
            )));
        }
        let s =
            self.salle().commande(source).cloned().ok_or_else(|| {
                ErreurNoyau::DocumentInconnu(format!("table {source} sans commande"))
            })?;
        let c =
            self.salle().commande(cible).cloned().ok_or_else(|| {
                ErreurNoyau::DocumentInconnu(format!("table {cible} sans commande"))
            })?;
        let mut fusion = c.clone();
        let decalage = c.couverts;
        let report = |table: &BTreeMap<u32, u32>, fusion: &mut CommandeSalle| {
            for (num, l) in &s.envoye {
                if let Some(n) = table.get(num) {
                    let mut l = l.clone();
                    l.num = *n;
                    fusion.envoye.insert(*n, l);
                }
            }
            for (num, couvert) in &s.couverts_lignes {
                if let Some(n) = table.get(num) {
                    fusion
                        .couverts_lignes
                        .insert(*n, couvert.saturating_add(decalage).min(COUVERTS_MAX));
                }
            }
        };
        match (&c.panier, &s.panier) {
            (_, None) => {}
            (None, Some(sp)) => {
                let mut p = sp.clone();
                p.id.clone_from(&c.id);
                fusion.panier = Some(p);
                let identite: BTreeMap<u32, u32> = quantites(sp).keys().map(|n| (*n, *n)).collect();
                report(&identite, &mut fusion);
            }
            (Some(cp), Some(sp)) => {
                let (f, table) = fusionner(cp, sp)?;
                fusion.panier = Some(f);
                report(&table, &mut fusion);
            }
        }
        fusion.couverts = c.couverts.saturating_add(s.couverts).min(COUVERTS_MAX);
        let le = self.maintenant()?.horodatage.en_rfc3339();
        let reg = self.salle_mut();
        let avant = reg.commandes.clone();
        reg.commandes.retain(|x| x.table != source);
        if let Some(x) = reg.commande_mut(cible) {
            *x = fusion;
        }
        reg.tracer(
            &le,
            &operateur,
            "FUSION",
            format!("table {source} fusionnée dans la table {cible}"),
        );
        if let Err(e) = reg.enregistrer() {
            reg.commandes = avant;
            return Err(e);
        }
        Ok(self.vue_plan_salle())
    }

    fn table_entiere(&self) -> Result<String, ErreurNoyau> {
        match &self.salle_active {
            Some(TableActive::Table { table, .. }) => Ok(table.clone()),
            Some(TableActive::Part { .. }) => Err(refus(
                "partage par article en cours : encaisser la part ou la poser d'abord",
            )),
            None => Err(ErreurNoyau::Metier(
                "aucune table ouverte dans le panier".to_owned(),
            )),
        }
    }

    fn affecter_couvert(
        &mut self,
        num: u32,
        couvert: Option<u16>,
    ) -> Result<VueTable, ErreurNoyau> {
        self.exiger_operateur()?;
        let table = self.table_entiere()?;
        let principale = self.panier.as_ref().is_some_and(|pc| {
            pc.panier
                .lignes()
                .iter()
                .any(|l| l.num == num && l.parent.is_none())
        });
        if !principale {
            return Err(ErreurNoyau::Metier(format!(
                "ligne {num} inconnue ou option"
            )));
        }
        let reg = self.salle_mut();
        let c = reg
            .commande_mut(&table)
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {table}")))?;
        match couvert {
            None => {
                c.couverts_lignes.remove(&num);
            }
            Some(k) if (1..=c.couverts).contains(&k) => {
                c.couverts_lignes.insert(num, k);
            }
            Some(k) => {
                return Err(ErreurNoyau::Metier(format!(
                    "couvert {k} hors table ({} couverts)",
                    c.couverts
                )));
            }
        }
        reg.enregistrer()?;
        self.vue_table()
    }

    fn calculer_partage(&self, mode: &ModePartageDto) -> Result<VuePartage, ErreurNoyau> {
        self.exiger_operateur()?;
        let table = self.table_entiere()?;
        let pc = self.panier.as_ref().ok_or(ErreurNoyau::PanierVide)?;
        if pc.panier.lignes().is_empty() {
            return Err(ErreurNoyau::PanierVide);
        }
        let total = pc.panier.totaux().map_err(metier)?.ttc;
        let (code, parts) = match mode {
            ModePartageDto::PartsEgales { parts } => {
                ("PARTS_EGALES", parts_egales(total, *parts).map_err(metier)?)
            }
            ModePartageDto::Montants { montants } => {
                let annonces = montants
                    .iter()
                    .map(|m| Montant::depuis_centimes(*m).map_err(metier))
                    .collect::<Result<Vec<_>, _>>()?;
                (
                    "MONTANTS",
                    parts_par_montants(total, &annonces).map_err(metier)?,
                )
            }
            ModePartageDto::ParCouvert => {
                let c = self
                    .salle()
                    .commande(&table)
                    .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {table}")))?;
                let lignes = pc.panier.lignes();
                let racine = |mut num: u32| {
                    while let Some(p) = lignes.iter().find(|l| l.num == num).and_then(|l| l.parent)
                    {
                        num = p;
                    }
                    num
                };
                let mut lc = Vec::with_capacity(lignes.len());
                for l in lignes {
                    lc.push(LigneCouvert {
                        num: l.num,
                        couvert: c.couverts_lignes.get(&racine(l.num)).copied(),
                        // Poids : montant brut de la ligne ; le total réel (remises déduites)
                        // est réparti au prorata, au plus fort reste (D-RES-02).
                        ttc: brut(l.ligne.prix.pu, l.ligne.quantite).map_err(metier)?,
                    });
                }
                (
                    "PAR_COUVERT",
                    parts_par_couvert(&lc, c.couverts, total).map_err(metier)?,
                )
            }
        };
        Ok(VuePartage {
            mode: code.to_owned(),
            total: total.centimes(),
            parts: parts.iter().map(|m| m.centimes()).collect(),
        })
    }

    fn scinder_table(&mut self, lignes: &[PartScissionDto]) -> Result<VueTable, ErreurNoyau> {
        let operateur = self.exiger_operateur()?.id.clone();
        let table = self.table_entiere()?;
        let fige = self.figer_courant(&table)?.ok_or(ErreurNoyau::PanierVide)?;
        let c = self
            .salle()
            .commande(&table)
            .cloned()
            .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("table {table}")))?;
        let demande: Vec<PartScission> = lignes
            .iter()
            .map(|p| PartScission {
                num: p.num,
                quantite_milli: p.quantite_milli,
            })
            .collect();
        let id_part = format!("{}-PART-{}", c.id, c.parts.saturating_add(1));
        let (part, reste, _) = scinder(&fige, &demande, id_part.clone())?;
        let panier_part = rejouer(&part)?;
        let mut avant = c.clone();
        avant.panier = Some(fige);
        let initiale = c.clone();
        let restantes = quantites(&reste);
        let mut nouvelle = c;
        nouvelle.parts = nouvelle.parts.saturating_add(1);
        nouvelle.envoye = nouvelle
            .envoye
            .into_iter()
            .filter_map(|(n, mut l)| {
                restantes.get(&n).map(|q| {
                    l.quantite_milli = l.quantite_milli.min(*q);
                    (n, l)
                })
            })
            .collect();
        nouvelle
            .couverts_lignes
            .retain(|n, _| restantes.contains_key(n));
        nouvelle.panier = Some(reste);
        let le = self.maintenant()?.horodatage.en_rfc3339();
        let reg = self.salle_mut();
        if let Some(x) = reg.commande_mut(&table) {
            *x = avant;
            x.detacher_part(id_part.clone(), nouvelle);
        }
        reg.tracer(
            &le,
            &operateur,
            "PARTAGE",
            format!("table {table} : part {id_part} détachée"),
        );
        if let Err(e) = reg.enregistrer() {
            if let Some(x) = reg.commande_mut(&table) {
                *x = initiale;
            }
            return Err(e);
        }
        self.panier = Some(PanierEnCours {
            panier: panier_part,
            commande: id_part.clone(),
        });
        self.salle_active = Some(TableActive::Part {
            table,
            panier: id_part,
        });
        self.vue_table()
    }

    /// Avant l'abandon du panier : une part en cours de partage ne s'abandonne pas (ses lignes
    /// appartiennent encore à la table) ; `POSER_TABLE` annule le partage.
    pub(super) fn avant_abandon_salle(&self) -> Result<(), ErreurNoyau> {
        if matches!(self.salle_active, Some(TableActive::Part { .. })) {
            return Err(refus(
                "partage en cours : POSER_TABLE l'annule (les lignes reviennent à la table)",
            ));
        }
        Ok(())
    }

    fn tracer_fin(&mut self, nature: &str, detail: String) {
        let le = self
            .maintenant()
            .map(|i| i.horodatage.en_rfc3339())
            .unwrap_or_default();
        let op = self
            .operateur
            .as_ref()
            .map(|o| o.id.clone())
            .unwrap_or_default();
        let reg = self.salle_mut();
        reg.tracer(&le, &op, nature, detail);
        if let Err(e) = reg.enregistrer() {
            tracing::warn!(erreur = %e, "commandes de table non réécrites");
        }
    }

    /// Après la validation du panier : la table encaissée est libérée ; après une part, le
    /// reste demeure sur la table.
    pub(super) fn apres_validation_salle(&mut self, id_panier: &str) {
        let Some(a) = self.salle_active.clone() else {
            return;
        };
        if a.panier() != id_panier {
            return;
        }
        self.salle_active = None;
        match a {
            TableActive::Table { table, .. } => {
                self.salle_mut().commandes.retain(|c| c.table != table);
                self.tracer_fin(
                    "ENCAISSEMENT",
                    format!("table {table} encaissée et libérée"),
                );
            }
            TableActive::Part { table, panier } => {
                if let Some(c) = self.salle_mut().commande_mut(&table) {
                    c.part_en_cours = None;
                }
                self.tracer_fin(
                    "ENCAISSEMENT",
                    format!("table {table} : part {panier} encaissée"),
                );
            }
        }
    }

    /// Après l'abandon du panier (JET `VENTE_ABANDONNEE`) : la table est libérée.
    pub(super) fn apres_abandon_salle(&mut self) {
        let Some(a) = self.salle_active.take() else {
            return;
        };
        let table = a.table().to_owned();
        self.salle_mut().commandes.retain(|c| c.table != table);
        self.tracer_fin("ABANDON", format!("table {table} abandonnée et libérée"));
    }
}

impl PosteNoyau {
    /// Plan de salle et occupation des tables du mode courant.
    pub fn plan_salle(&self) -> Result<VuePlanSalle, ErreurNoyau> {
        let g = self.verrou()?;
        g.exiger_operateur()?;
        Ok(g.vue_plan_salle())
    }

    /// Ouvre une table dans le panier (session ouverte, panier vide).
    pub fn ouvrir_table(
        &self,
        table: &str,
        couverts: Option<u16>,
    ) -> Result<VueTable, ErreurNoyau> {
        self.verrou()?.ouvrir_table(table, couverts)
    }

    /// Pose la table ouverte (ou annule le partage en cours).
    pub fn poser_table(&self) -> Result<VuePlanSalle, ErreurNoyau> {
        self.verrou()?.poser_table()
    }

    /// Transfère une commande vers une table libre.
    pub fn transferer_table(&self, de: &str, vers: &str) -> Result<VuePlanSalle, ErreurNoyau> {
        self.verrou()?.transferer_table(de, vers)
    }

    /// Fusionne la commande de `source` dans celle de `cible`.
    pub fn fusionner_tables(&self, source: &str, cible: &str) -> Result<VuePlanSalle, ErreurNoyau> {
        self.verrou()?.fusionner_tables(source, cible)
    }

    /// Affecte une ligne à un couvert.
    pub fn affecter_couvert(
        &self,
        num: u32,
        couvert: Option<u16>,
    ) -> Result<VueTable, ErreurNoyau> {
        self.verrou()?.affecter_couvert(num, couvert)
    }

    /// Détache une part (partage par article) dans le panier.
    pub fn scinder_table(&self, lignes: &[PartScissionDto]) -> Result<VueTable, ErreurNoyau> {
        self.verrou()?.scinder_table(lignes)
    }

    /// Calcule les parts de l'addition de la table ouverte.
    pub fn calculer_partage(&self, mode: &ModePartageDto) -> Result<VuePartage, ErreurNoyau> {
        self.verrou()?.calculer_partage(mode)
    }

    /// Envoie en préparation les lignes nouvelles ou modifiées de la table ouverte ; les bons
    /// des postes à imprimante sont imprimés **hors du verrou du cœur** (file des travaux prise
    /// d'abord, même ordre que les justificatifs).
    pub fn envoyer_preparation(&self) -> Result<VueEnvoi, ErreurNoyau> {
        let _file = self
            .peripheriques
            .travaux
            .lock()
            .map_err(|_| ErreurNoyau::Verrou)?;
        let (mut vue, travaux) = self.verrou()?.envoyer_preparation()?;
        if travaux.is_empty() {
            return Ok(vue);
        }
        let r = self.peripheriques.reglages()?;
        for t in travaux {
            let doc = rendre_bon_preparation(&t.bon, r.gabarit.support);
            let issue = match doc.en_escpos(r.page) {
                Err(e) => Err(e.to_string()),
                Ok(octets) => match &t.sortie {
                    SortiePreparation::Ecran => Ok(()),
                    SortiePreparation::ImprimantePoste => self.peripheriques.envoyer(&octets)?,
                    SortiePreparation::ImprimanteReseau { adresse } => {
                        TransportTcp::nouveau(adresse, DELAI_DEFAUT)
                            .envoyer(&octets)
                            .map_err(|e| e.to_string())
                    }
                },
            };
            if let Some(v) = vue.bons.get_mut(t.indice) {
                match issue {
                    Ok(()) => v.imprime = true,
                    Err(e) => {
                        tracing::warn!(erreur = %e, poste = %v.poste, "bon de préparation non imprimé");
                        v.erreur_impression = Some(e);
                    }
                }
            }
        }
        Ok(vue)
    }

    /// Transmet au serveur les bons de préparation en file (écran de cuisine, F-RES-07), par
    /// lots ; le verrou n'est jamais tenu pendant l'échange. Rend le nombre de bons transmis.
    pub async fn synchroniser_bons_preparation(
        &self,
        client: &ClientSync,
    ) -> Result<usize, ErreurNoyau> {
        let etab = table::etablissement(self.source().as_str())?;
        let mut total = 0_usize;
        loop {
            let lot: Vec<BonPreparationDto> = self
                .verrou()?
                .salle_reel
                .bons_a_envoyer
                .iter()
                .take(BONS_PAR_ENVOI)
                .cloned()
                .collect();
            if lot.is_empty() {
                break;
            }
            match client.envoyer_bons_preparation(&etab, &lot).await {
                Ok(_) => {}
                // Refus définitif (lot invalide) : abandonné, l'écran de cuisine n'est pas fiscal.
                Err(e) if operation_refusee(&e) => {
                    tracing::warn!(motif = %e, "bons de préparation refusés par le serveur");
                }
                Err(e) => {
                    let message = format!("bons de préparation : {}", message_operateur(&e));
                    self.verrou()?.tables.erreur = Some(message.clone());
                    return Err(ErreurNoyau::Metier(message));
                }
            }
            let ids: BTreeSet<&str> = lot.iter().map(|b| b.bon_id.as_str()).collect();
            let mut g = self.verrou()?;
            g.salle_reel
                .bons_a_envoyer
                .retain(|b| !ids.contains(b.bon_id.as_str()));
            if let Err(e) = g.salle_reel.enregistrer() {
                tracing::warn!(erreur = %e, "file des bons de préparation non réécrite");
            }
            total = total.saturating_add(lot.len());
        }
        Ok(total)
    }
}
