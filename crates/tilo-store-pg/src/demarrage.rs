// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle de la base au démarrage (inalterabilite-jet.md § 3.2 règle 3, § 3.6 et § 3.8,
//! I-INA-02, I-INA-04) : durabilité, rôle applicatif, triggers, registre monotone, schéma.
//!
//! [`DepotPg::controler_demarrage`] lit seulement. Il rend des anomalies typées ; l'appelant
//! inscrit le JET `ANOMALIE_INTEGRITE` ([`AnomalieDemarrage::nature`]) et applique la suite
//! ([`AnomalieDemarrage::suite`]). Ce contrôle ne prouve rien : la preuve est la chaîne. Il évite
//! de travailler sur une base dont une protection est tombée.

use std::fmt;

use sqlx::{Postgres, Transaction};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::Horodatage;

use crate::controle::dernier_jet;
use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee};

/// Empreinte SHA-512 du schéma `fiscal` et `referentiel` que produisent les migrations de cette
/// version, sur PostgreSQL 18. À recalculer avec chaque migration qui les touche : le test
/// `demarrage::schema_attendu` donne la valeur.
pub const EMPREINTE_SCHEMA: &str = "ae50b2d628f21db117064d71d6b7ce11f6559425f61bc49214cb52ce947a5e8f06d7531bc56e263e41175e3d10fc63ed8124a31c1bf0693405b52c308b5af04f";

/// Paramètres dont dépend la durabilité, et valeurs admises (la première est l'attendue).
const PARAMETRES: [(&str, &[&str]); 4] = [
    ("fsync", &["on"]),
    ("full_page_writes", &["on"]),
    // `remote_apply` attend en plus le serveur secondaire.
    ("synchronous_commit", &["on", "remote_apply"]),
    // `replica` neutraliserait les triggers.
    ("session_replication_role", &["origin"]),
];

/// Suite à donner à une anomalie (INA § 3.2 règle 3, § 3.8, § 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuiteDemarrage {
    /// Ne pas démarrer.
    RefuserDemarrage,
    /// Démarrer en lecture : aucune écriture fiscale jusqu'à intervention.
    BloquerEcritures,
}

/// Anomalie relevée au démarrage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnomalieDemarrage {
    /// Paramètre PostgreSQL qui n'assure pas la durabilité ou neutralise les triggers.
    Parametre {
        /// Nom.
        nom: &'static str,
        /// Valeur attendue.
        attendu: &'static str,
        /// Valeur de la session.
        obtenu: String,
    },
    /// Rôle de connexion trop puissant.
    Role {
        /// Rôle.
        role: String,
        /// Ce qu'il ne devrait pas être.
        motif: String,
    },
    /// Droit de modification sur une table en ajout seul.
    Droit {
        /// Table.
        table: String,
        /// Privilège en trop.
        privilege: String,
    },
    /// Trigger désactivé, ou protection absente d'une table.
    Trigger {
        /// Table.
        table: String,
        /// Constat.
        motif: String,
    },
    /// Registre monotone différent de la chaîne (INV-INALT-02).
    Tete {
        /// Source.
        source_id: String,
        /// Constat.
        motif: String,
    },
    /// Schéma différent de celui de cette version.
    Schema {
        /// Empreinte attendue (hexadécimal).
        attendue: &'static str,
        /// Empreinte de la base (hexadécimal).
        obtenue: String,
    },
}

impl AnomalieDemarrage {
    /// Champ `nature` du JET `ANOMALIE_INTEGRITE`.
    #[must_use]
    pub const fn nature(&self) -> &'static str {
        match self {
            AnomalieDemarrage::Parametre { .. } | AnomalieDemarrage::Role { .. } => "CONFIGURATION",
            AnomalieDemarrage::Droit { .. }
            | AnomalieDemarrage::Trigger { .. }
            | AnomalieDemarrage::Schema { .. } => "SCHEMA",
            AnomalieDemarrage::Tete { .. } => "INVARIANT",
        }
    }

    /// Suite à donner.
    #[must_use]
    pub const fn suite(&self) -> SuiteDemarrage {
        match self {
            AnomalieDemarrage::Parametre { .. } | AnomalieDemarrage::Role { .. } => {
                SuiteDemarrage::RefuserDemarrage
            }
            _ => SuiteDemarrage::BloquerEcritures,
        }
    }
}

impl fmt::Display for AnomalieDemarrage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnomalieDemarrage::Parametre {
                nom,
                attendu,
                obtenu,
            } => write!(f, "paramètre {nom} = {obtenu}, {attendu} attendu"),
            AnomalieDemarrage::Role { role, motif } => write!(f, "rôle {role} : {motif}"),
            AnomalieDemarrage::Droit { table, privilege } => {
                write!(f, "droit {privilege} sur {table}, en ajout seul")
            }
            AnomalieDemarrage::Trigger { table, motif } => write!(f, "{table} : {motif}"),
            AnomalieDemarrage::Tete { source_id, motif } => write!(f, "{source_id} : {motif}"),
            AnomalieDemarrage::Schema { attendue, obtenue } => {
                write!(f, "schéma {obtenue}, {attendue} attendu")
            }
        }
    }
}

/// Résultat du contrôle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RapportDemarrage {
    /// Anomalies, vide si la base est conforme.
    pub anomalies: Vec<AnomalieDemarrage>,
    /// Empreinte du schéma de la base.
    pub empreinte_schema: Empreinte512,
}

impl RapportDemarrage {
    /// Suite la plus stricte ; `None` : base conforme.
    #[must_use]
    pub fn suite(&self) -> Option<SuiteDemarrage> {
        let refus = |a: &AnomalieDemarrage| a.suite() == SuiteDemarrage::RefuserDemarrage;
        if self.anomalies.iter().any(refus) {
            Some(SuiteDemarrage::RefuserDemarrage)
        } else if self.anomalies.is_empty() {
            None
        } else {
            Some(SuiteDemarrage::BloquerEcritures)
        }
    }
}

/// Longueur maximale du détail inscrit au JET ; le journal technique porte la liste entière.
const DETAIL_MAX: usize = 1_000;

/// Rôles de la session (connexion et courant) qui ont plus que le moindre privilège (INA § 3.2).
const ROLES: &str = "SELECT r.rolname::text, m.motif FROM pg_roles r \
     CROSS JOIN LATERAL (VALUES \
       (r.rolsuper, 'superutilisateur'), \
       (r.rolbypassrls, 'BYPASSRLS'), \
       (r.rolcreaterole, 'CREATEROLE'), \
       (r.rolreplication, 'REPLICATION'), \
       (NOT r.rolsuper AND EXISTS (SELECT 1 FROM pg_class c \
          WHERE c.relnamespace IN ('fiscal'::regnamespace, 'referentiel'::regnamespace) \
            AND pg_has_role(r.oid, c.relowner, 'MEMBER')), \
        'propriétaire des tables fiscales, ou membre de leur propriétaire')) AS m (vrai, motif) \
     WHERE r.rolname IN (current_user, session_user) AND m.vrai ORDER BY 1, 2";

/// Droits de modification du rôle courant. Un superutilisateur les a tous : déjà signalé.
const DROITS: &str = "SELECT c.oid::regclass::text, p.privilege FROM pg_class c \
     CROSS JOIN (VALUES ('UPDATE'), ('DELETE'), ('TRUNCATE'), ('TRIGGER')) AS p (privilege) \
     WHERE c.relnamespace IN ('fiscal'::regnamespace, 'referentiel'::regnamespace) \
       AND c.relkind IN ('r','p') \
       AND NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) \
       AND has_table_privilege(c.oid, p.privilege) ORDER BY 1, 2";

/// Triggers inactifs (contraintes comprises) et tables, partitions comprises, sans protection
/// contre UPDATE (16), DELETE (8) ou TRUNCATE (32).
const TRIGGERS: &str = "SELECT t.tgrelid::regclass::text, 'trigger ' || t.tgname || ' inactif' \
       FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
       WHERE c.relnamespace IN ('fiscal'::regnamespace, 'referentiel'::regnamespace) \
         AND t.tgenabled NOT IN ('O','A') \
     UNION ALL \
     SELECT c.oid::regclass::text, 'aucun trigger ' || o.nom FROM pg_class c \
       CROSS JOIN (VALUES (16, 'UPDATE'), (8, 'DELETE'), (32, 'TRUNCATE')) AS o (bit, nom) \
       WHERE c.relnamespace IN ('fiscal'::regnamespace, 'referentiel'::regnamespace) \
         AND c.relkind IN ('r','p') \
         AND NOT EXISTS (SELECT 1 FROM pg_trigger t WHERE t.tgrelid = c.oid \
               AND NOT t.tgisinternal AND t.tgtype & 2 = 2 AND t.tgtype & o.bit = o.bit) \
     ORDER BY 1, 2";

/// Registre monotone comparé à la fin réelle de chaque chaîne et de chaque numérotation.
const TETES: &str = "SELECT t.source_id, 'tête du registre à ' || t.dernier_seq \
         || ', chaîne à ' || coalesce(i.seq, 0) FROM fiscal.tete_chaine t \
       JOIN fiscal.source s ON s.source_id = t.source_id \
       LEFT JOIN LATERAL (SELECT seq, hash FROM fiscal.chaine_index \
         WHERE source_id = t.source_id ORDER BY seq DESC LIMIT 1) i ON true \
       WHERE t.dernier_seq <> coalesce(i.seq, 0) \
          OR t.dernier_hash <> coalesce(i.hash, s.genese_hash) \
     UNION ALL \
     SELECT s.source_id, 'aucune tête dans le registre' FROM fiscal.source s \
       WHERE NOT EXISTS (SELECT 1 FROM fiscal.tete_chaine t WHERE t.source_id = s.source_id) \
     UNION ALL \
     SELECT t.source_id, 'compteur ' || t.type_enr || ' à ' || t.dernier_num_doc \
         || ', chaîne à ' || coalesce(i.num_doc, 0) FROM fiscal.tete_compteur t \
       LEFT JOIN LATERAL (SELECT num_doc FROM fiscal.chaine_index \
         WHERE source_id = t.source_id AND type_enr = t.type_enr \
         ORDER BY num_doc DESC LIMIT 1) i ON true \
       WHERE t.dernier_num_doc <> coalesce(i.num_doc, 0) \
     ORDER BY 1, 2";

/// Description canonique du schéma, une ligne par objet : tables, colonnes, contraintes, index,
/// triggers et leur état, fonctions, droits autres que la lecture. Les partitions, créées au fil
/// du temps, et le nom du propriétaire, propre à l'installation, n'y figurent pas.
const DESCRIPTION: &str = "WITH n AS (SELECT oid, nspname FROM pg_namespace \
       WHERE nspname IN ('fiscal','referentiel')), \
     c AS (SELECT c.*, n.nspname || '.' || c.relname AS nom FROM pg_class c \
       JOIN n ON n.oid = c.relnamespace WHERE NOT c.relispartition) \
     SELECT ligne FROM ( \
       SELECT concat_ws(' ', 'relation', c.nom, c.relkind, c.relpersistence, \
           pg_get_partkeydef(c.oid), CASE WHEN c.relkind = 'v' THEN pg_get_viewdef(c.oid) END) \
           AS ligne FROM c WHERE c.relkind <> 'i' AND c.relkind <> 'I' \
       UNION ALL SELECT concat_ws(' ', 'colonne', c.nom, a.attnum, a.attname, \
           format_type(a.atttypid, a.atttypmod), a.attnotnull, a.attidentity, a.attgenerated, \
           pg_get_expr(d.adbin, d.adrelid)) FROM c JOIN pg_attribute a ON a.attrelid = c.oid \
           LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum \
           WHERE c.relkind IN ('r','p') AND a.attnum > 0 AND NOT a.attisdropped \
       UNION ALL SELECT concat_ws(' ', 'contrainte', c.nom, k.conname, k.convalidated, \
           pg_get_constraintdef(k.oid)) FROM c JOIN pg_constraint k ON k.conrelid = c.oid \
           WHERE k.contype IN ('c','f','p','u','x') AND k.conparentid = 0 \
       UNION ALL SELECT concat_ws(' ', 'index', c.nom, i.indisvalid, pg_get_indexdef(c.oid)) \
           FROM c JOIN pg_index i ON i.indexrelid = c.oid \
       UNION ALL SELECT concat_ws(' ', 'trigger', c.nom, t.tgenabled, pg_get_triggerdef(t.oid)) \
           FROM c JOIN pg_trigger t ON t.tgrelid = c.oid WHERE NOT t.tgisinternal \
       UNION ALL SELECT concat_ws(' ', 'fonction', p.oid::regprocedure, p.prosecdef, \
           p.provolatile, p.proisstrict, p.proconfig, p.prosrc) \
           FROM pg_proc p JOIN n ON n.oid = p.pronamespace \
       UNION ALL SELECT concat_ws(' ', 'droit', c.nom, \
           CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE x.grantee::regrole::text END, \
           x.privilege_type, x.is_grantable) \
           FROM c CROSS JOIN LATERAL aclexplode(c.relacl) x \
           WHERE x.grantee <> c.relowner AND x.privilege_type <> 'SELECT' \
       UNION ALL SELECT concat_ws(' ', 'droit', p.oid::regprocedure, \
           CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE x.grantee::regrole::text END, \
           x.privilege_type, x.is_grantable) \
           FROM pg_proc p JOIN n ON n.oid = p.pronamespace \
           CROSS JOIN LATERAL aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) x \
           WHERE x.grantee <> p.proowner \
     ) s ORDER BY ligne COLLATE \"C\"";

impl DepotPg {
    /// Contrôle la base avant de servir : paramètres de durabilité, rôle, droits, triggers,
    /// registre monotone et empreinte du schéma. Lecture seule, sous le rôle applicatif réel. Une
    /// erreur signifie que le contrôle n'a pas pu se faire : à traiter comme un refus.
    pub async fn controler_demarrage(&self) -> Result<RapportDemarrage, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        // Les définitions rendues par PostgreSQL dépendent du chemin de recherche.
        sqlx::query("SET LOCAL search_path = pg_catalog")
            .execute(&mut *tx)
            .await?;
        let mut anomalies = Vec::new();
        for (nom, admis) in PARAMETRES {
            let obtenu: String = sqlx::query_scalar("SELECT current_setting($1)")
                .bind(nom)
                .fetch_one(&mut *tx)
                .await?;
            if !admis.contains(&obtenu.as_str()) {
                anomalies.push(AnomalieDemarrage::Parametre {
                    nom,
                    attendu: admis.first().copied().unwrap_or_default(),
                    obtenu,
                });
            }
        }
        for (role, motif) in couples(&mut tx, ROLES).await? {
            anomalies.push(AnomalieDemarrage::Role { role, motif });
        }
        for (table, privilege) in couples(&mut tx, DROITS).await? {
            anomalies.push(AnomalieDemarrage::Droit { table, privilege });
        }
        for (table, motif) in couples(&mut tx, TRIGGERS).await? {
            anomalies.push(AnomalieDemarrage::Trigger { table, motif });
        }
        for (source_id, motif) in couples(&mut tx, TETES).await? {
            anomalies.push(AnomalieDemarrage::Tete { source_id, motif });
        }
        let description: Vec<String> = sqlx::query_scalar(DESCRIPTION).fetch_all(&mut *tx).await?;
        if description.is_empty() {
            return Err(donnee("schéma fiscal absent : migrations non appliquées"));
        }
        let empreinte_schema = sha512(description.join("\n").as_bytes());
        let obtenue = empreinte_schema.en_hex();
        if obtenue != EMPREINTE_SCHEMA {
            anomalies.push(AnomalieDemarrage::Schema {
                attendue: EMPREINTE_SCHEMA,
                obtenue,
            });
        }
        tx.commit().await?;
        for a in &anomalies {
            tracing::error!(nature = a.nature(), anomalie = %a, "contrôle de démarrage");
        }
        Ok(RapportDemarrage {
            anomalies,
            empreinte_schema,
        })
    }

    /// Inscrit les anomalies du démarrage au JET de la chaîne serveur, en un seul
    /// `ANOMALIE_INTEGRITE` (INA § 3.2 règle 3) dont la `nature` est celle de l'anomalie la plus
    /// grave. Un redémarrage en boucle sur la même anomalie n'en ajoute pas d'autre. `false` :
    /// rien à inscrire, déjà inscrit, ou chaîne pas encore enrôlée.
    pub async fn inscrire_anomalies_demarrage(
        &self,
        serveur: &ChaineServeur,
        rapport: &RapportDemarrage,
        maintenant: Horodatage,
    ) -> Result<bool, ErreurDepot> {
        let refus = |a: &&AnomalieDemarrage| a.suite() == SuiteDemarrage::RefuserDemarrage;
        let Some(principale) = rapport
            .anomalies
            .iter()
            .find(refus)
            .or(rapport.anomalies.first())
        else {
            return Ok(false);
        };
        if self.tete(serveur.source_id()).await?.is_none() {
            return Ok(false);
        }
        let toutes: Vec<String> = rapport.anomalies.iter().map(ToString::to_string).collect();
        let detail: String = toutes.join(" ; ").chars().take(DETAIL_MAX).collect();
        let evenement = serveur.evenement(
            CodeJet::AnomalieIntegrite,
            maintenant,
            vec![
                ("nature", ValeurCanonique::chaine(principale.nature())),
                (
                    "source",
                    ValeurCanonique::chaine(serveur.source_id().as_str()),
                ),
                ("detail", ValeurCanonique::chaine(&detail)),
            ],
        )?;
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let deja = dernier_jet(&mut tx, serveur.source_id())
            .await?
            .is_some_and(|d| d.code == evenement.code && d.details == evenement.details);
        if deja {
            return Ok(false);
        }
        self.jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        tx.commit().await?;
        Ok(true)
    }
}

async fn couples(
    tx: &mut Transaction<'_, Postgres>,
    requete: &'static str,
) -> Result<Vec<(String, String)>, ErreurDepot> {
    Ok(sqlx::query_as(requete).fetch_all(&mut **tx).await?)
}
