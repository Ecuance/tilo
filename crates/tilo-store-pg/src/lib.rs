// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-store-pg — registre fiscal du serveur (PostgreSQL)
//!
//! Stockage **en ajout seul** du serveur Tilo (MS § 3.6, § 7.2 ; ADR 0002) :
//! - migrations embarquées (`migrations/`) : schéma `fiscal`, triggers d'ajout seul
//!   (LEG-INALT-01), registres monotones de tête et contrôle de contiguïté (INV-INALT-02/03) ;
//! - enrôlement d'une source (genèse calculée par `tilo-fiscal`, clés publiques) ;
//! - ingestion d'un lot : verrou de ligne de la tête (`SELECT … FOR UPDATE`), idempotence,
//!   refus des trous, détection des forks, **vérification complète par `tilo-fiscal`** (hash,
//!   chaînage, compteurs, politique, double signature vérifiée par deux implémentations), puis
//!   insertion. La base revérifie la contiguïté et la présence des deux signatures (défense en
//!   profondeur) : la preuve reste cryptographique (CLAUDE.md règle 2).
//!
//! - chaîne du serveur ([`ChaineServeur`], `SRV-<etab>`) : à l'acceptation d'un lot, accusé
//!   `ACCUSE_RECEPTION` doublement signé (MS § 7.2 étapes 5-6), dans la même transaction ; au
//!   refus, événements JET `TROU_DETECTE`, `FORK_DETECTE` + `SOURCE_BLOQUEE` (blocage de la
//!   source, migration 0002) ou `ANOMALIE_INTEGRITE` (MS § 7.3, catalogue INA § 6.4.8-9).
//!
//! Aucune fonction de modification ni de suppression n'existe, par construction (le blocage d'une
//! source passe par `fiscal.bloquer_source`, qui inscrit le blocage par ajout).

pub mod administration;
pub mod administration_web;
pub mod archivage;
pub mod borne;
pub mod catalogue;
pub mod consultation;
mod controle;
pub mod demarrage;
pub mod export;
pub mod facturation;
pub mod organisation;
pub mod planning;
pub mod preparation;
pub mod restauration;
pub mod retrait_web;
pub mod source_serveur;
pub mod suivi_web;
mod trousseau;
pub mod vente_en_ligne;

use std::collections::BTreeMap;

use controle::{
    RefusContenu, Suite, controler_contenu, dernier_jet, empreinte_piece, refus_de_chaine,
};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Postgres, Row, Transaction};
use tilo_fiscal::accuse::{AccuseReception, TYPE_ACCUSE};
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::chronologie::verifier_chronologie;
use tilo_fiscal::chaine::{
    ContexteVerification, EnTete, EnregistrementScelle, EtatChaine, ParametresGenese, genese,
    hash_enregistrement, verifier_chaine,
};
use tilo_fiscal::hachage::{AlgoHachage, Empreinte512};
use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle, sceller_evenement};
use tilo_fiscal::numerotation::{NatureSource, NumDoc, PolitiqueId, Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::{
    AlgId, KeyId, RoleSignature, Signataire, SignataireEcdsaP384, SignataireMlDsa87,
    SignatureEnregistrement, Verificateur, VerificateurCroise, verificateurs_croises,
};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::{CleVerification, Trousseau};

/// Migrations embarquées (DDL du registre).
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Types d'enregistrement de classe `TRACE` (jamais purgés, MS § 3.6).
const TYPES_TRACE: [&str; 10] = [
    "JET",
    TYPE_ACCUSE,
    "CLOTURE",
    "LOT_INGESTION",
    "ANCRAGE",
    "ARCHIVE",
    "EXPORT",
    "POLITIQUE",
    "EREPORTING_LOT",
    "EINV_TRANSMISSION",
];

/// Erreurs techniques du dépôt (les refus fiscaux sont des [`ResultatLot`]).
#[derive(Debug, thiserror::Error)]
pub enum ErreurDepot {
    /// Erreur PostgreSQL ou de connexion.
    #[error("base de données : {0}")]
    Sql(#[source] sqlx::Error),
    /// Verrou tenu par une autre transaction au-delà de [`DELAI_VERROU`] : rien n'est écrit,
    /// l'opération peut être recommencée telle quelle (ADR 0002).
    #[error("registre occupé par une autre écriture : réessayer")]
    VerrouOccupe,
    /// L'objet a changé depuis la version que l'auteur avait sous les yeux : rien n'est écrit.
    #[error(
        "{objet} modifié entre-temps : version {courante} en vigueur, version {attendue} attendue"
    )]
    VersionPerimee {
        /// Objet (table et identifiant).
        objet: String,
        /// Version affichée à la saisie (0 : objet absent).
        attendue: u32,
        /// Version courante (0 : objet absent).
        courante: u32,
    },
    /// Période d'agrégation vide ou de plus de [`consultation::JOURS_AGREGES_MAX`] jours.
    #[error("période de {0} jour(s) refusée : 1 à 366 jours")]
    PeriodeRefusee(i32),
    /// Proposition de paramètres fiscaux déjà acceptée ou refusée : rien n'est écrit.
    #[error("proposition {reference} déjà décidée ({decision})")]
    PropositionDecidee {
        /// Référence de la proposition.
        reference: String,
        /// Décision inscrite (`VALIDEE` ou `REFUSEE`).
        decision: String,
    },
    /// Échec de migration.
    #[error("migration : {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// Donnée stockée illisible (intégrité à vérifier : JET `ANOMALIE_INTEGRITE`).
    #[error("donnée stockée incohérente : {0}")]
    Donnee(String),
    /// Demande d'enrôlement invalide.
    #[error("enrôlement refusé : {0}")]
    Enrolement(String),
    /// Scellement d'un enregistrement de la chaîne serveur impossible (accusé, JET).
    #[error("scellement serveur : {0}")]
    Scellement(String),
    /// Catalogue : import ou publication refusé (réécriture, jeu incohérent, validation).
    #[error("référentiel : {0}")]
    Referentiel(String),
    /// Export de contrôle impossible (fichier existant, disque, chaîne purgée).
    #[error("export de contrôle : {0}")]
    Export(String),
    /// Archivage refusé (précondition, intervalle incomplet, rang d'archive, AR § 11.2).
    #[error("archivage : {0}")]
    Archive(String),
    /// Borne de table ou commande à table refusée (saisie, transition, borne révoquée).
    #[error("borne de table : {0}")]
    Borne(String),
    /// Restauration refusée (plan de salle incohérent, bon de préparation, écran de cuisine).
    #[error("restauration : {0}")]
    Restauration(String),
    /// Planning de préparation : saisie refusée (temps, capacité, préparateur, tâche d'avance).
    #[error("planning : {0}")]
    Preparation(String),
    /// Changement d'état refusé : la tâche a déjà été prise, terminée ou annulée, ou n'a pas été
    /// prise (F-RES-07).
    #[error("tâche {tache} à l'état {} : passage à {} refusé", .courant.code(), .demande.code())]
    TacheIndisponible {
        /// Identifiant de la tâche ([`preparation::RefTache::code`]).
        tache: String,
        /// État actuel.
        courant: tilo_preparation::EtatTache,
        /// État demandé.
        demande: tilo_preparation::EtatTache,
        /// Prénom ou code du préparateur affecté.
        preparateur: Option<String>,
    },
    /// Facture, avoir ou e-reporting refusé (ticket indisponible, client invalide, écart de
    /// rapprochement, F-DOC-01, TECH-EINV-04).
    #[error("facturation : {0}")]
    Facturation(String),
    /// Vente en ligne refusée (site, créneau, commande, transition d'état, F-WEB-01 à 04).
    #[error("vente en ligne : {0}")]
    VenteEnLigne(String),
}

/// Attente maximale d'un verrou, posée sur chaque connexion du dépôt (valeur PostgreSQL) : une
/// transaction bloquée ne doit pas épuiser le pool (ADR 0002). Les migrations en sont exemptées.
pub const DELAI_VERROU: &str = "5s";

/// SQLSTATE `lock_not_available` : [`DELAI_VERROU`] dépassé.
const VERROU_INDISPONIBLE: &str = "55P03";

impl From<sqlx::Error> for ErreurDepot {
    fn from(e: sqlx::Error) -> Self {
        let occupe = e
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::code)
            .is_some_and(|c| c == VERROU_INDISPONIBLE);
        if occupe {
            ErreurDepot::VerrouOccupe
        } else {
            ErreurDepot::Sql(e)
        }
    }
}

/// Refuse une écriture fondée sur une version qui n'est plus la courante. À appeler sous le verrou
/// qui sérialise les versions de l'objet ; `None` : aucune version attendue.
fn exiger_version(
    objet: impl FnOnce() -> String,
    attendue: Option<u32>,
    courante: u32,
) -> Result<(), ErreurDepot> {
    match attendue {
        Some(attendue) if attendue != courante => Err(ErreurDepot::VersionPerimee {
            objet: objet(),
            attendue,
            courante,
        }),
        _ => Ok(()),
    }
}

fn scellement(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Scellement(detail.to_string())
}

fn donnee(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Donnee(detail.to_string())
}

fn vers_i64(valeur: u64) -> Result<i64, ErreurDepot> {
    i64::try_from(valeur).map_err(|_| donnee("compteur hors de la plage BIGINT"))
}

fn vers_u64(valeur: i64) -> Result<u64, ErreurDepot> {
    u64::try_from(valeur).map_err(|_| donnee("compteur négatif en base"))
}

fn empreinte(octets: &[u8]) -> Result<Empreinte512, ErreurDepot> {
    Empreinte512::depuis_tranche(octets).map_err(donnee)
}

/// Opérateur JET d'une action d'administration : identifiant du compte, libellé `MCP:<compte>`
/// ou identifiant (D-STO-09 a).
fn operateur(auteur: &tilo_fiscal::auteur::AuteurAction) -> tilo_fiscal::jet::RefOperateur {
    tilo_fiscal::jet::RefOperateur {
        id: auteur.compte.clone(),
        nom_affiche: auteur.libelle(),
    }
}

async fn regler_delai_verrou(c: &mut sqlx::PgConnection, delai: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT set_config('lock_timeout', $1, false)")
        .bind(delai)
        .execute(c)
        .await?;
    Ok(())
}

/// Tête d'une chaîne telle que connue du serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tete {
    /// Source.
    pub source_id: SourceId,
    /// Dernière position acceptée (0 : chaîne vide).
    pub dernier_seq: u64,
    /// Hash de cette position (genèse si vide).
    pub dernier_hash: Empreinte512,
    /// Source bloquée.
    pub bloquee: bool,
}

/// Demande d'enrôlement d'une source. PROVISOIRE : sans PKI X.509 (D-STO-02, lot 2), les clés
/// publiques sont fournies directement par l'opérateur d'enrôlement.
#[derive(Clone, Debug)]
pub struct Enrolement {
    /// SIREN de l'assujetti.
    pub siren: Siren,
    /// Source à créer.
    pub source_id: SourceId,
    /// Libellé (ex. « Caisse 3 »).
    pub libelle: String,
    /// Clé ML-DSA-87 d'enrôlement (SPKI DER).
    pub spki_pq: Vec<u8>,
    /// Clé ECDSA P-384 d'enrôlement (SPKI DER).
    pub spki_cl: Vec<u8>,
    /// Source remplacée et sa dernière tête, pour une source successeur (MS § 5.5, § 7.5).
    pub source_precedente: Option<(SourceId, Empreinte512)>,
}

/// Issue fiscale de l'ingestion d'un lot (MS § 7.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultatLot {
    /// Lot ajouté (ou déjà présent à l'identique si `idempotent`).
    Accepte {
        /// Premier `seq` acquitté.
        de_seq: u64,
        /// Dernier `seq` acquitté.
        a_seq: u64,
        /// Hash de `a_seq`.
        tete_hash: Empreinte512,
        /// Aucun ajout : tout était déjà présent.
        idempotent: bool,
    },
    /// Trou : le serveur ne comble jamais un trou ; le poste renvoie à partir de `attendu`.
    Trou {
        /// Prochain `seq` attendu.
        attendu: u64,
    },
    /// Deux contenus pour un même `seq` : lot mis en quarantaine (MS § 7.3).
    Fork {
        /// Premier `seq` divergent.
        seq: u64,
    },
    /// Enregistrement invalide (hash, chaînage, signature, invariant) : lot mis en quarantaine.
    Invalide {
        /// `seq` en cause, s'il est connu.
        seq: Option<u64>,
        /// Description.
        motif: String,
        /// Invariant ou exigence (ex. `INV-INALT-01`).
        invariant: &'static str,
    },
    /// Type, code JET, politique ou moteur inconnu de cette version du serveur, dans un
    /// enregistrement bien signé (poste mis à jour avant le serveur) : lot refusé et conservé en
    /// quarantaine, sans être qualifié d'altération ni bloquer la source.
    NonPrisEnCharge {
        /// `seq` en cause.
        seq: Option<u64>,
        /// Description.
        motif: String,
    },
    /// Source bloquée, ou remplacée par une source successeur : intervention humaine.
    SourceBloquee,
    /// Source non enrôlée.
    SourceInconnue,
}

/// Chaîne fiscale du serveur (`SRV-<etab>` ou `SRV-A`) : identité, clés de signature et version.
/// Elle porte les accusés de réception et le JET serveur (en ajout seul, comme toute chaîne).
///
/// PROVISOIRE : clés en mémoire (chargées depuis des fichiers PKCS#8 par le binaire) ; la
/// conception prévoit un HSM (MS § 5.2, § 7.2 étape 5).
pub struct ChaineServeur {
    source_id: SourceId,
    libelle: String,
    siren: Siren,
    pq: SignataireMlDsa87,
    cl: SignataireEcdsaP384,
    politique: PolitiqueVerification,
    version: VersionLogicielle,
}

impl core::fmt::Debug for ChaineServeur {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ChaineServeur")
            .field("source_id", &self.source_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl ChaineServeur {
    /// Construit la chaîne serveur ; refuse une source qui n'est pas de nature serveur.
    pub fn nouvelle(
        source_id: SourceId,
        libelle: &str,
        siren: Siren,
        pq: SignataireMlDsa87,
        cl: SignataireEcdsaP384,
        version: VersionLogicielle,
    ) -> Result<Self, ErreurDepot> {
        if !matches!(
            source_id.nature(),
            NatureSource::ServeurEtablissement | NatureSource::ServeurAssujetti
        ) {
            return Err(ErreurDepot::Enrolement(format!(
                "{source_id} n'est pas une source serveur (SRV-<etab> ou SRV-A)"
            )));
        }
        Ok(ChaineServeur {
            source_id,
            libelle: canon::normaliser_texte(libelle),
            siren,
            pq,
            cl,
            politique: PolitiqueVerification::pol_fr_2027_1(),
            version,
        })
    }

    /// Version logicielle de la chaîne serveur (semver + hash de build, CLAUDE.md règle 10).
    #[must_use]
    pub const fn version(&self) -> &VersionLogicielle {
        &self.version
    }

    /// Source serveur.
    #[must_use]
    pub const fn source_id(&self) -> &SourceId {
        &self.source_id
    }

    /// Clés publiques du serveur, restreintes à sa source : trousseau de confiance à installer
    /// sur les postes pour vérifier les accusés.
    pub fn trousseau(&self) -> Result<Trousseau, ErreurDepot> {
        let mut trousseau = Trousseau::new();
        for signataire in self.signataires() {
            trousseau
                .ajouter(CleVerification::depuis_signataire(
                    signataire,
                    Some(self.source_id.clone()),
                ))
                .map_err(donnee)?;
        }
        Ok(trousseau)
    }

    /// Clés publiques du serveur (SPKI DER, ML-DSA-87 puis ECDSA P-384), à installer sur les
    /// postes pour vérifier les accusés et le référentiel (MS § 7.1).
    #[must_use]
    pub fn spki_publics(&self) -> (Vec<u8>, Vec<u8>) {
        (self.pq.spki_der().to_vec(), self.cl.spki_der().to_vec())
    }

    fn signataires(&self) -> [&dyn Signataire; 2] {
        [&self.pq, &self.cl]
    }

    fn enrolement(&self) -> Enrolement {
        Enrolement {
            siren: self.siren.clone(),
            source_id: self.source_id.clone(),
            libelle: self.libelle.clone(),
            spki_pq: self.pq.spki_der().to_vec(),
            spki_cl: self.cl.spki_der().to_vec(),
            source_precedente: None,
        }
    }

    /// Événement JET de la chaîne serveur, horodaté à l'heure serveur.
    fn evenement(
        &self,
        code: CodeJet,
        horodatage: Horodatage,
        details: Vec<(&str, ValeurCanonique)>,
    ) -> Result<EvenementJet, ErreurDepot> {
        let date = horodatage.en_rfc3339();
        let date_metier = date
            .get(..10)
            .and_then(|d| DateMetier::depuis_texte(d).ok())
            .ok_or_else(|| donnee("horodatage serveur illisible"))?;
        let mut evenement = EvenementJet::nouveau(
            code,
            horodatage,
            date_metier,
            self.source_id.clone(),
            &self.libelle,
            self.version.clone(),
        );
        for (cle, valeur) in details {
            evenement = evenement.avec_detail(cle, valeur);
        }
        Ok(evenement)
    }
}

/// Issue d'une ingestion contre-signée : résultat fiscal et accusé signé (lot accepté).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueLot {
    /// Résultat fiscal.
    pub resultat: ResultatLot,
    /// Accusé `ACCUSE_RECEPTION` de la chaîne serveur, si le lot est accepté.
    pub accuse: Option<EnregistrementScelle>,
}

/// Dépôt PostgreSQL du registre fiscal.
pub struct DepotPg {
    pool: PgPool,
    politiques: RegistrePolitiques,
    verificateurs: Vec<VerificateurCroise>,
}

impl DepotPg {
    /// Ouvre un pool de connexions. Les politiques de vérification sont celles livrées avec la
    /// version (`RegistrePolitiques::par_defaut`) ; la table `fiscal.politique` viendra ensuite.
    pub async fn connecter(url: &str) -> Result<Self, ErreurDepot> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .after_connect(|c, _| {
                Box::pin(async move { regler_delai_verrou(c, DELAI_VERROU).await })
            })
            .connect(url)
            .await?;
        Ok(Self::depuis_pool(pool, RegistrePolitiques::par_defaut()))
    }

    /// Construit le dépôt sur un pool existant, dont l'appelant règle `lock_timeout`
    /// ([`DELAI_VERROU`]).
    #[must_use]
    pub fn depuis_pool(pool: PgPool, politiques: RegistrePolitiques) -> Self {
        DepotPg {
            pool,
            politiques,
            verificateurs: verificateurs_croises(),
        }
    }

    /// Pool sous-jacent (lecture, santé).
    #[must_use]
    pub const fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Vérifie que la base répond.
    pub async fn verifier_connexion(&self) -> Result<(), ErreurDepot> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Applique les migrations embarquées (rôle de migration uniquement), sans délai de verrou :
    /// elles attendent la fin des transactions en cours.
    pub async fn migrer(&self) -> Result<(), ErreurDepot> {
        let mut connexion = self.pool.acquire().await?;
        regler_delai_verrou(&mut connexion, "0").await?;
        let issue = MIGRATIONS.run(&mut *connexion).await;
        regler_delai_verrou(&mut connexion, DELAI_VERROU).await?;
        Ok(issue?)
    }

    /// Enrôle une source : calcule la genèse, inscrit la source, ses clés et sa tête (trigger).
    /// Renvoie le hash de genèse.
    pub async fn enroler(&self, demande: &Enrolement) -> Result<Empreinte512, ErreurDepot> {
        let (pq, cl, genese) = Self::cles_et_genese(demande)?;
        let mut tx = self.pool.begin().await?;
        Self::enroler_dans(&mut tx, demande, &pq, &cl, genese).await?;
        tx.commit().await?;
        tracing::info!(source = %demande.source_id, "source enrôlée");
        Ok(genese)
    }

    /// Clés publiques d'enrôlement d'une demande (restreintes à la source) et genèse calculée.
    fn cles_et_genese(
        demande: &Enrolement,
    ) -> Result<(CleVerification, CleVerification, Empreinte512), ErreurDepot> {
        let pq = CleVerification::nouvelle(
            AlgId::ML_DSA_87,
            demande.spki_pq.clone(),
            Some(demande.source_id.clone()),
        );
        let cl = CleVerification::nouvelle(
            AlgId::ECDSA_P384_SHA384,
            demande.spki_cl.clone(),
            Some(demande.source_id.clone()),
        );
        let genese = genese(&ParametresGenese {
            siren: demande.siren.clone(),
            source_id: demande.source_id.clone(),
            key_id_pq: *pq.key_id(),
            key_id_cl: *cl.key_id(),
            tete_source_precedente: demande.source_precedente.as_ref().map(|(_, h)| *h),
        })
        .map_err(|e| ErreurDepot::Enrolement(e.to_string()))?;
        Ok((pq, cl, genese))
    }

    /// Inscrit la source, ses clés et sa tête (trigger) dans la transaction `tx`.
    async fn enroler_dans(
        tx: &mut Transaction<'_, Postgres>,
        demande: &Enrolement,
        pq: &CleVerification,
        cl: &CleVerification,
        genese: Empreinte512,
    ) -> Result<(), ErreurDepot> {
        if let Some((precedente, tete)) = &demande.source_precedente {
            let connue = lire_tete(tx, precedente.as_str(), false).await?;
            match connue {
                Some((_, hash, _)) if hash == *tete => {}
                Some(_) => {
                    return Err(ErreurDepot::Enrolement(format!(
                        "la tête fournie pour {precedente} n'est pas sa tête connue"
                    )));
                }
                None => {
                    return Err(ErreurDepot::Enrolement(format!(
                        "source précédente {precedente} inconnue"
                    )));
                }
            }
        }
        sqlx::query(
            "INSERT INTO fiscal.source (source_id, nature, siren, libelle, genese_hash, \
             source_precedente, tete_precedente) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(demande.source_id.as_str())
        .bind(demande.source_id.nature().code())
        .bind(demande.siren.as_str())
        .bind(&demande.libelle)
        .bind(genese.octets().as_slice())
        .bind(demande.source_precedente.as_ref().map(|(s, _)| s.as_str()))
        .bind(
            demande
                .source_precedente
                .as_ref()
                .map(|(_, tete)| tete.octets().as_slice()),
        )
        .execute(&mut **tx)
        .await?;
        for cle in [pq, cl] {
            sqlx::query(
                "INSERT INTO fiscal.cle_source (key_id, source_id, alg_id, spki_der) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(cle.key_id().octets().as_slice())
            .bind(demande.source_id.as_str())
            .bind(i32::from(cle.alg_id().code()))
            .bind(cle.spki_der())
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    /// Tête connue d'une source.
    pub async fn tete(&self, source: &SourceId) -> Result<Option<Tete>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let tete = lire_tete(&mut tx, source.as_str(), false).await?;
        tx.commit().await?;
        Ok(tete.map(|(dernier_seq, dernier_hash, bloquee)| Tete {
            source_id: source.clone(),
            dernier_seq,
            dernier_hash,
            bloquee,
        }))
    }

    /// Enrôle la chaîne du serveur si elle ne l'est pas encore ; sinon vérifie que les clés
    /// enrôlées sont exactement celles de `serveur`. Renvoie le hash de genèse.
    pub async fn enroler_serveur(
        &self,
        serveur: &ChaineServeur,
    ) -> Result<Empreinte512, ErreurDepot> {
        let genese_connue: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT genese_hash FROM fiscal.source WHERE source_id = $1")
                .bind(serveur.source_id.as_str())
                .fetch_optional(&self.pool)
                .await?;
        let Some(genese_connue) = genese_connue else {
            return self.enroler(&serveur.enrolement()).await;
        };
        let mut connues: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT key_id FROM fiscal.cle_source WHERE source_id = $1")
                .bind(serveur.source_id.as_str())
                .fetch_all(&self.pool)
                .await?;
        connues.sort();
        let mut attendues: Vec<Vec<u8>> = serveur
            .signataires()
            .iter()
            .map(|s| s.key_id().octets().to_vec())
            .collect();
        attendues.sort();
        if connues != attendues {
            return Err(ErreurDepot::Enrolement(format!(
                "les clés de {} ne sont pas celles enrôlées",
                serveur.source_id
            )));
        }
        empreinte(&genese_connue)
    }

    /// Ingère un lot d'enregistrements **contigus d'une même source** (forme déjà contrôlée par
    /// `tilo-api-types`). `brut` est le lot tel que reçu, conservé en quarantaine en cas de refus.
    /// Sans chaîne serveur : ni accusé signé ni JET serveur (voir [`Self::ingerer_lot_contresigne`]).
    pub async fn ingerer_lot(
        &self,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        brut: &[u8],
    ) -> Result<ResultatLot, ErreurDepot> {
        Ok(self.ingerer(source, lot, brut, None).await?.resultat)
    }

    /// Ingère un lot comme [`Self::ingerer_lot`], puis, dans la même transaction, scelle dans la
    /// chaîne de `serveur` l'accusé `ACCUSE_RECEPTION` (lot accepté ; renvoi idempotent de même
    /// `a_seq` : accusé d'origine, MS § 7.3). Au refus, inscrit au JET serveur `TROU_DETECTE`,
    /// `FORK_DETECTE` + `SOURCE_BLOQUEE` (la source est bloquée) ou `ANOMALIE_INTEGRITE` (suivi de
    /// `SOURCE_BLOQUEE` pour une clôture incohérente, CL § 9).
    /// `recu_le` est l'heure serveur (NTP).
    pub async fn ingerer_lot_contresigne(
        &self,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        brut: &[u8],
        serveur: &ChaineServeur,
        recu_le: Horodatage,
    ) -> Result<IssueLot, ErreurDepot> {
        if source == &serveur.source_id {
            return Ok(IssueLot {
                resultat: ResultatLot::Invalide {
                    seq: None,
                    motif: "la chaîne serveur n'est jamais alimentée par lot".to_owned(),
                    invariant: "INV-INALT-03",
                },
                accuse: None,
            });
        }
        self.ingerer(source, lot, brut, Some((serveur, recu_le)))
            .await
    }

    #[allow(clippy::too_many_lines)]
    async fn ingerer(
        &self,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        brut: &[u8],
        serveur: Option<(&ChaineServeur, Horodatage)>,
    ) -> Result<IssueLot, ErreurDepot> {
        let sans_accuse = |resultat| {
            Ok(IssueLot {
                resultat,
                accuse: None,
            })
        };
        let Some(premier) = lot.first() else {
            return sans_accuse(ResultatLot::Invalide {
                seq: None,
                motif: "lot vide".to_owned(),
                invariant: "MS § 7.2",
            });
        };
        if lot.iter().any(|e| e.en_tete.source_id != *source) {
            return sans_accuse(ResultatLot::Invalide {
                seq: None,
                motif: "enregistrement d'une autre source".to_owned(),
                invariant: "INV-INALT-03",
            });
        }

        let mut tx = self.pool.begin().await?;
        // 1. Verrou de la tête (ADR 0002, I-INA-01).
        let Some((dernier_seq, dernier_hash, bloquee)) =
            lire_tete(&mut tx, source.as_str(), true).await?
        else {
            return sans_accuse(ResultatLot::SourceInconnue);
        };
        if bloquee {
            return sans_accuse(ResultatLot::SourceBloquee);
        }

        // 2. Trou, recouvrement (idempotence) ou fork (MS § 7.3).
        let de_seq = premier.en_tete.seq.get();
        let a_seq = lot.last().map_or(de_seq, |e| e.en_tete.seq.get());
        let attendu = dernier_seq.saturating_add(1);
        if de_seq > attendu {
            drop(tx);
            tracing::warn!(source = %source, attendu, recu = de_seq, "trou de séquence");
            if let Some((srv, recu_le)) = serveur {
                self.jet_trou(srv, recu_le, source, attendu, de_seq).await?;
            }
            return sans_accuse(ResultatLot::Trou { attendu });
        }
        let mut nouveaux = Vec::with_capacity(lot.len());
        for enr in lot {
            let seq = enr.en_tete.seq.get();
            if seq > dernier_seq {
                nouveaux.push(enr.clone());
                continue;
            }
            let stocke: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT hash FROM fiscal.chaine_index WHERE source_id = $1 AND seq = $2",
            )
            .bind(source.as_str())
            .bind(vers_i64(seq)?)
            .fetch_optional(&mut *tx)
            .await?;
            let recalcule = hash_enregistrement(&enr.en_tete, &enr.canon).ok();
            let identique = stocke
                .as_deref()
                .is_some_and(|h| recalcule.is_some_and(|r| r.octets().as_slice() == h));
            if identique && Some(enr.hash) != recalcule {
                // Contenu connu, mais hash déclaré faux : il ne doit jamais atteindre l'accusé
                // (INV-INALT-01, INV-INALT-10).
                drop(tx);
                let refus = RefusContenu {
                    seq: Some(seq),
                    motif: "hash déclaré différent du hash recalculé".to_owned(),
                    invariant: "INV-INALT-01",
                    suite: Suite::Invalide,
                };
                return self.refuser(source, lot, brut, serveur, refus).await;
            }
            if !identique {
                drop(tx);
                tracing::warn!(source = %source, seq, "fork détecté : lot en quarantaine");
                let motif = "contenu différent pour un seq déjà accepté";
                match serveur {
                    Some((srv, recu_le)) => {
                        let hash_accepte = stocke.as_deref().map(empreinte).transpose()?;
                        let hash_recu = recalcule.unwrap_or(enr.hash);
                        self.fork(
                            srv,
                            empreinte_piece(Some(enr), brut),
                            recu_le,
                            source,
                            seq,
                            hash_accepte,
                            hash_recu,
                            motif,
                            brut,
                        )
                        .await?;
                    }
                    None => {
                        let piece = empreinte_piece(Some(enr), brut);
                        self.quarantaine(source, Some(seq), "FORK", motif, brut, piece)
                            .await?;
                    }
                }
                return sans_accuse(ResultatLot::Fork { seq });
            }
        }
        if nouveaux.is_empty() {
            let tete_hash = lot.last().map_or(dernier_hash, |e| e.hash);
            let accuse = match serveur {
                Some((srv, recu_le)) => Some(
                    self.accuser(
                        &mut tx,
                        srv,
                        recu_le,
                        source,
                        (de_seq, a_seq),
                        tete_hash,
                        true,
                    )
                    .await?,
                ),
                None => None,
            };
            tx.commit().await?;
            return Ok(IssueLot {
                resultat: ResultatLot::Accepte {
                    de_seq,
                    a_seq,
                    tete_hash,
                    idempotent: true,
                },
                accuse,
            });
        }

        // Source remplacée (ADR 0002, TECH-NUM-01) : la genèse du successeur engage cette tête,
        // la chaîne ne s'allonge plus. Un renvoi de ce qui est déjà reçu reste acquitté.
        if source_remplacee(&mut tx, source).await? {
            tracing::warn!(source = %source, de_seq, "lot d'une source remplacée : refusé");
            return sans_accuse(ResultatLot::SourceBloquee);
        }

        // 3. Vérification complète par tilo-fiscal, chronologie et contenu.
        let refus = self
            .refus_des_nouveaux(&mut tx, source, (dernier_seq, dernier_hash), &nouveaux)
            .await?;
        if let Some(refus) = refus {
            drop(tx);
            return self.refuser(source, lot, brut, serveur, refus).await;
        }

        // 4. Insertion (les triggers revérifient contiguïté et double signature).
        for enr in &nouveaux {
            inserer(&mut tx, enr).await?;
        }
        let tete_hash = nouveaux.last().map_or(dernier_hash, |e| e.hash);
        // 5. Accusé dans la chaîne serveur, même transaction (ordre des verrous : poste → SRV).
        let accuse = match serveur {
            Some((srv, recu_le)) => Some(
                self.accuser(
                    &mut tx,
                    srv,
                    recu_le,
                    source,
                    (de_seq, a_seq),
                    tete_hash,
                    false,
                )
                .await?,
            ),
            None => None,
        };
        tx.commit().await?;
        tracing::info!(source = %source, de_seq, a_seq, "lot accepté");
        Ok(IssueLot {
            resultat: ResultatLot::Accepte {
                de_seq,
                a_seq,
                tete_hash,
                idempotent: false,
            },
            accuse,
        })
    }

    /// Contrôles d'enregistrements nouveaux, contigus à la tête verrouillée, avant leur insertion :
    /// les mêmes pour un lot reçu d'un poste et pour une source tenue par le serveur
    /// ([`source_serveur`]).
    async fn refus_des_nouveaux(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        source: &SourceId,
        (dernier_seq, dernier_hash): (u64, Empreinte512),
        nouveaux: &[EnregistrementScelle],
    ) -> Result<Option<RefusContenu>, ErreurDepot> {
        // 3. Vérification complète par tilo-fiscal (MS § 4.3, § 12.5 : deux implémentations).
        let depart = self
            .etat_chaine(tx, source, dernier_seq, dernier_hash)
            .await?;
        let trousseau = trousseau::de_la_genese(tx, source).await?;
        let verificateurs: Vec<&dyn Verificateur> = self
            .verificateurs
            .iter()
            .map(|v| v as &dyn Verificateur)
            .collect();
        let contexte = ContexteVerification {
            politiques: &self.politiques,
            trousseau: &trousseau,
            verificateurs: &verificateurs,
        };
        let rapport = verifier_chaine(&depart, nouveaux, &contexte, None);
        // 3 bis. Chronologie (INV-INALT-09, TECH-HORO-01) : aucun horodatage antérieur, au-delà
        // de la tolérance de la politique, au précédent enregistrement horodaté de la source
        // (déjà accepté ou du lot). Même règle pure que le poste et tilo-verify.
        let mut anomalies = rapport.anomalies;
        let tolerance = nouveaux
            .iter()
            .filter_map(|e| self.politiques.obtenir(&e.en_tete.politique_id))
            .map(PolitiqueVerification::tolerance_horloge_ms)
            .min();
        if let Some(tolerance) = tolerance {
            let precedent = dernier_horodatage(tx, source, dernier_seq).await?;
            anomalies.extend(verifier_chronologie(precedent, nouveaux, tolerance));
            anomalies.sort_by_key(|a| a.index);
        }
        // 3 ter. Contenu : décodage strict par type et recalcul des clôtures (MS § 7.2 étape 4).
        match refus_de_chaine(&anomalies, nouveaux) {
            Some(r) => Ok(Some(r)),
            None => controler_contenu(tx, source, dernier_seq, nouveaux).await,
        }
    }

    /// Refuse un lot : quarantaine et, avec une chaîne serveur, JET (et blocage) selon la suite
    /// donnée. Un refus déjà conservé pour la même pièce n'ajoute rien.
    async fn refuser(
        &self,
        source: &SourceId,
        lot: &[EnregistrementScelle],
        brut: &[u8],
        serveur: Option<(&ChaineServeur, Horodatage)>,
        refus: RefusContenu,
    ) -> Result<IssueLot, ErreurDepot> {
        tracing::warn!(source = %source, seq = ?refus.seq, motif = %refus.motif, suite = ?refus.suite,
            "lot refusé : quarantaine");
        let en_cause = lot.iter().find(|e| Some(e.en_tete.seq.get()) == refus.seq);
        let piece = empreinte_piece(en_cause, brut);
        let resultat = if refus.suite == Suite::NonPrisEnCharge {
            self.quarantaine(
                source,
                refus.seq,
                "NON_PRIS_EN_CHARGE",
                &refus.motif,
                brut,
                piece,
            )
            .await?;
            ResultatLot::NonPrisEnCharge {
                seq: refus.seq,
                motif: refus.motif,
            }
        } else {
            match serveur {
                Some((srv, recu_le)) => {
                    self.invalide(srv, recu_le, source, &refus, brut, piece)
                        .await?;
                }
                None => {
                    self.quarantaine(source, refus.seq, "INVALIDE", &refus.motif, brut, piece)
                        .await?;
                }
            }
            ResultatLot::Invalide {
                seq: refus.seq,
                motif: refus.motif,
                invariant: refus.invariant,
            }
        };
        Ok(IssueLot {
            resultat,
            accuse: None,
        })
    }

    /// Accusé du lot `[de, a]` : celui d'origine s'il existe pour ce `a_seq` (renvoi idempotent),
    /// sinon un nouvel `ACCUSE_RECEPTION` scellé dans la chaîne serveur et indexé.
    #[allow(clippy::too_many_arguments)]
    async fn accuser(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        recu_le: Horodatage,
        source: &SourceId,
        (de_seq, a_seq): (u64, u64),
        tete_hash: Empreinte512,
        idempotent: bool,
    ) -> Result<EnregistrementScelle, ErreurDepot> {
        let origine = sqlx::query(
            "SELECT serveur_id, serveur_seq FROM fiscal.accuse_lot \
             WHERE source_id = $1 AND a_seq = $2",
        )
        .bind(source.as_str())
        .bind(vers_i64(a_seq)?)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(ligne) = origine {
            let serveur_id: String = ligne.try_get("serveur_id")?;
            let serveur_seq: i64 = ligne.try_get("serveur_seq")?;
            return charger_enregistrement(tx, &serveur_id, serveur_seq).await;
        }
        let accuse = AccuseReception {
            source_id: source.clone(),
            de_seq: Seq::depuis_lecture(de_seq).map_err(donnee)?,
            a_seq: Seq::depuis_lecture(a_seq).map_err(donnee)?,
            tete_hash,
            horodatage: recu_le,
            serveur_id: serveur.source_id.clone(),
            idempotent,
            version_logicielle: serveur.version.clone(),
        };
        let mut etat = self.etat_serveur(tx, serveur).await?;
        let enr = accuse
            .sceller(&etat, &serveur.politique, &serveur.signataires())
            .map_err(scellement)?;
        self.ajouter_serveur(tx, serveur, &mut etat, &enr).await?;
        sqlx::query(
            "INSERT INTO fiscal.accuse_lot (source_id, de_seq, a_seq, serveur_id, serveur_seq) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(source.as_str())
        .bind(vers_i64(de_seq)?)
        .bind(vers_i64(a_seq)?)
        .bind(serveur.source_id.as_str())
        .bind(vers_i64(enr.en_tete.seq.get())?)
        .execute(&mut **tx)
        .await?;
        Ok(enr)
    }

    /// État verrouillé de la chaîne serveur (ordre fixe des verrous : poste → `SRV-*`).
    async fn etat_serveur(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
    ) -> Result<EtatChaine, ErreurDepot> {
        let (seq, hash, _) = lire_tete(tx, serveur.source_id.as_str(), true)
            .await?
            .ok_or_else(|| {
                ErreurDepot::Enrolement(format!("chaîne serveur {} non enrôlée", serveur.source_id))
            })?;
        let mut etat = self.etat_chaine(tx, &serveur.source_id, seq, hash).await?;
        self.justifier_version_serveur(tx, serveur, &mut etat)
            .await?;
        Ok(etat)
    }

    /// INV-INALT-14, CLAUDE.md règle 10 : plusieurs binaires (back-office, serveur MCP, serveur
    /// de synchronisation) écrivent dans la chaîne serveur ; ils y inscrivent la même version de
    /// livraison (`tilo_version::version_livraison`, D-STO-18), si bien qu'un changement n'est
    /// constaté qu'au déploiement d'une nouvelle livraison (ou d'un binaire d'une autre
    /// livraison). Si le dernier JET de la chaîne porte une autre version logicielle que `serveur`,
    /// un `VERSION_LOGICIEL` est scellé **en tête de transaction**, avant tout autre enregistrement (un miroir suit donc toujours immédiatement
    /// son enregistrement, INV-INALT-04). Horodatage : heure système, jamais antérieure au dernier
    /// JET (INV-INALT-09).
    async fn justifier_version_serveur(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        etat: &mut EtatChaine,
    ) -> Result<(), ErreurDepot> {
        let Some(dernier) = dernier_jet(tx, &serveur.source_id).await? else {
            return Ok(());
        };
        if dernier.version_logicielle == serveur.version {
            return Ok(());
        }
        let systeme = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(donnee)?
            .as_millis();
        let systeme = i64::try_from(systeme).map_err(donnee)?;
        let ms = systeme.max(dernier.horodatage.ms_unix());
        let horodatage = Horodatage::depuis_ms_unix(ms).map_err(donnee)?;
        let ancienne = dernier.version_logicielle.as_str().to_owned();
        let nouvelle = serveur.version.as_str().to_owned();
        // TECH-VERS-01 : périmètre comparé à la dernière VERSION_LOGICIEL de la chaîne ; le hash
        // de build est le SHA-512 du binaire qui constate le changement.
        let precedente = derniere_version_logiciel(tx, &serveur.source_id).await?;
        let build =
            tilo_version::sha512_binaire().map_or_else(|_| "INCONNU".to_owned(), |e| e.en_hex());
        let (details, est_majeure) = tilo_version::details_version_logiciel(
            &dernier.version_logicielle,
            &serveur.version,
            precedente.as_ref(),
            &build,
            None,
        );
        let mut evenement = serveur.evenement(CodeJet::VersionLogiciel, horodatage, details)?;
        if est_majeure {
            evenement.gravite = tilo_fiscal::jet::Gravite::Alerte;
        }
        self.jet_serveur(tx, serveur, etat, &evenement).await?;
        tracing::info!(%ancienne, %nouvelle, "VERSION_LOGICIEL inscrit dans la chaîne serveur");
        Ok(())
    }

    /// Insère un enregistrement scellé de la chaîne serveur et avance l'état local.
    async fn ajouter_serveur(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        etat: &mut EtatChaine,
        enr: &EnregistrementScelle,
    ) -> Result<(), ErreurDepot> {
        inserer(tx, enr).await?;
        etat.avancer(enr, &serveur.politique).map_err(scellement)
    }

    /// Scelle et insère un événement JET dans la chaîne serveur.
    async fn jet_serveur(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        etat: &mut EtatChaine,
        evenement: &EvenementJet,
    ) -> Result<EnregistrementScelle, ErreurDepot> {
        let enr = sceller_evenement(etat, evenement, &serveur.politique, &serveur.signataires())
            .map_err(scellement)?;
        self.ajouter_serveur(tx, serveur, etat, &enr).await?;
        Ok(enr)
    }

    /// JET `TROU_DETECTE` (INA § 6.4.8) : le serveur ne comble jamais un trou. Un trou encore
    /// ouvert (même `seq` attendu) n'est inscrit qu'une fois, quel que soit le nombre de renvois.
    async fn jet_trou(
        &self,
        serveur: &ChaineServeur,
        recu_le: Horodatage,
        source: &SourceId,
        attendu: u64,
        recu: u64,
    ) -> Result<(), ErreurDepot> {
        let evenement = serveur.evenement(
            CodeJet::TrouDetecte,
            recu_le,
            vec![
                ("source", ValeurCanonique::chaine(source.as_str())),
                ("attendu", entier_canon(attendu)?),
                ("recu", entier_canon(recu)?),
            ],
        )?;
        let mut tx = self.pool.begin().await?;
        // Verrou de la source : deux renvois simultanés n'inscrivent pas deux fois le même trou.
        lire_tete(&mut tx, source.as_str(), true).await?;
        let deja: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM fiscal.trou_signale \
             WHERE source_id = $1 AND attendu = $2)",
        )
        .bind(source.as_str())
        .bind(vers_i64(attendu)?)
        .fetch_one(&mut *tx)
        .await?;
        if deja {
            return Ok(());
        }
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        sqlx::query(
            "INSERT INTO fiscal.trou_signale (source_id, attendu, jet_source_id, jet_seq) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(source.as_str())
        .bind(vers_i64(attendu)?)
        .bind(serveur.source_id.as_str())
        .bind(vers_i64(enr.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Fork (MS § 7.3) : quarantaine du lot, JET `FORK_DETECTE` puis `SOURCE_BLOQUEE`, blocage de
    /// la source (423 ensuite), dans une seule transaction.
    #[allow(clippy::too_many_arguments)]
    async fn fork(
        &self,
        serveur: &ChaineServeur,
        piece: Empreinte512,
        recu_le: Horodatage,
        source: &SourceId,
        seq: u64,
        hash_accepte: Option<Empreinte512>,
        hash_recu: Empreinte512,
        motif: &str,
        brut: &[u8],
    ) -> Result<(), ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        lire_tete(&mut tx, source.as_str(), true).await?;
        let Some(quarantaine_id) =
            inserer_quarantaine(&mut tx, source, Some(seq), "FORK", motif, brut, piece).await?
        else {
            // Fork déjà inscrit par un envoi simultané : source bloquée dans la même transaction.
            return Ok(());
        };
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let fork = serveur.evenement(
            CodeJet::ForkDetecte,
            recu_le,
            vec![
                ("source", ValeurCanonique::chaine(source.as_str())),
                ("seq", entier_canon(seq)?),
                (
                    "hash_accepte",
                    ValeurCanonique::chaine(&hash_accepte.map(|h| h.en_hex()).unwrap_or_default()),
                ),
                ("hash_recu", ValeurCanonique::chaine(&hash_recu.en_hex())),
                ("quarantaine_id", ValeurCanonique::Entier(quarantaine_id)),
            ],
        )?;
        let enr_fork = self.jet_serveur(&mut tx, serveur, &mut etat, &fork).await?;
        self.bloquer(
            &mut tx, serveur, &mut etat, recu_le, source, "FORK", &enr_fork,
        )
        .await?;
        tx.commit().await?;
        tracing::error!(source = %source, seq, "source bloquée après fork");
        Ok(())
    }

    /// Bloque `source` (423 ensuite) : JET `SOURCE_BLOQUEE` citant `evenement`, puis blocage.
    #[allow(clippy::too_many_arguments)]
    async fn bloquer(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        serveur: &ChaineServeur,
        etat: &mut EtatChaine,
        recu_le: Horodatage,
        source: &SourceId,
        motif: &str,
        evenement: &EnregistrementScelle,
    ) -> Result<(), ErreurDepot> {
        let blocage = serveur.evenement(
            CodeJet::SourceBloquee,
            recu_le,
            vec![
                ("source", ValeurCanonique::chaine(source.as_str())),
                ("motif", ValeurCanonique::chaine(motif)),
                ("evenement_ref", reference_canon(evenement)?),
            ],
        )?;
        let enr_blocage = self.jet_serveur(tx, serveur, etat, &blocage).await?;
        sqlx::query("SELECT fiscal.bloquer_source($1, $2, $3, $4)")
            .bind(source.as_str())
            .bind(motif)
            .bind(serveur.source_id.as_str())
            .bind(vers_i64(enr_blocage.en_tete.seq.get())?)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Lot invalide (hash, signature, invariant) : quarantaine et JET `ANOMALIE_INTEGRITE`, une
    /// seule fois par pièce ; clôture incohérente : la source est en plus bloquée (CL § 9).
    async fn invalide(
        &self,
        serveur: &ChaineServeur,
        recu_le: Horodatage,
        source: &SourceId,
        refus: &RefusContenu,
        brut: &[u8],
        piece: Empreinte512,
    ) -> Result<(), ErreurDepot> {
        let RefusContenu {
            seq,
            motif,
            invariant,
            suite,
        } = refus;
        let mut tx = self.pool.begin().await?;
        // Ordre des verrous : poste → SRV (MS § 7.2 étape 5).
        lire_tete(&mut tx, source.as_str(), true).await?;
        let Some(quarantaine_id) =
            inserer_quarantaine(&mut tx, source, *seq, "INVALIDE", motif, brut, piece).await?
        else {
            return Ok(());
        };
        let nature = match suite {
            Suite::Bloquer => "INVARIANT",
            Suite::Invalide | Suite::NonPrisEnCharge => "LOT_INVALIDE",
        };
        let mut details = vec![
            ("nature", ValeurCanonique::chaine(nature)),
            ("invariant_id", ValeurCanonique::chaine(invariant)),
            ("source", ValeurCanonique::chaine(source.as_str())),
            (
                "detail",
                ValeurCanonique::chaine(&format!("{motif} (quarantaine {quarantaine_id})")),
            ),
        ];
        if let Some(seq) = seq {
            details.push(("seq", entier_canon(*seq)?));
        }
        let evenement = serveur.evenement(CodeJet::AnomalieIntegrite, recu_le, details)?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        if *suite == Suite::Bloquer {
            let motif = "CLOTURE_INCOHERENTE";
            self.bloquer(&mut tx, serveur, &mut etat, recu_le, source, motif, &enr)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn quarantaine(
        &self,
        source: &SourceId,
        seq: Option<u64>,
        code: &str,
        motif: &str,
        brut: &[u8],
        piece: Empreinte512,
    ) -> Result<(), ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        lire_tete(&mut tx, source.as_str(), true).await?;
        inserer_quarantaine(&mut tx, source, seq, code, motif, brut, piece).await?;
        tx.commit().await?;
        Ok(())
    }

    /// État de chaîne à partir des registres (genèse, tête, compteurs, dernière politique).
    async fn etat_chaine(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        source: &SourceId,
        dernier_seq: u64,
        dernier_hash: Empreinte512,
    ) -> Result<EtatChaine, ErreurDepot> {
        let genese_octets: Vec<u8> =
            sqlx::query_scalar("SELECT genese_hash FROM fiscal.source WHERE source_id = $1")
                .bind(source.as_str())
                .fetch_one(&mut **tx)
                .await?;
        let genese = empreinte(&genese_octets)?;
        if dernier_seq == 0 {
            return Ok(EtatChaine::depuis_genese(source.clone(), genese));
        }
        let mut par_type = BTreeMap::new();
        let lignes = sqlx::query(
            "SELECT type_enr, dernier_num_doc, dernier_hash FROM fiscal.tete_compteur \
             WHERE source_id = $1",
        )
        .bind(source.as_str())
        .fetch_all(&mut **tx)
        .await?;
        for ligne in lignes {
            let type_enr: String = ligne.try_get("type_enr")?;
            let num: i64 = ligne.try_get("dernier_num_doc")?;
            let hash: Option<Vec<u8>> = ligne.try_get("dernier_hash")?;
            let hash = hash.ok_or_else(|| donnee("compteur sans hash"))?;
            par_type.insert(
                TypeEnr::nouveau(&type_enr).map_err(donnee)?,
                (
                    NumDoc::depuis_lecture(vers_u64(num)?).map_err(donnee)?,
                    empreinte(&hash)?,
                ),
            );
        }
        let politique: String = sqlx::query_scalar(
            "SELECT politique_id FROM fiscal.enregistrement WHERE source_id = $1 AND seq = $2",
        )
        .bind(source.as_str())
        .bind(vers_i64(dernier_seq)?)
        .fetch_one(&mut **tx)
        .await?;
        let rang = self
            .politiques
            .obtenir(&PolitiqueId::nouveau(&politique).map_err(donnee)?)
            .map(tilo_fiscal::politique::PolitiqueVerification::rang)
            .ok_or_else(|| donnee(format!("politique {politique} inconnue de cette version")))?;
        Ok(EtatChaine::reprise(
            source.clone(),
            genese,
            (
                Seq::depuis_lecture(dernier_seq).map_err(donnee)?,
                dernier_hash,
            ),
            par_type,
            Some(rang),
        ))
    }
}

fn entier_canon(valeur: u64) -> Result<ValeurCanonique, ErreurDepot> {
    Ok(ValeurCanonique::Entier(vers_i64(valeur)?))
}

/// Référence cryptographique (source, seq, hash) en valeur canonique.
fn reference_canon(enr: &EnregistrementScelle) -> Result<ValeurCanonique, ErreurDepot> {
    Ok(ValeurCanonique::objet([
        (
            "source_id",
            ValeurCanonique::chaine(enr.en_tete.source_id.as_str()),
        ),
        ("seq", entier_canon(enr.en_tete.seq.get())?),
        ("hash", ValeurCanonique::chaine(&enr.hash.en_hex())),
    ]))
}

/// Conserve un lot refusé, une seule fois par pièce (`piece`, voir `empreinte_piece`) : `None` si
/// elle est déjà en quarantaine. À appeler sous le verrou de la tête de `source`.
async fn inserer_quarantaine(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
    seq: Option<u64>,
    code: &str,
    motif: &str,
    brut: &[u8],
    piece: Empreinte512,
) -> Result<Option<i64>, ErreurDepot> {
    let deja: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal.quarantaine \
         WHERE source_id = $1 AND motif_code = $2 AND empreinte = $3)",
    )
    .bind(source.as_str())
    .bind(code)
    .bind(piece.octets().as_slice())
    .fetch_one(&mut **tx)
    .await?;
    if deja {
        return Ok(None);
    }
    let id = sqlx::query_scalar(
        "INSERT INTO fiscal.quarantaine (source_id, seq, motif_code, motif, contenu, empreinte) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(source.as_str())
    .bind(seq.map(vers_i64).transpose()?)
    .bind(code)
    .bind(motif)
    .bind(brut)
    .bind(piece.octets().as_slice())
    .fetch_one(&mut **tx)
    .await?;
    Ok(Some(id))
}

/// Dernière `VERSION_LOGICIEL` de la chaîne `source` (TECH-VERS-01 : comparaison de
/// l'empreinte du périmètre fiscal). Parcours des JET par pages, du plus récent au plus ancien :
/// l'appel n'a lieu qu'au changement de version, donc rarement.
async fn derniere_version_logiciel(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<Option<tilo_version::VersionPrecedente>, ErreurDepot> {
    const PAGE: i64 = 500;
    let mut avant = i64::MAX;
    loop {
        let lignes: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "SELECT seq, canon FROM fiscal.enregistrement \
             WHERE source_id = $1 AND type_enr = 'JET' AND seq < $2 \
             ORDER BY seq DESC LIMIT $3",
        )
        .bind(source.as_str())
        .bind(avant)
        .bind(PAGE)
        .fetch_all(&mut **tx)
        .await?;
        let nombre = lignes.len();
        for (seq, canon) in lignes {
            avant = seq;
            let ev = EvenementJet::depuis_canon(&canon).map_err(donnee)?;
            if ev.code == CodeJet::VersionLogiciel {
                return Ok(Some(tilo_version::VersionPrecedente::depuis_details(
                    &ev.details,
                )));
            }
        }
        if i64::try_from(nombre).map_or(true, |n| n < PAGE) {
            return Ok(None);
        }
    }
}

/// En-tête, canon et hash d'une ligne de `fiscal.enregistrement` (signatures non relues).
fn enregistrement_sans_signatures(
    ligne: &sqlx::postgres::PgRow,
) -> Result<EnregistrementScelle, ErreurDepot> {
    let source: String = ligne.try_get("source_id")?;
    let seq: i64 = ligne.try_get("seq")?;
    let type_enr: String = ligne.try_get("type_enr")?;
    let num_doc: i64 = ligne.try_get("num_doc")?;
    let hash_alg: i16 = ligne.try_get("hash_alg")?;
    let canon_v: i16 = ligne.try_get("canon_v")?;
    let politique: String = ligne.try_get("politique_id")?;
    let prev_hash: Vec<u8> = ligne.try_get("prev_hash")?;
    let prev_type_hash: Option<Vec<u8>> = ligne.try_get("prev_type_hash")?;
    let hash: Vec<u8> = ligne.try_get("hash")?;
    let canon: Vec<u8> = ligne.try_get("canon")?;
    let en_tete = EnTete {
        source_id: SourceId::nouveau(&source).map_err(donnee)?,
        seq: Seq::depuis_lecture(vers_u64(seq)?).map_err(donnee)?,
        type_enr: TypeEnr::nouveau(&type_enr).map_err(donnee)?,
        num_doc: NumDoc::depuis_lecture(vers_u64(num_doc)?).map_err(donnee)?,
        hash_alg: AlgoHachage::depuis_code(
            u16::try_from(hash_alg).map_err(|_| donnee("hash_alg hors plage"))?,
        ),
        canon_v: u16::try_from(canon_v).map_err(|_| donnee("canon_v hors plage"))?,
        politique_id: PolitiqueId::nouveau(&politique).map_err(donnee)?,
        prev_hash: empreinte(&prev_hash)?,
        prev_type_hash: prev_type_hash.as_deref().map(empreinte).transpose()?,
    };
    Ok(EnregistrementScelle {
        en_tete,
        canon,
        hash: empreinte(&hash)?,
        signatures: Vec::new(),
    })
}

/// Enregistrements relus par page, signatures comprises (mémoire bornée des lectures longues).
const PAGE_ENREGISTREMENTS: i64 = 200;

/// Relit un enregistrement scellé complet (en-tête, canon, hash, signatures).
async fn charger_enregistrement(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    seq: i64,
) -> Result<EnregistrementScelle, ErreurDepot> {
    charger_page(tx, source, seq.saturating_sub(1), seq)
        .await?
        .pop()
        .ok_or_else(|| sqlx::Error::RowNotFound.into())
}

/// Page d'enregistrements complets (signatures comprises) de `]apres, jusqu_a]`, dans l'ordre de la
/// chaîne : [`PAGE_ENREGISTREMENTS`] au plus, vide à la fin de l'intervalle.
async fn charger_page(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    apres: i64,
    jusqu_a: i64,
) -> Result<Vec<EnregistrementScelle>, ErreurDepot> {
    let mut page = sqlx::query(
        "SELECT source_id, seq, type_enr, num_doc, hash_alg, canon_v, politique_id, prev_hash, \
         prev_type_hash, hash, canon FROM fiscal.enregistrement \
         WHERE source_id = $1 AND seq > $2 AND seq <= $3 ORDER BY seq LIMIT $4",
    )
    .bind(source)
    .bind(apres)
    .bind(jusqu_a)
    .bind(PAGE_ENREGISTREMENTS)
    .fetch_all(&mut **tx)
    .await?
    .iter()
    .map(enregistrement_sans_signatures)
    .collect::<Result<Vec<_>, _>>()?;
    let (Some(premier), Some(dernier)) = (page.first(), page.last()) else {
        return Ok(page);
    };
    let bornes = (
        vers_i64(premier.en_tete.seq.get())?,
        vers_i64(dernier.en_tete.seq.get())?,
    );
    let lignes = sqlx::query(
        "SELECT seq, role, alg_id, key_id, valeur FROM fiscal.signature \
         WHERE source_id = $1 AND seq BETWEEN $2 AND $3 ORDER BY seq, idx",
    )
    .bind(source)
    .bind(bornes.0)
    .bind(bornes.1)
    .fetch_all(&mut **tx)
    .await?;
    // Les deux suites sont triées par position.
    let mut enregistrements = page.iter_mut().peekable();
    for ligne in &lignes {
        let seq = vers_u64(ligne.try_get("seq")?)?;
        while enregistrements
            .next_if(|e| e.en_tete.seq.get() < seq)
            .is_some()
        {}
        if let Some(e) = enregistrements.peek_mut()
            && e.en_tete.seq.get() == seq
        {
            e.signatures.push(signature_depuis(ligne)?);
        }
    }
    Ok(page)
}

fn signature_depuis(l: &sqlx::postgres::PgRow) -> Result<SignatureEnregistrement, ErreurDepot> {
    let role: String = l.try_get("role")?;
    let alg: i32 = l.try_get("alg_id")?;
    let key_id: Vec<u8> = l.try_get("key_id")?;
    Ok(SignatureEnregistrement {
        alg_id: AlgId::depuis_code(u16::try_from(alg).map_err(|_| donnee("alg_id hors plage"))?),
        key_id: KeyId::depuis_octets(*empreinte(&key_id)?.octets()),
        role: match role.as_str() {
            "EMETTEUR" => RoleSignature::Emetteur,
            "SURSIGNATURE" => RoleSignature::Sursignature,
            "TEMOIN" => RoleSignature::Temoin,
            autre => return Err(donnee(format!("rôle de signature inconnu {autre}"))),
        },
        valeur: l.try_get("valeur")?,
    })
}

/// Lit (et verrouille si demandé) la tête d'une source.
async fn lire_tete(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    verrouiller: bool,
) -> Result<Option<(u64, Empreinte512, bool)>, ErreurDepot> {
    let requete = if verrouiller {
        "SELECT dernier_seq, dernier_hash, bloquee FROM fiscal.verrouiller_tete($1)"
    } else {
        "SELECT dernier_seq, dernier_hash, bloquee FROM fiscal.tete_chaine WHERE source_id = $1"
    };
    let ligne = sqlx::query(requete)
        .bind(source)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(ligne) = ligne else {
        return Ok(None);
    };
    let seq: i64 = ligne.try_get("dernier_seq")?;
    let hash: Vec<u8> = ligne.try_get("dernier_hash")?;
    let bloquee: bool = ligne.try_get("bloquee")?;
    Ok(Some((vers_u64(seq)?, empreinte(&hash)?, bloquee)))
}

/// Vrai si une source successeur a été enrôlée pour `source` (ADR 0002). À lire sous le verrou de
/// sa tête.
async fn source_remplacee(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<bool, ErreurDepot> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal.source WHERE source_precedente = $1)",
    )
    .bind(source.as_str())
    .fetch_one(&mut **tx)
    .await?)
}

/// Horodatage du dernier enregistrement horodaté de la source jusqu'à `jusqu_a` (projection du
/// canon, contrôle de chronologie à l'ingestion : INV-INALT-09, TECH-HORO-01).
async fn dernier_horodatage(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
    jusqu_a: u64,
) -> Result<Option<Horodatage>, ErreurDepot> {
    let texte: Option<String> = sqlx::query_scalar(
        "SELECT to_char(horodatage AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         FROM fiscal.enregistrement \
         WHERE source_id = $1 AND seq <= $2 AND horodatage IS NOT NULL \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(source.as_str())
    .bind(vers_i64(jusqu_a)?)
    .fetch_optional(&mut **tx)
    .await?;
    texte
        .map(|t| Horodatage::depuis_rfc3339(&t).map_err(donnee))
        .transpose()
}

/// Date métier et horodatage portés par le canon, s'il en a (projection, hors preuve).
fn champs_temps(canon: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(valeur) = canon::decoder(canon) else {
        return (None, None);
    };
    let objet = valeur.en_objet();
    let texte = |cle: &str| {
        objet
            .and_then(|m| m.get(cle))
            .and_then(ValeurCanonique::en_chaine)
            .map(str::to_owned)
    };
    // FACTURE : la date d'émission tient lieu de date métier (projection, F-DOC-01).
    let date = texte("date_metier")
        .or_else(|| texte("date_emission"))
        .filter(|d| DateMetier::depuis_texte(d).is_ok());
    let horodatage = texte("horodatage").filter(|h| Horodatage::depuis_rfc3339(h).is_ok());
    (date, horodatage)
}

async fn inserer(
    tx: &mut Transaction<'_, Postgres>,
    enr: &EnregistrementScelle,
) -> Result<(), ErreurDepot> {
    let h = &enr.en_tete;
    let source = h.source_id.as_str();
    let seq = vers_i64(h.seq.get())?;
    let classe = if TYPES_TRACE.contains(&h.type_enr.as_str()) {
        "TRACE"
    } else {
        "TRANSACTION"
    };
    let prev_type = h.prev_type_hash.map(|p| p.octets().to_vec());
    sqlx::query(
        "INSERT INTO fiscal.chaine_index (source_id, seq, type_enr, num_doc, prev_hash, \
         prev_type_hash, hash) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(source)
    .bind(seq)
    .bind(h.type_enr.as_str())
    .bind(vers_i64(h.num_doc.get())?)
    .bind(h.prev_hash.octets().as_slice())
    .bind(prev_type.as_deref())
    .bind(enr.hash.octets().as_slice())
    .execute(&mut **tx)
    .await?;
    let (date_metier, horodatage) = champs_temps(&enr.canon);
    sqlx::query(
        "INSERT INTO fiscal.enregistrement (source_id, seq, classe, mois, type_enr, num_doc, \
         hash_alg, canon_v, politique_id, prev_hash, prev_type_hash, hash, canon, date_metier, \
         horodatage) VALUES ($1, $2, $3, \
         date_trunc('month', coalesce($13::date, current_date))::date, $4, $5, $6, $7, $8, $9, \
         $10, $11, $12, $13::date, $14::timestamptz)",
    )
    .bind(source)
    .bind(seq)
    .bind(classe)
    .bind(h.type_enr.as_str())
    .bind(vers_i64(h.num_doc.get())?)
    .bind(i16::try_from(h.hash_alg.code()).map_err(|_| donnee("hash_alg hors plage"))?)
    .bind(i16::try_from(h.canon_v).map_err(|_| donnee("canon_v hors plage"))?)
    .bind(h.politique_id.as_str())
    .bind(h.prev_hash.octets().as_slice())
    .bind(prev_type.as_deref())
    .bind(enr.hash.octets().as_slice())
    .bind(enr.canon.as_slice())
    .bind(date_metier)
    .bind(horodatage)
    .execute(&mut **tx)
    .await?;
    for (idx, s) in (0i16..).zip(&enr.signatures) {
        sqlx::query(
            "INSERT INTO fiscal.signature (source_id, seq, idx, role, alg_id, key_id, valeur) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(source)
        .bind(seq)
        .bind(idx)
        .bind(s.role.code())
        .bind(i32::from(s.alg_id.code()))
        .bind(s.key_id.octets().as_slice())
        .bind(s.valeur.as_slice())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
