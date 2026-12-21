// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Scénario de démonstration « **commande à table → ticket fiscal** » (F-RES-12, ADR 0005),
//! de bout en bout et sans raccourci :
//!
//! 1. des bornes de démonstration sont enregistrées pour l'établissement par la couche
//!    `tilo-store-pg` (comme l'outil MCP `borne_enregistrer` : jeton remis une fois, JET
//!    `PARAM_MODIFIE` avec auteur explicite dans la chaîne serveur) ;
//! 2. chaque table commande par l'**API HTTP réelle** de la borne (`tilo-borne` : carte, panier
//!    calculé par `tilo-domain`, commande recalculée côté serveur), appelle le serveur, demande
//!    l'addition et suit l'état de sa commande ;
//! 3. la caisse (vrai `tilo-poste-noyau`, synchronisation mTLS avec le vrai `tilo-serveur`) lit
//!    la file `commandes-table`, reprend chaque commande dans un panier **au même total**
//!    (TECH-RES-03), la passe en préparation puis servie, et l'encaisse : ticket chaîné et
//!    doublement signé (ML-DSA-87 + ECDSA P-384), que la commande cite (`ENCAISSEE`,
//!    TECH-RES-02) ; une commande envoyée en double est annulée par la caisse, **sans ticket**
//!    (TECH-RES-01 : une commande n'est pas une vente) ;
//! 4. clôture Z de la caisse, synchronisation, export de contrôle et `tilo-verify` (code 0
//!    exigé), puis révocation des bornes de démonstration (JET `PARAM_MODIFIE`).
//!
//! La borne est soit celle d'une URL donnée (binaire `tilo-borne` lancé à part, HTTP clair en
//! boucle locale), soit le routeur `tilo-borne` servi par le simulateur sur `127.0.0.1:<port>`.
//! Les écritures de la chaîne serveur (bornes) sont horodatées à l'heure réelle ; la caisse suit
//! son horloge simulée (jamais de recul, INV-INALT-14).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tilo_api_types::commandes_table::CommandeTableDto;
use tilo_borne::{ConfigBorne, EtatBorne, HorlogeSysteme};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::DepotPg;
use tilo_store_pg::borne::DemandeBorne;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::ErreurSimulation;
use crate::alea::Alea;
use crate::poste::{CAISSIER, PosteSimule, instant_local};
use crate::rapport::Rapport;
use crate::scenario::{
    Paiement, fermer_journee, finaliser, fond, hm, premiere_journee, reglements,
};
use crate::serveur::ServeurSimule;

/// Préfixe des tables de démonstration (`DEMO1`, `DEMO2`…).
pub const PREFIXE_TABLE: &str = "DEMO";
/// Libellé des bornes de démonstration.
pub const LIBELLE_BORNE: &str = "Démonstration service à table";
/// Nombre maximal de tables du scénario.
pub const TABLES_MAX: u32 = 20;

/// Paramètres du scénario « service à table ».
#[derive(Clone, Debug)]
pub struct ParametresBorne {
    /// Racine des dossiers de poste.
    pub racine_postes: PathBuf,
    /// Établissement (`PIZZ`).
    pub etablissement: String,
    /// Code de la caisse qui encaisse (`P01`).
    pub poste: String,
    /// Nombre de tables (au moins 4 pour la démonstration complète).
    pub tables: u32,
    /// Graine de l'aléa (composition des commandes).
    pub graine: u64,
    /// Préfixe attendu des catégories de la carte (`PZ_`) ; vide : pas de contrôle.
    pub prefixe_categories: String,
    /// Journée souhaitée (au plus tôt le lendemain de la dernière activité de la caisse).
    pub date_debut: Option<DateMetier>,
    /// Répertoire des exports de contrôle.
    pub exports: PathBuf,
    /// URL d'une borne déjà lancée (`http://127.0.0.1:8445`) ; `None` : borne servie par le
    /// simulateur.
    pub url_borne: Option<String>,
}

/// Commande d'une table, vue de la borne et de la caisse.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CommandeDemo {
    /// Table.
    pub table: String,
    /// Identifiant de la commande (UUID).
    pub commande_id: String,
    /// Numéro d'affichage (non fiscal).
    pub numero: i64,
    /// Nombre de lignes.
    pub lignes: usize,
    /// Total TTC calculé par la borne (centimes).
    pub total_borne: i64,
    /// Total TTC du panier repris par la caisse (centimes) ; `None` : commande non reprise.
    pub total_caisse: Option<i64>,
    /// États successifs observés **côté borne** (`GET /api/commandes`).
    pub etats: Vec<String>,
    /// Numéro du ticket fiscal cité par la commande (`ENCAISSEE`).
    pub ticket: Option<String>,
    /// Moyens de paiement du ticket.
    pub paiement: Option<String>,
}

/// Partie « borne » du rapport.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RapportBorne {
    /// URL de la borne utilisée.
    pub url: String,
    /// Caisse qui encaisse (source).
    pub poste: String,
    /// Catégories de la carte servie par la borne.
    pub categories: Vec<String>,
    /// Articles de la carte.
    pub articles: usize,
    /// Tables équipées (bornes de démonstration) et position du JET `PARAM_MODIFIE`.
    pub bornes: Vec<(String, u64)>,
    /// Commandes passées (y compris celle annulée).
    pub commandes: Vec<CommandeDemo>,
    /// Appels du serveur et demandes d'addition traités par la caisse.
    pub demandes_traitees: u32,
    /// Bornes de démonstration révoquées en fin de scénario.
    pub revoquees: usize,
}

impl RapportBorne {
    /// Commandes encaissées (ticket cité).
    #[must_use]
    pub fn encaissees(&self) -> Vec<&CommandeDemo> {
        self.commandes
            .iter()
            .filter(|c| c.etats.last().is_some_and(|e| e == "ENCAISSEE"))
            .collect()
    }

    /// Commandes annulées (sans ticket).
    #[must_use]
    pub fn annulees(&self) -> Vec<&CommandeDemo> {
        self.commandes
            .iter()
            .filter(|c| c.etats.last().is_some_and(|e| e == "ANNULEE"))
            .collect()
    }
}

/// Champ d'une réponse JSON (`Null` s'il manque).
fn champ<'a>(v: &'a Value, cle: &str) -> &'a Value {
    v.get(cle).unwrap_or(&Value::Null)
}

fn err_borne(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Configuration(format!("borne : {e}"))
}

/// Borne servie par le simulateur (routeur `tilo-borne` réel, HTTP en boucle locale).
struct BorneLocale {
    url: String,
    arret: Option<oneshot::Sender<()>>,
    tache: JoinHandle<()>,
}

impl BorneLocale {
    async fn demarrer(depot: Arc<DepotPg>) -> Result<Self, ErreurSimulation> {
        let etat = EtatBorne::nouveau(depot, ConfigBorne::default(), Arc::new(HorlogeSysteme));
        let routeur = tilo_borne::routeur(etat, None);
        let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(err_borne)?;
        let adresse = ecouteur.local_addr().map_err(err_borne)?;
        let (arret, rx) = oneshot::channel::<()>();
        let tache = tokio::spawn(async move {
            let fin = async {
                let _ = rx.await;
            };
            if let Err(e) = axum::serve(ecouteur, routeur)
                .with_graceful_shutdown(fin)
                .await
            {
                tracing::error!(erreur = %e, "borne simulée arrêtée sur erreur");
            }
        });
        Ok(BorneLocale {
            url: format!("http://{adresse}"),
            arret: Some(arret),
            tache,
        })
    }

    async fn arreter(mut self) {
        if let Some(a) = self.arret.take() {
            let _ = a.send(());
        }
        let _ = (&mut self.tache).await;
    }
}

/// Client HTTP de l'API de la borne (comme la PWA : jeton en `Authorization: Bearer`).
struct ClientBorne {
    http: reqwest::Client,
    base: String,
}

impl ClientBorne {
    fn nouveau(base: &str) -> Result<Self, ErreurSimulation> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(err_borne)?;
        Ok(ClientBorne {
            http,
            base: base.trim_end_matches('/').to_owned(),
        })
    }

    async fn appel(
        &self,
        post: bool,
        chemin: &str,
        jeton: &str,
        corps: Option<Value>,
    ) -> Result<Value, ErreurSimulation> {
        let url = format!("{}{chemin}", self.base);
        let mut r = if post {
            self.http.post(&url)
        } else {
            self.http.get(&url)
        }
        .bearer_auth(jeton);
        if let Some(c) = corps {
            r = r
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(c.to_string());
        }
        let reponse = r
            .send()
            .await
            .map_err(|e| err_borne(format!("{url} : {e}")))?;
        let statut = reponse.status();
        let octets = reponse.bytes().await.map_err(err_borne)?;
        let valeur: Value = serde_json::from_slice(&octets).unwrap_or(Value::Null);
        if !statut.is_success() {
            return Err(err_borne(format!("{chemin} : HTTP {statut} {valeur}")));
        }
        Ok(valeur)
    }

    async fn commande(
        &self,
        jeton: &str,
        commande_id: &str,
    ) -> Result<CommandeTableDto, ErreurSimulation> {
        let suivi = self.appel(false, "/api/commandes", jeton, None).await?;
        let commandes: Vec<CommandeTableDto> = serde_json::from_value(suivi).map_err(err_borne)?;
        commandes
            .into_iter()
            .find(|c| c.commande_id == commande_id)
            .ok_or_else(|| {
                err_borne(format!(
                    "commande {commande_id} absente du suivi de la table"
                ))
            })
    }
}

/// Table équipée d'une borne de démonstration.
struct TableDemo {
    code: String,
    borne_id: String,
    jeton: String,
}

/// Carte de la borne classée pour composer des commandes plausibles.
#[derive(Debug, Default)]
struct CarteBorne {
    categories: Vec<String>,
    articles: usize,
    pizzas: Vec<String>,
    plats: Vec<String>,
    entrees: Vec<String>,
    boissons: Vec<String>,
    desserts: Vec<String>,
}

impl CarteBorne {
    fn depuis(carte: &Value) -> Self {
        let mut c = CarteBorne::default();
        for k in champ(carte, "categories").as_array().into_iter().flatten() {
            if let Some(code) = champ(k, "code").as_str() {
                c.categories.push(code.to_owned());
            }
        }
        for a in champ(carte, "articles").as_array().into_iter().flatten() {
            let (Some(code), Some(cat)) =
                (champ(a, "code").as_str(), champ(a, "categorie").as_str())
            else {
                continue;
            };
            c.articles += 1;
            let cat = cat.to_uppercase();
            let contient = |mots: &[&str]| mots.iter().any(|m| cat.contains(m));
            let code = code.to_owned();
            if contient(&["BOISSON", "VIN", "BIERE"]) {
                c.boissons.push(code);
            } else if contient(&["DESSERT"]) {
                c.desserts.push(code);
            } else if contient(&["ANTIPAST", "ENTREE", "SALADE"]) {
                c.entrees.push(code);
            } else if contient(&["PIZZA"]) {
                c.pizzas.push(code);
            } else {
                c.plats.push(code);
            }
        }
        if c.pizzas.is_empty() {
            c.pizzas = c.plats.clone();
        }
        if c.plats.is_empty() {
            c.plats = c.pizzas.clone();
        }
        c
    }

    /// Lignes d'une table de `couverts` personnes (millièmes, une pièce = 1 000).
    fn commande(&self, alea: &mut Alea, couverts: u64, entree: bool) -> BTreeMap<String, i64> {
        let mut lignes = BTreeMap::new();
        let mut ajouter = |alea: &mut Alea, liste: &[String]| {
            if let Some(code) = alea.choisir(liste) {
                *lignes.entry(code.clone()).or_insert(0) += 1_000;
            }
        };
        if entree {
            ajouter(alea, &self.entrees);
        }
        for _ in 0..couverts {
            if alea.pourcent(70) {
                ajouter(alea, &self.pizzas);
            } else {
                ajouter(alea, &self.plats);
            }
            if alea.pourcent(80) {
                ajouter(alea, &self.boissons);
            }
            if alea.pourcent(40) {
                ajouter(alea, &self.desserts);
            }
        }
        lignes
    }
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

/// Ajoute l'état observé côté borne s'il a changé.
async fn observer(
    client: &ClientBorne,
    table: &TableDemo,
    c: &mut CommandeDemo,
) -> Result<CommandeTableDto, ErreurSimulation> {
    let vue = client.commande(&table.jeton, &c.commande_id).await?;
    let etat = vue.etat.code().to_owned();
    if c.etats.last() != Some(&etat) {
        c.etats.push(etat);
    }
    if let Some(t) = &vue.ticket {
        c.ticket = Some(t.numero.clone());
    }
    Ok(vue)
}

/// Envoie une commande depuis la borne de la table (panier calculé, puis commande).
async fn commander(
    client: &ClientBorne,
    table: &TableDemo,
    lignes: &BTreeMap<String, i64>,
) -> Result<CommandeDemo, ErreurSimulation> {
    let corps = json!({"lignes": lignes.iter()
        .map(|(code, q)| json!({"code_article": code, "quantite_milli": q}))
        .collect::<Vec<_>>()});
    let panier = client
        .appel(true, "/api/panier", &table.jeton, Some(corps.clone()))
        .await?;
    let c = client
        .appel(true, "/api/commandes", &table.jeton, Some(corps))
        .await?;
    let commande: CommandeTableDto = serde_json::from_value(c).map_err(err_borne)?;
    if champ(&panier, "total_ttc").as_i64() != Some(commande.total_ttc) {
        return Err(err_borne(format!(
            "table {} : panier affiché {} ≠ commande recalculée {}",
            table.code,
            champ(&panier, "total_ttc"),
            commande.total_ttc
        )));
    }
    Ok(CommandeDemo {
        table: table.code.clone(),
        commande_id: commande.commande_id,
        numero: commande.numero,
        lignes: commande.lignes.len(),
        total_borne: commande.total_ttc,
        etats: vec![commande.etat.code().to_owned()],
        ..CommandeDemo::default()
    })
}

/// Traite à la caisse les demandes de `nature` de la table (rend leur nombre).
fn traiter_demandes(
    poste: &PosteSimule,
    table: &str,
    nature: &str,
) -> Result<u32, ErreurSimulation> {
    let file = poste.noyau.commandes_table().map_err(|e| poste.erreur(e))?;
    let mut n = 0;
    for d in file
        .demandes
        .iter()
        .filter(|d| d.table == table && d.nature == nature)
    {
        poste
            .noyau
            .traiter_demande_table(d.demande_id)
            .map_err(|e| poste.erreur(e))?;
        n += 1;
    }
    Ok(n)
}

fn exiger_dans_file(poste: &PosteSimule, commande_id: &str) -> Result<(), ErreurSimulation> {
    let file = poste.noyau.commandes_table().map_err(|e| poste.erreur(e))?;
    if file.commandes.iter().any(|c| c.commande_id == commande_id) {
        Ok(())
    } else {
        Err(poste.erreur(format!(
            "commande {commande_id} absente de la file commandes-table (erreur : {:?})",
            file.erreur
        )))
    }
}

/// Enregistre une borne par table de démonstration (révoque d'abord celles d'un scénario
/// interrompu) ; JET `PARAM_MODIFIE` avec l'auteur `SIM-DEMO` (LEG-INALT-02).
async fn equiper_tables(
    serveur: &ServeurSimule,
    p: &ParametresBorne,
    rapport: &mut RapportBorne,
) -> Result<Vec<TableDemo>, ErreurSimulation> {
    let auteur = auteur_demo()?;
    let codes: Vec<String> = (1..=p.tables)
        .map(|i| format!("{PREFIXE_TABLE}{i}"))
        .collect();
    for b in serveur.depot.bornes(Some(&p.etablissement)).await? {
        if b.active() && codes.contains(&b.table) && b.libelle == LIBELLE_BORNE {
            serveur
                .depot
                .revoquer_borne(
                    &serveur.serveur,
                    &b.borne_id,
                    "démonstration précédente interrompue",
                    &auteur,
                    maintenant_reel()?,
                )
                .await?;
        }
    }
    let mut tables = Vec::with_capacity(codes.len());
    for code in codes {
        let e = serveur
            .depot
            .enregistrer_borne(
                &serveur.serveur,
                &DemandeBorne {
                    etablissement: p.etablissement.clone(),
                    table: code.clone(),
                    libelle: LIBELLE_BORNE.to_owned(),
                },
                &auteur,
                maintenant_reel()?,
            )
            .await?;
        rapport.bornes.push((code.clone(), e.jet_seq));
        tables.push(TableDemo {
            code,
            borne_id: e.borne.borne_id,
            jeton: e.jeton,
        });
    }
    Ok(tables)
}

async fn revoquer_tables(
    serveur: &ServeurSimule,
    tables: &[TableDemo],
) -> Result<usize, ErreurSimulation> {
    let auteur = auteur_demo()?;
    for t in tables {
        serveur
            .depot
            .revoquer_borne(
                &serveur.serveur,
                &t.borne_id,
                "fin de la démonstration du service à table",
                &auteur,
                maintenant_reel()?,
            )
            .await?;
    }
    Ok(tables.len())
}

fn libelle_paiement(p: Paiement) -> &'static str {
    match p {
        Paiement::Cb => "CB",
        Paiement::Especes { .. } => "espèces",
        Paiement::Mixte => "espèces + CB",
    }
}

/// Service d'une table : commande à la borne, prise en charge, préparation, service, addition,
/// encaissement ; la table `doublon` envoie aussi sa commande en double (annulée par la caisse).
#[allow(clippy::too_many_arguments)]
async fn servir_table(
    poste: &mut PosteSimule,
    client: &ClientBorne,
    table: &TableDemo,
    date: DateMetier,
    debut: u32,
    (doublon, appel, paiement): (bool, bool, Paiement),
    lignes: &BTreeMap<String, i64>,
    rapport: &mut RapportBorne,
) -> Result<(), ErreurSimulation> {
    let n = rapport.commandes.len();
    // La table commande à la borne (et l'envoie deux fois par erreur, ou appelle le serveur).
    poste.regler(date, debut)?;
    let mut commande = commander(client, table, lignes).await?;
    let mut double = None;
    if doublon {
        double = Some(commander(client, table, lignes).await?);
    }
    if appel {
        client
            .appel(
                true,
                "/api/demandes",
                &table.jeton,
                Some(json!({"nature": "APPEL_SERVEUR"})),
            )
            .await?;
    }

    // Caisse : file lue en mTLS ; doublon annulé (sans ticket), appel traité, commande reprise.
    poste.regler(date, debut + 2)?;
    poste.synchroniser_commandes_table().await?;
    exiger_dans_file(poste, &commande.commande_id)?;
    if let Some(d) = double.as_mut() {
        exiger_dans_file(poste, &d.commande_id)?;
        poste
            .noyau
            .marquer_commande_table(&d.commande_id, "ANNULEE")
            .map_err(|e| poste.erreur(e))?;
    }
    rapport.demandes_traitees += traiter_demandes(poste, &table.code, "APPEL_SERVEUR")?;
    let panier = poste
        .noyau
        .reprendre_commande_table(&commande.commande_id)
        .map_err(|e| poste.erreur(e))?;
    commande.total_caisse = Some(panier.totaux.ttc);
    if panier.totaux.ttc != commande.total_borne {
        return Err(poste.erreur(format!(
            "table {} : panier repris à {} ≠ commande de la borne {} (TECH-RES-03)",
            table.code, panier.totaux.ttc, commande.total_borne
        )));
    }
    poste.synchroniser_commandes_table().await?;
    observer(client, table, &mut commande).await?;
    if let Some(d) = double.as_mut() {
        observer(client, table, d).await?;
    }

    // Cuisine puis service : états transmis au serveur, suivis par la borne.
    for (minute, etat) in [(debut + 4, "EN_PREPARATION"), (debut + 15, "SERVIE")] {
        poste.regler(date, minute)?;
        poste
            .noyau
            .marquer_commande_table(&commande.commande_id, etat)
            .map_err(|e| poste.erreur(e))?;
        poste.synchroniser_commandes_table().await?;
        observer(client, table, &mut commande).await?;
    }

    // Addition demandée à la borne, puis encaissement : ticket chaîné et doublement signé.
    poste.regler(date, debut + 16)?;
    client
        .appel(
            true,
            "/api/demandes",
            &table.jeton,
            Some(json!({"nature": "ADDITION"})),
        )
        .await?;
    poste.regler(date, debut + 18)?;
    poste.synchroniser_commandes_table().await?;
    rapport.demandes_traitees += traiter_demandes(poste, &table.code, "ADDITION")?;
    let ticket = poste
        .noyau
        .valider(&reglements(
            panier.totaux.ttc,
            paiement,
            u64::try_from(n).unwrap_or(0) + 1,
        ))
        .map_err(|e| poste.erreur(e))?;
    commande.paiement = Some(libelle_paiement(paiement).to_owned());
    poste.synchroniser_commandes_table().await?;
    let vue = observer(client, table, &mut commande).await?;
    match vue.ticket {
        Some(t) if t.numero == ticket.numero && t.hash == ticket.hash => {}
        autre => {
            return Err(poste.erreur(format!(
                "table {} : la commande cite {autre:?} au lieu du ticket {} (TECH-RES-02)",
                table.code, ticket.numero
            )));
        }
    }
    rapport.commandes.push(commande);
    if let Some(d) = double {
        rapport.commandes.push(d);
    }
    Ok(())
}

/// Déroule le scénario « service à table » sur la caisse `p.poste` de `p.etablissement`.
pub async fn simuler_borne(
    serveur: &ServeurSimule,
    p: &ParametresBorne,
) -> Result<Rapport, ErreurSimulation> {
    if !(1..=TABLES_MAX).contains(&p.tables) {
        return Err(ErreurSimulation::Configuration(format!(
            "tables : de 1 à {TABLES_MAX}"
        )));
    }
    let source = format!("P-{}-{}", p.etablissement, p.poste);
    let fiche = serveur
        .depot
        .postes(Some(&p.etablissement))
        .await?
        .into_iter()
        .find(|f| f.source == source)
        .ok_or_else(|| {
            ErreurSimulation::Configuration(format!(
                "caisse {source} non enrôlée (poste_enroler, rôle SALLE)"
            ))
        })?;
    if !tilo_enrolement::DossierPoste::nouveau(&p.racine_postes, &source)
        .repertoire
        .join("tilo-poste.json")
        .exists()
    {
        return Err(ErreurSimulation::Configuration(format!(
            "dossier de la caisse {source} absent sous {} : enrôler une caisse de démonstration \
             (poste_enroler) puis relancer avec --poste <code>",
            p.racine_postes.display()
        )));
    }
    let date = premiere_journee(std::slice::from_ref(&fiche), &p.racine_postes, p.date_debut)?;
    let mut poste = PosteSimule::ouvrir(
        fiche,
        &p.racine_postes,
        serveur,
        instant_local(date, hm(11, 30), 0, 60)?,
    )
    .await?;

    // Borne : URL donnée (binaire tilo-borne) ou routeur servi ici.
    let locale = match &p.url_borne {
        Some(_) => None,
        None => Some(BorneLocale::demarrer(serveur.depot.clone()).await?),
    };
    let url = p
        .url_borne
        .clone()
        .or_else(|| locale.as_ref().map(|b| b.url.clone()))
        .unwrap_or_default();
    let mut borne = RapportBorne {
        url: url.clone(),
        poste: source.clone(),
        ..RapportBorne::default()
    };
    let client = ClientBorne::nouveau(&url)?;
    let tables = equiper_tables(serveur, p, &mut borne).await?;
    let resultat = derouler(&mut poste, &client, &tables, date, p, &mut borne).await;
    // Bornes de démonstration révoquées dans tous les cas (QR jamais imprimés).
    let revocation = revoquer_tables(serveur, &tables).await;
    if let Some(b) = locale {
        b.arreter().await;
    }
    let journee = match resultat {
        Ok(j) => j,
        Err(e) => {
            let _ = poste.arreter().await;
            return Err(e);
        }
    };
    borne.revoquees = revocation?;
    let mut rapport = Rapport {
        etablissement: p.etablissement.clone(),
        graine: p.graine,
        journees: vec![date.en_texte()],
        postes: vec![journee],
        ..Rapport::default()
    };
    finaliser(serveur, vec![poste], &p.exports, date, &mut rapport).await?;
    rapport.borne = Some(borne);
    Ok(rapport)
}

async fn derouler(
    poste: &mut PosteSimule,
    client: &ClientBorne,
    tables: &[TableDemo],
    date: DateMetier,
    p: &ParametresBorne,
    borne: &mut RapportBorne,
) -> Result<crate::rapport::JourneePoste, ErreurSimulation> {
    // Ouverture de la caisse : référentiel rafraîchi, opérateur, fond de caisse.
    poste.regler(date, hm(11, 30))?;
    poste.rafraichir_referentiel().await?;
    poste
        .noyau
        .connecter(CAISSIER.0, CAISSIER.1)
        .map_err(|e| poste.erreur(e))?;
    poste
        .noyau
        .ouvrir_session(fond())
        .map_err(|e| poste.erreur(e))?;

    // Carte servie par la borne : seulement les catégories de l'établissement.
    let premiere = tables
        .first()
        .ok_or_else(|| ErreurSimulation::Configuration("aucune table".to_owned()))?;
    let vue = client
        .appel(false, "/api/borne", &premiere.jeton, None)
        .await?;
    if champ(&vue, "table").as_str() != Some(premiere.code.as_str()) {
        return Err(err_borne(format!(
            "jeton de {} : borne {vue}",
            premiere.code
        )));
    }
    let carte = CarteBorne::depuis(
        &client
            .appel(false, "/api/carte", &premiere.jeton, None)
            .await?,
    );
    borne.categories = carte.categories.clone();
    borne.articles = carte.articles;
    if let Some(autre) = carte
        .categories
        .iter()
        .find(|c| !c.starts_with(&p.prefixe_categories))
    {
        return Err(err_borne(format!(
            "la carte de {} affiche la catégorie {autre}, hors du préfixe « {} »",
            p.etablissement, p.prefixe_categories
        )));
    }
    if carte.plats.is_empty() || carte.boissons.is_empty() {
        return Err(err_borne(format!(
            "carte incomplète (plats et boissons attendus) : {:?}",
            carte.categories
        )));
    }

    // Service : une table toutes les 20 minutes à partir de 12:00.
    let mut alea = Alea::nouveau(p.graine);
    let paiements = [
        Paiement::Cb,
        Paiement::Especes { arrondi: true },
        Paiement::Mixte,
    ];
    for (i, table) in tables.iter().enumerate() {
        let rang = u32::try_from(i).unwrap_or(0);
        let couverts = alea.entre(2, 4);
        let lignes = carte.commande(&mut alea, couverts, i == 0);
        let paiement = paiements
            .get(i % paiements.len())
            .copied()
            .unwrap_or(Paiement::Cb);
        servir_table(
            poste,
            client,
            table,
            date,
            hm(12, 0) + 20 * rang,
            (i == 1, i == 2, paiement),
            &lignes,
            borne,
        )
        .await?;
    }

    // Fin de service : X, fermeture comptée, Z.
    let ventes = u32::try_from(borne.encaissees().len()).unwrap_or(u32::MAX);
    fermer_journee(poste, date, (ventes, 0, 0))
}
