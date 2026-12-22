// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Binaire `tilo-simulateur` : simule des journées de restaurant sur les postes enrôlés d'un
//! établissement, avec le serveur `tilo-serveur` démarré en interne (mTLS), puis vérifie chaque
//! poste par `tilo-verify`. Voir le README de l'outil.
//!
//! Variables d'environnement (mêmes noms que `tilo-serveur`) : `TILO_DATABASE_URL`, `TILO_SIREN` ;
//! chaîne serveur : `SRV-<etab>` si ses clés de démonstration existent sous
//! `<postes>/serveurs/`, sinon `TILO_SERVEUR_SOURCE`, `TILO_SERVEUR_LIBELLE` (facultative),
//! `TILO_CLE_MLDSA87`, `TILO_CLE_ECDSA_P384` (PKCS#8 DER) ; `TILO_SIM_POSTES_REPERTOIRE` ou
//! `TILO_MCP_POSTES_REPERTOIRE` pour la racine des dossiers de poste.
//!
//! `--servir` : serveur de démonstration longue durée pour l'application de caisse (mTLS sur
//! `--ecoute`, `127.0.0.1:8443` par défaut), sans simulation, jusqu'à Ctrl-C.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use tilo_enrolement::{cles_chaine_serveur, cles_chaine_serveur_presentes};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::DateMetier;
use tilo_simulateur::{
    ErreurSimulation, Parametres, ParametresBorne, ParametresSalle, ServeurSimule, servir, simuler,
    simuler_borne, simuler_salle,
};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tracing_subscriber::EnvFilter;

/// Simulateur de service de restaurant Tilo (postes réels, serveur réel, contrôle tilo-verify).
#[derive(Debug, Parser)]
#[command(name = "tilo-simulateur", version)]
struct Arguments {
    /// Code de l'établissement simulé.
    #[arg(long, default_value = "PIZZ")]
    etablissement: String,
    /// Nombre de journées.
    #[arg(long, default_value_t = 1)]
    jours: u32,
    /// Couverts servis par journée.
    #[arg(long, default_value_t = 80)]
    couverts: u32,
    /// Graine de l'aléa (même graine : même service).
    #[arg(long, default_value_t = 2027)]
    graine: u64,
    /// Racine des dossiers de poste (défaut : ~/.local/mcp/tilo-postes).
    #[arg(long, env = "TILO_SIM_POSTES_REPERTOIRE")]
    postes: Option<PathBuf>,
    /// Répertoire des exports de contrôle (défaut : <postes>/exports-simulation).
    #[arg(long)]
    exports: Option<PathBuf>,
    /// Préfixe des catégories vendues (vide : toutes).
    #[arg(long, default_value = "PZ_")]
    categories: String,
    /// Première journée souhaitée (AAAA-MM-JJ) ; jamais avant le lendemain de la dernière activité.
    #[arg(long)]
    date_debut: Option<String>,
    /// Pas de coupure réseau.
    #[arg(long)]
    sans_coupure: bool,
    /// Journée courte (un service, quelques tickets).
    #[arg(long)]
    courte: bool,
    /// Applique les migrations du registre avant de démarrer (développement).
    #[arg(long)]
    migrer: bool,
    /// Applique les migrations du registre puis s'arrête (développement).
    #[arg(long)]
    migrer_seulement: bool,
    /// Rapport en JSON.
    #[arg(long)]
    json: bool,
    /// Scénario « service à table » : commandes passées aux bornes (API HTTP), reprises et
    /// encaissées par la caisse --poste, Z, export et tilo-verify.
    #[arg(long)]
    borne: bool,
    /// URL d'une borne déjà lancée (ex. http://127.0.0.1:8445) ; défaut : borne servie par le
    /// simulateur en boucle locale.
    #[arg(long, requires = "borne")]
    borne_url: Option<String>,
    /// Scénario « service à table au poste » : plan de salle défini au serveur, tables ouvertes à
    /// la caisse --poste, envoi en cuisine, transfert et fusion, additions partagées (par article,
    /// parts égales, par couvert), Z, export et tilo-verify.
    #[arg(long, conflicts_with = "borne")]
    salle: bool,
    /// Caisse qui encaisse les commandes à table (scénarios --borne et --salle).
    #[arg(long, default_value = "P01")]
    poste: String,
    /// Nombre de tables équipées de bornes de démonstration (scénario --borne).
    #[arg(long, default_value_t = 5)]
    tables: u32,
    /// Serveur de démonstration longue durée pour l'application de caisse : aucune simulation,
    /// le serveur fiscal réel (mTLS) reste en écoute sur --ecoute jusqu'à Ctrl-C.
    #[arg(long, conflicts_with_all = ["borne", "salle", "migrer_seulement"])]
    servir: bool,
    /// Adresse d'écoute du mode --servir (celle des dossiers de démonstration : url_serveur).
    #[arg(long, default_value = "127.0.0.1:8443", requires = "servir")]
    ecoute: SocketAddr,
    /// TPE simulé en écoute sur cette adresse (protocole de démonstration TILO-TPE-SIM/1,
    /// F-PAI-04) jusqu'à Ctrl-C, sans base ni serveur fiscal. Section `tpe` du poste :
    /// `{"adresse": "127.0.0.1:8890"}`. Montants de démonstration : centimes 13 = refus, 66 =
    /// coupure après débit, 99 = annulation par le client.
    #[arg(long, conflicts_with_all = ["borne", "servir", "migrer_seulement"])]
    tpe: Option<SocketAddr>,
}

/// Mode --tpe : TPE simulé servi en TILO-TPE-SIM/1 (aucun débit réel, aucune donnée de carte).
fn servir_tpe(adresse: SocketAddr) -> Result<String, ErreurSimulation> {
    let ecouteur =
        std::net::TcpListener::bind(adresse).map_err(|e| conf(format!("{adresse} : {e}")))?;
    let tpe = std::sync::Arc::new(tilo_tpe::TpeSimule::nouveau("TPE-DEMO"));
    println!(
        "TPE simulé (TILO-TPE-SIM/1) en écoute sur {adresse} : centimes 13 = refus, 66 = coupure \
         après débit, 99 = annulation client ; Ctrl-C pour arrêter"
    );
    let arret = std::sync::atomic::AtomicBool::new(false);
    tilo_tpe::protocole::servir(&ecouteur, tpe, &arret);
    Ok(format!("TPE simulé {adresse} arrêté"))
}

fn variable(nom: &str) -> Result<String, ErreurSimulation> {
    std::env::var(nom).map_err(|_| ErreurSimulation::Configuration(format!("{nom} manquante")))
}

fn conf(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Configuration(e.to_string())
}

fn lire(chemin: &str) -> Result<Vec<u8>, ErreurSimulation> {
    std::fs::read(chemin).map_err(|e| conf(format!("{chemin} : {e}")))
}

/// Chaîne serveur de l'établissement : `SRV-<etab>` avec ses clés de démonstration
/// (`<racine>/serveurs/SRV-<etab>/`, créées par `etablissement_creer`) si elles existent, sinon la
/// chaîne des variables `TILO_SERVEUR_SOURCE` / `TILO_CLE_*`.
fn chaine_serveur(racine: &Path, etablissement: &str) -> Result<ChaineServeur, ErreurSimulation> {
    let siren = Siren::nouveau(&variable("TILO_SIREN")?).map_err(conf)?;
    // Chaîne serveur : version de livraison, commune aux binaires serveur (D-STO-18).
    let version = tilo_version::version_livraison().map_err(conf)?;
    let propre = format!("SRV-{etablissement}");
    if cles_chaine_serveur_presentes(racine, &propre) {
        let (pq, cl) = cles_chaine_serveur(racine, &propre).map_err(conf)?;
        let source = SourceId::nouveau(&propre).map_err(conf)?;
        return ChaineServeur::nouvelle(
            source,
            &format!("Serveur {etablissement}"),
            siren,
            pq,
            cl,
            version,
        )
        .map_err(conf);
    }
    let source = SourceId::nouveau(&variable("TILO_SERVEUR_SOURCE")?).map_err(conf)?;
    let libelle =
        std::env::var("TILO_SERVEUR_LIBELLE").unwrap_or_else(|_| "Serveur Tilo".to_owned());
    let pq =
        SignataireMlDsa87::depuis_pkcs8(&lire(&variable("TILO_CLE_MLDSA87")?)?).map_err(conf)?;
    let cl = SignataireEcdsaP384::depuis_pkcs8(&lire(&variable("TILO_CLE_ECDSA_P384")?)?)
        .map_err(conf)?;
    ChaineServeur::nouvelle(source, &libelle, siren, pq, cl, version).map_err(conf)
}

fn racine_par_defaut() -> Result<PathBuf, ErreurSimulation> {
    if let Ok(r) = std::env::var("TILO_MCP_POSTES_REPERTOIRE") {
        return Ok(PathBuf::from(r));
    }
    let maison = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| conf("HOME / USERPROFILE absent : --postes exigé"))?;
    Ok(PathBuf::from(maison)
        .join(".local")
        .join("mcp")
        .join("tilo-postes"))
}

async fn executer(a: Arguments) -> Result<String, ErreurSimulation> {
    if let Some(adresse) = a.tpe {
        return tokio::task::spawn_blocking(move || servir_tpe(adresse))
            .await
            .map_err(conf)?;
    }
    let racine = match a.postes {
        Some(r) => r,
        None => racine_par_defaut()?,
    };
    let exports = a
        .exports
        .unwrap_or_else(|| racine.join("exports-simulation"));
    let date_debut = a
        .date_debut
        .as_deref()
        .map(DateMetier::depuis_texte)
        .transpose()
        .map_err(conf)?;
    let depot = DepotPg::connecter(&variable("TILO_DATABASE_URL")?).await?;
    if a.migrer || a.migrer_seulement {
        depot.migrer().await?;
        if a.migrer_seulement {
            return Ok("migrations du registre appliquées".to_owned());
        }
    }
    let etablissement = a.etablissement.trim().to_ascii_uppercase();
    let chaine = chaine_serveur(&racine, &etablissement)?;
    if a.servir {
        let serveur = ServeurSimule::demarrer_sur(depot, chaine, &racine, a.ecoute).await?;
        let arret = async {
            if let Err(e) = tokio::signal::ctrl_c().await {
                tracing::error!(erreur = %e, "signal Ctrl-C indisponible : arrêt");
            }
        };
        let resultat = servir(
            &serveur,
            &etablissement,
            &racine,
            |accueil| {
                // Bilan immédiat (le rapport final n'est écrit qu'à l'arrêt).
                println!("{}", accueil.en_texte());
            },
            arret,
        )
        .await;
        serveur.arreter().await;
        let accueil = resultat?;
        return Ok(format!("serveur {} arrêté proprement", accueil.url));
    }
    let serveur = ServeurSimule::demarrer(depot, chaine, &racine).await?;
    if a.salle {
        let parametres = ParametresSalle {
            racine_postes: racine,
            etablissement,
            poste: a.poste.trim().to_ascii_uppercase(),
            graine: a.graine,
            prefixe_categories: a.categories,
            date_debut,
            exports,
        };
        let resultat = simuler_salle(&serveur, &parametres).await;
        serveur.arreter().await;
        let rapport = resultat?;
        return if a.json {
            serde_json::to_string_pretty(&rapport).map_err(conf)
        } else {
            Ok(rapport.en_texte())
        };
    }
    if a.borne {
        let parametres = ParametresBorne {
            racine_postes: racine,
            etablissement,
            poste: a.poste.trim().to_ascii_uppercase(),
            tables: a.tables,
            graine: a.graine,
            prefixe_categories: a.categories,
            date_debut,
            exports,
            url_borne: a.borne_url,
        };
        let resultat = simuler_borne(&serveur, &parametres).await;
        serveur.arreter().await;
        let rapport = resultat?;
        return if a.json {
            serde_json::to_string_pretty(&rapport).map_err(conf)
        } else {
            Ok(rapport.en_texte())
        };
    }
    let parametres = Parametres {
        racine_postes: racine,
        etablissement,
        jours: a.jours,
        couverts: a.couverts,
        graine: a.graine,
        prefixe_categories: a.categories,
        date_debut,
        coupure: !a.sans_coupure,
        exports,
        courte: a.courte,
    };
    let resultat = simuler(&serveur, &parametres).await;
    serveur.arreter().await;
    let rapport = resultat?;
    if a.json {
        serde_json::to_string_pretty(&rapport).map_err(conf)
    } else {
        Ok(rapport.en_texte())
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    match executer(Arguments::parse()).await {
        Ok(texte) => {
            println!("{texte}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("tilo-simulateur : {e}");
            ExitCode::FAILURE
        }
    }
}
