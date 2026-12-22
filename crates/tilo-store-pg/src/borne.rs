// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bornes de commande à table et commandes des clients (F-RES-12, ADR 0005 ; migrations 0005
//! et 0010).
//!
//! - **Bornes** : une borne est rattachée à **une** table d'un établissement et authentifiée par
//!   un jeton opaque `tilo_borne_<préfixe>_<secret>` (64 bits de préfixe, 256 bits de secret tirés
//!   par `aws-lc-rs`), délivré une seule fois et stocké sous forme d'**empreinte SHA-512**
//!   (ADR 0001). L'enregistrement et la révocation sont inscrits au JET de la chaîne serveur
//!   (`PARAM_MODIFIE`, auteur structuré, LEG-INALT-02, TECH-JET-01) **dans la même transaction**.
//! - **Commandes à table** : données de catégorie C, non fiscales (INA § 4.1, TECH-RES-01), mais
//!   tenues en ajout seul ; l'état est une suite d'événements de rang contigu, et l'encaissement
//!   cite le ticket scellé du poste (TECH-RES-02). Les changements d'état d'une commande sont
//!   sérialisés par un verrou consultatif de transaction (`caisse_app` n'a pas le privilège
//!   `UPDATE` qu'exigerait `SELECT … FOR UPDATE`).
//! - **Demandes** (appel du serveur, addition) : ajout seul, traitement inscrit à part.
//!
//! Aucune fonction de modification ni de suppression, par construction.

use aws_lc_rs::rand::{SecureRandom as _, SystemRandom};
use sqlx::Row;
use tilo_domain::commandes_table::{
    ChangementEtatDto, CommandeTableDto, DemandeTableDto, EtatCommandeTable, FileCommandesTableDto,
    LIGNES_MAX_COMMANDE, LigneCommandeTableDto, NatureDemandeTable, RefTicketDto,
};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{Empreinte512, en_hex, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::Horodatage;

use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee, operateur};

/// Préfixe des jetons de borne.
pub const PREFIXE_JETON: &str = "tilo_borne_";

/// Table citée par le JET `PARAM_MODIFIE` des bornes.
const TABLE_BORNE: &str = "borne.borne";

/// Durée pendant laquelle une commande close reste affichée sur la borne.
const AFFICHAGE_APRES_CLOTURE: &str = "15 minutes";

/// Commandes ouvertes (ni encaissées ni annulées) admises par table sur les 12 dernières heures.
pub const COMMANDES_OUVERTES_MAX: i64 = 20;

/// Commandes admises par table et par minute.
pub const COMMANDES_PAR_MINUTE_MAX: i64 = 6;

/// Commandes rendues au plus par la file d'un établissement (les plus récentes).
const FILE_MAX: i64 = 500;

/// Clé d'un envoi de commande : UUID tiré par la borne et empreinte du contenu demandé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleCommande {
    cle: String,
    contenu: Empreinte512,
}

impl CleCommande {
    /// Clé `cle` (UUID) liée au contenu demandé (octets quelconques, stables d'un renvoi à
    /// l'autre).
    pub fn nouvelle(cle: &str, contenu: &[u8]) -> Result<Self, ErreurDepot> {
        if !uuid_valide(cle) {
            return Err(refus("clé de commande invalide (UUID attendu)"));
        }
        Ok(CleCommande {
            cle: cle.to_ascii_lowercase(),
            contenu: sha512(contenu),
        })
    }
}

/// Issue d'un envoi de commande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceptionCommande {
    /// Commande enregistrée.
    Nouvelle(CommandeTableDto),
    /// Renvoi d'une commande déjà enregistrée (même clé, même contenu).
    DejaRecue(CommandeTableDto),
    /// Clé déjà employée par cette borne pour un autre contenu.
    CleReutilisee,
    /// Trop de commandes ouvertes ou trop d'envois récents pour cette table.
    Limite,
}

fn refus(detail: impl Into<String>) -> ErreurDepot {
    ErreurDepot::Borne(detail.into())
}

/// Code d'établissement ou de table : 1 à `max` caractères `[A-Z0-9_-]`.
fn code_valide(texte: &str, max: usize) -> bool {
    (1..=max).contains(&texte.len())
        && texte
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub(crate) fn aleatoire<const N: usize>() -> Result<[u8; N], ErreurDepot> {
    let mut octets = [0u8; N];
    SystemRandom::new()
        .fill(&mut octets)
        .map_err(|_| refus("source d'aléa indisponible"))?;
    Ok(octets)
}

/// UUID version 4 (aléa `aws-lc-rs`), forme textuelle canonique.
pub(crate) fn uuid_v4() -> Result<String, ErreurDepot> {
    let mut o = aleatoire::<16>()?;
    if let Some(b) = o.get_mut(6) {
        *b = (*b & 0x0f) | 0x40;
    }
    if let Some(b) = o.get_mut(8) {
        *b = (*b & 0x3f) | 0x80;
    }
    let h = en_hex(&o);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        h.get(0..8).unwrap_or_default(),
        h.get(8..12).unwrap_or_default(),
        h.get(12..16).unwrap_or_default(),
        h.get(16..20).unwrap_or_default(),
        h.get(20..32).unwrap_or_default()
    ))
}

pub(crate) fn uuid_valide(texte: &str) -> bool {
    texte.len() == 36
        && texte.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Préfixe et secret d'un jeton bien formé.
fn decouper_jeton(jeton: &str) -> Option<(&str, &str)> {
    let (prefixe, secret) = jeton.strip_prefix(PREFIXE_JETON)?.split_once('_')?;
    let ok = prefixe.len() == 16
        && secret.len() == 64
        && prefixe
            .bytes()
            .chain(secret.bytes())
            .all(|b| b.is_ascii_hexdigit());
    ok.then_some((prefixe, secret))
}

/// Verrou consultatif de transaction sur un objet du schéma `borne`.
async fn verrouiller(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    nature: &str,
    id: &str,
) -> Result<(), ErreurDepot> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("borne.{nature}:{}", id.to_ascii_lowercase()))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Comparaison à temps constant de deux empreintes.
pub(crate) fn egal_temps_constant(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Demande d'enregistrement d'une borne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeBorne {
    /// Établissement (`[A-Z0-9]`, 16 caractères au plus).
    pub etablissement: String,
    /// Table servie (`[A-Z0-9_-]`, 16 caractères au plus).
    pub table: String,
    /// Libellé (80 caractères au plus).
    pub libelle: String,
}

impl DemandeBorne {
    /// Contrôle de forme, à faire pour toutes les bornes d'un lot avant d'en enregistrer une.
    pub fn controler(&self) -> Result<(), ErreurDepot> {
        if !self
            .etablissement
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            || !code_valide(&self.etablissement, 16)
        {
            return Err(refus(
                "établissement invalide ([A-Z0-9], 16 caractères au plus)",
            ));
        }
        if !code_valide(&self.table, 16) {
            return Err(refus(format!(
                "table « {} » invalide ([A-Z0-9_-], 16 caractères au plus)",
                self.table
            )));
        }
        if self.libelle.trim().is_empty() || self.libelle.trim().chars().count() > 80 {
            return Err(refus("libellé obligatoire, 80 caractères au plus"));
        }
        Ok(())
    }
}

/// Révocation d'une borne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revocation {
    /// Instant (RFC 3339).
    pub revoquee_le: String,
    /// Motif.
    pub motif: String,
    /// Auteur (`MCP:<compte>`, …).
    pub auteur: String,
}

/// Borne enregistrée (sans secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Borne {
    /// Identifiant (UUID).
    pub borne_id: String,
    /// Établissement.
    pub etablissement: String,
    /// Table servie.
    pub table: String,
    /// Libellé.
    pub libelle: String,
    /// Préfixe public du jeton (identifie la borne dans les journaux, jamais le secret).
    pub jeton_prefixe: String,
    /// Enregistrement (RFC 3339).
    pub enregistree_le: String,
    /// Auteur de l'enregistrement.
    pub auteur: String,
    /// Révocation, le cas échéant.
    pub revocation: Option<Revocation>,
}

impl Borne {
    /// Borne utilisable (non révoquée).
    #[must_use]
    pub const fn active(&self) -> bool {
        self.revocation.is_none()
    }

    /// Acteur inscrit dans les événements de commande : `BORNE:<préfixe>`.
    #[must_use]
    pub fn acteur(&self) -> String {
        format!("BORNE:{}", self.jeton_prefixe)
    }
}

/// Résultat d'un enregistrement : le jeton n'est rendu **qu'ici**, une seule fois.
#[derive(Clone, Debug)]
pub struct BorneEnregistree {
    /// Borne.
    pub borne: Borne,
    /// Jeton secret à inscrire dans le QR code ou la tablette.
    pub jeton: String,
    /// Position du JET `PARAM_MODIFIE` dans la chaîne serveur.
    pub jet_seq: u64,
}

const COLONNES_BORNE: &str = "b.borne_id::text AS borne_id, b.etablissement, b.table_code, \
    b.libelle, b.jeton_prefixe, \
    to_char(b.enregistree_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS enregistree_le, \
    b.auteur, \
    to_char(r.revoquee_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS revoquee_le, \
    r.motif, r.auteur AS revocation_auteur";

fn borne_depuis(ligne: &sqlx::postgres::PgRow) -> Result<Borne, ErreurDepot> {
    let revoquee_le: Option<String> = ligne.try_get("revoquee_le")?;
    let revocation = match revoquee_le {
        Some(le) => Some(Revocation {
            revoquee_le: le,
            motif: ligne.try_get("motif")?,
            auteur: ligne.try_get("revocation_auteur")?,
        }),
        None => None,
    };
    Ok(Borne {
        borne_id: ligne.try_get("borne_id")?,
        etablissement: ligne.try_get("etablissement")?,
        table: ligne.try_get("table_code")?,
        libelle: ligne.try_get("libelle")?,
        jeton_prefixe: ligne.try_get("jeton_prefixe")?,
        enregistree_le: ligne.try_get("enregistree_le")?,
        auteur: ligne.try_get("auteur")?,
        revocation,
    })
}

/// Préfixe de l'acteur d'une ligne `PRISE_EN_CHARGE` qui **rend** la commande (ajout seul : la
/// prise n'est pas effacée, une ligne postérieure la lève).
const ACTEUR_LIBERATION: &str = "LIBEREE:";

/// Une commande est « prise par » l'acteur de sa dernière ligne `PRISE_EN_CHARGE`, sauf si cette
/// ligne la rend ([`ACTEUR_LIBERATION`]).
const COLONNES_COMMANDE: &str = "c.commande_id::text AS commande_id, c.numero, c.etablissement, \
    c.table_code, c.borne_id::text AS borne_id, c.lignes::text AS lignes, c.total_ttc, c.jeu_hash, \
    to_char(c.recue_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS recue_le, \
    (SELECT e.etat FROM borne.commande_etat e WHERE e.commande_id = c.commande_id \
       ORDER BY e.rang DESC LIMIT 1) AS etat, \
    (SELECT e.ticket::text FROM borne.commande_etat e WHERE e.commande_id = c.commande_id \
       ORDER BY e.rang DESC LIMIT 1) AS ticket, \
    (SELECT e.acteur FROM borne.commande_etat e WHERE e.commande_id = c.commande_id \
       AND e.etat = 'PRISE_EN_CHARGE' ORDER BY e.rang DESC LIMIT 1) AS preneur";

fn commande_depuis(ligne: &sqlx::postgres::PgRow) -> Result<CommandeTableDto, ErreurDepot> {
    let lignes: String = ligne.try_get("lignes")?;
    let etat: String = ligne.try_get("etat")?;
    let ticket: Option<String> = ligne.try_get("ticket")?;
    let preneur: Option<String> = ligne.try_get("preneur")?;
    let rendue = preneur
        .as_ref()
        .is_some_and(|a| a.starts_with(ACTEUR_LIBERATION));
    let etat = EtatCommandeTable::depuis_code(&etat)
        .ok_or_else(|| donnee(format!("état de commande inconnu : {etat}")))?;
    Ok(CommandeTableDto {
        commande_id: ligne.try_get("commande_id")?,
        numero: ligne.try_get("numero")?,
        etablissement: ligne.try_get("etablissement")?,
        table: ligne.try_get("table_code")?,
        borne_id: ligne.try_get("borne_id")?,
        lignes: serde_json::from_str(&lignes).map_err(donnee)?,
        total_ttc: ligne.try_get("total_ttc")?,
        jeu_hash: ligne.try_get("jeu_hash")?,
        recue_le: ligne.try_get("recue_le")?,
        // Rendue sans avoir été préparée : de nouveau à prendre.
        etat: if rendue && etat == EtatCommandeTable::PriseEnCharge {
            EtatCommandeTable::Recue
        } else {
            etat
        },
        prise_par: preneur.filter(|_| !rendue),
        ticket: ticket
            .map(|t| serde_json::from_str::<RefTicketDto>(&t))
            .transpose()
            .map_err(donnee)?,
    })
}

impl DepotPg {
    /// Enregistre une borne pour une table et lui délivre son jeton (rendu une seule fois) ;
    /// JET `PARAM_MODIFIE` (opération `CREATION`) dans la même transaction (TECH-JET-01).
    pub async fn enregistrer_borne(
        &self,
        serveur: &ChaineServeur,
        demande: &DemandeBorne,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<BorneEnregistree, ErreurDepot> {
        demande.controler()?;
        let libelle = demande.libelle.trim();
        let borne_id = uuid_v4()?;
        let prefixe = en_hex(&aleatoire::<8>()?);
        let jeton = format!("{PREFIXE_JETON}{prefixe}_{}", en_hex(&aleatoire::<32>()?));
        let empreinte_jeton = sha512(jeton.as_bytes());
        let contenu = serde_json::json!({
            "borne_id": borne_id,
            "etablissement": demande.etablissement,
            "table": demande.table,
            "libelle": libelle,
            "jeton_prefixe": prefixe,
            "jeton_sha512": empreinte_jeton.en_hex(),
        });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_BORNE)),
                ("id", ValeurCanonique::chaine(&borne_id)),
                ("version", ValeurCanonique::Entier(1)),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine("CREATION")),
                        (
                            "etablissement",
                            ValeurCanonique::chaine(&demande.etablissement),
                        ),
                        ("table", ValeurCanonique::chaine(&demande.table)),
                        ("libelle", ValeurCanonique::chaine(libelle)),
                        ("jeton_prefixe", ValeurCanonique::chaine(&prefixe)),
                    ])]),
                ),
                ("auteur", auteur.en_valeur()),
            ],
        )?;
        evenement.operateur = Some(operateur(auteur));
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        let jet_seq = enr.en_tete.seq.get();
        sqlx::query(
            "INSERT INTO borne.borne (borne_id, etablissement, table_code, libelle, jeton_prefixe, \
             jeton_empreinte, enregistree_le, auteur, jet_seq) \
             VALUES ($1::uuid, $2, $3, $4, $5, $6, $7::timestamptz, $8, $9)",
        )
        .bind(&borne_id)
        .bind(&demande.etablissement)
        .bind(&demande.table)
        .bind(libelle)
        .bind(&prefixe)
        .bind(empreinte_jeton.octets().as_slice())
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(jet_seq)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(borne = %borne_id, etablissement = %demande.etablissement,
            table = %demande.table, jet_seq, "borne de table enregistrée (JET PARAM_MODIFIE)");
        let borne = self
            .borne(&borne_id)
            .await?
            .ok_or_else(|| donnee("borne enregistrée introuvable"))?;
        Ok(BorneEnregistree {
            borne,
            jeton,
            jet_seq,
        })
    }

    /// Révoque une borne (définitif : une nouvelle borne doit être enregistrée) ; JET
    /// `PARAM_MODIFIE` (opération `REVOCATION`, version 2) dans la même transaction.
    pub async fn revoquer_borne(
        &self,
        serveur: &ChaineServeur,
        borne_id: &str,
        motif: &str,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<Borne, ErreurDepot> {
        if !uuid_valide(borne_id) {
            return Err(refus("identifiant de borne invalide"));
        }
        let motif = motif.trim();
        if motif.is_empty() || motif.chars().count() > 200 {
            return Err(refus("motif obligatoire, 200 caractères au plus"));
        }
        let borne = self
            .borne(borne_id)
            .await?
            .ok_or_else(|| refus(format!("borne {borne_id} inconnue")))?;
        if !borne.active() {
            return Err(refus(format!("borne {borne_id} déjà révoquée")));
        }
        let contenu = serde_json::json!({
            "borne_id": borne_id,
            "revoquee": true,
            "motif": motif,
        });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_BORNE)),
                ("id", ValeurCanonique::chaine(borne_id)),
                ("version", ValeurCanonique::Entier(2)),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine("REVOCATION")),
                        ("motif", ValeurCanonique::chaine(motif)),
                        (
                            "jeton_prefixe",
                            ValeurCanonique::chaine(&borne.jeton_prefixe),
                        ),
                    ])]),
                ),
                ("auteur", auteur.en_valeur()),
            ],
        )?;
        evenement.operateur = Some(operateur(auteur));
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        // La clé primaire de borne.revocation interdit une double révocation concurrente.
        sqlx::query(
            "INSERT INTO borne.revocation (borne_id, revoquee_le, motif, auteur, jet_seq) \
             VALUES ($1::uuid, $2::timestamptz, $3, $4, $5)",
        )
        .bind(borne_id)
        .bind(maintenant.en_rfc3339())
        .bind(motif)
        .bind(auteur.libelle())
        .bind(crate::vers_i64(enr.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(borne = %borne_id, "borne de table révoquée (JET PARAM_MODIFIE)");
        self.borne(borne_id)
            .await?
            .ok_or_else(|| donnee("borne révoquée introuvable"))
    }

    /// Borne par identifiant.
    pub async fn borne(&self, borne_id: &str) -> Result<Option<Borne>, ErreurDepot> {
        if !uuid_valide(borne_id) {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {COLONNES_BORNE} FROM borne.borne b \
             LEFT JOIN borne.revocation r ON r.borne_id = b.borne_id WHERE b.borne_id = $1::uuid"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(borne_id)
            .fetch_optional(&self.pool)
            .await?
            .as_ref()
            .map(borne_depuis)
            .transpose()
    }

    /// Bornes enregistrées (toutes, ou d'un établissement), révoquées comprises.
    pub async fn bornes(&self, etablissement: Option<&str>) -> Result<Vec<Borne>, ErreurDepot> {
        let sql = format!(
            "SELECT {COLONNES_BORNE} FROM borne.borne b \
             LEFT JOIN borne.revocation r ON r.borne_id = b.borne_id \
             WHERE ($1::text IS NULL OR b.etablissement = $1) \
             ORDER BY b.etablissement, b.table_code, b.enregistree_le"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(borne_depuis)
            .collect()
    }

    /// Borne **active** authentifiée par son jeton ; `None` pour un jeton mal formé, inconnu,
    /// faux ou révoqué (aucune distinction n'est rendue à l'appelant).
    pub async fn authentifier_borne(&self, jeton: &str) -> Result<Option<Borne>, ErreurDepot> {
        let Some((prefixe, _)) = decouper_jeton(jeton) else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT {COLONNES_BORNE}, b.jeton_empreinte FROM borne.borne b \
             LEFT JOIN borne.revocation r ON r.borne_id = b.borne_id WHERE b.jeton_prefixe = $1"
        );
        let Some(ligne) = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(prefixe)
            .fetch_optional(&self.pool)
            .await?
        else {
            return Ok(None);
        };
        let attendue: Vec<u8> = ligne.try_get("jeton_empreinte")?;
        if !egal_temps_constant(&attendue, sha512(jeton.as_bytes()).octets()) {
            return Ok(None);
        }
        let borne = borne_depuis(&ligne)?;
        Ok(borne.active().then_some(borne))
    }

    /// Commande déjà reçue sous cette clé : `None` si la clé est nouvelle pour cette borne.
    /// À consulter avant le calcul : un renvoi reste reconnu même si la carte a changé.
    pub async fn commande_deja_recue(
        &self,
        borne: &Borne,
        cle: &CleCommande,
    ) -> Result<Option<ReceptionCommande>, ErreurDepot> {
        let ligne = sqlx::query(
            "SELECT commande_id::text AS commande_id, contenu_hash FROM borne.commande \
             WHERE borne_id = $1::uuid AND cle_client = $2::uuid",
        )
        .bind(&borne.borne_id)
        .bind(&cle.cle)
        .fetch_optional(&self.pool)
        .await?;
        let Some(ligne) = ligne else {
            return Ok(None);
        };
        let contenu: Vec<u8> = ligne.try_get("contenu_hash")?;
        if contenu != cle.contenu.octets() {
            return Ok(Some(ReceptionCommande::CleReutilisee));
        }
        let id: String = ligne.try_get("commande_id")?;
        let commande = self
            .commande_table(&borne.etablissement, &id)
            .await?
            .ok_or_else(|| donnee("commande enregistrée introuvable"))?;
        Ok(Some(ReceptionCommande::DejaRecue(commande)))
    }

    /// Enregistre une commande calculée, sans clé d'envoi (voir [`Self::recevoir_commande_table`]).
    pub async fn enregistrer_commande_table(
        &self,
        borne: &Borne,
        lignes: &[LigneCommandeTableDto],
        total_ttc: i64,
        jeu_hash: &str,
        maintenant: Horodatage,
    ) -> Result<CommandeTableDto, ErreurDepot> {
        match self
            .recevoir_commande_table(borne, None, lignes, total_ttc, jeu_hash, maintenant)
            .await?
        {
            ReceptionCommande::Nouvelle(c) | ReceptionCommande::DejaRecue(c) => Ok(c),
            ReceptionCommande::CleReutilisee => Err(refus("clé de commande déjà employée")),
            ReceptionCommande::Limite => Err(refus("trop de commandes pour cette table")),
        }
    }

    /// Reçoit une commande calculée (lignes résolues par `tilo-domain`) avec son premier état
    /// `RECUE` (TECH-RES-01). Avec une clé, un renvoi ne crée pas de doublon ; le nombre de
    /// commandes ouvertes et le débit sont bornés par table.
    pub async fn recevoir_commande_table(
        &self,
        borne: &Borne,
        cle: Option<&CleCommande>,
        lignes: &[LigneCommandeTableDto],
        total_ttc: i64,
        jeu_hash: &str,
        maintenant: Horodatage,
    ) -> Result<ReceptionCommande, ErreurDepot> {
        if !borne.active() {
            return Err(refus("borne révoquée"));
        }
        if lignes.is_empty() || lignes.len() > LIGNES_MAX_COMMANDE {
            return Err(refus(format!(
                "une commande compte de 1 à {LIGNES_MAX_COMMANDE} lignes"
            )));
        }
        let commande_id = uuid_v4()?;
        let instant = maintenant.en_rfc3339();
        let mut tx = self.pool.begin().await?;
        // Envois d'une même borne sérialisés : contrôles et insertion voient le même état.
        verrouiller(&mut tx, "borne", &borne.borne_id).await?;
        if let Some(c) = cle {
            let existe: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM borne.commande \
                 WHERE borne_id = $1::uuid AND cle_client = $2::uuid)",
            )
            .bind(&borne.borne_id)
            .bind(&c.cle)
            .fetch_one(&mut *tx)
            .await?;
            if existe {
                tx.rollback().await?;
                return self
                    .commande_deja_recue(borne, c)
                    .await?
                    .ok_or_else(|| donnee("commande enregistrée introuvable"));
            }
        }
        let (ouvertes, recentes): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM borne.commande_etat f \
                 WHERE f.commande_id = c.commande_id AND f.etat IN ('ENCAISSEE','ANNULEE'))), \
               count(*) FILTER (WHERE c.recue_le > $2::timestamptz - interval '1 minute') \
             FROM borne.commande c \
             WHERE c.borne_id = $1::uuid AND c.recue_le > $2::timestamptz - interval '12 hours'",
        )
        .bind(&borne.borne_id)
        .bind(&instant)
        .fetch_one(&mut *tx)
        .await?;
        if ouvertes >= COMMANDES_OUVERTES_MAX || recentes >= COMMANDES_PAR_MINUTE_MAX {
            tracing::warn!(borne = %borne.borne_id, table = %borne.table, ouvertes, recentes,
                "commande à table refusée : limite de la table atteinte");
            return Ok(ReceptionCommande::Limite);
        }
        sqlx::query(
            "INSERT INTO borne.commande (commande_id, etablissement, borne_id, table_code, lignes, \
             total_ttc, jeu_hash, recue_le, cle_client, contenu_hash) \
             VALUES ($1::uuid, $2, $3::uuid, $4, $5::jsonb, $6, $7, $8::timestamptz, $9::uuid, $10)",
        )
        .bind(&commande_id)
        .bind(&borne.etablissement)
        .bind(&borne.borne_id)
        .bind(&borne.table)
        .bind(serde_json::to_string(lignes).map_err(donnee)?)
        .bind(total_ttc)
        .bind(jeu_hash)
        .bind(&instant)
        .bind(cle.map(|c| c.cle.as_str()))
        .bind(cle.map(|c| c.contenu.octets().as_slice()))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO borne.commande_etat (commande_id, rang, etat, horodatage, acteur) \
             VALUES ($1::uuid, 1, 'RECUE', $2::timestamptz, $3)",
        )
        .bind(&commande_id)
        .bind(&instant)
        .bind(borne.acteur())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.commande_table(&borne.etablissement, &commande_id)
            .await?
            .map(ReceptionCommande::Nouvelle)
            .ok_or_else(|| donnee("commande enregistrée introuvable"))
    }

    /// Commande d'un établissement.
    pub async fn commande_table(
        &self,
        etablissement: &str,
        commande_id: &str,
    ) -> Result<Option<CommandeTableDto>, ErreurDepot> {
        if !uuid_valide(commande_id) {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {COLONNES_COMMANDE} FROM borne.commande c \
             WHERE c.commande_id = $1::uuid AND c.etablissement = $2"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(commande_id)
            .bind(etablissement)
            .fetch_optional(&self.pool)
            .await?
            .as_ref()
            .map(commande_depuis)
            .transpose()
    }

    /// Commandes affichées par une borne : celles des 12 dernières heures qui ne sont pas closes
    /// depuis plus de 15 minutes (les convives suivants ne voient pas les commandes passées).
    pub async fn commandes_de_borne(
        &self,
        borne: &Borne,
        maintenant: Horodatage,
    ) -> Result<Vec<CommandeTableDto>, ErreurDepot> {
        let sql = format!(
            "SELECT {COLONNES_COMMANDE} FROM borne.commande c \
             WHERE c.borne_id = $1::uuid \
               AND c.recue_le > $2::timestamptz - interval '12 hours' \
               AND NOT EXISTS (SELECT 1 FROM borne.commande_etat f \
                   WHERE f.commande_id = c.commande_id AND f.etat IN ('ENCAISSEE','ANNULEE') \
                     AND f.horodatage < $2::timestamptz - interval '{AFFICHAGE_APRES_CLOTURE}') \
             ORDER BY c.numero"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&borne.borne_id)
            .bind(maintenant.en_rfc3339())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(commande_depuis)
            .collect()
    }

    /// File des postes d'un établissement : commandes non closes (les 500 plus récentes) et
    /// demandes non traitées.
    pub async fn file_commandes_table(
        &self,
        etablissement: &str,
    ) -> Result<FileCommandesTableDto, ErreurDepot> {
        let sql = format!(
            "SELECT {COLONNES_COMMANDE} FROM borne.commande c \
             WHERE c.etablissement = $1 AND NOT EXISTS (SELECT 1 FROM borne.commande_etat f \
               WHERE f.commande_id = c.commande_id AND f.etat IN ('ENCAISSEE','ANNULEE')) \
             ORDER BY c.numero DESC LIMIT {FILE_MAX}"
        );
        let mut commandes = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(commande_depuis)
            .collect::<Result<Vec<_>, _>>()?;
        commandes.reverse();
        if i64::try_from(commandes.len()).is_ok_and(|n| n >= FILE_MAX) {
            tracing::warn!(%etablissement, FILE_MAX,
                "file des commandes à table tronquée : clore les commandes anciennes");
        }
        let demandes = sqlx::query(
            "SELECT d.demande_id, d.etablissement, d.table_code, d.nature, \
             to_char(d.emise_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS emise_le \
             FROM borne.demande d WHERE d.etablissement = $1 \
               AND NOT EXISTS (SELECT 1 FROM borne.demande_traitee t \
                               WHERE t.demande_id = d.demande_id) \
             ORDER BY d.demande_id",
        )
        .bind(etablissement)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(demande_depuis)
        .collect::<Result<Vec<_>, _>>()?;
        let plan_salle = self.plan_salle(etablissement).await?.map(|p| p.version);
        Ok(FileCommandesTableDto {
            commandes,
            demandes,
            plan_salle,
        })
    }

    /// Ajoute un état à une commande de l'établissement (transition en avant seulement ;
    /// `ENCAISSEE` exige la référence du ticket scellé, TECH-RES-02). `None` : commande inconnue.
    ///
    /// Relance : le même état est accepté sans écriture ; pour `ENCAISSEE`, seulement si le
    /// ticket cité est celui déjà inscrit, sinon refus ([`ErreurDepot::Borne`]).
    ///
    /// Prise (F-RES-12, TECH-RES-02) : `PRISE_EN_CHARGE` est refusée si un autre poste tient la
    /// commande ; `RECUE` la rend. L'état de préparation ne recule jamais : il est réinscrit après
    /// la ligne de prise ou de libération. `ENCAISSEE` reste acceptée d'un autre poste : son ticket
    /// est déjà scellé, et le taire laisserait la commande s'encaisser une seconde fois.
    pub async fn changer_etat_commande_table(
        &self,
        etablissement: &str,
        commande_id: &str,
        changement: &ChangementEtatDto,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<Option<CommandeTableDto>, ErreurDepot> {
        if (changement.etat == EtatCommandeTable::Encaissee) != changement.ticket.is_some() {
            return Err(refus(
                "le ticket d'encaissement est exigé pour ENCAISSEE, et seulement pour cet état",
            ));
        }
        if let Some(t) = &changement.ticket
            && (t.hash.len() != 128
                || !t.hash.bytes().all(|b| b.is_ascii_hexdigit())
                || t.numero.is_empty())
        {
            return Err(refus("référence de ticket invalide"));
        }
        if !uuid_valide(commande_id) {
            return Ok(None);
        }
        let mut tx = self.pool.begin().await?;
        // Le contrôle de la transition et l'ajout de l'état se font sous le même verrou.
        verrouiller(&mut tx, "commande", commande_id).await?;
        let sql = format!(
            "SELECT {COLONNES_COMMANDE} FROM borne.commande c \
             WHERE c.commande_id = $1::uuid AND c.etablissement = $2"
        );
        let Some(courante) = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(commande_id)
            .bind(etablissement)
            .fetch_optional(&mut *tx)
            .await?
            .as_ref()
            .map(commande_depuis)
            .transpose()?
        else {
            return Ok(None);
        };
        let mut lignes: Vec<(EtatCommandeTable, String)> = Vec::new();
        let sur_la_prise = matches!(
            changement.etat,
            EtatCommandeTable::PriseEnCharge | EtatCommandeTable::Recue
        );
        if sur_la_prise && !courante.etat.est_final() {
            let ici = courante.prise_par.as_deref() == Some(acteur);
            let prendre = changement.etat == EtatCommandeTable::PriseEnCharge;
            match &courante.prise_par {
                Some(autre) if !ici => {
                    return Err(refus(format!(
                        "commande n° {} déjà prise par le poste {autre} : l'y encaisser ou l'y \
                         abandonner",
                        courante.numero
                    )));
                }
                // Relance idempotente : déjà prise ici, ou déjà rendue.
                Some(_) if prendre => return Ok(Some(courante)),
                None if !prendre => return Ok(Some(courante)),
                _ => {}
            }
            let auteur = if prendre {
                acteur.to_owned()
            } else {
                format!("{ACTEUR_LIBERATION}{acteur}")
            };
            lignes.push((EtatCommandeTable::PriseEnCharge, auteur));
            if courante.etat > EtatCommandeTable::PriseEnCharge {
                lignes.push((courante.etat, acteur.to_owned()));
            }
        } else if courante.etat == changement.etat {
            if courante.ticket != changement.ticket {
                return Err(refus(format!(
                    "commande déjà encaissée par le ticket {}",
                    courante.ticket.as_ref().map_or("inconnu", |t| &t.numero)
                )));
            }
            // Relance idempotente (renvoi après coupure réseau).
            return Ok(Some(courante));
        } else if courante.etat.transition_permise(changement.etat) {
            lignes.push((changement.etat, acteur.to_owned()));
        } else {
            return Err(refus(format!(
                "transition {} → {} refusée",
                courante.etat.code(),
                changement.etat.code()
            )));
        }
        let ticket = changement
            .ticket
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(donnee)?;
        // Rang suivant calculé dans l'instruction ; la clé primaire (commande_id, rang) refuse un
        // changement concurrent au même rang.
        for (etat, auteur) in lignes {
            let resultat = sqlx::query(
                "INSERT INTO borne.commande_etat (commande_id, rang, etat, horodatage, acteur, \
                 ticket) SELECT $1::uuid, max(rang) + 1, $2, $3::timestamptz, $4, $5::jsonb \
                 FROM borne.commande_etat WHERE commande_id = $1::uuid",
            )
            .bind(commande_id)
            .bind(etat.code())
            .bind(maintenant.en_rfc3339())
            .bind(auteur)
            .bind(&ticket)
            .execute(&mut *tx)
            .await;
            if let Err(sqlx::Error::Database(e)) = &resultat
                && e.is_unique_violation()
            {
                return Err(refus("changement d'état concurrent : relire la commande"));
            }
            resultat?;
        }
        tx.commit().await?;
        self.commande_table(etablissement, commande_id).await
    }

    /// Demande faite depuis la table ; idempotente tant qu'une demande de même nature n'est pas
    /// traitée.
    pub async fn demander_table(
        &self,
        borne: &Borne,
        nature: NatureDemandeTable,
        maintenant: Horodatage,
    ) -> Result<DemandeTableDto, ErreurDepot> {
        if !borne.active() {
            return Err(refus("borne révoquée"));
        }
        let mut tx = self.pool.begin().await?;
        // Deux appuis simultanés : le second attend, puis lit la demande du premier.
        let cle = format!("{}:{}", borne.borne_id, nature.code());
        verrouiller(&mut tx, "demande", &cle).await?;
        let existante = sqlx::query(
            "SELECT d.demande_id, d.etablissement, d.table_code, d.nature, \
             to_char(d.emise_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS emise_le \
             FROM borne.demande d WHERE d.borne_id = $1::uuid AND d.nature = $2 \
               AND NOT EXISTS (SELECT 1 FROM borne.demande_traitee t \
                               WHERE t.demande_id = d.demande_id) \
             ORDER BY d.demande_id LIMIT 1",
        )
        .bind(&borne.borne_id)
        .bind(nature.code())
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(l) = existante {
            return demande_depuis(&l);
        }
        let ligne = sqlx::query(
            "INSERT INTO borne.demande (etablissement, borne_id, table_code, nature, emise_le) \
             VALUES ($1, $2::uuid, $3, $4, $5::timestamptz) \
             RETURNING demande_id, etablissement, table_code, nature, \
             to_char(emise_le AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS emise_le",
        )
        .bind(&borne.etablissement)
        .bind(&borne.borne_id)
        .bind(&borne.table)
        .bind(nature.code())
        .bind(maintenant.en_rfc3339())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        demande_depuis(&ligne)
    }

    /// Inscrit le traitement d'une demande de l'établissement (idempotent) ; `false` si la
    /// demande est inconnue.
    pub async fn traiter_demande_table(
        &self,
        etablissement: &str,
        demande_id: i64,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        let existe = sqlx::query(
            "SELECT 1 AS un FROM borne.demande WHERE demande_id = $1 AND etablissement = $2",
        )
        .bind(demande_id)
        .bind(etablissement)
        .fetch_optional(&self.pool)
        .await?
        .is_some();
        if !existe {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO borne.demande_traitee (demande_id, traitee_le, acteur) \
             VALUES ($1, $2::timestamptz, $3) ON CONFLICT (demande_id) DO NOTHING",
        )
        .bind(demande_id)
        .bind(maintenant.en_rfc3339())
        .bind(acteur)
        .execute(&self.pool)
        .await?;
        Ok(true)
    }
}

fn demande_depuis(ligne: &sqlx::postgres::PgRow) -> Result<DemandeTableDto, ErreurDepot> {
    let nature: String = ligne.try_get("nature")?;
    Ok(DemandeTableDto {
        demande_id: ligne.try_get("demande_id")?,
        etablissement: ligne.try_get("etablissement")?,
        table: ligne.try_get("table_code")?,
        nature: NatureDemandeTable::depuis_code(&nature)
            .ok_or_else(|| donnee(format!("nature de demande inconnue : {nature}")))?,
        emise_le: ligne.try_get("emise_le")?,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn jetons_et_identifiants_bien_formes() {
        let id = uuid_v4().unwrap();
        assert!(uuid_valide(&id), "{id}");
        assert_eq!(id.as_bytes()[14], b'4');
        let jeton = format!(
            "{PREFIXE_JETON}{}_{}",
            en_hex(&aleatoire::<8>().unwrap()),
            en_hex(&aleatoire::<32>().unwrap())
        );
        assert!(decouper_jeton(&jeton).is_some());
        assert!(decouper_jeton("tilo_borne_abc_def").is_none());
        assert!(decouper_jeton(&jeton.replace("tilo_borne_", "tilo_mcp_")).is_none());
        assert!(egal_temps_constant(b"abc", b"abc"));
        assert!(!egal_temps_constant(b"abc", b"abd"));
        assert!(!egal_temps_constant(b"abc", b"ab"));
        assert!(code_valide("T12", 16));
        assert!(!code_valide("t12", 16));
        assert!(!code_valide("", 16));
    }
}
