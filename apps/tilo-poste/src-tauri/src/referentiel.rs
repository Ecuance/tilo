//! Référentiel (catalogue) signé du serveur sur le poste (schema-catalogue-prix § 6.4) : relecture
//! et revérification du dernier jeu appliqué au démarrage, puis synchronisation descendante
//! périodique en tâche de fond (le verrou du noyau n'est jamais tenu pendant l'échange réseau ;
//! le poste vend hors ligne avec son jeu, bascules programmées comprises).
//!
//! Le catalogue statique de développement (`developpement::catalogue`) n'est utilisé que si la
//! configuration le demande explicitement (`catalogue_developpement`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_poste_noyau::{CatalogueReferentiel, PosteNoyau};
use tilo_referentiel::ParametresVente;

use crate::config::ConfigFichier;

/// Nature du référentiel affichée par l'IHM.
pub const NATURE_REFERENTIEL: &str = "SERVEUR";

/// Paramètres de vente du poste. PROVISOIRE : territoire métropolitain et régime « sur place »
/// par défaut, en attendant leur configuration par établissement (CAT § 5).
#[must_use]
pub fn parametres_vente(fichier: &ConfigFichier) -> ParametresVente {
    ParametresVente {
        etablissement: fichier.etab_id.clone(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal: Canal::Caisse,
    }
}

/// Recharge le dernier jeu appliqué puis, si la synchronisation est configurée et demandée,
/// lance la synchronisation descendante périodique. Les échecs sont journalisés (et inscrits au
/// JET par le noyau quand ils touchent à l'intégrité) sans empêcher le démarrage : sans jeu
/// appliqué, la vente est refusée par le catalogue.
pub fn brancher(
    repertoire: &Path,
    fichier: &ConfigFichier,
    noyau: &PosteNoyau,
    catalogue: &Arc<CatalogueReferentiel>,
    synchronisation: bool,
) {
    if !fichier.synchronisation.active {
        tracing::error!("référentiel du serveur attendu mais synchronisation non configurée");
        return;
    }
    let client = match crate::synchro::construire_client(repertoire, &fichier.synchronisation) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(erreur = %e, "client du référentiel non construit");
            return;
        }
    };
    match noyau.charger_referentiel(catalogue, client.trousseau_serveur()) {
        Ok(Some(h)) => tracing::info!(jeu = %h.en_hex(), "référentiel rechargé"),
        Ok(None) => {
            tracing::warn!("aucun référentiel appliqué : vente impossible avant synchronisation")
        }
        Err(e) => tracing::error!(erreur = %e, "référentiel local refusé"),
    }
    if !synchronisation {
        return;
    }
    let periode = Duration::from_secs(fichier.synchronisation.periode_secondes.max(5));
    let (n, cat) = (noyau.clone(), catalogue.clone());
    tauri::async_runtime::spawn(async move {
        loop {
            match n.synchroniser_referentiel(&client, &cat).await {
                Ok(Some(h)) => tracing::info!(jeu = %h.en_hex(), "nouveau référentiel appliqué"),
                Ok(None) => {}
                Err(e) => tracing::warn!(erreur = %e, "synchronisation du référentiel"),
            }
            tokio::time::sleep(periode).await;
        }
    });
}
