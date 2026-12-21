// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Mode `--servir` : le serveur fiscal réel du simulateur (`tilo-serveur`, mTLS, PKI de
//! démonstration) reste en écoute pour l'**application de caisse** (`apps/tilo-poste`) jusqu'à
//! l'arrêt demandé (Ctrl-C). Il sert exactement les mêmes routes que pendant une simulation :
//! synchronisation montante des chaînes de poste (accusés signés, règle 8), publication du
//! référentiel (D-CAT-20) et file `commandes-table` des bornes (F-RES-12, TECH-RES-01).
//!
//! Le simulateur n'ouvre **aucun** dossier de poste dans ce mode : la base locale appartient à
//! l'application qui l'ouvre (une seule chaîne par poste, jamais de copie : règle 8). Le bilan
//! de démarrage ne fait que **lire** les dossiers et signale les incohérences (URL, chaîne
//! serveur, horloge) sans rien réécrire.

use std::future::Future;
use std::path::Path;

use tilo_enrolement::DossierPoste;
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::temps::DateMetier;
use tilo_poste_noyau::{Horloge as _, HorlogeSysteme};

use crate::ErreurSimulation;
use crate::poste::derniere_activite;
use crate::serveur::ServeurSimule;

/// Poste connu du serveur pour l'établissement servi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosteConnu {
    /// Source réelle (`P-<etab>-<poste>`).
    pub source: String,
    /// Libellé de la fiche.
    pub libelle: String,
    /// Profil (`SALLE`, `COMPTOIR`, `BAR`).
    pub profil: String,
    /// Dernière position acceptée par le serveur (`None` : source non enrôlée).
    pub tete_serveur: Option<u64>,
    /// Source bloquée par le serveur (divergence inscrite au JET).
    pub bloquee: bool,
    /// Dossier de démonstration (`<postes>/<source>`), s'il existe.
    pub dossier: Option<String>,
    /// Incohérences relevées (en français) : l'application ne pourra pas synchroniser.
    pub alertes: Vec<String>,
}

/// Bilan du démarrage en mode `--servir`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accueil {
    /// URL de base servie (`https://127.0.0.1:8443`).
    pub url: String,
    /// Source de la chaîne serveur (`SRV-<etab>`).
    pub source_serveur: String,
    /// Établissement servi.
    pub etablissement: String,
    /// Postes enrôlés de l'établissement.
    pub postes: Vec<PosteConnu>,
}

impl Accueil {
    /// Bilan en texte (journalisé au démarrage).
    #[must_use]
    pub fn en_texte(&self) -> String {
        let mut t = format!(
            "Serveur Tilo en écoute (mTLS, TLS 1.3 + ML-KEM-1024) : {}\n\
             Chaîne serveur : {} — établissement {}\n\
             Postes connus ({}) :\n",
            self.url,
            self.source_serveur,
            self.etablissement,
            self.postes.len()
        );
        if self.postes.is_empty() {
            t.push_str("  (aucun poste enrôlé : poste_enroler)\n");
        }
        for p in &self.postes {
            let tete = p
                .tete_serveur
                .map_or_else(|| "non enrôlé".to_owned(), |s| format!("tête serveur {s}"));
            let bloquee = if p.bloquee { ", BLOQUÉ" } else { "" };
            t.push_str(&format!(
                "  - {} « {} » ({}) : {tete}{bloquee}\n",
                p.source, p.libelle, p.profil
            ));
            if let Some(d) = &p.dossier {
                t.push_str(&format!("      dossier : {d}\n"));
            }
            for a in &p.alertes {
                t.push_str(&format!("      ATTENTION : {a}\n"));
            }
        }
        t.push_str("Arrêt propre : Ctrl-C.");
        t
    }
}

fn conf(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Configuration(e.to_string())
}

/// Hôte et port d'une URL `https://hote:port` ; `localhost` vaut `127.0.0.1`.
fn hote_port(url: &str) -> Option<(String, u16)> {
    let reste = url.strip_prefix("https://")?.trim_end_matches('/');
    let (hote, port) = reste.rsplit_once(':')?;
    let hote = if hote.eq_ignore_ascii_case("localhost") {
        "127.0.0.1"
    } else {
        hote
    };
    Some((hote.to_owned(), port.parse().ok()?))
}

/// Lit l'état des postes de `etablissement` (fiches, têtes serveur, dossiers) sans rien écrire.
pub async fn accueil(
    serveur: &ServeurSimule,
    etablissement: &str,
    racine_postes: &Path,
) -> Result<Accueil, ErreurSimulation> {
    let url = serveur.url();
    let source_serveur = serveur.serveur.source_id().as_str().to_owned();
    let aujourd_hui = HorlogeSysteme {
        tz_min: 60,
        coupure_min: 240,
    }
    .maintenant()
    .map_err(conf)?
    .date_metier;
    let mut postes = Vec::new();
    for fiche in serveur.depot.postes(Some(etablissement)).await? {
        let source = SourceId::nouveau(&fiche.source).map_err(conf)?;
        let tete = serveur.depot.tete(&source).await?;
        let dossier = DossierPoste::nouveau(racine_postes, &fiche.source);
        let mut alertes = Vec::new();
        let present = dossier.repertoire.join("tilo-poste.json").exists();
        if present {
            controler_dossier(
                &dossier,
                &source,
                &url,
                &source_serveur,
                aujourd_hui,
                &mut alertes,
            );
        } else {
            alertes.push(format!(
                "pas de dossier de démonstration sous {}",
                racine_postes.display()
            ));
        }
        postes.push(PosteConnu {
            source: fiche.source,
            libelle: fiche.libelle,
            profil: fiche.profil,
            tete_serveur: tete.as_ref().map(|t| t.dernier_seq),
            bloquee: tete.is_some_and(|t| t.bloquee),
            dossier: present.then(|| dossier.repertoire.display().to_string()),
            alertes,
        });
    }
    Ok(Accueil {
        url,
        source_serveur,
        etablissement: etablissement.to_owned(),
        postes,
    })
}

fn controler_dossier(
    dossier: &DossierPoste,
    source: &SourceId,
    url: &str,
    source_serveur: &str,
    aujourd_hui: DateMetier,
    alertes: &mut Vec<String>,
) {
    let config = match dossier.lire_config() {
        Ok(c) => c,
        Err(e) => {
            alertes.push(format!("tilo-poste.json illisible : {e}"));
            return;
        }
    };
    let sync = &config.synchronisation;
    if !sync.active {
        alertes.push("synchronisation désactivée dans tilo-poste.json".to_owned());
    }
    if sync.serveur_id != source_serveur {
        alertes.push(format!(
            "serveur_id {} ≠ {source_serveur} : accusés refusés par le poste",
            sync.serveur_id
        ));
    }
    match (hote_port(&sync.url_serveur), hote_port(url)) {
        (Some(a), Some(b)) if a == b => {}
        _ => alertes.push(format!(
            "url_serveur {} ≠ {url} : relancer avec --ecoute correspondante",
            sync.url_serveur
        )),
    }
    // Dernière activité postérieure à aujourd'hui (journées simulées en avance) : l'horloge
    // système de l'application est en retard sur la chaîne (aucun recul d'horloge admis).
    match derniere_activite(dossier, source) {
        Ok(Some((date, _))) if date > aujourd_hui => alertes.push(format!(
            "dernière activité le {} (journée simulée), postérieure à aujourd'hui {}",
            date.en_texte(),
            aujourd_hui.en_texte()
        )),
        Ok(_) => {}
        Err(e) => alertes.push(format!("base locale illisible : {e}")),
    }
}

/// Bilan de démarrage, `annoncer` (journal), puis attente de `arret` (Ctrl-C) : le serveur
/// sert les postes pendant toute l'attente. L'appelant arrête ensuite le serveur
/// ([`ServeurSimule::arreter`]).
pub async fn servir(
    serveur: &ServeurSimule,
    etablissement: &str,
    racine_postes: &Path,
    annoncer: impl FnOnce(&Accueil),
    arret: impl Future<Output = ()>,
) -> Result<Accueil, ErreurSimulation> {
    let bilan = accueil(serveur, etablissement, racine_postes).await?;
    tracing::info!(url = %bilan.url, serveur = %bilan.source_serveur, postes = bilan.postes.len(), "serveur de démonstration en écoute");
    annoncer(&bilan);
    arret.await;
    tracing::info!("arrêt demandé : fin du service");
    Ok(bilan)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn urls_comparees_par_hote_et_port() {
        assert_eq!(
            hote_port("https://localhost:8443/"),
            hote_port("https://127.0.0.1:8443")
        );
        assert_ne!(
            hote_port("https://127.0.0.1:8443"),
            hote_port("https://127.0.0.1:9443")
        );
        assert!(hote_port("http://127.0.0.1:8443").is_none());
        assert_eq!(
            hote_port("https://127.0.0.1:8443").unwrap(),
            ("127.0.0.1".to_owned(), 8443)
        );
    }
}
