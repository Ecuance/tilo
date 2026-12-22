// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Planning de préparation** (F-RES-07, F-WEB-03 ; migration 0013) : temps et capacités des
//! postes, préparateurs, tâches d'avance et états des tâches. Le planning n'est pas stocké : il
//! est recalculé à chaque lecture par [`tilo_preparation::planifier`].
//!
//! Rien n'est fiscal et tout est en **ajout seul**, sauf le prénom ou code des préparateurs, tenu à
//! part et effaçable (RGPD, [`DepotPg::effacer_preparateur`]). Les paramètres (temps, capacités,
//! préparateurs) sont versionnés comme le plan de salle : une version par changement, inscrite au
//! JET de la chaîne serveur (`PARAM_MODIFIE`, TECH-JET-01) dans la même transaction. Le JET étant
//! inaltérable, il cite l'identifiant d'un préparateur, jamais son prénom.
//!
//! Aucune statistique par préparateur n'est calculée (données de salariés).

use std::collections::BTreeMap;

use sqlx::{Postgres, Row, Transaction};
use tilo_domain::restauration::POSTE_PAR_DEFAUT;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_preparation::{DUREE_MAX_S, EtatTache, ParametresPreparation, nom_preparateur};

use crate::borne::{uuid_v4, uuid_valide};
use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee, operateur};

/// Table citée par le JET des temps et capacités.
const TABLE_TEMPS: &str = "preparation.temps";
/// Table citée par le JET des préparateurs.
const TABLE_PREPARATEUR: &str = "preparation.preparateur";

const HORODATAGE_SQL: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

/// Tâche d'avance `a` (retrait `r`) prévue le jour `$2` ; `isodow` : 1 = lundi.
const PREVUE_CE_JOUR: &str = "(r.a_partir_du IS NULL OR $2::date < r.a_partir_du) \
    AND CASE WHEN a.jours = 0 THEN a.a_partir_du = $2::date \
        ELSE a.a_partir_du <= $2::date \
             AND a.jours & (1 << (extract(isodow FROM $2::date)::int - 1)) <> 0 END";

fn refus(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Preparation(detail.to_string())
}

/// Tâche désignée par son origine ; son [`code`](RefTache::code) est l'identifiant stable utilisé
/// par le planning et l'historique des états.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefTache {
    /// Ligne d'un bon d'envoi d'un poste de caisse.
    LigneBon {
        /// Bon.
        bon_id: String,
        /// Numéro de ligne du bon.
        num: u32,
    },
    /// Ligne d'une commande de borne.
    LigneBorne {
        /// Commande (UUID).
        commande_id: String,
        /// Rang de la ligne dans la commande, à partir de 1.
        num: u32,
    },
    /// Ligne d'une commande du site de vente en ligne.
    LigneSite {
        /// Commande (UUID).
        commande_id: String,
        /// Rang de la ligne dans la commande, à partir de 1.
        num: u32,
    },
    /// Occurrence d'une tâche d'avance : une par jour concerné.
    Avance {
        /// Tâche d'avance (UUID).
        tache_avance_id: String,
        /// Jour.
        date: DateMetier,
    },
}

impl RefTache {
    /// Identifiant textuel stable.
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            RefTache::LigneBon { bon_id, num } => format!("BON:{bon_id}:{num}"),
            RefTache::LigneBorne { commande_id, num } => format!("BORNE:{commande_id}:{num}"),
            RefTache::LigneSite { commande_id, num } => format!("WEB:{commande_id}:{num}"),
            RefTache::Avance {
                tache_avance_id,
                date,
            } => format!("AVANCE:{tache_avance_id}:{}", date.en_texte()),
        }
    }

    /// Lit un identifiant textuel ; `None` s'il est mal formé.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        let (origine, reste) = code.split_once(':')?;
        let (id, fin) = reste.rsplit_once(':')?;
        let lue = match origine {
            "BON" => RefTache::LigneBon {
                bon_id: id.to_owned(),
                num: fin.parse().ok()?,
            },
            "BORNE" if uuid_valide(id) => RefTache::LigneBorne {
                commande_id: id.to_owned(),
                num: fin.parse().ok()?,
            },
            "WEB" if uuid_valide(id) => RefTache::LigneSite {
                commande_id: id.to_owned(),
                num: fin.parse().ok()?,
            },
            "AVANCE" if uuid_valide(id) => RefTache::Avance {
                tache_avance_id: id.to_owned(),
                date: DateMetier::depuis_texte(fin).ok()?,
            },
            _ => return None,
        };
        // Une seule écriture par tâche (« 03 » et « 3 » seraient deux historiques).
        (lue.code() == code).then_some(lue)
    }
}

/// Temps et capacités enregistrés (résultat de [`DepotPg::definir_temps_preparation`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempsEnregistres {
    /// Version courante après l'opération.
    pub version: u32,
    /// Empreinte SHA-512 (hex) du contenu.
    pub hash_contenu: String,
    /// Position du JET `PARAM_MODIFIE` ; `None` si le contenu était identique (rien n'est créé).
    pub jet_seq: Option<u64>,
}

/// Version courante des temps et capacités.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempsPreparationLus {
    /// Version.
    pub version: u32,
    /// Empreinte SHA-512 (hex) du contenu.
    pub hash_contenu: String,
    /// Contenu.
    pub parametres: ParametresPreparation,
    /// Création (RFC 3339).
    pub cree_le: String,
    /// Auteur.
    pub auteur: String,
    /// Position du JET.
    pub jet_seq: u64,
}

/// Préparateur (version courante).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preparateur {
    /// Identifiant (UUID).
    pub preparateur_id: String,
    /// Prénom ou code affiché ; `None` : effacé.
    pub nom: Option<String>,
    /// Peut prendre des tâches.
    pub actif: bool,
    /// Version.
    pub version: u32,
}

/// Résultat de [`DepotPg::definir_preparateur`] et de [`DepotPg::effacer_preparateur`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparateurEnregistre {
    /// Préparateur.
    pub preparateur: Preparateur,
    /// Position du JET ; `None` si rien n'a changé.
    pub jet_seq: Option<u64>,
}

/// Version de préparateur à inscrire (sans le nom, tenu à part).
struct VersionPreparateur<'a> {
    etablissement: &'a str,
    id: &'a str,
    version: u32,
    actif: bool,
    nom_modifie: bool,
    operation: &'a str,
}

/// Tâche d'avance à créer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NouvelleTacheAvance {
    /// Libellé (80 caractères au plus).
    pub libelle: String,
    /// Quantité (millièmes, `> 0`).
    pub quantite_milli: i64,
    /// Poste de préparation du plan de salle.
    pub poste: String,
    /// Durée totale en secondes ; `None` : temps du poste.
    pub duree_s: Option<u32>,
    /// Échéance : heure locale, en minutes depuis minuit (0 à 1439).
    pub echeance_min: u16,
    /// Premier jour.
    pub a_partir_du: DateMetier,
    /// Jours répétés (1 = lundi … 7 = dimanche) ; vide : le seul jour `a_partir_du`.
    pub jours: Vec<u8>,
}

/// Occurrence d'une tâche d'avance un jour donné.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacheAvanceDuJour {
    /// Occurrence ([`RefTache::Avance`]).
    pub tache: RefTache,
    /// Libellé.
    pub libelle: String,
    /// Quantité (millièmes).
    pub quantite_milli: i64,
    /// Poste de préparation.
    pub poste: String,
    /// Durée totale en secondes ; `None` : temps du poste.
    pub duree_s: Option<u32>,
    /// Échéance : heure locale, en minutes depuis minuit.
    pub echeance_min: u16,
    /// Création (ms Unix).
    pub creee_ms: i64,
    /// État de cette occurrence.
    pub etat: EtatTacheLu,
}

/// État courant d'une tâche.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EtatTacheLu {
    /// État.
    pub etat: EtatTache,
    /// Préparateur affecté (UUID).
    pub preparateur_id: Option<String>,
    /// Prénom ou code du préparateur affecté ; `None` avec un `preparateur_id` : effacé.
    pub preparateur: Option<String>,
    /// Instant de l'état (ms Unix) ; `None` : aucun événement. En `EN_COURS`, c'est la prise.
    pub depuis_ms: Option<i64>,
    /// Rang de l'état (0 : aucun événement).
    pub rang: u32,
    /// Écran ou compte qui a inscrit l'état.
    pub acteur: Option<String>,
}

/// Action demandée sur une tâche depuis un écran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionTache {
    /// Passer à cet état.
    Etat(EtatTache),
    /// Confier une tâche en cours à un autre préparateur.
    Reaffecter,
}

/// Demande d'un écran : elle ne vaut que pour l'état qu'il affichait (`rang_vu`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemandeTache<'a> {
    /// Action.
    pub action: ActionTache,
    /// Rang de l'état affiché ([`EtatTacheLu::rang`]).
    pub rang_vu: u32,
    /// Préparateur affecté à la prise ou à la réaffectation (UUID).
    pub preparateur: Option<&'a str>,
    /// Écran (`KDS:<préfixe du jeton>`), jamais un préparateur.
    pub acteur: &'a str,
}

impl DemandeTache<'_> {
    /// L'état courant est-il déjà celui que cette demande a produit (réponse perdue, renvoi) ?
    /// Terminer, rendre ou annuler deux fois revient au même, quel que soit l'écran ; une prise
    /// n'est reconnue que du même écran, pour le même préparateur.
    fn deja_faite(&self, courant: &EtatTacheLu) -> bool {
        let (etat, pas) = match self.action {
            ActionTache::Etat(e) => (e, 1),
            ActionTache::Reaffecter => (EtatTache::EnCours, 2),
        };
        courant.etat == etat
            && courant.rang == self.rang_vu.saturating_add(pas)
            && (etat != EtatTache::EnCours
                || (courant.preparateur_id.as_deref() == self.preparateur
                    && courant.acteur.as_deref() == Some(self.acteur)))
    }
}

/// Tâche d'avance définie, avec son identifiant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacheAvanceDefinie {
    /// Identifiant (UUID).
    pub tache_avance_id: String,
    /// Définition.
    pub definition: NouvelleTacheAvance,
}

fn etablissement_valide(e: &str) -> Result<(), ErreurDepot> {
    let ok = (1..=16).contains(&e.len())
        && e.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    ok.then_some(())
        .ok_or_else(|| refus("établissement invalide ([A-Z0-9], 16 caractères au plus)"))
}

fn vers_u32(valeur: i32) -> Result<u32, ErreurDepot> {
    u32::try_from(valeur).map_err(|_| donnee("compteur négatif en base"))
}

fn vers_i32(valeur: u32) -> Result<i32, ErreurDepot> {
    i32::try_from(valeur).map_err(|_| donnee("compteur hors de la plage INTEGER"))
}

const fn creation_ou_modification(version: u32) -> &'static str {
    if version == 1 {
        "CREATION"
    } else {
        "MODIFICATION"
    }
}

/// Événement `PARAM_MODIFIE` d'un paramètre du planning.
fn param_modifie(
    serveur: &ChaineServeur,
    (table, id, version): (&str, &str, u32),
    operation: &str,
    hash_contenu: &str,
    resume: Vec<(&'static str, ValeurCanonique)>,
    auteur: &AuteurAction,
    maintenant: Horodatage,
) -> Result<EvenementJet, ErreurDepot> {
    let resume = ValeurCanonique::objet(
        [("operation", ValeurCanonique::chaine(operation))]
            .into_iter()
            .chain(resume),
    );
    let mut evenement = serveur.evenement(
        CodeJet::ParamModifie,
        maintenant,
        vec![
            ("domaine", ValeurCanonique::chaine("PARAMETRE")),
            ("table", ValeurCanonique::chaine(table)),
            ("id", ValeurCanonique::chaine(id)),
            ("version", ValeurCanonique::Entier(i64::from(version))),
            ("hash_contenu", ValeurCanonique::chaine(hash_contenu)),
            ("resume_diff", ValeurCanonique::Tableau(vec![resume])),
            ("auteur", auteur.en_valeur()),
        ],
    )?;
    evenement.operateur = Some(operateur(auteur));
    Ok(evenement)
}

const PREPARATEURS_COURANTS: &str = "SELECT DISTINCT ON (v.preparateur_id) \
    v.preparateur_id::text AS id, n.nom, v.actif, v.version FROM preparation.preparateur v \
    LEFT JOIN preparation.preparateur_nom n USING (preparateur_id) \
    WHERE v.etablissement = $1 ORDER BY v.preparateur_id, v.version DESC";

fn preparateur_depuis(l: &sqlx::postgres::PgRow) -> Result<Preparateur, ErreurDepot> {
    Ok(Preparateur {
        preparateur_id: l.try_get("id")?,
        nom: l.try_get("nom")?,
        actif: l.try_get("actif")?,
        version: vers_u32(l.try_get("version")?)?,
    })
}

/// Le rang suivant n'est obtenu qu'une fois : une demande simultanée n'insère rien.
const INSERTION_ETAT: &str = "INSERT INTO preparation.tache_etat (etablissement, tache, rang, \
    etat, preparateur_id, horodatage, acteur) \
    VALUES ($1, $2, $3, $4, $5::uuid, $6::timestamptz, $7) \
    ON CONFLICT (etablissement, tache, rang) DO NOTHING";

const COLONNES_TACHE_AVANCE: &str = "a.tache_avance_id::text AS id, a.libelle, \
    a.quantite_milli, a.poste, a.duree_s, a.echeance_min, a.jours, \
    to_char(a.a_partir_du, 'YYYY-MM-DD') AS a_partir_du";

fn tache_avance_depuis(l: &sqlx::postgres::PgRow) -> Result<TacheAvanceDefinie, ErreurDepot> {
    let duree: Option<i32> = l.try_get("duree_s")?;
    let echeance: i16 = l.try_get("echeance_min")?;
    let jours: i16 = l.try_get("jours")?;
    let date: String = l.try_get("a_partir_du")?;
    Ok(TacheAvanceDefinie {
        tache_avance_id: l.try_get("id")?,
        definition: NouvelleTacheAvance {
            libelle: l.try_get("libelle")?,
            quantite_milli: l.try_get("quantite_milli")?,
            poste: l.try_get("poste")?,
            duree_s: duree.map(vers_u32).transpose()?,
            echeance_min: u16::try_from(echeance).map_err(donnee)?,
            a_partir_du: DateMetier::depuis_texte(&date).map_err(donnee)?,
            jours: (1..=7_u8).filter(|j| jours & (1 << (j - 1)) != 0).collect(),
        },
    })
}

async fn temps_courants<'e>(
    executeur: impl sqlx::PgExecutor<'e>,
    etablissement: &str,
) -> Result<Option<TempsPreparationLus>, ErreurDepot> {
    let sql = format!(
        "SELECT version, contenu, hash_contenu, auteur, jet_seq, \
         to_char(cree_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS cree_le \
         FROM preparation.temps WHERE etablissement = $1 ORDER BY version DESC LIMIT 1"
    );
    let Some(l) = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(etablissement)
        .fetch_optional(executeur)
        .await?
    else {
        return Ok(None);
    };
    let contenu: serde_json::Value = l.try_get("contenu")?;
    Ok(Some(TempsPreparationLus {
        version: vers_u32(l.try_get("version")?)?,
        hash_contenu: l.try_get("hash_contenu")?,
        parametres: serde_json::from_value(contenu)
            .map_err(|e| donnee(format!("temps de préparation stockés : {e}")))?,
        cree_le: l.try_get("cree_le")?,
        auteur: l.try_get("auteur")?,
        jet_seq: crate::vers_u64(l.try_get("jet_seq")?)?,
    }))
}

async fn preparateurs_courants<'e>(
    executeur: impl sqlx::PgExecutor<'e>,
    etablissement: &str,
) -> Result<Vec<Preparateur>, ErreurDepot> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id, nom, actif, version FROM ({PREPARATEURS_COURANTS}) p ORDER BY nom, id"
    )))
    .bind(etablissement)
    .fetch_all(executeur)
    .await?
    .iter()
    .map(preparateur_depuis)
    .collect()
}

impl DepotPg {
    /// Refuse un poste absent du plan de salle courant : ses tâches n'apparaîtraient sur aucun
    /// écran. Sans poste au plan, seul `CUISINE` existe.
    async fn verifier_postes_preparation<'a>(
        &self,
        etablissement: &str,
        postes: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ErreurDepot> {
        let plan = self.plan_salle(etablissement).await?;
        let du_plan = plan.map_or_else(Vec::new, |p| p.version.plan.postes_preparation);
        for poste in postes {
            // Sans poste par défaut au plan, les lignes non routées vont à `CUISINE`.
            let repli = poste == POSTE_PAR_DEFAUT && !du_plan.iter().any(|p| p.defaut);
            if !repli && !du_plan.iter().any(|p| p.code == poste) {
                return Err(refus(format!(
                    "poste de préparation {poste} absent du plan de salle"
                )));
            }
        }
        Ok(())
    }

    /// Temps et capacités courants d'un établissement.
    pub async fn temps_preparation(
        &self,
        etablissement: &str,
    ) -> Result<Option<TempsPreparationLus>, ErreurDepot> {
        temps_courants(&self.pool, etablissement).await
    }

    /// Définit les temps et capacités (nouvelle version contiguë, JET `PARAM_MODIFIE` dans la même
    /// transaction). Un contenu identique à la version courante ne crée rien.
    pub async fn definir_temps_preparation(
        &self,
        serveur: &ChaineServeur,
        etablissement: &str,
        parametres: &ParametresPreparation,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<TempsEnregistres, ErreurDepot> {
        self.definir_temps_preparation_depuis(
            serveur,
            etablissement,
            parametres,
            None,
            auteur,
            maintenant,
        )
        .await
    }

    /// Comme [`DepotPg::definir_temps_preparation`], seulement si la version courante est
    /// `attendue` (0 : temps jamais définis) ; sinon [`ErreurDepot::VersionPerimee`]. `None` :
    /// aucun contrôle.
    pub async fn definir_temps_preparation_depuis(
        &self,
        serveur: &ChaineServeur,
        etablissement: &str,
        parametres: &ParametresPreparation,
        attendue: Option<u32>,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<TempsEnregistres, ErreurDepot> {
        etablissement_valide(etablissement)?;
        parametres.valider().map_err(refus)?;
        self.verifier_postes_preparation(
            etablissement,
            parametres.postes.keys().map(String::as_str),
        )
        .await?;
        let contenu = serde_json::to_value(parametres).map_err(donnee)?;
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut tx = self.pool.begin().await?;
        // La tête de la chaîne serveur est verrouillée : la version lue est la dernière.
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let courant = temps_courants(&mut *tx, etablissement).await?;
        crate::exiger_version(
            || format!("temps de préparation de {etablissement}"),
            attendue,
            courant.as_ref().map_or(0, |c| c.version),
        )?;
        if let Some(c) = courant.as_ref().filter(|c| c.hash_contenu == hash_contenu) {
            return Ok(TempsEnregistres {
                version: c.version,
                hash_contenu,
                jet_seq: None,
            });
        }
        let version = courant.map_or(1, |c| c.version.saturating_add(1));
        let entier = |n: usize| crate::vers_i64(n as u64).map(ValeurCanonique::Entier);
        let evenement = param_modifie(
            serveur,
            (TABLE_TEMPS, etablissement, version),
            creation_ou_modification(version),
            &hash_contenu,
            vec![
                ("postes", entier(parametres.postes.len())?),
                ("articles", entier(parametres.articles.len())?),
            ],
            auteur,
            maintenant,
        )?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        let jet_seq = enr.en_tete.seq.get();
        sqlx::query(
            "INSERT INTO preparation.temps (etablissement, version, contenu, hash_contenu, \
             cree_le, auteur, jet_seq) VALUES ($1, $2, $3, $4, $5::timestamptz, $6, $7)",
        )
        .bind(etablissement)
        .bind(vers_i32(version)?)
        .bind(&contenu)
        .bind(&hash_contenu)
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(jet_seq)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(
            etablissement,
            version,
            jet_seq,
            "temps de préparation enregistrés (JET PARAM_MODIFIE)"
        );
        Ok(TempsEnregistres {
            version,
            hash_contenu,
            jet_seq: Some(jet_seq),
        })
    }

    /// Préparateurs d'un établissement, actifs ou non, par nom.
    pub async fn preparateurs(&self, etablissement: &str) -> Result<Vec<Preparateur>, ErreurDepot> {
        preparateurs_courants(&self.pool, etablissement).await
    }

    /// Crée un préparateur (`id` : `None`) ou en définit la version suivante, avec JET
    /// `PARAM_MODIFIE`. Refuse le nom d'un autre préparateur actif de l'établissement.
    #[allow(clippy::too_many_arguments)]
    pub async fn definir_preparateur(
        &self,
        serveur: &ChaineServeur,
        etablissement: &str,
        id: Option<&str>,
        nom: &str,
        actif: bool,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<PreparateurEnregistre, ErreurDepot> {
        etablissement_valide(etablissement)?;
        let nom = nom_preparateur(nom).map_err(refus)?;
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let connus = preparateurs_courants(&mut *tx, etablissement).await?;
        let mut nom_modifie = false;
        let (preparateur_id, version) = match id {
            None => (uuid_v4()?, 1),
            Some(id) => {
                let courant = connus
                    .iter()
                    .find(|p| p.preparateur_id == id)
                    .ok_or_else(|| refus(format!("préparateur {id} inconnu")))?;
                if courant.nom.is_none() {
                    return Err(refus(format!("préparateur {id} effacé")));
                }
                nom_modifie = courant.nom.as_deref() != Some(nom.as_str());
                if !nom_modifie && courant.actif == actif {
                    return Ok(PreparateurEnregistre {
                        preparateur: courant.clone(),
                        jet_seq: None,
                    });
                }
                (id.to_owned(), courant.version.saturating_add(1))
            }
        };
        let homonyme = |p: &Preparateur| {
            p.actif
                && p.preparateur_id != preparateur_id
                && p.nom
                    .as_ref()
                    .is_some_and(|n| n.to_lowercase() == nom.to_lowercase())
        };
        if actif && connus.iter().any(homonyme) {
            return Err(refus(format!("un préparateur actif s'appelle déjà {nom}")));
        }
        let jet_seq = self
            .inscrire_preparateur(
                &mut tx,
                serveur,
                &mut etat,
                VersionPreparateur {
                    etablissement,
                    id: &preparateur_id,
                    version,
                    actif,
                    nom_modifie,
                    operation: creation_ou_modification(version),
                },
                auteur,
                maintenant,
            )
            .await?;
        sqlx::query(
            "INSERT INTO preparation.preparateur_nom (preparateur_id, etablissement, nom) \
             VALUES ($1::uuid, $2, $3) \
             ON CONFLICT (preparateur_id) DO UPDATE SET nom = EXCLUDED.nom",
        )
        .bind(&preparateur_id)
        .bind(etablissement)
        .bind(&nom)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(PreparateurEnregistre {
            preparateur: Preparateur {
                preparateur_id,
                nom: Some(nom),
                actif,
                version,
            },
            jet_seq: Some(jet_seq),
        })
    }

    /// Efface un préparateur (RGPD, définitif) : le désactive par une nouvelle version, avec JET
    /// `PARAM_MODIFIE`, et supprime son nom, dans la même transaction. Ses tâches restent, sans
    /// nom. Un préparateur déjà effacé ne change pas.
    ///
    /// Les sauvegardes de la base gardent le nom jusqu'à leur propre expiration.
    pub async fn effacer_preparateur(
        &self,
        serveur: &ChaineServeur,
        etablissement: &str,
        id: &str,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<PreparateurEnregistre, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let courant = preparateurs_courants(&mut *tx, etablissement)
            .await?
            .into_iter()
            .find(|p| p.preparateur_id == id)
            .ok_or_else(|| refus(format!("préparateur {id} inconnu")))?;
        if courant.nom.is_none() {
            return Ok(PreparateurEnregistre {
                preparateur: courant,
                jet_seq: None,
            });
        }
        let version = courant.version.saturating_add(1);
        let jet_seq = self
            .inscrire_preparateur(
                &mut tx,
                serveur,
                &mut etat,
                VersionPreparateur {
                    etablissement,
                    id,
                    version,
                    actif: false,
                    nom_modifie: true,
                    operation: "EFFACEMENT",
                },
                auteur,
                maintenant,
            )
            .await?;
        sqlx::query("DELETE FROM preparation.preparateur_nom WHERE preparateur_id = $1::uuid")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(PreparateurEnregistre {
            preparateur: Preparateur {
                preparateur_id: id.to_owned(),
                nom: None,
                actif: false,
                version,
            },
            jet_seq: Some(jet_seq),
        })
    }

    /// Inscrit une version de préparateur et son JET ; rend la position du JET.
    async fn inscrire_preparateur(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        etat: &mut EtatChaine,
        v: VersionPreparateur<'_>,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<u64, ErreurDepot> {
        // Ni le nom ni une empreinte du nom dans le JET, qui ne s'efface pas.
        let contenu = serde_json::json!({
            "preparateur_id": v.id,
            "etablissement": v.etablissement,
            "actif": v.actif,
            "version": v.version,
            "nom_modifie": v.nom_modifie,
        });
        let evenement = param_modifie(
            serveur,
            (TABLE_PREPARATEUR, v.id, v.version),
            v.operation,
            &sha512(contenu.to_string().as_bytes()).en_hex(),
            vec![
                ("etablissement", ValeurCanonique::chaine(v.etablissement)),
                ("actif", ValeurCanonique::Booleen(v.actif)),
                ("nom_modifie", ValeurCanonique::Booleen(v.nom_modifie)),
            ],
            auteur,
            maintenant,
        )?;
        let enr = self.jet_serveur(tx, serveur, etat, &evenement).await?;
        let jet_seq = enr.en_tete.seq.get();
        sqlx::query(
            "INSERT INTO preparation.preparateur (preparateur_id, version, etablissement, actif, \
             cree_le, auteur, jet_seq) VALUES ($1::uuid, $2, $3, $4, $5::timestamptz, $6, $7)",
        )
        .bind(v.id)
        .bind(vers_i32(v.version)?)
        .bind(v.etablissement)
        .bind(v.actif)
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(jet_seq)?)
        .execute(&mut **tx)
        .await?;
        Ok(jet_seq)
    }

    /// Ajoute une tâche d'avance ; rend son identifiant (UUID).
    pub async fn ajouter_tache_avance(
        &self,
        etablissement: &str,
        tache: &NouvelleTacheAvance,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<String, ErreurDepot> {
        let id = uuid_v4()?;
        self.enregistrer_tache_avance(etablissement, &id, tache, acteur, maintenant)
            .await?;
        Ok(id)
    }

    /// Ajoute une tâche d'avance sous un identifiant (UUID) choisi par l'appelant : un renvoi à
    /// l'identique ne crée rien ; le même identifiant pour une autre tâche est refusé.
    pub async fn enregistrer_tache_avance(
        &self,
        etablissement: &str,
        id: &str,
        tache: &NouvelleTacheAvance,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<(), ErreurDepot> {
        if !uuid_valide(id) {
            return Err(refus("identifiant de tâche invalide (UUID attendu)"));
        }
        etablissement_valide(etablissement)?;
        let libelle = tache.libelle.trim();
        if libelle.is_empty() || libelle.chars().count() > 80 {
            return Err(refus("libellé obligatoire, 80 caractères au plus"));
        }
        if tache.quantite_milli <= 0 {
            return Err(refus("quantité nulle ou négative"));
        }
        if tache
            .duree_s
            .is_some_and(|d| !(1..=DUREE_MAX_S).contains(&d))
        {
            return Err(refus("durée de 1 seconde à 24 heures attendue"));
        }
        if tache.echeance_min >= 1440 {
            return Err(refus("échéance de 00:00 à 23:59 attendue"));
        }
        if tache.jours.iter().any(|j| !(1..=7).contains(j)) {
            return Err(refus("jours de 1 (lundi) à 7 (dimanche) attendus"));
        }
        let jours = tache
            .jours
            .iter()
            .fold(0_i16, |masque, j| masque | (1 << (j - 1)));
        self.verifier_postes_preparation(etablissement, [tache.poste.as_str()])
            .await?;
        let ajoutee = sqlx::query(
            "INSERT INTO preparation.tache_avance (tache_avance_id, etablissement, libelle, \
             quantite_milli, poste, duree_s, echeance_min, a_partir_du, jours, creee_le, acteur) \
             VALUES ($1::uuid, $2, $3, $4, $5, $6, $7, $8::date, $9, $10::timestamptz, $11) \
             ON CONFLICT (tache_avance_id) DO NOTHING",
        )
        .bind(id)
        .bind(etablissement)
        .bind(libelle)
        .bind(tache.quantite_milli)
        .bind(&tache.poste)
        .bind(tache.duree_s.map(vers_i32).transpose()?)
        .bind(i16::try_from(tache.echeance_min).map_err(refus)?)
        .bind(tache.a_partir_du.en_texte())
        .bind(jours)
        .bind(maintenant.en_rfc3339())
        .bind(acteur)
        .execute(&self.pool)
        .await?;
        if ajoutee.rows_affected() == 1 {
            return Ok(());
        }
        let connue = self.tache_avance(etablissement, id).await?;
        let mut demandee = NouvelleTacheAvance {
            libelle: libelle.to_owned(),
            ..tache.clone()
        };
        demandee.jours.sort_unstable();
        demandee.jours.dedup();
        if connue.is_some_and(|c| c.definition == demandee) {
            Ok(())
        } else {
            Err(refus("identifiant déjà utilisé pour une autre tâche"))
        }
    }

    /// Tâche d'avance d'un établissement, retirée ou non.
    pub async fn tache_avance(
        &self,
        etablissement: &str,
        id: &str,
    ) -> Result<Option<TacheAvanceDefinie>, ErreurDepot> {
        let sql = format!(
            "SELECT {COLONNES_TACHE_AVANCE} FROM preparation.tache_avance a \
             WHERE a.etablissement = $1 AND a.tache_avance_id = $2::uuid"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .as_ref()
            .map(tache_avance_depuis)
            .transpose()
    }

    /// Tâches d'avance qui ont encore au moins un jour prévu à partir de `date`, par échéance.
    pub async fn taches_avance_definies(
        &self,
        etablissement: &str,
        date: DateMetier,
    ) -> Result<Vec<TacheAvanceDefinie>, ErreurDepot> {
        let sql = format!(
            "SELECT {COLONNES_TACHE_AVANCE} FROM preparation.tache_avance a \
             LEFT JOIN preparation.tache_avance_retrait r USING (tache_avance_id) \
             WHERE a.etablissement = $1 AND (a.jours <> 0 OR a.a_partir_du >= $2::date) \
             AND (r.a_partir_du IS NULL \
                  OR r.a_partir_du > greatest($2::date, a.a_partir_du)) \
             ORDER BY a.echeance_min, a.creee_le, a.tache_avance_id"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(date.en_texte())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(tache_avance_depuis)
            .collect()
    }

    /// Retire une tâche d'avance à partir d'un jour (définitif) ; les occurrences antérieures
    /// restent. `false` : tâche inconnue dans cet établissement, ou déjà retirée.
    pub async fn retirer_tache_avance(
        &self,
        etablissement: &str,
        tache_avance_id: &str,
        a_partir_du: DateMetier,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        if !uuid_valide(tache_avance_id) {
            return Ok(false);
        }
        let r = sqlx::query(
            "INSERT INTO preparation.tache_avance_retrait (tache_avance_id, etablissement, \
             a_partir_du, retiree_le, acteur) \
             SELECT tache_avance_id, etablissement, $3::date, $4::timestamptz, $5 \
             FROM preparation.tache_avance WHERE tache_avance_id = $1::uuid AND etablissement = $2 \
             ON CONFLICT (tache_avance_id) DO NOTHING",
        )
        .bind(tache_avance_id)
        .bind(etablissement)
        .bind(a_partir_du.en_texte())
        .bind(maintenant.en_rfc3339())
        .bind(acteur)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() == 1)
    }

    /// Tâches d'avance prévues un jour donné, avec l'état de l'occurrence, par échéance.
    pub async fn taches_avance(
        &self,
        etablissement: &str,
        date: DateMetier,
    ) -> Result<Vec<TacheAvanceDuJour>, ErreurDepot> {
        let sql = format!(
            "SELECT a.tache_avance_id::text AS id, a.libelle, a.quantite_milli, a.poste, \
             a.duree_s, a.echeance_min, \
             (extract(epoch FROM a.creee_le) * 1000)::bigint AS creee_ms \
             FROM preparation.tache_avance a \
             LEFT JOIN preparation.tache_avance_retrait r USING (tache_avance_id) \
             WHERE a.etablissement = $1 AND {PREVUE_CE_JOUR} \
             ORDER BY a.echeance_min, a.creee_le, a.tache_avance_id"
        );
        let mut taches = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(date.en_texte())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|l| {
                let duree: Option<i32> = l.try_get("duree_s")?;
                let echeance: i16 = l.try_get("echeance_min")?;
                Ok(TacheAvanceDuJour {
                    tache: RefTache::Avance {
                        tache_avance_id: l.try_get("id")?,
                        date,
                    },
                    libelle: l.try_get("libelle")?,
                    quantite_milli: l.try_get("quantite_milli")?,
                    poste: l.try_get("poste")?,
                    duree_s: duree.map(vers_u32).transpose()?,
                    echeance_min: u16::try_from(echeance).map_err(donnee)?,
                    creee_ms: l.try_get("creee_ms")?,
                    etat: EtatTacheLu::default(),
                })
            })
            .collect::<Result<Vec<_>, ErreurDepot>>()?;
        let refs: Vec<RefTache> = taches.iter().map(|t| t.tache.clone()).collect();
        let mut etats = self.etats_taches(etablissement, &refs).await?;
        for t in &mut taches {
            t.etat = etats.remove(&t.tache.code()).unwrap_or_default();
        }
        Ok(taches)
    }

    /// État courant des tâches demandées qui ont au moins un événement, par
    /// [`code`](RefTache::code) ; une tâche absente du résultat est `A_FAIRE`.
    pub async fn etats_taches(
        &self,
        etablissement: &str,
        taches: &[RefTache],
    ) -> Result<BTreeMap<String, EtatTacheLu>, ErreurDepot> {
        let codes: Vec<String> = taches.iter().map(RefTache::code).collect();
        sqlx::query(
            "SELECT e.tache, e.rang, e.etat, e.preparateur_id::text AS preparateur_id, n.nom, e.acteur, \
             (extract(epoch FROM e.horodatage) * 1000)::bigint AS depuis_ms \
             FROM (SELECT DISTINCT ON (tache) * FROM preparation.tache_etat \
                   WHERE etablissement = $1 AND tache = ANY($2) ORDER BY tache, rang DESC) e \
             LEFT JOIN preparation.preparateur_nom n ON n.preparateur_id = e.preparateur_id",
        )
        .bind(etablissement)
        .bind(&codes)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(|l| {
            let etat: String = l.try_get("etat")?;
            Ok((
                l.try_get("tache")?,
                EtatTacheLu {
                    etat: EtatTache::depuis_code(&etat)
                        .ok_or_else(|| donnee(format!("état de tâche {etat}")))?,
                    preparateur_id: l.try_get("preparateur_id")?,
                    preparateur: l.try_get("nom")?,
                    depuis_ms: Some(l.try_get("depuis_ms")?),
                    rang: vers_u32(l.try_get("rang")?)?,
                    acteur: Some(l.try_get("acteur")?),
                },
            ))
        })
        .collect()
    }

    /// État courant d'une tâche (`A_FAIRE` sans événement).
    async fn etat_tache(
        &self,
        etablissement: &str,
        tache: &RefTache,
    ) -> Result<EtatTacheLu, ErreurDepot> {
        let mut etats = self
            .etats_taches(etablissement, std::slice::from_ref(tache))
            .await?;
        Ok(etats.remove(&tache.code()).unwrap_or_default())
    }

    /// La tâche existe-t-elle dans cet établissement ?
    async fn tache_existe(
        &self,
        etablissement: &str,
        tache: &RefTache,
    ) -> Result<bool, ErreurDepot> {
        let existe = match tache {
            RefTache::LigneBon { bon_id, num } => {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM restauration.bon_preparation b, \
                     jsonb_array_elements(b.lignes) l WHERE b.etablissement = $1 \
                     AND b.bon_id = $2 AND b.nature = 'ENVOI' AND (l->>'num')::bigint = $3)",
                )
                .bind(etablissement)
                .bind(bon_id)
                .bind(i64::from(*num))
                .fetch_one(&self.pool)
                .await?
            }
            RefTache::LigneBorne { commande_id, num } => {
                uuid_valide(commande_id)
                    && sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM borne.commande WHERE etablissement = $1 \
                         AND commande_id = $2::uuid \
                         AND $3 BETWEEN 1 AND jsonb_array_length(lignes))",
                    )
                    .bind(etablissement)
                    .bind(commande_id)
                    .bind(i64::from(*num))
                    .fetch_one(&self.pool)
                    .await?
            }
            RefTache::LigneSite { commande_id, num } => {
                uuid_valide(commande_id)
                    && sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM web.commande WHERE etablissement = $1 \
                         AND commande_id = $2::uuid \
                         AND $3 BETWEEN 1 AND jsonb_array_length(lignes))",
                    )
                    .bind(etablissement)
                    .bind(commande_id)
                    .bind(i64::from(*num))
                    .fetch_one(&self.pool)
                    .await?
            }
            RefTache::Avance {
                tache_avance_id,
                date,
            } => {
                uuid_valide(tache_avance_id)
                    && sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT EXISTS (SELECT 1 FROM preparation.tache_avance a \
                         LEFT JOIN preparation.tache_avance_retrait r USING (tache_avance_id) \
                         WHERE a.etablissement = $1 AND a.tache_avance_id = $3::uuid \
                         AND {PREVUE_CE_JOUR})"
                    )))
                    .bind(etablissement)
                    .bind(date.en_texte())
                    .bind(tache_avance_id)
                    .fetch_one(&self.pool)
                    .await?
            }
        };
        Ok(existe)
    }

    /// Change l'état d'une tâche : prendre (`EN_COURS`, avec `preparateur` facultatif), rendre
    /// (`A_FAIRE`), terminer, annuler. `false` : tâche inconnue dans cet établissement.
    ///
    /// De deux demandes simultanées, une seule est enregistrée ; l'autre reçoit
    /// [`ErreurDepot::TacheIndisponible`], avec l'état obtenu par la première.
    ///
    /// `acteur` désigne l'écran ou le compte, jamais un préparateur : il ne s'efface pas.
    pub async fn changer_tache(
        &self,
        etablissement: &str,
        tache: &RefTache,
        etat: EtatTache,
        preparateur: Option<&str>,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        if preparateur.is_some() && etat != EtatTache::EnCours {
            return Err(refus("un préparateur n'est affecté qu'à la prise"));
        }
        if !self.tache_existe(etablissement, tache).await? {
            return Ok(false);
        }
        if let Some(id) = preparateur {
            self.verifier_preparateur(etablissement, id).await?;
        }
        let indisponible = |courant: EtatTacheLu| ErreurDepot::TacheIndisponible {
            tache: tache.code(),
            courant: courant.etat,
            demande: etat,
            preparateur: courant.preparateur,
        };
        let courant = self.etat_tache(etablissement, tache).await?;
        if !courant.etat.peut_passer_a(etat) {
            return Err(indisponible(courant));
        }
        let affecte = match etat {
            EtatTache::AFaire => None,
            EtatTache::EnCours => preparateur,
            EtatTache::Terminee | EtatTache::Annulee => courant.preparateur_id.as_deref(),
        };
        // Le rang suivant est la seule arbitre : une demande simultanée attend ici la première,
        // puis n'insère rien.
        let r = sqlx::query(INSERTION_ETAT)
            .bind(etablissement)
            .bind(tache.code())
            .bind(vers_i32(courant.rang.saturating_add(1))?)
            .bind(etat.code())
            .bind(affecte)
            .bind(maintenant.en_rfc3339())
            .bind(acteur)
            .execute(&self.pool)
            .await?;
        if r.rows_affected() == 0 {
            return Err(indisponible(self.etat_tache(etablissement, tache).await?));
        }
        Ok(true)
    }

    /// Exécute la demande d'un écran si la tâche est encore dans l'état qu'il affichait. Un renvoi
    /// de la même demande rend le même résultat. `None` : tâche inconnue dans cet établissement ;
    /// [`ErreurDepot::TacheIndisponible`] : un autre écran l'a changée entre-temps.
    pub async fn demander_tache(
        &self,
        etablissement: &str,
        tache: &RefTache,
        demande: &DemandeTache<'_>,
        maintenant: Horodatage,
    ) -> Result<Option<EtatTacheLu>, ErreurDepot> {
        if !self.tache_existe(etablissement, tache).await? {
            return Ok(None);
        }
        let courant = self.etat_tache(etablissement, tache).await?;
        if courant.rang == demande.rang_vu {
            let issue = match demande.action {
                ActionTache::Etat(etat) => self
                    .changer_tache(
                        etablissement,
                        tache,
                        etat,
                        demande.preparateur,
                        demande.acteur,
                        maintenant,
                    )
                    .await
                    .map(|_| ()),
                ActionTache::Reaffecter => {
                    self.reaffecter_tache(etablissement, tache, &courant, demande, maintenant)
                        .await
                }
            };
            // Tâche changée entre la lecture et l'écriture : peut-être par cette même demande,
            // reçue deux fois en même temps ; l'état relu tranche.
            if !matches!(issue, Ok(()) | Err(ErreurDepot::TacheIndisponible { .. })) {
                issue?;
            }
        }
        let courant = self.etat_tache(etablissement, tache).await?;
        if demande.deja_faite(&courant) {
            return Ok(Some(courant));
        }
        Err(ErreurDepot::TacheIndisponible {
            tache: tache.code(),
            courant: courant.etat,
            demande: match demande.action {
                ActionTache::Etat(e) => e,
                ActionTache::Reaffecter => EtatTache::EnCours,
            },
            preparateur: courant.preparateur,
        })
    }

    /// Rend la tâche puis la confie à un autre préparateur, dans une seule transaction.
    async fn reaffecter_tache(
        &self,
        etablissement: &str,
        tache: &RefTache,
        courant: &EtatTacheLu,
        demande: &DemandeTache<'_>,
        maintenant: Horodatage,
    ) -> Result<(), ErreurDepot> {
        let Some(id) = demande.preparateur else {
            return Err(refus("préparateur obligatoire pour une réaffectation"));
        };
        if courant.etat != EtatTache::EnCours {
            return Err(refus("seule une tâche en cours se réaffecte"));
        }
        self.verifier_preparateur(etablissement, id).await?;
        let mut tx = self.pool.begin().await?;
        for (pas, etat, qui) in [
            (1, EtatTache::AFaire, None),
            (2, EtatTache::EnCours, Some(id)),
        ] {
            let r = sqlx::query(INSERTION_ETAT)
                .bind(etablissement)
                .bind(tache.code())
                .bind(vers_i32(courant.rang.saturating_add(pas))?)
                .bind(etat.code())
                .bind(qui)
                .bind(maintenant.en_rfc3339())
                .bind(demande.acteur)
                .execute(&mut *tx)
                .await?;
            if r.rows_affected() == 0 {
                // Rang pris par un autre écran : rien n'est inscrit, l'appelant relit l'état.
                return Ok(());
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Refuse un préparateur inconnu de l'établissement, inactif ou effacé.
    async fn verifier_preparateur(&self, etablissement: &str, id: &str) -> Result<(), ErreurDepot> {
        let connus = self.preparateurs(etablissement).await?;
        if connus.iter().any(|p| p.preparateur_id == id && p.actif) {
            Ok(())
        } else {
            Err(refus(format!("préparateur {id} inconnu ou inactif")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_de_tache_relue_et_unique() {
        let id = "0b6a8f5e-3a53-4c1e-9f0e-1f2a3b4c5d6e";
        for code in [
            "BON:E01-P01:c1:2:FOUR:3".to_owned(),
            format!("BORNE:{id}:1"),
            format!("AVANCE:{id}:2027-01-04"),
            format!("WEB:{id}:2"),
        ] {
            assert_eq!(
                RefTache::depuis_code(&code).map(|t| t.code()),
                Some(code.clone())
            );
        }
        for code in [
            "",
            "BON:x",
            "BON:x:03",
            "BON:x:-1",
            "BORNE:x:1",
            "AVANCE:x:2027-01-04",
            "WEB:x:1",
        ] {
            assert_eq!(RefTache::depuis_code(code), None, "{code}");
        }
    }
}
