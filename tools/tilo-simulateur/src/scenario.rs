// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Déroulé d'une simulation : ouverture des postes, plan de la journée (groupes de clients,
//! tickets, coupure réseau, retour) tiré à graine, exécution dans l'ordre du temps simulé sur les
//! vrais noyaux, rapport X, fermeture comptée, Z ; puis synchronisation finale, comparaison des
//! têtes poste / serveur et contrôle `tilo-verify` de chaque poste.

use std::collections::BTreeMap;
use std::time::Duration;

use tilo_fiscal::temps::DateMetier;
use tilo_poste_noyau::ipc::{ComptageDto, CoupureDto, LigneRetourDto, ReglementDto, VueGrille};
use tilo_poste_noyau::{Horloge as _, HorlogeSysteme};

use crate::alea::Alea;
use crate::controle::exporter_et_verifier;
use crate::poste::{CAISSIER, PosteSimule, Profil, derniere_activite, instant_local};
use crate::rapport::{JourneePoste, Montants, Rapport, TeteSynchronisee, TvaTaux};
use crate::serveur::ServeurSimule;
use crate::{ErreurSimulation, Parametres};

/// Fond de caisse d'ouverture : 150 € (5 billets de 20 €, 5 de 10 €).
pub(crate) fn fond() -> ComptageDto {
    ComptageDto {
        coupures: vec![
            CoupureDto {
                valeur: 2000,
                nombre: 5,
            },
            CoupureDto {
                valeur: 1000,
                nombre: 5,
            },
        ],
        autres: BTreeMap::new(),
    }
}

/// Décompose un montant d'espèces en coupures usuelles (comptage du tiroir).
fn coupures(mut reste: i64) -> Vec<CoupureDto> {
    const VALEURS: [u32; 13] = [
        10_000, 5_000, 2_000, 1_000, 500, 200, 100, 50, 20, 10, 5, 2, 1,
    ];
    let mut v = Vec::new();
    for valeur in VALEURS {
        let n = reste / i64::from(valeur);
        if n > 0 {
            reste -= n * i64::from(valeur);
            v.push(CoupureDto {
                valeur,
                nombre: u32::try_from(n).unwrap_or(u32::MAX),
            });
        }
    }
    v
}

pub(crate) const fn hm(h: u32, m: u32) -> u32 {
    h * 60 + m
}

/// Carte vendue par un poste, classée d'après les catégories du référentiel.
#[derive(Clone, Debug, Default)]
struct Carte {
    plats: Vec<String>,
    pizzas: Vec<String>,
    entrees: Vec<String>,
    desserts: Vec<String>,
    boissons: Vec<String>,
    cafes: Vec<String>,
}

impl Carte {
    fn depuis(grille: &VueGrille, prefixe: &str) -> Self {
        let retenus: Vec<_> = if !prefixe.is_empty()
            && grille
                .articles
                .iter()
                .any(|a| a.categorie.starts_with(prefixe))
        {
            grille
                .articles
                .iter()
                .filter(|a| a.categorie.starts_with(prefixe))
                .collect()
        } else {
            grille.articles.iter().collect()
        };
        let mut c = Carte::default();
        for a in retenus {
            let cat = a.categorie.to_uppercase();
            let code = a.code.clone();
            let contient = |mots: &[&str]| mots.iter().any(|m| cat.contains(m));
            if a.code.to_uppercase().contains("CAFE") {
                c.cafes.push(code);
            } else if contient(&["BOISSON", "VIN", "BIERE", "BAR", "APERITIF"]) {
                c.boissons.push(code);
            } else if contient(&["DESSERT"]) {
                c.desserts.push(code);
            } else if contient(&["ANTIPAST", "ENTREE"]) {
                c.entrees.push(code);
            } else {
                if contient(&["PIZZA"]) {
                    c.pizzas.push(code.clone());
                }
                c.plats.push(code);
            }
        }
        if c.pizzas.is_empty() {
            c.pizzas = c.plats.clone();
        }
        if c.cafes.is_empty() {
            c.cafes = c.boissons.clone();
        }
        c
    }

    fn complete(&self) -> bool {
        !self.plats.is_empty() && !self.boissons.is_empty()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Paiement {
    Cb,
    Especes { arrondi: bool },
    Mixte,
}

#[derive(Clone, Debug)]
struct Commande {
    regime: &'static str,
    lignes: BTreeMap<String, i64>,
    paiement: Paiement,
    annuler: bool,
}

#[derive(Clone, Debug)]
enum Action {
    Ticket(Commande),
    Couper,
    Retablir,
    Retour,
}

#[derive(Clone, Debug)]
struct Evenement {
    minute: u32,
    poste: usize,
    action: Action,
}

fn ajouter(lignes: &mut BTreeMap<String, i64>, alea: &mut Alea, liste: &[String], n: u64) {
    for _ in 0..n {
        if let Some(code) = alea.choisir(liste) {
            *lignes.entry(code.clone()).or_insert(0) += 1_000;
        }
    }
}

fn paiement(alea: &mut Alea, poids: [u64; 3]) -> Paiement {
    match alea.pondere(&poids) {
        Some(1) => Paiement::Especes {
            arrondi: alea.pourcent(50),
        },
        Some(2) => Paiement::Mixte,
        _ => Paiement::Cb,
    }
}

/// Postes par rôle (repli sur le premier poste si un rôle manque).
struct Roles {
    salle: usize,
    comptoir: Option<usize>,
    bar: Option<usize>,
}

impl Roles {
    fn depuis(postes: &[PosteSimule]) -> Self {
        let trouver = |p: Profil| postes.iter().position(|x| x.profil == p);
        Roles {
            salle: trouver(Profil::Salle).unwrap_or(0),
            comptoir: trouver(Profil::Comptoir),
            bar: trouver(Profil::Bar),
        }
    }
}

/// Plan d'une journée, trié par minute.
fn planifier(
    roles: &Roles,
    cartes: &[Carte],
    jour: u32,
    p: &Parametres,
    alea: &mut Alea,
) -> Vec<Evenement> {
    let mut plan = Vec::new();
    let carte = |i: usize| cartes.get(i).cloned().unwrap_or_default();
    let services: Vec<(u32, u32, u64)> = if p.courte {
        vec![(hm(12, 0), hm(13, 15), 100)]
    } else {
        vec![(hm(12, 0), hm(14, 15), 45), (hm(19, 0), hm(22, 30), 55)]
    };
    let couverts = u64::from(p.couverts.max(1));
    for (debut, fin, part) in services {
        let mut restants = (couverts * part).div_ceil(100);
        while restants > 0 {
            let taille =
                (alea.pondere(&[15, 40, 15, 20, 6, 4]).unwrap_or(1) as u64 + 1).min(restants);
            restants -= taille;
            let arrivee = debut + u32::try_from(alea.sous(u64::from(fin - debut))).unwrap_or(0);
            let canal = alea.pondere(&[62, 28, 10]).unwrap_or(0);
            let mut lignes = BTreeMap::new();
            let (poste, minute, regime, poids) = match (canal, roles.comptoir, roles.bar) {
                (1, comptoir, _) => {
                    let i = comptoir.unwrap_or(roles.salle);
                    let c = carte(i);
                    ajouter(&mut lignes, alea, &c.pizzas, taille);
                    for _ in 0..taille {
                        if alea.pourcent(40) {
                            ajouter(&mut lignes, alea, &c.boissons, 1);
                        }
                        if alea.pourcent(20) {
                            ajouter(&mut lignes, alea, &c.desserts, 1);
                        }
                    }
                    let regime = if alea.pourcent(15) {
                        "SUR_PLACE"
                    } else {
                        "A_EMPORTER"
                    };
                    (i, arrivee, regime, [55, 35, 10])
                }
                (2, _, Some(bar)) => {
                    let c = carte(bar);
                    ajouter(&mut lignes, alea, &c.boissons, taille);
                    if alea.pourcent(25) {
                        ajouter(&mut lignes, alea, &c.entrees, 1);
                    }
                    (bar, arrivee, "SUR_PLACE", [45, 50, 5])
                }
                _ => {
                    let i = roles.salle;
                    let c = carte(i);
                    if taille >= 2 && alea.pourcent(35) {
                        ajouter(&mut lignes, alea, &c.entrees, 1 + taille / 4);
                    }
                    for _ in 0..taille {
                        if alea.pourcent(65) {
                            ajouter(&mut lignes, alea, &c.pizzas, 1);
                        } else {
                            ajouter(&mut lignes, alea, &c.plats, 1);
                        }
                        if alea.pourcent(75) {
                            ajouter(&mut lignes, alea, &c.boissons, 1);
                        }
                        if alea.pourcent(40) {
                            ajouter(&mut lignes, alea, &c.desserts, 1);
                        }
                        if alea.pourcent(45) {
                            ajouter(&mut lignes, alea, &c.cafes, 1);
                        }
                    }
                    let duree = if p.courte {
                        alea.entre(5, 20)
                    } else {
                        alea.entre(45, 80)
                    };
                    let minute = (arrivee + u32::try_from(duree).unwrap_or(45)).min(hm(23, 0));
                    (i, minute, "SUR_PLACE", [60, 25, 15])
                }
            };
            if lignes.is_empty() {
                continue;
            }
            plan.push(Evenement {
                minute,
                poste,
                action: Action::Ticket(Commande {
                    regime,
                    lignes,
                    paiement: paiement(alea, poids),
                    annuler: alea.pourcent(2),
                }),
            });
        }
    }

    // Bar : apéritifs du soir et cafés du midi ; coupure réseau (première journée).
    let reseau = roles.bar.or(roles.comptoir).unwrap_or(roles.salle);
    if let Some(bar) = roles.bar {
        let c = carte(bar);
        let extras: Vec<(u32, u32, u64, bool)> = if p.courte {
            vec![(hm(12, 25), hm(12, 45), 3, false)]
        } else {
            vec![
                (hm(18, 30), hm(19, 45), couverts / 10 + 1, false),
                (hm(13, 30), hm(14, 30), couverts / 15 + 1, true),
            ]
        };
        for (debut, fin, n, cafe) in extras {
            for _ in 0..n {
                let mut lignes = BTreeMap::new();
                let liste = if cafe { &c.cafes } else { &c.boissons };
                let n = alea.entre(1, 3);
                ajouter(&mut lignes, alea, liste, n);
                if lignes.is_empty() {
                    continue;
                }
                plan.push(Evenement {
                    minute: debut + u32::try_from(alea.sous(u64::from(fin - debut))).unwrap_or(0),
                    poste: bar,
                    action: Action::Ticket(Commande {
                        regime: "SUR_PLACE",
                        lignes,
                        paiement: paiement(alea, [40, 55, 5]),
                        annuler: false,
                    }),
                });
            }
        }
    }
    if p.coupure && jour == 0 {
        let (couper, retablir) = if p.courte {
            (hm(12, 20), hm(12, 50))
        } else {
            (hm(19, 30), hm(21, 30))
        };
        plan.push(Evenement {
            minute: couper,
            poste: reseau,
            action: Action::Couper,
        });
        plan.push(Evenement {
            minute: retablir,
            poste: reseau,
            action: Action::Retablir,
        });
    }
    // Première commande à emporter du comptoir (le retour du jour s'y rapporte).
    let comptoir = roles.comptoir.unwrap_or(roles.salle);
    let c = carte(comptoir);
    let mut lignes = BTreeMap::new();
    ajouter(&mut lignes, alea, &c.pizzas, 2);
    ajouter(&mut lignes, alea, &c.desserts, 1);
    if !lignes.is_empty() {
        plan.push(Evenement {
            minute: hm(11, 50),
            poste: comptoir,
            action: Action::Ticket(Commande {
                regime: "A_EMPORTER",
                lignes,
                paiement: Paiement::Cb,
                annuler: false,
            }),
        });
    }
    // Un retour (avoir remboursé en espèces) par journée, au comptoir.
    plan.push(Evenement {
        minute: if p.courte { hm(13, 20) } else { hm(20, 15) },
        poste: roles.comptoir.unwrap_or(roles.salle),
        action: Action::Retour,
    });
    // Au moins une annulation par journée (erreur de saisie, contre-passation).
    let tickets: Vec<usize> = plan
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e.action, Action::Ticket(_)))
        .map(|(i, _)| i)
        .collect();
    if let Some(i) = alea.choisir(&tickets).copied()
        && let Some(Evenement {
            action: Action::Ticket(c),
            ..
        }) = plan.get_mut(i)
    {
        c.annuler = true;
    }
    plan.sort_by_key(|e| (e.minute, e.poste));
    plan
}

/// Compteurs d'un poste pendant une journée.
#[derive(Clone, Debug, Default)]
struct Compteurs {
    ventes: u32,
    annulations: u32,
    retours: u32,
    numeros: Vec<String>,
    cartes: u64,
}

fn cb(montant: i64, n: u64) -> ReglementDto {
    ReglementDto {
        moyen: "CB".to_owned(),
        montant,
        ref_externe: Some(format!("SIM-{n:06}")),
    }
}

fn esp(montant: i64) -> ReglementDto {
    ReglementDto {
        moyen: "ESPECES".to_owned(),
        montant,
        ref_externe: None,
    }
}

pub(crate) fn reglements(total: i64, p: Paiement, n: u64) -> Vec<ReglementDto> {
    match p {
        Paiement::Cb => vec![cb(total, n)],
        Paiement::Especes { arrondi } => {
            let m = if arrondi {
                total.div_euclid(500) * 500 + if total % 500 == 0 { 0 } else { 500 }
            } else {
                total
            };
            vec![esp(m)]
        }
        Paiement::Mixte if total > 1_500 => {
            let e = if total > 3_000 { 2_000 } else { 1_000 };
            vec![esp(e), cb(total - e, n)]
        }
        Paiement::Mixte => vec![cb(total, n)],
    }
}

fn encaisser(
    poste: &mut PosteSimule,
    date: DateMetier,
    minute: u32,
    commande: &Commande,
    compteurs: &mut Compteurs,
) -> Result<(), ErreurSimulation> {
    let mut annuler = commande.annuler;
    loop {
        poste.regler(date, minute)?;
        if commande.regime != poste.config.vente.regime_defaut {
            poste
                .noyau
                .choisir_regime(commande.regime)
                .map_err(|e| poste.erreur(e))?;
        }
        let mut total = 0;
        for (code, quantite) in &commande.lignes {
            total = poste
                .noyau
                .ajouter_ligne(code, *quantite)
                .map_err(|e| poste.erreur(format!("{code} : {e}")))?
                .totaux
                .ttc;
        }
        compteurs.cartes += 1;
        let ticket = poste
            .noyau
            .valider(&reglements(total, commande.paiement, compteurs.cartes))
            .map_err(|e| poste.erreur(e))?;
        compteurs.ventes += 1;
        if !annuler {
            compteurs.numeros.push(ticket.numero);
            return Ok(());
        }
        // Erreur de saisie : contre-passation (jamais de modification), puis nouvelle saisie.
        poste.regler(date, minute)?;
        poste
            .noyau
            .annuler(&ticket.numero, "ERREUR_SAISIE", None)
            .map_err(|e| poste.erreur(e))?;
        compteurs.annulations += 1;
        annuler = false;
    }
}

fn retour(
    poste: &mut PosteSimule,
    date: DateMetier,
    minute: u32,
    compteurs: &mut Compteurs,
) -> Result<(), ErreurSimulation> {
    let Some(numero) = compteurs.numeros.first().cloned() else {
        return Ok(());
    };
    poste.regler(date, minute)?;
    let lignes = [LigneRetourDto {
        num: 1,
        quantite_milli: 1_000,
    }];
    let evaluation = poste
        .noyau
        .evaluer_retour(&numero, &lignes)
        .map_err(|e| poste.erreur(e))?;
    poste
        .noyau
        .retourner(
            &numero,
            &lignes,
            &[esp(evaluation.remboursement)],
            "RETOUR",
            Some("article retourné par le client (simulation)".to_owned()),
        )
        .map_err(|e| poste.erreur(e))?;
    compteurs.retours += 1;
    Ok(())
}

async fn journee(
    postes: &mut [PosteSimule],
    date: DateMetier,
    jour: u32,
    p: &Parametres,
    alea: &mut Alea,
    rapport: &mut Rapport,
) -> Result<(), ErreurSimulation> {
    let mut cartes = Vec::new();
    for poste in postes.iter_mut() {
        poste.regler(date, hm(10, 45))?;
        poste.rafraichir_referentiel().await?;
        poste
            .noyau
            .connecter(CAISSIER.0, CAISSIER.1)
            .map_err(|e| poste.erreur(e))?;
        poste
            .noyau
            .ouvrir_session(fond())
            .map_err(|e| poste.erreur(e))?;
        let grille = poste
            .noyau
            .articles(None, None)
            .map_err(|e| poste.erreur(e))?;
        let carte = Carte::depuis(&grille, &p.prefixe_categories);
        if !carte.complete() {
            return Err(poste.erreur(format!(
                "carte incomplète (plats et boissons attendus, préfixe « {} ») : {} articles \
                 vendables",
                p.prefixe_categories, grille.total
            )));
        }
        cartes.push(carte);
    }
    let roles = Roles::depuis(postes);
    let plan = planifier(&roles, &cartes, jour, p, alea);
    let mut compteurs = vec![Compteurs::default(); postes.len()];
    for ev in plan {
        let (Some(poste), Some(c)) = (postes.get_mut(ev.poste), compteurs.get_mut(ev.poste)) else {
            continue;
        };
        match &ev.action {
            Action::Ticket(commande) => encaisser(poste, date, ev.minute, commande, c)?,
            Action::Retour => retour(poste, date, ev.minute, c)?,
            Action::Couper => {
                poste.regler(date, ev.minute)?;
                poste.relais.couper();
                poste
                    .attendre("passage hors ligne", Duration::from_secs(60), |e| {
                        !e.en_ligne && e.derniere_erreur_sync.is_some()
                    })
                    .await?;
                tracing::info!(source = %poste.source, "réseau coupé");
            }
            Action::Retablir => {
                poste.regler(date, ev.minute)?;
                poste.relais.retablir();
                poste.synchroniser();
                tracing::info!(source = %poste.source, "réseau rétabli");
            }
        }
    }

    // Fermeture : rapport X, comptage exact du tiroir et des cartes, Z.
    for (poste, c) in postes.iter_mut().zip(compteurs) {
        let j = fermer_journee(poste, date, (c.ventes, c.annulations, c.retours))?;
        rapport.postes.push(j);
    }
    Ok(())
}

/// Fermeture d'une journée sur un poste : rapport X, fermeture de session avec comptage exact du
/// tiroir et des cartes, Z (et M / A en cascade), déconnexion, synchronisation déclenchée.
pub(crate) fn fermer_journee(
    poste: &mut PosteSimule,
    date: DateMetier,
    (ventes, annulations, retours): (u32, u32, u32),
) -> Result<JourneePoste, ErreurSimulation> {
    poste.regler(date, hm(23, 10))?;
    let x = poste.noyau.rapport_x(false).map_err(|e| poste.erreur(e))?;
    let attendu = x.especes.as_ref().map_or(0, |e| e.attendu);
    let net = |moyen: &str| {
        x.moyens
            .iter()
            .find(|m| m.moyen == moyen)
            .map_or(0, |m| m.net)
    };
    poste.regler(date, hm(23, 12))?;
    poste
        .noyau
        .fermer_session(
            ComptageDto {
                coupures: coupures(attendu),
                autres: BTreeMap::from([("CB".to_owned(), net("CB"))]),
            },
            None,
        )
        .map_err(|e| {
            poste.erreur(format!(
                "{e} (espèces attendues selon le X : {:?}, moyens : {:?})",
                x.especes, x.moyens
            ))
        })?;
    poste.regler(date, hm(23, 15))?;
    let clotures = poste.noyau.cloture_z(None).map_err(|e| poste.erreur(e))?;
    let z = clotures
        .iter()
        .find(|c| c.niveau == "J")
        .ok_or_else(|| poste.erreur("Z absent"))?;
    let journee = JourneePoste {
        source: poste.source.as_str().to_owned(),
        profil: poste.profil.code().to_owned(),
        date: date.en_texte(),
        ventes,
        annulations,
        retours,
        hors_ligne: x.tickets_hors_ligne,
        ca: Montants {
            ht: z.ca.ht,
            tva: z.ca.tva,
            ttc: z.ca.ttc,
        },
        tva: x
            .tva
            .iter()
            .map(|t| TvaTaux {
                taux_bp: t.taux_bp,
                montants: Montants {
                    ht: t.montants.ht,
                    tva: t.montants.tva,
                    ttc: t.montants.ttc,
                },
            })
            .collect(),
        especes: net("ESPECES"),
        cb: net("CB"),
        z_numero: z.numero_niveau,
        perpetuel_ttc: z.perpetuel_ttc,
        clotures: clotures.iter().map(|c| c.niveau.clone()).collect(),
    };
    poste.noyau.deconnecter().map_err(|e| poste.erreur(e))?;
    poste.synchroniser();
    Ok(journee)
}

/// Première journée simulable pour les postes `fiches` : jamais avant aujourd'hui, la mise en
/// service ni le lendemain de la dernière activité d'un poste (aucun recul d'horloge,
/// INV-INALT-14) ; au plus tôt `date_debut`.
pub(crate) fn premiere_journee(
    fiches: &[tilo_store_pg::organisation::PosteEnregistre],
    racine_postes: &std::path::Path,
    date_debut: Option<DateMetier>,
) -> Result<DateMetier, ErreurSimulation> {
    let systeme = HorlogeSysteme {
        tz_min: 60,
        coupure_min: 240,
    };
    let mut debut = systeme
        .maintenant()
        .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?
        .date_metier;
    if let Some(d) = date_debut {
        debut = debut.max(d);
    }
    for f in fiches {
        let source = tilo_fiscal::numerotation::SourceId::nouveau(&f.source)
            .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?;
        let dossier = tilo_enrolement::DossierPoste::nouveau(racine_postes, &f.source);
        let config = dossier
            .lire_config()
            .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?;
        let mes = DateMetier::depuis_texte(&config.mise_en_service)
            .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?;
        debut = debut.max(mes);
        if let Some((d, _)) = derniere_activite(&dossier, &source)? {
            let lendemain = d
                .lendemain()
                .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?;
            debut = debut.max(lendemain);
        }
    }

    Ok(debut)
}

/// Fin de simulation : synchronisation finale (tout acquitté, têtes identiques côté serveur),
/// puis export de contrôle et vérification `tilo-verify` de chaque poste (code 0 exigé).
pub(crate) async fn finaliser(
    serveur: &ServeurSimule,
    postes: Vec<PosteSimule>,
    exports: &std::path::Path,
    date: DateMetier,
    rapport: &mut Rapport,
) -> Result<(), ErreurSimulation> {
    // Synchronisation finale : tout est acquitté, têtes identiques côté serveur.
    for poste in &postes {
        let etat = poste
            .attendre("synchronisation finale", Duration::from_secs(180), |e| {
                e.en_ligne && e.en_attente_sync == 0
            })
            .await?;
        let tete = serveur.depot.tete(&poste.source).await?.ok_or_else(|| {
            ErreurSimulation::Synchronisation(format!("{} absent du serveur", poste.source))
        })?;
        if tete.dernier_seq != etat.reel.tete.seq || tete.bloquee {
            return Err(ErreurSimulation::Synchronisation(format!(
                "{} : tête serveur {} (bloquée : {}), tête locale {}",
                poste.source, tete.dernier_seq, tete.bloquee, etat.reel.tete.seq
            )));
        }
        rapport.tetes.push(TeteSynchronisee {
            source: poste.source.as_str().to_owned(),
            locale: etat.reel.tete.seq,
            serveur: tete.dernier_seq,
        });
    }

    // Export de contrôle et vérification de chaque poste (code 0 exigé).
    std::fs::create_dir_all(exports)
        .map_err(|e| ErreurSimulation::Controle(format!("{} : {e}", exports.display())))?;
    let horodatage = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    for poste in postes {
        let arrete = poste.arreter().await?;
        let vers = exports.join(format!(
            "{}-{}-{horodatage}",
            arrete.source,
            date.en_texte()
        ));
        let (controle, texte) = exporter_et_verifier(&arrete, &vers)?;
        if controle.code_verify != 0 {
            return Err(ErreurSimulation::Controle(format!(
                "{} : tilo-verify code {}\n{texte}",
                arrete.source, controle.code_verify
            )));
        }
        rapport.controles.push(controle);
    }
    Ok(())
}

/// Simule `p.jours` journées de l'établissement `p.etablissement` sur ses postes enrôlés, avec le
/// serveur `serveur`, puis contrôle chaque poste (`tilo-verify`, code 0 exigé).
pub async fn simuler(serveur: &ServeurSimule, p: &Parametres) -> Result<Rapport, ErreurSimulation> {
    if p.jours == 0 || p.couverts == 0 {
        return Err(ErreurSimulation::Configuration(
            "jours et couverts doivent être positifs".to_owned(),
        ));
    }
    let fiches = serveur.depot.postes(Some(&p.etablissement)).await?;
    if fiches.is_empty() {
        return Err(ErreurSimulation::Configuration(format!(
            "aucun poste enrôlé pour l'établissement {} (poste_enroler)",
            p.etablissement
        )));
    }
    let debut = premiere_journee(&fiches, &p.racine_postes, p.date_debut)?;
    let mut postes = Vec::new();
    for f in fiches {
        let depart = instant_local(debut, hm(10, 30), 0, 60)?;
        postes.push(PosteSimule::ouvrir(f, &p.racine_postes, serveur, depart).await?);
    }
    let mut alea = Alea::nouveau(p.graine);
    let mut rapport = Rapport {
        etablissement: p.etablissement.clone(),
        graine: p.graine,
        ..Rapport::default()
    };
    let mut date = debut;
    for jour in 0..p.jours {
        tracing::info!(date = %date.en_texte(), "journée simulée");
        journee(&mut postes, date, jour, p, &mut alea, &mut rapport).await?;
        rapport.journees.push(date.en_texte());
        if jour + 1 < p.jours {
            date = date
                .lendemain()
                .map_err(|e| ErreurSimulation::Configuration(e.to_string()))?;
        }
    }

    finaliser(serveur, postes, &p.exports, date, &mut rapport).await?;
    Ok(rapport)
}

#[cfg(test)]
mod tests {
    use super::{Paiement, coupures, reglements};

    #[test]
    fn coupures_exactes() {
        let total: i64 = coupures(18_789)
            .iter()
            .map(|c| i64::from(c.valeur) * i64::from(c.nombre))
            .sum();
        assert_eq!(total, 18_789);
        assert!(coupures(0).is_empty());
    }

    #[test]
    fn reglements_couvrent_le_total() {
        let r = reglements(2_340, Paiement::Especes { arrondi: true }, 1);
        assert_eq!(r.first().map(|x| x.montant), Some(2_500));
        let r = reglements(4_000, Paiement::Mixte, 2);
        assert_eq!(r.iter().map(|x| x.montant).sum::<i64>(), 4_000);
        let r = reglements(1_000, Paiement::Mixte, 3);
        assert_eq!(r.len(), 1);
    }
}
