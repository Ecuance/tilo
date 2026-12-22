// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénario de démonstration « **service à table au poste** » (F-RES-01, F-RES-02, F-RES-04,
//! F-RES-05), de bout en bout et sans raccourci :
//!
//! 1. le plan de salle (zones, tables, postes de préparation et routage par catégorie) est défini
//!    par la couche `tilo-store-pg` (comme l'outil MCP `plan_salle_definir` : version, JET
//!    `PARAM_MODIFIE` avec auteur explicite dans la chaîne serveur) ;
//! 2. la caisse (vrai `tilo-poste-noyau`, synchronisation mTLS avec le vrai `tilo-serveur`)
//!    reçoit le plan avec la file des commandes à table, ouvre des tables, envoie en préparation
//!    (bons différentiels par poste : cuisine sur l'écran, bar sur l'imprimante du poste), puis
//!    transfère une table et en fusionne deux (journal de service non fiscal) ;
//! 3. les bons transmis au serveur sont relus dans le registre (écran de cuisine, F-RES-07) ;
//! 4. additions partagées : **par article** (une part détachée, un ticket par part), **parts
//!    égales** et **par couvert** (un ticket, N règlements calculés par `tilo-domain`, D-RES-01,
//!    D-RES-02) ; chaque ticket est chaîné et doublement signé (ML-DSA-87 + ECDSA P-384) ;
//! 5. clôture Z, synchronisation, export de contrôle et `tilo-verify` (code 0 exigé).

use std::path::PathBuf;

use serde::Serialize;
use tilo_domain::restauration::{
    FormeTable, PlanSalle, PostePreparation, SortiePreparation, TableSalle, Zone,
};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_poste_noyau::ipc::{ModePartageDto, PartScissionDto, ReglementDto, VueTicket};

use crate::ErreurSimulation;
use crate::poste::{CAISSIER, PosteSimule, instant_local};
use crate::rapport::Rapport;
use crate::scenario::{fermer_journee, finaliser, fond, hm, premiere_journee};
use crate::serveur::ServeurSimule;

/// Paramètres du scénario « service à table au poste ».
#[derive(Clone, Debug)]
pub struct ParametresSalle {
    /// Racine des dossiers de poste.
    pub racine_postes: PathBuf,
    /// Établissement.
    pub etablissement: String,
    /// Code de la caisse (`P01`).
    pub poste: String,
    /// Graine (choix des articles).
    pub graine: u64,
    /// Préfixe des catégories vendues (vide : toutes).
    pub prefixe_categories: String,
    /// Journée souhaitée.
    pub date_debut: Option<DateMetier>,
    /// Répertoire des exports de contrôle.
    pub exports: PathBuf,
}

/// Ticket d'une addition de table.
#[derive(Clone, Debug, Default, Serialize)]
pub struct TicketSalle {
    /// Table.
    pub table: String,
    /// Mode de partage (`PAR_ARTICLE`, `PARTS_EGALES`, `PAR_COUVERT`).
    pub mode: String,
    /// Numéro du ticket fiscal.
    pub numero: String,
    /// Total TTC (centimes).
    pub ttc: i64,
    /// Nombre de règlements.
    pub reglements: usize,
}

/// Partie « salle » du rapport.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RapportSalle {
    /// Caisse.
    pub poste: String,
    /// Version du plan de salle et position de son JET `PARAM_MODIFIE`.
    pub plan_version: u32,
    /// Position du JET (absent : plan identique déjà en vigueur).
    pub plan_jet: Option<u64>,
    /// Bons de préparation émis par la caisse.
    pub bons_emis: u32,
    /// Bons imprimés (postes à imprimante).
    pub bons_imprimes: u32,
    /// Bons relus dans le registre du serveur.
    pub bons_serveur: usize,
    /// Postes de préparation servis.
    pub postes_preparation: Vec<String>,
    /// Entrées du journal de service (transfert, fusion…).
    pub journal: Vec<String>,
    /// Tickets émis.
    pub tickets: Vec<TicketSalle>,
}

fn auteur_demo() -> Result<AuteurAction, ErreurSimulation> {
    AuteurAction::nouveau("SIM-DEMO", "ADMIN", OrigineAction::Cli, false)
        .map_err(|e| ErreurSimulation::Configuration(e.to_string()))
}

fn maintenant_reel() -> Result<Horodatage, ErreurSimulation> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0);
    Horodatage::depuis_ms_unix(ms).map_err(|e| ErreurSimulation::Configuration(e.to_string()))
}

fn est_boisson(categorie: &str) -> bool {
    let c = categorie.to_uppercase();
    ["BOISSON", "VIN", "BIERE", "BAR", "CAFE", "SOFT"]
        .iter()
        .any(|m| c.contains(m))
}

/// Plan de démonstration : salle et terrasse, cuisine (écran, poste par défaut) et bar
/// (imprimante du poste) routé par catégorie.
fn plan_demo(boissons: Vec<String>) -> PlanSalle {
    let table = |code: &str, zone: &str, couverts: u16, x: u16, y: u16| TableSalle {
        code: code.to_owned(),
        zone: zone.to_owned(),
        couverts,
        x,
        y,
        forme: if couverts > 2 {
            FormeTable::Rectangulaire
        } else {
            FormeTable::Ronde
        },
    };
    PlanSalle {
        zones: vec![
            Zone {
                code: "SALLE".to_owned(),
                libelle: "Salle".to_owned(),
                ordre: 1,
            },
            Zone {
                code: "TERRASSE".to_owned(),
                libelle: "Terrasse".to_owned(),
                ordre: 2,
            },
        ],
        tables: vec![
            table("S1", "SALLE", 4, 20, 20),
            table("S2", "SALLE", 2, 200, 20),
            table("S3", "SALLE", 4, 380, 20),
            table("S4", "SALLE", 6, 560, 20),
            table("T1", "TERRASSE", 2, 20, 300),
            table("T2", "TERRASSE", 2, 200, 300),
        ],
        postes_preparation: vec![
            PostePreparation {
                code: "CUISINE".to_owned(),
                libelle: "Cuisine".to_owned(),
                categories: Vec::new(),
                articles: Vec::new(),
                sortie: SortiePreparation::Ecran,
                defaut: true,
            },
            PostePreparation {
                code: "BAR".to_owned(),
                libelle: "Bar".to_owned(),
                categories: boissons,
                articles: Vec::new(),
                sortie: SortiePreparation::ImprimantePoste,
                defaut: false,
            },
        ],
    }
}

fn cb(montant: i64, n: usize) -> ReglementDto {
    ReglementDto {
        moyen: "CB".to_owned(),
        montant,
        ref_externe: Some(format!("SIM-SALLE-{n:04}")),
    }
}

fn especes(montant: i64) -> ReglementDto {
    ReglementDto {
        moyen: "ESPECES".to_owned(),
        montant,
        ref_externe: None,
    }
}

/// Articles de la carte : (plats, boissons) vendables à table.
struct Carte {
    plats: Vec<String>,
    boissons: Vec<String>,
    categories_boissons: Vec<String>,
}

fn carte(poste: &PosteSimule, prefixe: &str) -> Result<Carte, ErreurSimulation> {
    let grille = poste
        .noyau
        .articles(None, None)
        .map_err(|e| poste.erreur(e))?;
    let mut c = Carte {
        plats: Vec::new(),
        boissons: Vec::new(),
        categories_boissons: Vec::new(),
    };
    for a in &grille.articles {
        let cat = a.categorie.to_uppercase();
        // Menus et formules (compositions) exclus : une table conserve des lignes simples.
        if !a.categorie.starts_with(prefixe) || cat.contains("MENU") || cat.contains("FORMULE") {
            continue;
        }
        if est_boisson(&a.categorie) {
            c.boissons.push(a.code.clone());
            if !c.categories_boissons.contains(&a.categorie) {
                c.categories_boissons.push(a.categorie.clone());
            }
        } else {
            c.plats.push(a.code.clone());
        }
    }
    if c.plats.is_empty() {
        return Err(poste.erreur("carte sans plat vendable à table"));
    }
    if c.boissons.is_empty() {
        c.boissons = c.plats.clone();
    }
    Ok(c)
}

fn choisir(liste: &[String], i: usize) -> &str {
    liste.get(i % liste.len().max(1)).map_or("", String::as_str)
}

struct Service<'a> {
    poste: &'a mut PosteSimule,
    date: DateMetier,
    rapport: RapportSalle,
}

impl Service<'_> {
    fn erreur(&self, e: impl core::fmt::Display) -> ErreurSimulation {
        self.poste.erreur(e)
    }

    /// Ouvre une table, ajoute des lignes, envoie en préparation et pose la table.
    fn commander(
        &mut self,
        minute: u32,
        table: &str,
        couverts: u16,
        lignes: &[&str],
    ) -> Result<(), ErreurSimulation> {
        self.poste.regler(self.date, minute)?;
        let n = &self.poste.noyau;
        n.ouvrir_table(table, Some(couverts))
            .map_err(|e| self.erreur(format!("table {table} : {e}")))?;
        for code in lignes {
            n.ajouter_ligne(code, 1_000)
                .map_err(|e| self.erreur(format!("{code} : {e}")))?;
        }
        self.envoyer(table)?;
        self.poste.noyau.poser_table().map_err(|e| self.erreur(e))?;
        Ok(())
    }

    fn envoyer(&mut self, table: &str) -> Result<(), ErreurSimulation> {
        let envoi = self
            .poste
            .noyau
            .envoyer_preparation()
            .map_err(|e| self.erreur(format!("envoi de la table {table} : {e}")))?;
        for b in &envoi.bons {
            self.rapport.bons_emis += 1;
            if b.imprime {
                self.rapport.bons_imprimes += 1;
            }
            if let Some(e) = &b.erreur_impression {
                return Err(self.erreur(format!("bon {} non imprimé : {e}", b.bon_id)));
            }
            if !self.rapport.postes_preparation.contains(&b.poste) {
                self.rapport.postes_preparation.push(b.poste.clone());
            }
        }
        Ok(())
    }

    fn valider(
        &mut self,
        table: &str,
        mode: &str,
        reglements: &[ReglementDto],
    ) -> Result<VueTicket, ErreurSimulation> {
        let ticket = self
            .poste
            .noyau
            .valider(reglements)
            .map_err(|e| self.erreur(format!("table {table} ({mode}) : {e}")))?;
        self.rapport.tickets.push(TicketSalle {
            table: table.to_owned(),
            mode: mode.to_owned(),
            numero: ticket.numero.clone(),
            ttc: ticket.totaux.ttc,
            reglements: reglements.len(),
        });
        Ok(ticket)
    }

    fn numero_cb(&self) -> usize {
        self.rapport.tickets.len() + 1
    }
}

/// Déroule le scénario « service à table au poste » sur la caisse `p.poste`.
pub async fn simuler_salle(
    serveur: &ServeurSimule,
    p: &ParametresSalle,
) -> Result<Rapport, ErreurSimulation> {
    let source = format!("P-{}-{}", p.etablissement, p.poste);
    let fiche = serveur
        .depot
        .postes(Some(&p.etablissement))
        .await?
        .into_iter()
        .find(|f| f.source == source)
        .ok_or_else(|| ErreurSimulation::Configuration(format!("caisse {source} non enrôlée")))?;
    let date = premiere_journee(std::slice::from_ref(&fiche), &p.racine_postes, p.date_debut)?;
    let mut poste = PosteSimule::ouvrir(
        fiche,
        &p.racine_postes,
        serveur,
        instant_local(date, hm(11, 0), 0, 60)?,
    )
    .await?;
    let resultat = derouler(serveur, &mut poste, date, p).await;
    let (journee, salle) = match resultat {
        Ok(r) => r,
        Err(e) => {
            let _ = poste.arreter().await;
            return Err(e);
        }
    };
    let mut rapport = Rapport {
        etablissement: p.etablissement.clone(),
        graine: p.graine,
        journees: vec![date.en_texte()],
        postes: vec![journee],
        ..Rapport::default()
    };
    finaliser(serveur, vec![poste], &p.exports, date, &mut rapport).await?;
    rapport.salle = Some(salle);
    Ok(rapport)
}

async fn derouler(
    serveur: &ServeurSimule,
    poste: &mut PosteSimule,
    date: DateMetier,
    p: &ParametresSalle,
) -> Result<(crate::rapport::JourneePoste, RapportSalle), ErreurSimulation> {
    // Ouverture : référentiel, carte, plan de salle défini au serveur (JET PARAM_MODIFIE).
    poste.regler(date, hm(11, 0))?;
    poste.rafraichir_referentiel().await?;
    poste
        .noyau
        .connecter(CAISSIER.0, CAISSIER.1)
        .map_err(|e| poste.erreur(e))?;
    poste
        .noyau
        .ouvrir_session(fond())
        .map_err(|e| poste.erreur(e))?;
    let c = carte(poste, &p.prefixe_categories)?;
    let plan = plan_demo(c.categories_boissons.clone());
    let enregistre = serveur
        .depot
        .definir_plan_salle(
            &serveur.serveur,
            &p.etablissement,
            &plan,
            &auteur_demo()?,
            maintenant_reel()?,
        )
        .await?;
    poste.synchroniser_commandes_table().await?;
    let vue = poste.noyau.plan_salle().map_err(|e| poste.erreur(e))?;
    if vue.version != Some(enregistre.version) {
        return Err(poste.erreur(format!(
            "plan de salle v{} attendu à la caisse, reçu {:?}",
            enregistre.version, vue.version
        )));
    }
    let mut s = Service {
        poste,
        date,
        rapport: RapportSalle {
            poste: format!("P-{}-{}", p.etablissement, p.poste),
            plan_version: enregistre.version,
            plan_jet: enregistre.jet_seq,
            ..RapportSalle::default()
        },
    };
    let g = usize::try_from(p.graine % 7).unwrap_or(0);
    let plat = |i: usize| choisir(&c.plats, g + i).to_owned();
    let boisson = |i: usize| choisir(&c.boissons, g + i).to_owned();

    // Service du midi : trois tables commandées, envoi différentiel du dessert à S1.
    let (p0, p1, p2, p3) = (plat(0), plat(1), plat(2), plat(3));
    let (b0, b1) = (boisson(0), boisson(1));
    s.commander(
        hm(12, 0),
        "S1",
        4,
        &[&p0, &p1, &p2, &p3, &b0, &b0, &b1, &b1],
    )?;
    s.commander(hm(12, 5), "S2", 2, &[&p1, &p2, &b0])?;
    s.commander(hm(12, 10), "T1", 2, &[&p3, &b1, &b1])?;
    s.poste.regler(date, hm(12, 40))?;
    s.poste
        .noyau
        .ouvrir_table("S1", None)
        .map_err(|e| s.erreur(e))?;
    s.poste
        .noyau
        .ajouter_ligne(&p0, 2_000)
        .map_err(|e| s.erreur(e))?;
    s.envoyer("S1")?;
    s.poste.noyau.poser_table().map_err(|e| s.erreur(e))?;

    // Bons transmis au serveur (écran de cuisine) et relus dans le registre.
    s.poste.synchroniser_commandes_table().await?;
    let s1 = s
        .poste
        .noyau
        .plan_salle()
        .map_err(|e| s.erreur(e))?
        .zones
        .iter()
        .flat_map(|z| z.tables.iter())
        .find(|t| t.code == "S1")
        .and_then(|t| t.ouverte.as_ref().map(|o| o.commande.clone()))
        .ok_or_else(|| s.erreur("table S1 non ouverte"))?;
    let bons_s1 = serveur
        .depot
        .bons_de_commande(&p.etablissement, &s1)
        .await?;
    if bons_s1.is_empty() {
        return Err(s.erreur("aucun bon de la table S1 au registre du serveur"));
    }

    // Transfert de S2 vers S3, puis fusion de T1 dans S3 (journal de service).
    s.poste.regler(date, hm(12, 50))?;
    s.poste
        .noyau
        .transferer_table("S2", "S3")
        .map_err(|e| s.erreur(e))?;
    s.poste.regler(date, hm(12, 52))?;
    let vue = s
        .poste
        .noyau
        .fusionner_tables("T1", "S3")
        .map_err(|e| s.erreur(e))?;
    s.rapport.journal = vue.journal.iter().map(|e| e.detail.clone()).collect();
    s.poste.regler(date, hm(12, 55))?;
    s.poste
        .noyau
        .ouvrir_table("S3", None)
        .map_err(|e| s.erreur(e))?;
    s.envoyer("S3").or_else(|e| {
        if e.to_string().contains("rien de nouveau") {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    s.poste.noyau.poser_table().map_err(|e| s.erreur(e))?;

    // S1 : une part par article (un ticket), puis le reste en trois parts égales (un ticket).
    s.poste.regler(date, hm(13, 30))?;
    let t = s
        .poste
        .noyau
        .ouvrir_table("S1", None)
        .map_err(|e| s.erreur(e))?;
    let premiere = t
        .panier
        .lignes
        .first()
        .ok_or_else(|| s.erreur("table S1 vide"))?;
    let part = s
        .poste
        .noyau
        .scinder_table(&[PartScissionDto {
            num: premiere.num,
            quantite_milli: 1_000,
        }])
        .map_err(|e| s.erreur(e))?;
    let n = s.numero_cb();
    s.valider("S1", "PAR_ARTICLE", &[cb(part.panier.totaux.ttc, n)])?;
    s.poste.regler(date, hm(13, 32))?;
    s.poste
        .noyau
        .ouvrir_table("S1", None)
        .map_err(|e| s.erreur(e))?;
    let parts = s
        .poste
        .noyau
        .calculer_partage(&ModePartageDto::PartsEgales { parts: 3 })
        .map_err(|e| s.erreur(e))?;
    let n = s.numero_cb();
    let reglements: Vec<ReglementDto> = parts
        .parts
        .iter()
        .enumerate()
        .map(|(i, m)| if i == 1 { especes(*m) } else { cb(*m, n + i) })
        .collect();
    let ticket = s.valider("S1", "PARTS_EGALES", &reglements)?;
    if ticket.totaux.ttc != parts.total {
        return Err(s.erreur("parts égales : total du ticket différent du total partagé"));
    }

    // S3 : lignes affectées aux couverts, addition par couvert (un ticket, N règlements).
    s.poste.regler(date, hm(13, 40))?;
    let t = s
        .poste
        .noyau
        .ouvrir_table("S3", None)
        .map_err(|e| s.erreur(e))?;
    let couverts = t.couverts.max(1);
    for (i, l) in t.panier.lignes.iter().enumerate() {
        let couvert = u16::try_from(i % usize::from(couverts)).unwrap_or(0) + 1;
        s.poste
            .noyau
            .affecter_couvert(l.num, Some(couvert))
            .map_err(|e| s.erreur(e))?;
    }
    let parts = s
        .poste
        .noyau
        .calculer_partage(&ModePartageDto::ParCouvert)
        .map_err(|e| s.erreur(e))?;
    let n = s.numero_cb();
    let reglements: Vec<ReglementDto> = parts
        .parts
        .iter()
        .enumerate()
        .filter(|(_, m)| **m > 0)
        .map(|(i, m)| cb(*m, n + i))
        .collect();
    s.valider("S3", "PAR_COUVERT", &reglements)?;
    let plan = s.poste.noyau.plan_salle().map_err(|e| s.erreur(e))?;
    if plan
        .zones
        .iter()
        .flat_map(|z| z.tables.iter())
        .any(|t| t.ouverte.is_some())
    {
        return Err(s.erreur("tables encore ouvertes après les additions"));
    }

    // Dernière synchronisation des bons, bilan du registre, fin de service : X, fermeture, Z.
    s.poste.synchroniser_commandes_table().await?;
    s.rapport.bons_serveur = serveur
        .depot
        .bons_de_commande(&p.etablissement, &s1)
        .await?
        .len();
    let ventes = u32::try_from(s.rapport.tickets.len()).unwrap_or(u32::MAX);
    let rapport = std::mem::take(&mut s.rapport);
    let journee = fermer_journee(s.poste, date, (ventes, 0, 0))?;
    Ok((journee, rapport))
}
