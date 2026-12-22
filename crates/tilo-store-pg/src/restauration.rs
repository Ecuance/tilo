// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Restauration** (F-RES-01, F-RES-02, F-RES-07 ; migration 0007) : plan de salle versionné,
//! bons de préparation des postes et écrans de cuisine.
//!
//! - **Plan de salle** : référentiel **non fiscal** (zones, tables, couverts, postes de
//!   préparation et routage), versionné en **ajout seul** : chaque modification crée la version
//!   suivante (contiguë), inscrite au JET de la chaîne serveur (`PARAM_MODIFIE`, table
//!   `restauration.plan_salle`, auteur structuré `MCP:<compte>`, TECH-JET-01) dans la même
//!   transaction. Une définition identique à la version courante ne crée rien (idempotence).
//! - **Bons de préparation** : reçus des postes (idempotents par identifiant), affichés par
//!   l'écran de cuisine ; leur état (`PRET`, `SERVI`) est une suite d'événements en ajout seul.
//!   Un bon n'est pas un justificatif (aucun prix).
//! - **Écrans de cuisine** : jeton opaque `tilo_kds_<préfixe>_<secret>` (aléa `aws-lc-rs`) remis
//!   une seule fois, conservé en empreinte SHA-512 (ADR 0001) ; enregistrement et révocation au
//!   JET (`PARAM_MODIFIE`, table `restauration.ecran`).
//!
//! Aucune fonction de modification ni de suppression, par construction.

use sqlx::Row;
use tilo_domain::restauration::{
    BonCuisineDto, BonPreparationDto, EtatBon, LigneBon, NatureBon, PlanSalle, PlanSalleVersionDto,
    code_valide,
};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{en_hex, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::Horodatage;

use crate::borne::{aleatoire, egal_temps_constant, uuid_v4, uuid_valide};
use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee, operateur};

/// Préfixe des jetons d'écran de cuisine.
pub const PREFIXE_JETON_ECRAN: &str = "tilo_kds_";

/// Table citée par le JET `PARAM_MODIFIE` du plan de salle.
const TABLE_PLAN: &str = "restauration.plan_salle";
/// Table citée par le JET `PARAM_MODIFIE` des écrans de cuisine.
const TABLE_ECRAN: &str = "restauration.ecran";
/// Nombre maximal de bons reçus en un envoi.
pub const BONS_MAX_ENVOI: usize = 100;
/// Durée d'affichage d'un bon non servi à l'écran de cuisine.
const FENETRE_CUISINE: &str = "12 hours";

const HORODATAGE_SQL: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'";

fn refus(detail: impl Into<String>) -> ErreurDepot {
    ErreurDepot::Restauration(detail.into())
}

fn etablissement_valide(e: &str) -> bool {
    (1..=16).contains(&e.len())
        && e.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Plan de salle enregistré (résultat de [`DepotPg::definir_plan_salle`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanEnregistre {
    /// Version courante après l'opération.
    pub version: u32,
    /// Empreinte SHA-512 (hex) du contenu.
    pub hash_contenu: String,
    /// Position du JET `PARAM_MODIFIE` ; `None` si le plan était identique (rien n'est créé).
    pub jet_seq: Option<u64>,
}

/// Version du plan de salle, avec sa traçabilité.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanSalleLu {
    /// Version et contenu.
    pub version: PlanSalleVersionDto,
    /// Création (RFC 3339).
    pub cree_le: String,
    /// Auteur (`MCP:<compte>`…).
    pub auteur: String,
    /// Position du JET.
    pub jet_seq: u64,
}

/// Rôle porté par le jeton d'un écran de cuisine (migration 0015).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoleEcran {
    /// Prend, termine et rend les tâches de son écran.
    #[default]
    Preparateur,
    /// En plus : réaffecte, saisit et retire des tâches d'avance.
    Responsable,
}

impl RoleEcran {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            RoleEcran::Preparateur => "PREPARATEUR",
            RoleEcran::Responsable => "RESPONSABLE",
        }
    }

    /// Rôle lu depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        [RoleEcran::Preparateur, RoleEcran::Responsable]
            .into_iter()
            .find(|r| r.code() == code)
    }
}

/// Écran de cuisine à enregistrer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemandeEcran {
    /// Établissement (`[A-Z0-9]`, 16 caractères au plus).
    pub etablissement: String,
    /// Poste de préparation affiché (`None` : tous).
    pub poste_preparation: Option<String>,
    /// Libellé (80 caractères au plus).
    pub libelle: String,
    /// Rôle.
    pub role: RoleEcran,
}

/// Écran de cuisine enregistré (sans secret).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcranCuisine {
    /// Identifiant (UUID).
    pub ecran_id: String,
    /// Établissement.
    pub etablissement: String,
    /// Poste de préparation affiché (`None` : tous).
    pub poste_preparation: Option<String>,
    /// Libellé.
    pub libelle: String,
    /// Rôle.
    pub role: RoleEcran,
    /// Préfixe public du jeton.
    pub jeton_prefixe: String,
    /// Enregistrement (RFC 3339).
    pub enregistre_le: String,
    /// Auteur.
    pub auteur: String,
    /// Révocation (instant RFC 3339 et motif).
    pub revocation: Option<(String, String)>,
}

impl EcranCuisine {
    /// Écran utilisable.
    #[must_use]
    pub fn actif(&self) -> bool {
        self.revocation.is_none()
    }
}

/// Écran enregistré et son jeton, remis une seule fois.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcranEnregistre {
    /// Écran.
    pub ecran: EcranCuisine,
    /// Jeton (`tilo_kds_…`) : seule son empreinte est conservée.
    pub jeton: String,
    /// Position du JET.
    pub jet_seq: u64,
}

fn decouper_jeton_ecran(jeton: &str) -> Option<(&str, &str)> {
    let (prefixe, secret) = jeton.strip_prefix(PREFIXE_JETON_ECRAN)?.split_once('_')?;
    let ok = prefixe.len() == 16
        && secret.len() == 64
        && prefixe
            .bytes()
            .chain(secret.bytes())
            .all(|b| b.is_ascii_hexdigit());
    ok.then_some((prefixe, secret))
}

fn colonnes_ecran() -> String {
    format!(
        "e.ecran_id::text AS ecran_id, e.etablissement, e.poste_preparation, e.libelle, \
         e.role, e.jeton_prefixe, to_char(e.enregistre_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS enregistre_le, \
         e.auteur, to_char(r.revoque_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS revoque_le, r.motif"
    )
}

fn ecran_depuis(l: &sqlx::postgres::PgRow) -> Result<EcranCuisine, ErreurDepot> {
    let revoque: Option<String> = l.try_get("revoque_le")?;
    let motif: Option<String> = l.try_get("motif")?;
    let role: String = l.try_get("role")?;
    Ok(EcranCuisine {
        ecran_id: l.try_get("ecran_id")?,
        etablissement: l.try_get("etablissement")?,
        poste_preparation: l.try_get("poste_preparation")?,
        libelle: l.try_get("libelle")?,
        role: RoleEcran::depuis_code(&role)
            .ok_or_else(|| donnee(format!("rôle d'écran {role}")))?,
        jeton_prefixe: l.try_get("jeton_prefixe")?,
        enregistre_le: l.try_get("enregistre_le")?,
        auteur: l.try_get("auteur")?,
        revocation: revoque.map(|r| (r, motif.unwrap_or_default())),
    })
}

fn bon_depuis(l: &sqlx::postgres::PgRow) -> Result<BonCuisineDto, ErreurDepot> {
    let nature: String = l.try_get("nature")?;
    let etat: Option<String> = l.try_get("etat")?;
    let lignes: serde_json::Value = l.try_get("lignes")?;
    let rang: i32 = l.try_get("rang")?;
    let couverts: Option<i16> = l.try_get("couverts")?;
    Ok(BonCuisineDto {
        bon_id: l.try_get("bon_id")?,
        origine: "POSTE".to_owned(),
        source: l.try_get("source_id")?,
        table: l.try_get("table_code")?,
        couverts: couverts.and_then(|c| u16::try_from(c).ok()),
        poste_preparation: l.try_get("poste_preparation")?,
        libelle_poste: l.try_get("libelle_poste")?,
        nature: NatureBon::depuis_code(&nature)
            .ok_or_else(|| donnee(format!("nature de bon {nature}")))?,
        rang: u32::try_from(rang).map_err(|_| donnee("rang de bon négatif"))?,
        lignes: serde_json::from_value::<Vec<LigneBon>>(lignes)
            .map_err(|e| donnee(format!("lignes de bon : {e}")))?,
        emis_le: l.try_get("emis_le")?,
        etat: match etat.as_deref() {
            None => EtatBon::Recu,
            Some(e) => EtatBon::depuis_code(e).ok_or_else(|| donnee(format!("état de bon {e}")))?,
        },
    })
}

fn verifier_bon(b: &BonPreparationDto) -> Result<(), ErreurDepot> {
    if b.bon_id.is_empty() || b.bon_id.len() > 200 {
        return Err(refus("identifiant de bon de 1 à 200 caractères"));
    }
    if !code_valide(&b.poste_preparation) {
        return Err(refus(format!(
            "poste de préparation {} invalide",
            b.poste_preparation
        )));
    }
    if b.rang == 0 || b.lignes.is_empty() || b.lignes.len() > 200 {
        return Err(refus("bon sans ligne ou de rang nul"));
    }
    if b.lignes.iter().any(|l| l.quantite_milli <= 0) {
        return Err(refus("quantité de bon nulle ou négative"));
    }
    Horodatage::depuis_rfc3339(&b.emis_le).map_err(|e| refus(format!("émission : {e}")))?;
    Ok(())
}

impl DepotPg {
    /// Plan de salle courant d'un établissement.
    pub async fn plan_salle(
        &self,
        etablissement: &str,
    ) -> Result<Option<PlanSalleLu>, ErreurDepot> {
        let sql = format!(
            "SELECT version, contenu, hash_contenu, auteur, jet_seq, \
             to_char(cree_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS cree_le \
             FROM restauration.plan_salle WHERE etablissement = $1 \
             ORDER BY version DESC LIMIT 1"
        );
        let Some(l) = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .fetch_optional(&self.pool)
            .await?
        else {
            return Ok(None);
        };
        let version: i32 = l.try_get("version")?;
        let contenu: serde_json::Value = l.try_get("contenu")?;
        let jet_seq: i64 = l.try_get("jet_seq")?;
        Ok(Some(PlanSalleLu {
            version: PlanSalleVersionDto {
                version: u32::try_from(version).map_err(|_| donnee("version de plan"))?,
                hash_contenu: l.try_get("hash_contenu")?,
                plan: serde_json::from_value(contenu)
                    .map_err(|e| donnee(format!("plan de salle stocké : {e}")))?,
            },
            cree_le: l.try_get("cree_le")?,
            auteur: l.try_get("auteur")?,
            jet_seq: crate::vers_u64(jet_seq)?,
        }))
    }

    /// Définit le plan de salle (nouvelle version contiguë, JET `PARAM_MODIFIE` dans la même
    /// transaction). Un plan identique à la version courante ne crée rien.
    pub async fn definir_plan_salle(
        &self,
        serveur: &ChaineServeur,
        etablissement: &str,
        plan: &PlanSalle,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<PlanEnregistre, ErreurDepot> {
        if !etablissement_valide(etablissement) {
            return Err(refus(
                "établissement invalide ([A-Z0-9], 16 caractères au plus)",
            ));
        }
        plan.valider().map_err(|e| refus(e.to_string()))?;
        let contenu = serde_json::to_value(plan).map_err(|e| donnee(e.to_string()))?;
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let courant = self.plan_salle(etablissement).await?;
        if let Some(c) = &courant
            && c.version.hash_contenu == hash_contenu
        {
            return Ok(PlanEnregistre {
                version: c.version.version,
                hash_contenu,
                jet_seq: None,
            });
        }
        let version = courant
            .as_ref()
            .map_or(1, |c| c.version.version.saturating_add(1));
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_PLAN)),
                ("id", ValeurCanonique::chaine(etablissement)),
                ("version", ValeurCanonique::Entier(i64::from(version))),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        (
                            "operation",
                            ValeurCanonique::chaine(if version == 1 {
                                "CREATION"
                            } else {
                                "MODIFICATION"
                            }),
                        ),
                        (
                            "zones",
                            ValeurCanonique::Entier(crate::vers_i64(plan.zones.len() as u64)?),
                        ),
                        (
                            "tables",
                            ValeurCanonique::Entier(crate::vers_i64(plan.tables.len() as u64)?),
                        ),
                        (
                            "postes_preparation",
                            ValeurCanonique::Entier(crate::vers_i64(
                                plan.postes_preparation.len() as u64,
                            )?),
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
        let jet_seq = enr.en_tete.seq.get();
        // Clé primaire (établissement, version) : deux définitions concurrentes ne peuvent pas
        // prendre la même version (la seconde échoue et sa transaction, JET compris, est annulée).
        sqlx::query(
            "INSERT INTO restauration.plan_salle (etablissement, version, contenu, hash_contenu, \
             cree_le, auteur, jet_seq) VALUES ($1, $2, $3, $4, $5::timestamptz, $6, $7)",
        )
        .bind(etablissement)
        .bind(i32::try_from(version).map_err(|_| donnee("version de plan"))?)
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
            "plan de salle enregistré (JET PARAM_MODIFIE)"
        );
        Ok(PlanEnregistre {
            version,
            hash_contenu,
            jet_seq: Some(jet_seq),
        })
    }

    /// Enregistre les bons de préparation d'un poste (idempotent : un bon déjà reçu est ignoré) ;
    /// rend le nombre de bons nouveaux.
    pub async fn enregistrer_bons_preparation(
        &self,
        etablissement: &str,
        source_id: &str,
        bons: &[BonPreparationDto],
        maintenant: Horodatage,
    ) -> Result<usize, ErreurDepot> {
        if bons.len() > BONS_MAX_ENVOI {
            return Err(refus(format!("{BONS_MAX_ENVOI} bons au plus par envoi")));
        }
        for b in bons {
            verifier_bon(b)?;
        }
        let mut tx = self.pool.begin().await?;
        let mut nouveaux = 0_usize;
        for b in bons {
            let lignes = serde_json::to_value(&b.lignes).map_err(|e| donnee(e.to_string()))?;
            let r = sqlx::query(
                "INSERT INTO restauration.bon_preparation (bon_id, etablissement, source_id, \
                 commande, table_code, couverts, poste_preparation, libelle_poste, nature, rang, \
                 lignes, serveur, emis_le, recu_le) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, \
                 $10, $11, $12, $13::timestamptz, $14::timestamptz) ON CONFLICT (bon_id) DO NOTHING",
            )
            .bind(&b.bon_id)
            .bind(etablissement)
            .bind(source_id)
            .bind(&b.commande)
            .bind(&b.table)
            .bind(b.couverts.map(i16::try_from).transpose().map_err(|_| refus("couverts"))?)
            .bind(&b.poste_preparation)
            .bind(&b.libelle_poste)
            .bind(b.nature.code())
            .bind(i32::try_from(b.rang).map_err(|_| refus("rang de bon"))?)
            .bind(&lignes)
            .bind(&b.serveur)
            .bind(&b.emis_le)
            .bind(maintenant.en_rfc3339())
            .execute(&mut *tx)
            .await?;
            nouveaux = nouveaux.saturating_add(usize::try_from(r.rows_affected()).unwrap_or(0));
        }
        tx.commit().await?;
        Ok(nouveaux)
    }

    /// Bons des postes à afficher en cuisine (non servis, émis depuis moins de 12 heures), par
    /// ancienneté ; `poste` : un seul poste de préparation.
    pub async fn bons_cuisine(
        &self,
        etablissement: &str,
        poste: Option<&str>,
    ) -> Result<Vec<BonCuisineDto>, ErreurDepot> {
        let sql = format!(
            "SELECT b.bon_id, b.source_id, b.table_code, b.couverts, b.poste_preparation, \
             b.libelle_poste, b.nature, b.rang, b.lignes, \
             to_char(b.emis_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS emis_le, \
             (SELECT e.etat FROM restauration.bon_etat e WHERE e.bon_id = b.bon_id \
              ORDER BY e.rang DESC LIMIT 1) AS etat \
             FROM restauration.bon_preparation b \
             WHERE b.etablissement = $1 AND ($2::text IS NULL OR b.poste_preparation = $2) \
               AND b.emis_le > now() - interval '{FENETRE_CUISINE}' \
             ORDER BY b.emis_le, b.bon_id"
        );
        let bons = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(poste)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(bon_depuis)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(bons
            .into_iter()
            .filter(|b| b.etat != EtatBon::Servi)
            .collect())
    }

    /// Tous les bons d'une commande (contrôle, simulateur), par rang puis poste.
    pub async fn bons_de_commande(
        &self,
        etablissement: &str,
        commande: &str,
    ) -> Result<Vec<BonCuisineDto>, ErreurDepot> {
        let sql = format!(
            "SELECT b.bon_id, b.source_id, b.table_code, b.couverts, b.poste_preparation, \
             b.libelle_poste, b.nature, b.rang, b.lignes, \
             to_char(b.emis_le AT TIME ZONE 'UTC', {HORODATAGE_SQL}) AS emis_le, \
             (SELECT e.etat FROM restauration.bon_etat e WHERE e.bon_id = b.bon_id \
              ORDER BY e.rang DESC LIMIT 1) AS etat \
             FROM restauration.bon_preparation b \
             WHERE b.etablissement = $1 AND b.commande = $2 ORDER BY b.rang, b.poste_preparation"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .bind(commande)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(bon_depuis)
            .collect()
    }

    /// Ajoute un état (`PRET`, `SERVI`) à un bon de l'établissement, en avant seulement.
    /// `false` : bon inconnu dans cet établissement.
    pub async fn marquer_bon(
        &self,
        etablissement: &str,
        bon_id: &str,
        etat: EtatBon,
        acteur: &str,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        if etat == EtatBon::Recu {
            return Err(refus("état PRET ou SERVI attendu"));
        }
        let mut tx = self.pool.begin().await?;
        // Verrou consultatif : `SELECT … FOR UPDATE` exigerait le droit UPDATE, que le rôle
        // applicatif n'a pas (I-INA-02).
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("restauration.bon:{bon_id}"))
            .execute(&mut *tx)
            .await?;
        let existe = sqlx::query(
            "SELECT 1 FROM restauration.bon_preparation WHERE bon_id = $1 AND etablissement = $2",
        )
        .bind(bon_id)
        .bind(etablissement)
        .fetch_optional(&mut *tx)
        .await?;
        if existe.is_none() {
            return Ok(false);
        }
        let dernier = sqlx::query(
            "SELECT rang, etat FROM restauration.bon_etat WHERE bon_id = $1 \
             ORDER BY rang DESC LIMIT 1",
        )
        .bind(bon_id)
        .fetch_optional(&mut *tx)
        .await?;
        let (rang, courant) = match dernier {
            None => (0_i32, EtatBon::Recu),
            Some(l) => {
                let e: String = l.try_get("etat")?;
                (
                    l.try_get("rang")?,
                    EtatBon::depuis_code(&e).ok_or_else(|| donnee(format!("état {e}")))?,
                )
            }
        };
        if etat <= courant {
            return Err(refus(format!(
                "bon déjà {} : transition vers {} refusée",
                courant.code(),
                etat.code()
            )));
        }
        sqlx::query(
            "INSERT INTO restauration.bon_etat (bon_id, rang, etat, horodatage, acteur) \
             VALUES ($1, $2, $3, $4::timestamptz, $5)",
        )
        .bind(bon_id)
        .bind(rang.saturating_add(1))
        .bind(etat.code())
        .bind(maintenant.en_rfc3339())
        .bind(acteur)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Enregistre un écran de cuisine : jeton remis une seule fois, JET `PARAM_MODIFIE`.
    pub async fn enregistrer_ecran_cuisine(
        &self,
        serveur: &ChaineServeur,
        demande: &DemandeEcran,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<EcranEnregistre, ErreurDepot> {
        let etablissement = demande.etablissement.as_str();
        let poste_preparation = demande.poste_preparation.as_deref();
        let role = demande.role.code();
        if !etablissement_valide(etablissement) {
            return Err(refus(
                "établissement invalide ([A-Z0-9], 16 caractères au plus)",
            ));
        }
        if let Some(p) = poste_preparation
            && !code_valide(p)
        {
            return Err(refus(
                "poste de préparation invalide ([A-Z0-9_-], 16 au plus)",
            ));
        }
        let libelle = demande.libelle.trim();
        if libelle.is_empty() || libelle.chars().count() > 80 {
            return Err(refus("libellé obligatoire, 80 caractères au plus"));
        }
        let ecran_id = uuid_v4()?;
        let prefixe = en_hex(&aleatoire::<8>()?);
        let jeton = format!(
            "{PREFIXE_JETON_ECRAN}{prefixe}_{}",
            en_hex(&aleatoire::<32>()?)
        );
        let empreinte_jeton = sha512(jeton.as_bytes());
        let contenu = serde_json::json!({
            "ecran_id": ecran_id,
            "etablissement": etablissement,
            "poste_preparation": poste_preparation,
            "libelle": libelle,
            "role": role,
            "jeton_prefixe": prefixe,
            "jeton_sha512": empreinte_jeton.en_hex(),
        });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_ECRAN)),
                ("id", ValeurCanonique::chaine(&ecran_id)),
                ("version", ValeurCanonique::Entier(1)),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine("CREATION")),
                        ("etablissement", ValeurCanonique::chaine(etablissement)),
                        (
                            "poste_preparation",
                            ValeurCanonique::chaine(poste_preparation.unwrap_or("TOUS")),
                        ),
                        ("libelle", ValeurCanonique::chaine(libelle)),
                        ("role", ValeurCanonique::chaine(role)),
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
            "INSERT INTO restauration.ecran (ecran_id, etablissement, poste_preparation, libelle, \
             jeton_prefixe, jeton_empreinte, enregistre_le, auteur, jet_seq, role) \
             VALUES ($1::uuid, $2, $3, $4, $5, $6, $7::timestamptz, $8, $9, $10)",
        )
        .bind(&ecran_id)
        .bind(etablissement)
        .bind(poste_preparation)
        .bind(libelle)
        .bind(&prefixe)
        .bind(empreinte_jeton.octets().as_slice())
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(jet_seq)?)
        .bind(role)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let ecran = self
            .ecran_cuisine(&ecran_id)
            .await?
            .ok_or_else(|| donnee("écran enregistré introuvable"))?;
        Ok(EcranEnregistre {
            ecran,
            jeton,
            jet_seq,
        })
    }

    /// Écran de cuisine par identifiant.
    pub async fn ecran_cuisine(&self, ecran_id: &str) -> Result<Option<EcranCuisine>, ErreurDepot> {
        if !uuid_valide(ecran_id) {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {} FROM restauration.ecran e \
             LEFT JOIN restauration.ecran_revocation r ON r.ecran_id = e.ecran_id \
             WHERE e.ecran_id = $1::uuid",
            colonnes_ecran()
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(ecran_id)
            .fetch_optional(&self.pool)
            .await?
            .as_ref()
            .map(ecran_depuis)
            .transpose()
    }

    /// Écrans de cuisine (actifs et révoqués) ; `None` : tous les établissements.
    pub async fn ecrans_cuisine(
        &self,
        etablissement: Option<&str>,
    ) -> Result<Vec<EcranCuisine>, ErreurDepot> {
        let sql = format!(
            "SELECT {} FROM restauration.ecran e \
             LEFT JOIN restauration.ecran_revocation r ON r.ecran_id = e.ecran_id \
             WHERE ($1::text IS NULL OR e.etablissement = $1) ORDER BY e.enregistre_le",
            colonnes_ecran()
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(etablissement)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(ecran_depuis)
            .collect()
    }

    /// Écran **actif** authentifié par son jeton ; `None` sinon (aucune distinction rendue).
    pub async fn authentifier_ecran_cuisine(
        &self,
        jeton: &str,
    ) -> Result<Option<EcranCuisine>, ErreurDepot> {
        let Some((prefixe, _)) = decouper_jeton_ecran(jeton) else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT {}, e.jeton_empreinte FROM restauration.ecran e \
             LEFT JOIN restauration.ecran_revocation r ON r.ecran_id = e.ecran_id \
             WHERE e.jeton_prefixe = $1",
            colonnes_ecran()
        );
        let Some(l) = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(prefixe)
            .fetch_optional(&self.pool)
            .await?
        else {
            return Ok(None);
        };
        let attendue: Vec<u8> = l.try_get("jeton_empreinte")?;
        if !egal_temps_constant(&attendue, sha512(jeton.as_bytes()).octets()) {
            return Ok(None);
        }
        let e = ecran_depuis(&l)?;
        Ok(e.actif().then_some(e))
    }

    /// Révoque un écran de cuisine (définitif), JET `PARAM_MODIFIE`.
    pub async fn revoquer_ecran_cuisine(
        &self,
        serveur: &ChaineServeur,
        ecran_id: &str,
        motif: &str,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<EcranCuisine, ErreurDepot> {
        let motif = motif.trim();
        if motif.is_empty() || motif.chars().count() > 200 {
            return Err(refus("motif obligatoire, 200 caractères au plus"));
        }
        let ecran = self
            .ecran_cuisine(ecran_id)
            .await?
            .ok_or_else(|| refus(format!("écran {ecran_id} inconnu")))?;
        if !ecran.actif() {
            return Err(refus(format!("écran {ecran_id} déjà révoqué")));
        }
        let contenu = serde_json::json!({ "ecran_id": ecran_id, "revoque": true, "motif": motif });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_ECRAN)),
                ("id", ValeurCanonique::chaine(ecran_id)),
                ("version", ValeurCanonique::Entier(2)),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine("REVOCATION")),
                        ("motif", ValeurCanonique::chaine(motif)),
                        (
                            "jeton_prefixe",
                            ValeurCanonique::chaine(&ecran.jeton_prefixe),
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
        sqlx::query(
            "INSERT INTO restauration.ecran_revocation (ecran_id, revoque_le, motif, auteur, \
             jet_seq) VALUES ($1::uuid, $2::timestamptz, $3, $4, $5)",
        )
        .bind(ecran_id)
        .bind(maintenant.en_rfc3339())
        .bind(motif)
        .bind(auteur.libelle())
        .bind(crate::vers_i64(enr.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.ecran_cuisine(ecran_id)
            .await?
            .ok_or_else(|| donnee("écran révoqué introuvable"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton_d_ecran_bien_forme_seulement() {
        let j = format!("{PREFIXE_JETON_ECRAN}{}_{}", "a".repeat(16), "b".repeat(64));
        assert!(decouper_jeton_ecran(&j).is_some());
        assert!(decouper_jeton_ecran("tilo_borne_aaaa_bbbb").is_none());
        assert!(decouper_jeton_ecran(&j.replace('b', "z")).is_none());
    }
}
