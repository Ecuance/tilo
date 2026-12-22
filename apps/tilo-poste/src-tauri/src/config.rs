// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Configuration du poste, lue dans le répertoire de données de l'application Tauri
//! (`<données>/tilo-poste.json`). Au premier lancement, une configuration de **développement**
//! est écrite : établissement fictif, mise en service à la date du jour (stable ensuite),
//! synchronisation **désactivée** (MS § 7). Le fichier est ensuite relu tel quel ; une erreur de
//! lecture empêche le démarrage (pas de valeur par défaut silencieuse).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_fiscal::cloture::{Exercice, ParametresCloture};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::Etablissement;
use tilo_poste_noyau::{HorlogeFuseau, PredecesseurEnrole, RegleHeureEte, ecrire_durable};

use crate::erreurs::ErreurDemarrage;

/// Nom du fichier de configuration dans le répertoire de données.
pub const NOM_FICHIER: &str = "tilo-poste.json";

/// Variable d'environnement de **développement** : répertoire de données imposé à la place du
/// répertoire Tauri (`%APPDATA%\fr.ecuance.tilo.poste`), pour ouvrir **sur place** un dossier de
/// poste enrôlé par l'outil MCP `poste_enroler` ou le simulateur (`~/.local/mcp/tilo-postes/
/// P-PIZZ-P01`). Jamais de copie du dossier : une copie de la base fourcherait la chaîne fiscale
/// (CLAUDE.md règle 8).
pub const VARIABLE_REPERTOIRE: &str = "TILO_POSTE_REPERTOIRE";

/// Nombre d'exercices suivants générés par la configuration de développement.
const EXERCICES_SUIVANTS_DEV: u16 = 9;

/// Établissement recopié dans les tickets et clôtures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EtablissementFichier {
    /// SIREN (9 chiffres).
    pub siren: String,
    /// SIRET (14 chiffres).
    pub siret: String,
    /// Raison sociale ou enseigne.
    pub nom: String,
    /// Adresse imprimée.
    pub adresse: String,
}

/// Exercice comptable (dates `AAAA-MM-JJ`, fin au dernier jour d'un mois, D-CLO-08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExerciceFichier {
    /// Identifiant (`2027`, `2027-2028`…).
    pub id: String,
    /// Premier jour.
    pub debut: String,
    /// Dernier jour.
    pub fin: String,
}

/// Synchronisation avec le serveur (TLS 1.3 + mTLS, MS § 7.1-7.2). Chemins absolus ou relatifs
/// au répertoire de données.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSyncFichier {
    /// Synchronisation active (désactivée par défaut, notamment en développement).
    pub active: bool,
    /// URL de base du serveur (`https://…`).
    pub url_serveur: String,
    /// Source du serveur, signataire des accusés (`SRV-…`).
    pub serveur_id: String,
    /// Période entre deux synchronisations, en secondes.
    pub periode_secondes: u64,
    /// Autorité de certification du serveur (PEM).
    pub ca_serveur: String,
    /// Certificat client P-384 du poste et sa chaîne (PEM).
    pub certificat_poste: String,
    /// Clé privée PKCS#8 du certificat client (PEM).
    pub cle_poste: String,
    /// Clé publique ML-DSA-87 du serveur (SPKI DER), pour vérifier les accusés.
    pub cle_serveur_ml_dsa_87: String,
    /// Clé publique ECDSA P-384 du serveur (SPKI DER).
    pub cle_serveur_ecdsa_p384: String,
}

/// Paramètres de vente de l'établissement et du poste (CAT § 7.1, F-TAR-01) : territoire de
/// TVA, régime de consommation par défaut et régimes proposés au choix par ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ConfigVenteFichier {
    /// Territoire de TVA de l'établissement (`METROPOLE`, `CORSE`, `DOM_GMR`, `DOM_GM`).
    pub territoire: String,
    /// Régime par défaut du poste (`SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET`).
    pub regime_defaut: String,
    /// Régimes proposés à l'écran pour chaque ticket (vide : pas de choix).
    pub regimes_proposes: Vec<String>,
}

impl Default for ConfigVenteFichier {
    fn default() -> Self {
        ConfigVenteFichier {
            territoire: "METROPOLE".to_owned(),
            regime_defaut: "SUR_PLACE".to_owned(),
            regimes_proposes: Vec::new(),
        }
    }
}

/// TPE intégré (F-PAI-04, D-INT-01). Absent : TPE autonome (D-TPE-01), le règlement CB est
/// saisi avec sa référence facultative.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigTpeFichier {
    /// Protocole : `TILO_SIM` (protocole de démonstration du simulateur). `CAISSE_AP` sera
    /// disponible après achat de la spécification (D-INT-01).
    #[serde(default = "protocole_tpe_defaut")]
    pub protocole: String,
    /// `SIMULE` (TPE simulé dans le processus, démonstration) ou `hôte:port` du TPE (simulateur
    /// réseau : `tilo-simulateur --tpe 127.0.0.1:8890`).
    pub adresse: String,
    /// Code du terminal (référentiel `terminal_paiement_version`).
    #[serde(default = "code_tpe_defaut")]
    pub code: String,
    /// Attente maximale de la carte, en secondes.
    #[serde(default = "delai_tpe_defaut")]
    pub delai_reponse_secondes: u64,
}

fn protocole_tpe_defaut() -> String {
    "TILO_SIM".to_owned()
}

fn code_tpe_defaut() -> String {
    "TPE-1".to_owned()
}

fn delai_tpe_defaut() -> u64 {
    120
}

impl ConfigTpeFichier {
    /// Vrai pour un terminal qui n'encaisse rien : simulateur ou protocole de démonstration.
    #[must_use]
    pub fn est_simule(&self) -> bool {
        self.adresse == "SIMULE" || self.protocole == "TILO_SIM"
    }

    /// Terminal décrit par la configuration (aucun SDK : implémentations internes, D-INT-01).
    pub fn terminal(
        &self,
    ) -> Result<std::sync::Arc<dyn tilo_poste_noyau::tpe::TerminalPaiement>, String> {
        use tilo_poste_noyau::tpe;
        match (self.protocole.as_str(), self.adresse.as_str()) {
            (_, "SIMULE") => Ok(std::sync::Arc::new(tpe::TpeSimule::nouveau(&self.code))),
            ("TILO_SIM", adresse) => Ok(std::sync::Arc::new(tpe::protocole::TpeReseau::nouveau(
                adresse,
                &self.code,
                std::time::Duration::from_secs(self.delai_reponse_secondes.clamp(10, 600)),
            ))),
            (autre, _) => Err(format!(
                "tpe.protocole {autre} non disponible : seul TILO_SIM est implémenté \
                 (Caisse-AP après achat de la spécification, D-INT-01)"
            )),
        }
    }
}

/// Contenu de `tilo-poste.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFichier {
    /// Vrai pour une configuration de développement (établissement fictif, référentiel et clés
    /// de développement) : affiché en permanence par l'IHM.
    pub developpement: bool,
    /// Identifiant de l'établissement (`E01`).
    pub etab_id: String,
    /// Identifiant du poste dans l'établissement (`P01`) : sources `P-<etab>-<poste>` et
    /// `F-<etab>-<poste>` (CLAUDE.md règle 8).
    pub poste: String,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Établissement.
    pub etablissement: EtablissementFichier,
    /// Date de mise en service (genèse), **stable** d'un démarrage à l'autre.
    pub mise_en_service: String,
    /// Exercice de la mise en service.
    pub exercice: ExerciceFichier,
    /// Exercices suivants, dans l'ordre.
    pub exercices_suivants: Vec<ExerciceFichier>,
    /// Fuseau recopié dans les Z (`Europe/Paris`).
    pub fuseau: String,
    /// Décalage local d'hiver en minutes ; l'heure d'été est appliquée selon `fuseau`
    /// (`Europe/Paris` : règle de l'Union européenne, F-ACC-06).
    pub decalage_minutes: i16,
    /// Heure de coupure de la journée commerciale (`HH:MM`) ; c'est aussi l'heure du Z
    /// automatique (D-CLO-01).
    pub heure_coupure: String,
    /// Z automatique (CL § 5.1, activé par défaut) : Z de secours au démarrage si la journée
    /// précédente n'est pas close, et Z à l'heure de coupure si le poste est allumé.
    #[serde(default = "z_automatique_par_defaut")]
    pub z_automatique: bool,
    /// Seuil d'écart de caisse exigeant un motif, en centimes (D-INA-06).
    pub seuil_ecart: i64,
    /// Référence de la justification fiscale de la version (JET `VERSION_LOGICIEL`).
    pub justification_version: Option<String>,
    /// Synchronisation.
    pub synchronisation: ConfigSyncFichier,
    /// Périphériques (imprimante ESC/POS, tiroir-caisse) : imprimante **simulée** par défaut.
    #[serde(default)]
    pub peripheriques: tilo_poste_noyau::pilotes::config::ConfigPeripheriques,
    /// Catalogue statique de développement (sans valeur fiscale) au lieu du référentiel signé
    /// publié par le serveur (schema-catalogue-prix § 6.4). Absent : suit `developpement`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalogue_developpement: Option<bool>,
    /// Paramètres de vente (territoire, régimes) ; absents : métropole, sur place, sans choix.
    #[serde(default)]
    pub vente: ConfigVenteFichier,
    /// TPE intégré (F-PAI-04) ; absent : TPE autonome (D-TPE-01).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tpe: Option<ConfigTpeFichier>,
    /// Source remplacée, telle que le serveur la connaît : source successeur enrôlée par
    /// l'administration (ADR 0002).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_precedente: Option<PredecesseurEnrole>,
}

fn z_automatique_par_defaut() -> bool {
    true
}

fn date(texte: &str, champ: &str) -> Result<DateMetier, String> {
    DateMetier::depuis_texte(texte).map_err(|e| format!("{champ} : {e}"))
}

fn exercice(e: &ExerciceFichier) -> Result<Exercice, String> {
    Ok(Exercice {
        id: e.id.clone(),
        debut: date(&e.debut, "exercice.debut")?,
        fin: date(&e.fin, "exercice.fin")?,
    })
}

fn exercice_civil(annee: u16) -> Result<ExerciceFichier, String> {
    let debut = DateMetier::nouvelle(annee, 1, 1).map_err(|e| e.to_string())?;
    let fin = DateMetier::nouvelle(annee, 12, 31).map_err(|e| e.to_string())?;
    Ok(ExerciceFichier {
        id: annee.to_string(),
        debut: debut.en_texte(),
        fin: fin.en_texte(),
    })
}

impl ConfigFichier {
    /// Configuration de **développement** : établissement fictif « Tilo développement »,
    /// exercices civils à partir de l'année de mise en service, synchronisation désactivée.
    pub fn developpement(mise_en_service: DateMetier) -> Result<Self, String> {
        let texte = mise_en_service.en_texte();
        let annee: u16 = texte
            .get(0..4)
            .and_then(|a| a.parse().ok())
            .ok_or_else(|| format!("date de mise en service invalide : {texte}"))?;
        let mut exercices_suivants = Vec::new();
        for i in 1..=EXERCICES_SUIVANTS_DEV {
            let a = annee
                .checked_add(i)
                .ok_or_else(|| "année hors plage".to_owned())?;
            exercices_suivants.push(exercice_civil(a)?);
        }
        Ok(ConfigFichier {
            developpement: true,
            etab_id: "E01".to_owned(),
            poste: "P01".to_owned(),
            libelle_poste: "Caisse 1 (développement)".to_owned(),
            etablissement: EtablissementFichier {
                siren: "123456789".to_owned(),
                siret: "12345678900017".to_owned(),
                nom: "Tilo développement (établissement fictif)".to_owned(),
                adresse: "1 rue de l'Exemple, 75000 Paris".to_owned(),
            },
            mise_en_service: texte,
            exercice: exercice_civil(annee)?,
            exercices_suivants,
            fuseau: "Europe/Paris".to_owned(),
            decalage_minutes: 60,
            heure_coupure: "04:00".to_owned(),
            z_automatique: true,
            seuil_ecart: 1_000,
            justification_version: None,
            synchronisation: ConfigSyncFichier {
                periode_secondes: 30,
                ..ConfigSyncFichier::default()
            },
            peripheriques: tilo_poste_noyau::pilotes::config::ConfigPeripheriques::default(),
            catalogue_developpement: Some(true),
            vente: ConfigVenteFichier {
                regimes_proposes: vec!["SUR_PLACE".to_owned(), "A_EMPORTER".to_owned()],
                ..ConfigVenteFichier::default()
            },
            tpe: None,
            source_precedente: None,
        })
    }

    /// Lit `<repertoire>/tilo-poste.json`, ou l'écrit au premier lancement avec la
    /// configuration de développement (mise en service = `aujourd_hui`).
    pub fn charger_ou_creer(
        repertoire: &Path,
        aujourd_hui: DateMetier,
    ) -> Result<Self, ErreurDemarrage> {
        let chemin = repertoire.join(NOM_FICHIER);
        let erreur = |detail: String| ErreurDemarrage::Configuration {
            chemin: chemin.display().to_string(),
            detail,
        };
        match std::fs::read(&chemin) {
            Ok(octets) => serde_json::from_slice(&octets).map_err(|e| erreur(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let config = ConfigFichier::developpement(aujourd_hui).map_err(erreur)?;
                let json = serde_json::to_vec_pretty(&config).map_err(|e| erreur(e.to_string()))?;
                std::fs::write(&chemin, json).map_err(|e| erreur(e.to_string()))?;
                tracing::warn!(chemin = %chemin.display(), "configuration de développement créée");
                Ok(config)
            }
            Err(e) => Err(erreur(e.to_string())),
        }
    }

    /// Contrôle un répertoire imposé par [`VARIABLE_REPERTOIRE`] : il doit déjà contenir un
    /// `tilo-poste.json` lisible de **développement** (`developpement: true`). Jamais de
    /// configuration créée à la volée dans ce cas (un chemin erroné ouvrirait une nouvelle chaîne),
    /// et jamais un poste d'exploitation ouvert par une variable de développement.
    pub fn controler_repertoire_impose(repertoire: &Path) -> Result<Self, ErreurDemarrage> {
        let chemin = repertoire.join(NOM_FICHIER);
        let refus = |detail: String| {
            ErreurDemarrage::Repertoire(format!(
                "{VARIABLE_REPERTOIRE}={} : {detail}",
                repertoire.display()
            ))
        };
        let octets = std::fs::read(&chemin)
            .map_err(|e| refus(format!("{} illisible ({e})", chemin.display())))?;
        let config: ConfigFichier =
            serde_json::from_slice(&octets).map_err(|e| ErreurDemarrage::Configuration {
                chemin: chemin.display().to_string(),
                detail: e.to_string(),
            })?;
        if !config.developpement {
            return Err(refus(
                "configuration d'exploitation (developpement = false) : variable réservée au \
                 développement"
                    .to_owned(),
            ));
        }
        Ok(config)
    }

    /// Refuse un poste d'exploitation (`developpement: false`) tant que des composants de
    /// développement y sont branchés (LEG-SECU-01) : un opérateur au PIN public, une clé en
    /// clair ou un paiement simulé n'ont aucune valeur dans une chaîne réelle. À appeler avant
    /// toute écriture dans le répertoire.
    pub fn controler_exploitation(&self) -> Result<(), ErreurDemarrage> {
        if self.developpement {
            return Ok(());
        }
        let mut composants = Vec::new();
        if crate::developpement::OPERATEURS_CODES {
            composants.push("opérateurs et codes PIN intégrés au programme");
        }
        if crate::cles::NATURE_SIGNATAIRES == "LOGICIELS_DEVELOPPEMENT" {
            composants.push("clés de signature logicielles, sans conteneur matériel");
        }
        if self.utilise_catalogue_developpement() {
            composants.push("catalogue de développement");
        }
        if self.tpe.as_ref().is_some_and(ConfigTpeFichier::est_simule) {
            composants.push("terminal de paiement simulé");
        }
        if composants.is_empty() {
            Ok(())
        } else {
            Err(ErreurDemarrage::ComposantsDeveloppement(composants))
        }
    }

    /// Configuration de la source successeur (ADR 0002) : même poste physique, nouvel
    /// identifiant, mise en service `jour` dans l'exercice qui le contient.
    pub fn pour_successeur(&self, successeur: &SourceId, jour: DateMetier) -> Result<Self, String> {
        let prefixe = format!("P-{}-", self.etab_id);
        let poste = successeur
            .as_str()
            .strip_prefix(&prefixe)
            .ok_or_else(|| format!("source {successeur} étrangère à {}", self.etab_id))?;
        let mut exercices = std::iter::once(&self.exercice).chain(&self.exercices_suivants);
        let courant = loop {
            let e = exercices.next().ok_or_else(|| {
                format!(
                    "aucun exercice configuré ne contient le {}",
                    jour.en_texte()
                )
            })?;
            let x = exercice(e)?;
            if x.debut <= jour && jour <= x.fin {
                break e.clone();
            }
        };
        Ok(ConfigFichier {
            poste: poste.to_owned(),
            mise_en_service: jour.en_texte(),
            exercice: courant,
            exercices_suivants: exercices.cloned().collect(),
            source_precedente: None,
            ..self.clone()
        })
    }

    /// Dossier du successeur de `source` déposé dans le répertoire de données (sous-répertoire au
    /// nom de la nouvelle source, outil MCP `poste_remplacer`), avec sa configuration.
    pub fn dossier_successeur(
        repertoire: &Path,
        source: &SourceId,
    ) -> Result<Option<(SourceId, Self)>, String> {
        let Ok(entrees) = std::fs::read_dir(repertoire) else {
            return Ok(None);
        };
        for e in entrees.flatten() {
            let nom = e.file_name();
            let Some(id) = nom.to_str().and_then(|n| SourceId::nouveau(n).ok()) else {
                continue;
            };
            let Ok(octets) = std::fs::read(e.path().join(NOM_FICHIER)) else {
                continue;
            };
            let c: ConfigFichier =
                serde_json::from_slice(&octets).map_err(|e| format!("dossier {id} : {e}"))?;
            if c.source_precedente
                .as_ref()
                .is_some_and(|p| p.source_id == source.as_str())
                && c.source()? == id
            {
                return Ok(Some((id, c)));
            }
        }
        Ok(None)
    }

    /// Configuration du successeur enrôlé : réglages de la caisse conservés (périphériques, TPE,
    /// exercices), identité et accès au serveur du dossier `dossier`, dont les fichiers restent
    /// en place.
    pub fn pour_successeur_enrole(
        &self,
        successeur: &SourceId,
        dossier: &Self,
        jour: DateMetier,
    ) -> Result<Self, String> {
        let mut c = self.pour_successeur(successeur, jour)?;
        c.libelle_poste.clone_from(&dossier.libelle_poste);
        c.etablissement = dossier.etablissement.clone();
        c.source_precedente.clone_from(&dossier.source_precedente);
        c.synchronisation = dossier.synchronisation.clone();
        let s = &mut c.synchronisation;
        for chemin in [
            &mut s.ca_serveur,
            &mut s.certificat_poste,
            &mut s.cle_poste,
            &mut s.cle_serveur_ml_dsa_87,
            &mut s.cle_serveur_ecdsa_p384,
        ] {
            if Path::new(chemin.as_str()).is_relative() {
                *chemin = format!("{successeur}/{chemin}");
            }
        }
        Ok(c)
    }

    /// Remplace `tilo-poste.json` (écriture durable).
    pub fn ecrire(&self, repertoire: &Path) -> Result<(), ErreurDemarrage> {
        let chemin = repertoire.join(NOM_FICHIER);
        let erreur = |detail: String| ErreurDemarrage::Configuration {
            chemin: chemin.display().to_string(),
            detail,
        };
        let json = serde_json::to_vec_pretty(self).map_err(|e| erreur(e.to_string()))?;
        ecrire_durable(&chemin, &json).map_err(|e| erreur(e.to_string()))
    }

    /// Vrai si le catalogue statique de développement est demandé (explicitement, ou par une
    /// configuration de développement antérieure à ce choix).
    #[must_use]
    pub fn utilise_catalogue_developpement(&self) -> bool {
        self.catalogue_developpement.unwrap_or(self.developpement)
    }

    /// Source réelle `P-<etab>-<poste>`.
    pub fn source(&self) -> Result<SourceId, String> {
        SourceId::nouveau(&format!("P-{}-{}", self.etab_id, self.poste)).map_err(|e| e.to_string())
    }

    /// Source de formation `F-<etab>-<poste>` (base séparée, CLAUDE.md règle 4).
    pub fn source_formation(&self) -> Result<SourceId, String> {
        SourceId::nouveau(&format!("F-{}-{}", self.etab_id, self.poste)).map_err(|e| e.to_string())
    }

    /// Minutes après minuit de l'heure de coupure.
    pub fn coupure_minutes(&self) -> Result<u16, String> {
        let invalide = || format!("heure de coupure invalide : {}", self.heure_coupure);
        let (h, m) = self.heure_coupure.split_once(':').ok_or_else(invalide)?;
        let h: u16 = h.parse().map_err(|_| invalide())?;
        let m: u16 = m.parse().map_err(|_| invalide())?;
        if h > 23 || m > 59 {
            return Err(invalide());
        }
        Ok(h * 60 + m)
    }

    /// Horloge système selon le fuseau (heure d'été), le décalage d'hiver et la coupure
    /// configurés (F-ACC-06).
    pub fn horloge(&self) -> Result<HorlogeFuseau, String> {
        Ok(HorlogeFuseau {
            tz_hiver_min: self.decalage_minutes,
            heure_ete: RegleHeureEte::du_fuseau(&self.fuseau),
            coupure_min: self.coupure_minutes()?,
        })
    }

    /// Établissement fiscal.
    pub fn etablissement(&self) -> Result<Etablissement, String> {
        Ok(Etablissement {
            siren: Siren::nouveau(&self.etablissement.siren).map_err(|e| e.to_string())?,
            siret: self.etablissement.siret.clone(),
            nom: self.etablissement.nom.clone(),
            adresse: self.etablissement.adresse.clone(),
        })
    }

    /// Date de mise en service.
    pub fn date_mise_en_service(&self) -> Result<DateMetier, String> {
        date(&self.mise_en_service, "mise_en_service")
    }

    /// Exercice courant.
    pub fn exercice(&self) -> Result<Exercice, String> {
        exercice(&self.exercice)
    }

    /// Exercices suivants.
    pub fn exercices_suivants(&self) -> Result<Vec<Exercice>, String> {
        self.exercices_suivants.iter().map(exercice).collect()
    }

    /// Paramètres recopiés dans les Z.
    pub fn parametres_cloture(&self) -> ParametresCloture {
        ParametresCloture {
            fuseau: self.fuseau.clone(),
            heure_coupure: self.heure_coupure.clone(),
            version_param: 1,
        }
    }
}

/// Résout un chemin de la configuration : absolu tel quel, sinon relatif au répertoire de
/// données.
#[must_use]
pub fn resoudre(repertoire: &Path, chemin: &str) -> PathBuf {
    let p = Path::new(chemin);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        repertoire.join(p)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn configuration_de_developpement_creee_puis_relue() {
        let dir = tempfile::tempdir().unwrap();
        let jour = DateMetier::nouvelle(2026, 12, 19).unwrap();
        let c = ConfigFichier::charger_ou_creer(dir.path(), jour).unwrap();
        assert!(c.developpement);
        assert!(
            !c.synchronisation.active,
            "synchronisation désactivée par défaut"
        );
        assert_eq!(c.source().unwrap().as_str(), "P-E01-P01");
        assert_eq!(c.source_formation().unwrap().as_str(), "F-E01-P01");
        assert_eq!(c.coupure_minutes().unwrap(), 240);
        assert_eq!(c.exercice().unwrap().fin.en_texte(), "2026-12-31");
        assert_eq!(c.exercices_suivants().unwrap().len(), 9);
        // Relu à l'identique un autre jour : la mise en service reste stable.
        let autre = DateMetier::nouvelle(2027, 3, 1).unwrap();
        assert_eq!(
            ConfigFichier::charger_ou_creer(dir.path(), autre).unwrap(),
            c
        );
    }

    #[test]
    fn configuration_invalide_refusee() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(NOM_FICHIER), b"{\"inconnu\": 1}").unwrap();
        let jour = DateMetier::nouvelle(2026, 12, 19).unwrap();
        let e = ConfigFichier::charger_ou_creer(dir.path(), jour).unwrap_err();
        assert_eq!(e.code(), "CONFIGURATION");
    }
}
