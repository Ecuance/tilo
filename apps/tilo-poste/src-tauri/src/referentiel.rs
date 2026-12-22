// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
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

/// Territoire de TVA d'après son code de configuration (D-CAT-04 b).
fn territoire(code: &str) -> Result<TerritoireTva, String> {
    Ok(match code {
        "METROPOLE" => TerritoireTva::Metropole,
        "CORSE" => TerritoireTva::Corse,
        "DOM_GMR" => TerritoireTva::DomGmr,
        "DOM_GM" => TerritoireTva::DomGm,
        autre => {
            return Err(format!(
                "vente.territoire : {autre} inconnu (METROPOLE, CORSE, DOM_GMR, DOM_GM)"
            ));
        }
    })
}

/// Régime de consommation d'après son code de configuration (MET § 2.4.3).
fn regime(champ: &str, code: &str) -> Result<RegimeConsommation, String> {
    Ok(match code {
        "SUR_PLACE" => RegimeConsommation::SurPlace,
        "A_EMPORTER" => RegimeConsommation::AEmporter,
        "LIVRAISON" => RegimeConsommation::Livraison,
        "SANS_OBJET" => RegimeConsommation::SansObjet,
        autre => {
            return Err(format!(
                "{champ} : {autre} inconnu (SUR_PLACE, A_EMPORTER, LIVRAISON, SANS_OBJET)"
            ));
        }
    })
}

/// Paramètres de vente du poste : territoire de TVA et régime par défaut lus dans la section
/// `vente` de la configuration de l'établissement / du poste (CAT § 7.1), plus codés en dur.
pub fn parametres_vente(fichier: &ConfigFichier) -> Result<ParametresVente, String> {
    Ok(ParametresVente {
        etablissement: fichier.etab_id.clone(),
        territoire: territoire(&fichier.vente.territoire)?,
        regime_defaut: regime("vente.regime_defaut", &fichier.vente.regime_defaut)?,
        canal: Canal::Caisse,
    })
}

/// Régimes proposés au choix par ticket (`vente.regimes_proposes`, F-TAR-01) ; vide : pas de
/// choix, régime par défaut seulement.
pub fn regimes_proposes(fichier: &ConfigFichier) -> Result<Vec<RegimeConsommation>, String> {
    fichier
        .vente
        .regimes_proposes
        .iter()
        .map(|c| regime("vente.regimes_proposes", c))
        .collect()
}

/// Recharge le dernier jeu appliqué puis, si la synchronisation est configurée et demandée,
/// lance la synchronisation descendante périodique (référentiel, puis commandes à table des
/// bornes, F-RES-12). Les échecs sont journalisés (et inscrits au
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
            // Commandes à table des bornes (F-RES-12) : changements envoyés, file relue.
            let r = n.synchroniser_commandes_table(&client).await;
            if let Err(e) = &r {
                tracing::debug!(erreur = %e, "synchronisation des commandes à table");
            }
            // Une réservation de commande du site n'attend pas la période entière (F-WEB-03),
            // sauf si le serveur vient d'échouer.
            for _ in 0..periode.as_secs() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if r.is_ok() && n.retraits_a_envoyer() {
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tilo_fiscal::temps::DateMetier;

    fn fichier() -> ConfigFichier {
        ConfigFichier::developpement(DateMetier::nouvelle(2027, 1, 4).unwrap()).unwrap()
    }

    #[test]
    fn parametres_de_vente_lus_dans_la_configuration() {
        // Configuration de développement : métropole, sur place, choix sur place / à emporter.
        let f = fichier();
        let p = parametres_vente(&f).unwrap();
        assert_eq!(p.territoire, TerritoireTva::Metropole);
        assert_eq!(p.regime_defaut, RegimeConsommation::SurPlace);
        assert_eq!(p.etablissement, "E01");
        assert_eq!(
            regimes_proposes(&f).unwrap(),
            vec![RegimeConsommation::SurPlace, RegimeConsommation::AEmporter]
        );

        // Établissement en Corse, vente à emporter par défaut, sans choix à l'écran.
        let mut f = fichier();
        f.vente.territoire = "CORSE".to_owned();
        f.vente.regime_defaut = "A_EMPORTER".to_owned();
        f.vente.regimes_proposes.clear();
        let p = parametres_vente(&f).unwrap();
        assert_eq!(p.territoire, TerritoireTva::Corse);
        assert_eq!(p.regime_defaut, RegimeConsommation::AEmporter);
        assert!(regimes_proposes(&f).unwrap().is_empty());
    }

    #[test]
    fn codes_de_vente_inconnus_refuses() {
        let mut f = fichier();
        f.vente.territoire = "MARS".to_owned();
        assert!(
            parametres_vente(&f)
                .unwrap_err()
                .contains("vente.territoire")
        );
        let mut f = fichier();
        f.vente.regimes_proposes = vec!["DRIVE".to_owned()];
        assert!(
            regimes_proposes(&f)
                .unwrap_err()
                .contains("vente.regimes_proposes")
        );
        // Section absente du fichier : valeurs par défaut (métropole, sur place, sans choix).
        let v: crate::config::ConfigVenteFichier = serde_json::from_str("{}").unwrap();
        assert_eq!(v.territoire, "METROPOLE");
        assert_eq!(v.regime_defaut, "SUR_PLACE");
        assert!(v.regimes_proposes.is_empty());
    }
}
