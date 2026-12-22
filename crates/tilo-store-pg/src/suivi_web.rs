// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Exploitation d'un site de vente en ligne (F-WEB-01 à F-WEB-04, migration 0014) : textes
//! obligatoires, secrets des pages de suivi, alertes, paiements à relire, effacement des
//! coordonnées. Rien n'est fiscal ; tout est en ajout seul, sauf les coordonnées (RGPD).

use sqlx::Row;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{en_hex, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::Horodatage;

use crate::borne::aleatoire;
use crate::vente_en_ligne::{CommandeWeb, refus};
use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee, operateur};

/// Table citée par le JET `PARAM_MODIFIE` des textes d'un site.
const TABLE_MENTIONS: &str = "web.site_mentions";
/// Longueur maximale d'un texte (caractères).
const TEXTE_MAX: usize = 100_000;
/// Secrets de suivi délivrés au plus pour une commande : un à la création, un par renvoi.
const SECRETS_MAX: i64 = 10;
/// Lignes rendues au plus par une lecture.
pub const PAGE: i64 = 500;

/// Textes sans lesquels le site reste fermé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextesSite {
    /// Mentions légales.
    pub mentions_legales: String,
    /// Conditions générales de vente.
    pub conditions_vente: String,
    /// Information sur les allergènes, due avant l'achat à distance (LEG-CAT-17).
    pub information_allergenes: String,
}

/// Nature d'une alerte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NatureAlerte {
    /// Le prestataire a accepté un autre montant : rien n'est vendu, à rembourser.
    MontantDifferent,
    /// Second paiement d'une commande déjà vendue, à rembourser.
    PaiementEnDouble,
    /// Paiement accepté après l'expiration : vente honorée, créneau peut-être en surcharge.
    PaiementApresExpiration,
    /// Commande au retrait encaissée par deux postes : un des deux tickets est à annuler.
    DoubleEncaissement,
    /// Ticket d'un poste pour une commande annulée, expirée ou payée en ligne : à annuler ou à
    /// régulariser.
    TicketSansCommande,
    /// Paiement dont le prestataire ne donne pas l'issue : à vérifier auprès de lui. Sa relecture
    /// automatique s'arrête ; une acceptation annoncée ensuite reste honorée.
    PaiementSansIssue,
}

impl NatureAlerte {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            NatureAlerte::MontantDifferent => "MONTANT_DIFFERENT",
            NatureAlerte::PaiementEnDouble => "PAIEMENT_EN_DOUBLE",
            NatureAlerte::PaiementApresExpiration => "PAIEMENT_APRES_EXPIRATION",
            NatureAlerte::DoubleEncaissement => "DOUBLE_ENCAISSEMENT",
            NatureAlerte::TicketSansCommande => "TICKET_SANS_COMMANDE",
            NatureAlerte::PaiementSansIssue => "PAIEMENT_SANS_ISSUE",
        }
    }

    fn depuis_code(code: &str) -> Option<Self> {
        [
            NatureAlerte::MontantDifferent,
            NatureAlerte::PaiementEnDouble,
            NatureAlerte::PaiementApresExpiration,
            NatureAlerte::DoubleEncaissement,
            NatureAlerte::TicketSansCommande,
            NatureAlerte::PaiementSansIssue,
        ]
        .into_iter()
        .find(|n| n.code() == code)
    }
}

/// Suite donnée à une alerte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuiteAlerte {
    /// Remboursement demandé au prestataire.
    RemboursementDemande,
    /// Remboursement confirmé.
    Remboursee,
    /// Remboursement refusé : à traiter à la main.
    RemboursementRefuse,
    /// Traitée par le personnel.
    Traitee,
}

impl SuiteAlerte {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            SuiteAlerte::RemboursementDemande => "REMBOURSEMENT_DEMANDE",
            SuiteAlerte::Remboursee => "REMBOURSEE",
            SuiteAlerte::RemboursementRefuse => "REMBOURSEMENT_REFUSE",
            SuiteAlerte::Traitee => "TRAITEE",
        }
    }
}

/// Alerte d'un site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlerteWeb {
    /// Identifiant.
    pub alerte_id: i64,
    /// Nature.
    pub nature: NatureAlerte,
    /// Commande.
    pub commande_id: String,
    /// Transaction du prestataire, ou ticket en trop.
    pub reference: String,
    /// Montant de la commande (centimes).
    pub montant_attendu: i64,
    /// Montant rapporté (centimes).
    pub montant_recu: i64,
    /// Suites inscrites (codes), dans l'ordre.
    pub suites: Vec<String>,
}

const ALERTES: &str = "SELECT a.alerte_id, a.nature, a.commande_id::text AS commande_id, \
    a.reference, a.montant_attendu, a.montant_recu, \
    ARRAY(SELECT s.suite FROM web.alerte_suivi s WHERE s.alerte_id = a.alerte_id \
          ORDER BY s.horodatage, s.suite) AS suites FROM web.alerte a WHERE a.site = $1";

/// Débits `i` de la commande `c` du site `$1`, d'issue `INCONNUE` et sans issue connue depuis.
macro_rules! sans_issue {
    () => {
        "web.paiement u JOIN web.paiement i ON i.transaction_id = u.transaction_id \
           AND i.phase = 'INITIEE' AND i.sens = 'DEBIT' \
         JOIN web.commande c ON c.commande_id = i.commande_id \
         WHERE c.site = $1 AND u.phase = 'INCONNUE' \
           AND NOT EXISTS (SELECT 1 FROM web.paiement p \
                 WHERE p.transaction_id = i.transaction_id \
                   AND p.phase IN ('ACCEPTEE','REFUSEE','ANNULEE','ABANDONNEE')) \
           AND NOT EXISTS (SELECT 1 FROM web.alerte m WHERE m.reference = i.transaction_id \
                 AND m.nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE'))"
    };
}

fn alerte_depuis(l: &sqlx::postgres::PgRow) -> Result<AlerteWeb, ErreurDepot> {
    let nature: String = l.try_get("nature")?;
    Ok(AlerteWeb {
        alerte_id: l.try_get("alerte_id")?,
        nature: NatureAlerte::depuis_code(&nature)
            .ok_or_else(|| donnee(format!("nature d'alerte {nature}")))?,
        commande_id: l.try_get("commande_id")?,
        reference: l.try_get("reference")?,
        montant_attendu: l.try_get("montant_attendu")?,
        montant_recu: l.try_get("montant_recu")?,
        suites: l.try_get("suites")?,
    })
}

/// Lève une alerte ; sans effet si elle l'est déjà.
pub(crate) async fn inscrire_alerte<'e>(
    executeur: impl sqlx::PgExecutor<'e>,
    nature: NatureAlerte,
    commande: &CommandeWeb,
    reference: &str,
    montant_recu: i64,
    maintenant: Horodatage,
) -> Result<(), ErreurDepot> {
    let r = sqlx::query(
        "INSERT INTO web.alerte (nature, site, commande_id, reference, montant_attendu, \
         montant_recu, horodatage) VALUES ($1, $2, $3::uuid, $4, $5, $6, $7::timestamptz) \
         ON CONFLICT (nature, reference) DO NOTHING",
    )
    .bind(nature.code())
    .bind(&commande.site)
    .bind(&commande.commande_id)
    .bind(reference)
    .bind(commande.total_ttc)
    .bind(montant_recu)
    .bind(maintenant.en_rfc3339())
    .execute(executeur)
    .await?;
    if r.rows_affected() > 0 {
        tracing::warn!(nature = nature.code(), site = %commande.site,
            commande = %commande.commande_id, reference, montant_recu,
            attendu = commande.total_ttc, "alerte de vente en ligne");
    }
    Ok(())
}

impl DepotPg {
    /// Enregistre une version des textes d'un site ; JET `PARAM_MODIFIE` de la chaîne serveur dans
    /// la même transaction (TECH-JET-01). Rend le numéro de version.
    pub async fn definir_textes_site(
        &self,
        serveur: &ChaineServeur,
        site: &str,
        textes: &TextesSite,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<u32, ErreurDepot> {
        self.definir_textes_site_depuis(serveur, site, textes, None, auteur, maintenant)
            .await
    }

    /// Comme [`DepotPg::definir_textes_site`], seulement si la version courante est `attendue`
    /// (0 : textes jamais définis) ; sinon [`ErreurDepot::VersionPerimee`]. `None` : aucun contrôle.
    pub async fn definir_textes_site_depuis(
        &self,
        serveur: &ChaineServeur,
        site: &str,
        textes: &TextesSite,
        attendue: Option<u32>,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<u32, ErreurDepot> {
        let champs = [
            &textes.mentions_legales,
            &textes.conditions_vente,
            &textes.information_allergenes,
        ];
        if champs
            .iter()
            .any(|t| t.trim().is_empty() || t.chars().count() > TEXTE_MAX)
        {
            return Err(refus(
                "mentions légales, conditions de vente et allergènes obligatoires, \
                 100 000 caractères au plus chacun",
            ));
        }
        let contenu = serde_json::json!({
            "site": site,
            "mentions_legales": textes.mentions_legales,
            "conditions_vente": textes.conditions_vente,
            "information_allergenes": textes.information_allergenes,
        });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut tx = self.pool.begin().await?;
        // Le verrou de la chaîne serveur sérialise aussi les versions.
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let connu: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM web.site WHERE site = $1)")
                .bind(site)
                .fetch_one(&mut *tx)
                .await?;
        if !connu {
            return Err(refus(format!("site {site} inconnu")));
        }
        let version: i32 = sqlx::query_scalar(
            "SELECT coalesce(max(version), 0) + 1 FROM web.site_mentions WHERE site = $1",
        )
        .bind(site)
        .fetch_one(&mut *tx)
        .await?;
        crate::exiger_version(
            || format!("textes du site {site}"),
            attendue,
            u32::try_from(version.saturating_sub(1)).map_err(donnee)?,
        )?;
        let operation = if version == 1 {
            "CREATION"
        } else {
            "MODIFICATION"
        };
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_MENTIONS)),
                ("id", ValeurCanonique::chaine(site)),
                ("version", ValeurCanonique::Entier(i64::from(version))),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([(
                        "operation",
                        ValeurCanonique::chaine(operation),
                    )])]),
                ),
                ("auteur", auteur.en_valeur()),
            ],
        )?;
        evenement.operateur = Some(operateur(auteur));
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        sqlx::query(
            "INSERT INTO web.site_mentions (site, version, mentions_legales, conditions_vente, \
             information_allergenes, hash_contenu, cree_le, auteur, jet_seq) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::timestamptz, $8, $9)",
        )
        .bind(site)
        .bind(version)
        .bind(&textes.mentions_legales)
        .bind(&textes.conditions_vente)
        .bind(&textes.information_allergenes)
        .bind(&hash_contenu)
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(enr.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        u32::try_from(version).map_err(donnee)
    }

    /// Textes courants d'un site ; `None` : jamais définis.
    pub async fn textes_site(&self, site: &str) -> Result<Option<TextesSite>, ErreurDepot> {
        sqlx::query(
            "SELECT mentions_legales, conditions_vente, information_allergenes \
             FROM web.site_mentions WHERE site = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(site)
        .fetch_optional(&self.pool)
        .await?
        .map(|l| {
            Ok(TextesSite {
                mentions_legales: l.try_get("mentions_legales")?,
                conditions_vente: l.try_get("conditions_vente")?,
                information_allergenes: l.try_get("information_allergenes")?,
            })
        })
        .transpose()
    }

    /// Établissement et libellé d'un site ouvert aux commandes ; `None` : inconnu ou fermé.
    pub async fn site_actif(&self, site: &str) -> Result<Option<(String, String)>, ErreurDepot> {
        let l: Option<(String, String, bool)> = sqlx::query_as(
            "SELECT etablissement, libelle, actif FROM web.site WHERE site = $1 \
             ORDER BY version DESC LIMIT 1",
        )
        .bind(site)
        .fetch_optional(&self.pool)
        .await?;
        Ok(l.and_then(|(e, libelle, actif)| actif.then_some((e, libelle))))
    }

    /// Délivre un secret de suivi (256 bits aléatoires) : seule son empreinte SHA-512 est
    /// stockée. `None` : trop de secrets déjà délivrés pour cette commande.
    pub async fn delivrer_secret_suivi(
        &self,
        commande_id: &str,
        maintenant: Horodatage,
    ) -> Result<Option<String>, ErreurDepot> {
        let secret = en_hex(&aleatoire::<32>()?);
        let r = sqlx::query(
            "INSERT INTO web.commande_suivi (empreinte, commande_id, cree_le) \
             SELECT $1, $2::uuid, $3::timestamptz \
             WHERE (SELECT count(*) FROM web.commande_suivi WHERE commande_id = $2::uuid) < $4",
        )
        .bind(sha512(secret.as_bytes()).octets().as_slice())
        .bind(commande_id)
        .bind(maintenant.en_rfc3339())
        .bind(SECRETS_MAX)
        .execute(&self.pool)
        .await?;
        Ok((r.rows_affected() == 1).then_some(secret))
    }

    /// Commande d'un site, si le secret est l'un des siens. Une commande inconnue et un secret
    /// faux ne se distinguent pas.
    pub async fn commande_web_suivie(
        &self,
        site: &str,
        commande_id: &str,
        secret: &str,
    ) -> Result<Option<CommandeWeb>, ErreurDepot> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT commande_id::text FROM web.commande_suivi WHERE empreinte = $1",
        )
        .bind(sha512(secret.as_bytes()).octets().as_slice())
        .fetch_optional(&self.pool)
        .await?;
        match id {
            Some(id) if id.eq_ignore_ascii_case(commande_id) => self.commande_web(site, &id).await,
            _ => Ok(None),
        }
    }

    /// Lève une alerte (sans effet si elle l'est déjà).
    pub async fn lever_alerte_web(
        &self,
        nature: NatureAlerte,
        commande: &CommandeWeb,
        reference: &str,
        montant_recu: i64,
        maintenant: Horodatage,
    ) -> Result<(), ErreurDepot> {
        inscrire_alerte(
            &self.pool,
            nature,
            commande,
            reference,
            montant_recu,
            maintenant,
        )
        .await
    }

    /// Inscrit une suite d'alerte (sans effet si elle l'est déjà).
    pub async fn suivre_alerte_web(
        &self,
        alerte_id: i64,
        suite: SuiteAlerte,
        acteur: &str,
        detail: Option<&str>,
        maintenant: Horodatage,
    ) -> Result<(), ErreurDepot> {
        let detail: Option<String> = detail.map(|d| d.chars().take(200).collect());
        sqlx::query(
            "INSERT INTO web.alerte_suivi (alerte_id, suite, horodatage, acteur, detail) \
             VALUES ($1, $2, $3::timestamptz, $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(alerte_id)
        .bind(suite.code())
        .bind(maintenant.en_rfc3339())
        .bind(acteur)
        .bind(detail.filter(|d| !d.is_empty()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Alertes d'un site que le personnel n'a pas marquées traitées, des plus anciennes aux plus
    /// récentes.
    pub async fn alertes_web(&self, site: &str) -> Result<Vec<AlerteWeb>, ErreurDepot> {
        self.lire_alertes(site, "'TRAITEE'", "").await
    }

    /// Alertes dont le remboursement n'a pas encore d'issue.
    pub async fn alertes_web_a_rembourser(
        &self,
        site: &str,
    ) -> Result<Vec<AlerteWeb>, ErreurDepot> {
        self.lire_alertes(
            site,
            "'TRAITEE','REMBOURSEE','REMBOURSEMENT_REFUSE'",
            "AND a.nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE')",
        )
        .await
    }

    async fn lire_alertes(
        &self,
        site: &str,
        suites_closes: &'static str,
        filtre: &'static str,
    ) -> Result<Vec<AlerteWeb>, ErreurDepot> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "{ALERTES} {filtre} AND NOT EXISTS (SELECT 1 FROM web.alerte_suivi s \
             WHERE s.alerte_id = a.alerte_id AND s.suite IN ({suites_closes})) \
             ORDER BY a.alerte_id LIMIT {PAGE}"
        )))
        .bind(site)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(alerte_depuis)
        .collect()
    }

    /// Paiements ouverts d'une commande depuis sa création.
    pub async fn nombre_paiements_web(&self, commande_id: &str) -> Result<i64, ErreurDepot> {
        Ok(sqlx::query_scalar(
            "SELECT count(*) FROM web.paiement WHERE commande_id = $1::uuid \
             AND phase = 'INITIEE' AND sens = 'DEBIT'",
        )
        .bind(commande_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Paiements qui ont une phase scellée mais dont la suite manque, acceptations d'abord :
    ///
    /// - acceptation dont la vente n'est pas scellée, ou second paiement accepté sans alerte :
    ///   **sans limite d'âge**, le client est débité (LEG-CHAMP-04) ;
    /// - issue `INCONNUE` à préciser : ouverte depuis `depuis`, ou plus ancienne tant que l'alerte
    ///   `PAIEMENT_SANS_ISSUE` n'est pas levée ([`DepotPg::signaler_paiements_sans_issue`]).
    pub async fn paiements_web_a_relire(
        &self,
        site: &str,
        depuis: Horodatage,
    ) -> Result<Vec<String>, ErreurDepot> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT t.transaction_id FROM ( \
               SELECT p.transaction_id, p.horodatage, 0 AS ordre FROM web.paiement p \
               JOIN web.commande c ON c.commande_id = p.commande_id \
               WHERE c.site = $1 AND p.phase = 'ACCEPTEE' AND p.sens = 'DEBIT' \
                 AND NOT EXISTS (SELECT 1 FROM web.alerte a WHERE a.reference = p.transaction_id \
                       AND a.nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE')) \
                 AND p.commande_id = ANY (ARRAY( \
                       SELECT g.commande_id FROM web.paiement g \
                       WHERE g.phase = 'ACCEPTEE' AND g.sens = 'DEBIT' \
                         AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                               WHERE e.commande_id = g.commande_id AND e.etat = 'PAYEE') \
                       UNION ALL \
                       SELECT g.commande_id FROM web.paiement g \
                       WHERE g.phase = 'ACCEPTEE' AND g.sens = 'DEBIT' \
                       GROUP BY g.commande_id HAVING count(*) > 1 AND count(*) > 1 + (SELECT count(*) \
                         FROM web.alerte a WHERE a.commande_id = g.commande_id \
                           AND a.nature = 'PAIEMENT_EN_DOUBLE'))) \
               UNION ALL \
               SELECT i.transaction_id, i.horodatage, 1 FROM ",
            sans_issue!(),
            " AND (i.horodatage >= $2::timestamptz OR NOT EXISTS (SELECT 1 FROM web.alerte a \
                   WHERE a.reference = i.transaction_id AND a.nature = 'PAIEMENT_SANS_ISSUE')) \
             ) t ORDER BY t.ordre, t.horodatage, t.transaction_id LIMIT $3"
        ))
        .bind(site)
        .bind(depuis.en_rfc3339())
        .bind(PAGE)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Lève l'alerte `PAIEMENT_SANS_ISSUE` des paiements ouverts avant `limite` et toujours
    /// `INCONNUE` : à appeler **après** leur relecture, qu'elle arrête. Rend le nombre d'alertes
    /// levées.
    pub async fn signaler_paiements_sans_issue(
        &self,
        site: &str,
        limite: Horodatage,
        maintenant: Horodatage,
    ) -> Result<u64, ErreurDepot> {
        let n = sqlx::query(concat!(
            "INSERT INTO web.alerte (nature, site, commande_id, reference, montant_attendu, \
             montant_recu, horodatage) \
             SELECT 'PAIEMENT_SANS_ISSUE', c.site, c.commande_id, i.transaction_id, i.montant, 0, \
               $3::timestamptz FROM ",
            sans_issue!(),
            " AND i.horodatage < $2::timestamptz ON CONFLICT (nature, reference) DO NOTHING"
        ))
        .bind(site)
        .bind(limite.en_rfc3339())
        .bind(maintenant.en_rfc3339())
        .execute(&self.pool)
        .await?
        .rows_affected();
        if n > 0 {
            tracing::warn!(site, alertes = n, "paiements en ligne sans issue");
        }
        Ok(n)
    }

    /// Efface les coordonnées devenues inutiles (RGPD) : commande close avant `limite` ou, si elle
    /// n'a jamais été close, créneau de retrait passé avant `limite`. Rend le nombre d'effacements.
    pub async fn effacer_clients_web_avant(
        &self,
        site: &str,
        limite: Horodatage,
    ) -> Result<u64, ErreurDepot> {
        Ok(sqlx::query(
            "DELETE FROM web.commande_client k USING web.commande c, web.creneau_reservation r, \
             LATERAL (SELECT e.etat, e.horodatage FROM web.commande_etat e \
                      WHERE e.commande_id = c.commande_id ORDER BY e.rang DESC LIMIT 1) d \
             WHERE c.commande_id = k.commande_id AND r.commande_id = c.commande_id \
               AND c.site = $1 \
               AND CASE WHEN d.etat IN ('RETIREE','EXPIREE','ANNULEE') THEN d.horodatage \
                        ELSE r.fin END <= $2::timestamptz",
        )
        .bind(site)
        .bind(limite.en_rfc3339())
        .execute(&self.pool)
        .await?
        .rows_affected())
    }
}
