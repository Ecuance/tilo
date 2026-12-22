// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vente en ligne (F-WEB-01 à F-WEB-04, migration 0012) : sites, créneaux de retrait, commandes.
//!
//! - **Site** : paramètres versionnés (établissement, ouverture, règles de créneaux), inscrits au
//!   JET de la chaîne serveur (`PARAM_MODIFIE`, TECH-JET-01) dans la même transaction.
//! - **Commande** : donnée non fiscale en ajout seul. Son contenu est figé à la réception (prix,
//!   taux, `jeu_hash`, instant) ; son état est une suite d'événements de rang contigu. Les
//!   changements d'une commande sont sérialisés par un verrou consultatif de transaction.
//! - **Vente** : `PAYEE`, et l'annulation d'une vente payée, ne s'inscrivent qu'avec leur ticket
//!   scellé, par [`crate::source_serveur`] ; [`DepotPg::changer_etat_commande_web`] les refuse.
//! - **Créneaux** : capacité par établissement ; réservation sous verrou, dans la transaction qui
//!   crée la commande. `EXPIREE` ou `ANNULEE` libère la place.
//! - **Coordonnées** : table à part, seule effaçable (RGPD) ; elles n'entrent dans aucune
//!   empreinte.
//!
//! Ordre des verrous : tête de `WEB-<site>`, puis commande, puis créneaux, puis tête `SRV-*`.

use sqlx::{Postgres, Row, Transaction};
use tilo_domain::commandes_table::{
    LIGNES_MAX_COMMANDE, LigneCommandeTableDto, LigneDemandeeDto, RefTicketDto,
};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::borne::{uuid_v4, uuid_valide};
use crate::{ChaineServeur, DepotPg, ErreurDepot, donnee, operateur};

/// Délai de paiement : au-delà, une commande sans paiement accepté expire (conception, partie 1).
pub const EXPIRATION_PAIEMENT_MS: i64 = 15 * 60_000;

/// Commandes rendues au plus par [`DepotPg::commandes_web_a_expirer`].
const EXPIRATIONS_MAX: i64 = 500;

/// Commandes simultanément en attente de paiement en ligne, par site : au-delà, un robot
/// viderait les créneaux.
pub const EN_PAIEMENT_MAX: i64 = 50;

/// Commandes à payer au retrait, créneau non passé, par site.
pub const AU_RETRAIT_MAX: i64 = 200;

/// Commandes non payées d'un même téléphone, créneau non passé.
pub const PAR_TELEPHONE_MAX: i64 = 3;

/// Table citée par le JET `PARAM_MODIFIE` d'un site.
const TABLE_SITE: &str = "web.site";

pub(crate) fn refus(detail: impl Into<String>) -> ErreurDepot {
    ErreurDepot::VenteEnLigne(detail.into())
}

/// État d'une commande en ligne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EtatCommandeWeb {
    /// Paiement en ligne attendu.
    EnPaiement,
    /// Payée en ligne : ticket scellé dans `WEB-<site>`.
    Payee,
    /// À payer au retrait : aucune écriture fiscale en ligne (D-FON-03 b).
    PayeeARetirer,
    /// En préparation.
    EnPreparation,
    /// Prête.
    Prete,
    /// Remise au client.
    Retiree,
    /// Paiement non reçu à temps : créneau libéré.
    Expiree,
    /// Annulée.
    Annulee,
}

impl EtatCommandeWeb {
    const TOUS: [EtatCommandeWeb; 8] = [
        EtatCommandeWeb::EnPaiement,
        EtatCommandeWeb::Payee,
        EtatCommandeWeb::PayeeARetirer,
        EtatCommandeWeb::EnPreparation,
        EtatCommandeWeb::Prete,
        EtatCommandeWeb::Retiree,
        EtatCommandeWeb::Expiree,
        EtatCommandeWeb::Annulee,
    ];

    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            EtatCommandeWeb::EnPaiement => "EN_PAIEMENT",
            EtatCommandeWeb::Payee => "PAYEE",
            EtatCommandeWeb::PayeeARetirer => "PAYEE_A_RETIRER",
            EtatCommandeWeb::EnPreparation => "EN_PREPARATION",
            EtatCommandeWeb::Prete => "PRETE",
            EtatCommandeWeb::Retiree => "RETIREE",
            EtatCommandeWeb::Expiree => "EXPIREE",
            EtatCommandeWeb::Annulee => "ANNULEE",
        }
    }

    /// État lu depuis son code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|e| e.code() == code)
    }

    /// Transition permise, sans retour. La remise peut sauter la préparation : elle est constatée
    /// au comptoir, que la cuisine ait ou non marqué la commande. `EXPIREE → PAYEE` : un paiement accepté après
    /// l'expiration est scellé et honoré. Une commande en paiement n'est pas annulée, elle expire :
    /// un paiement peut encore aboutir.
    #[must_use]
    pub const fn transition_permise(self, suivant: Self) -> bool {
        use EtatCommandeWeb as E;
        matches!(
            (self, suivant),
            (E::EnPaiement, E::Payee | E::Expiree)
                | (E::Expiree, E::Payee)
                | (E::Payee | E::PayeeARetirer, E::EnPreparation)
                | (E::EnPreparation, E::Prete)
                | (
                    E::Payee | E::PayeeARetirer | E::EnPreparation | E::Prete,
                    E::Retiree
                )
                | (
                    E::Payee | E::PayeeARetirer | E::EnPreparation | E::Prete | E::Retiree,
                    E::Annulee
                )
        )
    }

    /// Commande close : ses coordonnées peuvent être effacées.
    #[must_use]
    pub const fn est_close(self) -> bool {
        matches!(
            self,
            EtatCommandeWeb::Retiree | EtatCommandeWeb::Expiree | EtatCommandeWeb::Annulee
        )
    }
}

/// Mode de paiement d'une commande en ligne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModePaiementWeb {
    /// En ligne : vente scellée par le poste virtuel.
    EnLigne,
    /// Au retrait : vente scellée par le poste de caisse.
    AuRetrait,
}

impl ModePaiementWeb {
    /// Code stable.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            ModePaiementWeb::EnLigne => "EN_LIGNE",
            ModePaiementWeb::AuRetrait => "AU_RETRAIT",
        }
    }
}

/// Règle de créneaux d'un jour de la semaine (heures locales de l'établissement, en minutes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegleCreneau {
    /// Jour ISO : 1 (lundi) à 7 (dimanche).
    pub jour_semaine: u8,
    /// Ouverture (minutes depuis minuit).
    pub debut_min: u16,
    /// Fermeture (minutes depuis minuit, 1440 au plus).
    pub fin_min: u16,
    /// Durée d'un créneau (5 à 240 minutes).
    pub duree_min: u16,
    /// Commandes par créneau.
    pub capacite: u16,
    /// Délai minimal entre la commande et le début du créneau (minutes).
    pub delai_min: u16,
}

/// Paramètres d'un site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionSite {
    /// Code du site (`[A-Z0-9]`, 16 caractères au plus) : source fiscale `WEB-<site>`.
    pub site: String,
    /// Établissement qui prépare et remet les commandes (figé à la première version).
    pub etablissement: String,
    /// Libellé.
    pub libelle: String,
    /// Site ouvert aux commandes.
    pub actif: bool,
    /// Règles de créneaux.
    pub creneaux: Vec<RegleCreneau>,
}

/// Version enregistrée d'un site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteWeb {
    /// Paramètres.
    pub definition: DefinitionSite,
    /// Version courante.
    pub version: u32,
    /// Position du JET `PARAM_MODIFIE` dans la chaîne serveur.
    pub jet_seq: u64,
}

/// Créneau de retrait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Creneau {
    /// Début (UTC).
    pub debut: Horodatage,
    /// Fin exclue (UTC).
    pub fin: Horodatage,
}

/// Créneau ouvert et places restantes (au moins une).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreneauLibre {
    /// Créneau.
    pub creneau: Creneau,
    /// Places restantes.
    pub places: u32,
}

/// Coordonnées du client (donnée personnelle, effaçable).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientWeb {
    /// Nom donné pour le retrait.
    pub nom: String,
    /// Téléphone (`+` facultatif, 6 à 15 chiffres).
    pub telephone: String,
}

/// Clé d'un envoi de commande : UUID tiré par le site, liée au contenu **demandé** (articles,
/// quantités, créneau, mode de paiement). Les coordonnées n'y entrent pas : l'empreinte n'est pas
/// effaçable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleCommandeWeb {
    cle: String,
    contenu: Empreinte512,
}

impl CleCommandeWeb {
    /// Clé `cle` (UUID) d'une demande.
    pub fn nouvelle(
        cle: &str,
        demandes: &[LigneDemandeeDto],
        creneau_debut: Horodatage,
        mode: ModePaiementWeb,
    ) -> Result<Self, ErreurDepot> {
        if !uuid_valide(cle) {
            return Err(refus("clé de commande invalide (UUID attendu)"));
        }
        let contenu = serde_json::json!({
            "lignes": demandes,
            "creneau": creneau_debut.en_rfc3339(),
            "mode": mode.code(),
        });
        Ok(CleCommandeWeb {
            cle: cle.to_ascii_lowercase(),
            contenu: sha512(contenu.to_string().as_bytes()),
        })
    }
}

/// Commande à enregistrer, déjà calculée par `tilo-carte` à `recue_le` / `tz_min`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NouvelleCommandeWeb {
    /// Site.
    pub site: String,
    /// Clé d'envoi.
    pub cle: CleCommandeWeb,
    /// Mode de paiement.
    pub mode: ModePaiementWeb,
    /// Lignes calculées (prix et taux figés).
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total TTC (centimes).
    pub total_ttc: i64,
    /// Racine du jeu de catalogue (hexadécimal).
    pub jeu_hash: String,
    /// Début du créneau de retrait.
    pub creneau_debut: Horodatage,
    /// Coordonnées.
    pub client: ClientWeb,
    /// Instant du calcul et de la commande.
    pub recue_le: Horodatage,
    /// Décalage local à cet instant (minutes).
    pub tz_min: i16,
}

/// Issue d'un envoi de commande.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceptionCommandeWeb {
    /// Commande enregistrée, créneau réservé.
    Nouvelle(CommandeWeb),
    /// Renvoi d'une commande déjà enregistrée (même clé, même contenu).
    DejaRecue(CommandeWeb),
    /// Clé déjà employée pour un autre contenu.
    CleReutilisee,
    /// Créneau complet, fermé ou trop proche.
    CreneauIndisponible,
    /// Trop de commandes non payées pour ce site ou ce téléphone.
    Limite,
}

/// Commande en ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandeWeb {
    /// Identifiant (UUID version 4).
    pub commande_id: String,
    /// Numéro d'affichage (non fiscal).
    pub numero: i64,
    /// Site.
    pub site: String,
    /// Établissement.
    pub etablissement: String,
    /// Mode de paiement.
    pub mode: ModePaiementWeb,
    /// Lignes figées.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total TTC (centimes).
    pub total_ttc: i64,
    /// Racine du jeu de catalogue.
    pub jeu_hash: String,
    /// Instant du calcul.
    pub recue_le: Horodatage,
    /// Décalage local à cet instant (minutes).
    pub tz_min: i16,
    /// Créneau de retrait.
    pub creneau: Creneau,
    /// État courant.
    pub etat: EtatCommandeWeb,
    /// Ticket de la vente : poste virtuel si elle est payée en ligne, poste de caisse au retrait.
    pub ticket: Option<RefTicketDto>,
    /// Ticket d'annulation, s'il existe.
    pub annulation: Option<RefTicketDto>,
    /// Coordonnées, tant qu'elles ne sont pas effacées.
    pub client: Option<ClientWeb>,
}

/// Instant en texte RFC 3339 UTC, à la milliseconde (forme relue par [`horodatage`]).
macro_rules! utc {
    ($e:literal) => {
        concat!(
            "to_char(",
            $e,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
        )
    };
}
pub(crate) use utc;

pub(crate) const SELECTION_COMMANDE: &str = concat!(
    "SELECT c.commande_id::text AS commande_id, c.numero, c.site, c.etablissement, \
     c.mode_paiement, c.lignes::text AS lignes, c.total_ttc, c.jeu_hash, c.tz_min, ",
    utc!("c.recue_le"),
    " AS recue_le, ",
    utc!("r.debut"),
    " AS creneau_debut, ",
    utc!("r.fin"),
    " AS creneau_fin, p.nom, p.telephone, \
     (SELECT e.etat FROM web.commande_etat e WHERE e.commande_id = c.commande_id \
        ORDER BY e.rang DESC LIMIT 1) AS etat, \
     (SELECT e.ticket::text FROM web.commande_etat e WHERE e.commande_id = c.commande_id \
        AND e.etat IN ('PAYEE','RETIREE') AND e.ticket IS NOT NULL ORDER BY e.rang LIMIT 1) \
        AS ticket, \
     (SELECT e.ticket::text FROM web.commande_etat e WHERE e.commande_id = c.commande_id \
        AND e.etat = 'ANNULEE') AS annulation \
     FROM web.commande c \
     JOIN web.creneau_reservation r ON r.commande_id = c.commande_id \
     LEFT JOIN web.commande_client p ON p.commande_id = c.commande_id "
);

pub(crate) fn horodatage(
    ligne: &sqlx::postgres::PgRow,
    colonne: &str,
) -> Result<Horodatage, ErreurDepot> {
    let texte: String = ligne.try_get(colonne)?;
    Horodatage::depuis_rfc3339(&texte).map_err(donnee)
}

fn reference(
    ligne: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<RefTicketDto>, ErreurDepot> {
    let texte: Option<String> = ligne.try_get(col)?;
    texte
        .map(|t| serde_json::from_str(&t))
        .transpose()
        .map_err(donnee)
}

pub(crate) fn commande_depuis(ligne: &sqlx::postgres::PgRow) -> Result<CommandeWeb, ErreurDepot> {
    let lignes: String = ligne.try_get("lignes")?;
    let etat: String = ligne.try_get("etat")?;
    let mode: String = ligne.try_get("mode_paiement")?;
    let nom: Option<String> = ligne.try_get("nom")?;
    let telephone: Option<String> = ligne.try_get("telephone")?;
    Ok(CommandeWeb {
        commande_id: ligne.try_get("commande_id")?,
        numero: ligne.try_get("numero")?,
        site: ligne.try_get("site")?,
        etablissement: ligne.try_get("etablissement")?,
        mode: match mode.as_str() {
            "EN_LIGNE" => ModePaiementWeb::EnLigne,
            "AU_RETRAIT" => ModePaiementWeb::AuRetrait,
            autre => return Err(donnee(format!("mode de paiement inconnu : {autre}"))),
        },
        lignes: serde_json::from_str(&lignes).map_err(donnee)?,
        total_ttc: ligne.try_get("total_ttc")?,
        jeu_hash: ligne.try_get("jeu_hash")?,
        recue_le: horodatage(ligne, "recue_le")?,
        tz_min: ligne.try_get("tz_min")?,
        creneau: Creneau {
            debut: horodatage(ligne, "creneau_debut")?,
            fin: horodatage(ligne, "creneau_fin")?,
        },
        etat: EtatCommandeWeb::depuis_code(&etat)
            .ok_or_else(|| donnee(format!("état de commande inconnu : {etat}")))?,
        ticket: reference(ligne, "ticket")?,
        annulation: reference(ligne, "annulation")?,
        client: nom
            .zip(telephone)
            .map(|(nom, telephone)| ClientWeb { nom, telephone }),
    })
}

/// Verrou consultatif de transaction sur un objet du schéma `web`.
async fn verrouiller(
    tx: &mut Transaction<'_, Postgres>,
    nature: &str,
    id: &str,
) -> Result<(), ErreurDepot> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("web.{nature}:{}", id.to_ascii_lowercase()))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Commande relue dans la transaction, sous son verrou.
pub(crate) async fn commande_verrouillee(
    tx: &mut Transaction<'_, Postgres>,
    commande_id: &str,
) -> Result<Option<CommandeWeb>, ErreurDepot> {
    if !uuid_valide(commande_id) {
        return Ok(None);
    }
    verrouiller(tx, "commande", commande_id).await?;
    let sql = format!("{SELECTION_COMMANDE} WHERE c.commande_id = $1::uuid");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(commande_id)
        .fetch_optional(&mut **tx)
        .await?
        .as_ref()
        .map(commande_depuis)
        .transpose()
}

/// Vrai si un débit de la commande est accepté (phase scellée dans la chaîne du site).
async fn debit_accepte(
    tx: &mut Transaction<'_, Postgres>,
    commande_id: &str,
) -> Result<bool, ErreurDepot> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM web.paiement WHERE commande_id = $1::uuid \
         AND phase = 'ACCEPTEE' AND sens = 'DEBIT')",
    )
    .bind(commande_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Ajoute l'état `suivant` à une commande verrouillée par [`commande_verrouillee`].
pub(crate) async fn ajouter_etat(
    tx: &mut Transaction<'_, Postgres>,
    commande: &CommandeWeb,
    suivant: EtatCommandeWeb,
    acteur: &str,
    motif: Option<&str>,
    ticket: Option<&RefTicketDto>,
    maintenant: Horodatage,
) -> Result<(), ErreurDepot> {
    if !commande.etat.transition_permise(suivant) {
        return Err(refus(format!(
            "transition {} → {} refusée",
            commande.etat.code(),
            suivant.code()
        )));
    }
    let ticket = ticket
        .map(serde_json::to_string)
        .transpose()
        .map_err(donnee)?;
    sqlx::query(
        "INSERT INTO web.commande_etat (commande_id, rang, etat, horodatage, acteur, motif, ticket) \
         SELECT $1::uuid, max(rang) + 1, $2, $3::timestamptz, $4, $5, $6::jsonb \
         FROM web.commande_etat WHERE commande_id = $1::uuid",
    )
    .bind(&commande.commande_id)
    .bind(suivant.code())
    .bind(maintenant.en_rfc3339())
    .bind(acteur)
    .bind(motif)
    .bind(ticket)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Créneaux ouverts du site le jour local `jour` : règles de la version courante, délai minimal
/// écoulé, places restantes. Les réservations des commandes expirées ou annulées ne comptent pas ;
/// la capacité est celle de l'établissement, tous sites confondus.
///
/// `v.debut > c.debut - 5 heures` borne la lecture par l'index : un créneau dure au plus 240 min de
/// l'horloge locale, soit 300 min réelles la nuit du passage à l'heure d'hiver.
const CRENEAUX: &str = concat!(
    "WITH s AS (SELECT site, version, etablissement, fuseau, actif FROM web.site \
                WHERE site = $1 ORDER BY version DESC LIMIT 1), \
     c AS (SELECT s.etablissement, r.capacite, r.delai_min, \
             ($2::date + make_interval(mins => m)) AT TIME ZONE s.fuseau AS debut, \
             ($2::date + make_interval(mins => m + r.duree_min)) AT TIME ZONE s.fuseau AS fin \
           FROM s JOIN web.creneau_regle r ON r.site = s.site AND r.version = s.version \
           CROSS JOIN LATERAL generate_series(r.debut_min, r.fin_min - r.duree_min, r.duree_min) m \
           WHERE s.actif AND r.jour_semaine = extract(isodow FROM $2::date)), \
     o AS (SELECT c.debut, c.fin, c.capacite - (SELECT count(*) FROM web.creneau_reservation v \
             WHERE v.etablissement = c.etablissement AND v.debut < c.fin AND v.fin > c.debut \
               AND v.debut > c.debut - interval '5 hours' \
               AND (SELECT e.etat FROM web.commande_etat e WHERE e.commande_id = v.commande_id \
                    ORDER BY e.rang DESC LIMIT 1) NOT IN ('EXPIREE','ANNULEE')) AS places \
           FROM c WHERE c.debut >= $3::timestamptz + make_interval(mins => c.delai_min)) \
     SELECT ",
    utc!("o.debut"),
    " AS debut, ",
    utc!("o.fin"),
    " AS fin, o.places::bigint AS places FROM o WHERE o.places > 0 ORDER BY o.debut"
);

fn creneau_depuis(ligne: &sqlx::postgres::PgRow) -> Result<CreneauLibre, ErreurDepot> {
    let places: i64 = ligne.try_get("places")?;
    Ok(CreneauLibre {
        creneau: Creneau {
            debut: horodatage(ligne, "debut")?,
            fin: horodatage(ligne, "fin")?,
        },
        places: u32::try_from(places).map_err(donnee)?,
    })
}

fn code_valide(code: &str) -> bool {
    (1..=16).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn controler_definition(d: &DefinitionSite) -> Result<(), ErreurDepot> {
    if !code_valide(&d.site) || !code_valide(&d.etablissement) {
        return Err(refus(
            "site ou établissement invalide ([A-Z0-9], 16 caractères au plus)",
        ));
    }
    let libelle = d.libelle.trim();
    if libelle.is_empty() || libelle.chars().count() > 80 {
        return Err(refus("libellé obligatoire, 80 caractères au plus"));
    }
    for (i, r) in d.creneaux.iter().enumerate() {
        let valide = (1..=7).contains(&r.jour_semaine)
            && r.debut_min < 1440
            && r.fin_min <= 1440
            && (5..=240).contains(&r.duree_min)
            && r.debut_min.saturating_add(r.duree_min) <= r.fin_min
            && (1..=1000).contains(&r.capacite)
            && r.delai_min <= 10_080;
        if !valide {
            return Err(refus(format!(
                "règle de créneaux {} invalide",
                i.saturating_add(1)
            )));
        }
        let chevauche = d.creneaux.iter().take(i).any(|p| {
            p.jour_semaine == r.jour_semaine && p.debut_min < r.fin_min && r.debut_min < p.fin_min
        });
        if chevauche {
            return Err(refus(format!(
                "règle de créneaux {} : plage déjà couverte ce jour-là",
                i.saturating_add(1)
            )));
        }
    }
    Ok(())
}

fn controler_commande(n: &NouvelleCommandeWeb) -> Result<ClientWeb, ErreurDepot> {
    if n.lignes.is_empty() || n.lignes.len() > LIGNES_MAX_COMMANDE {
        return Err(refus(format!(
            "une commande compte de 1 à {LIGNES_MAX_COMMANDE} lignes"
        )));
    }
    let somme = n
        .lignes
        .iter()
        .try_fold(0_i64, |s, l| s.checked_add(l.total_ttc));
    if n.total_ttc <= 0 || somme != Some(n.total_ttc) {
        return Err(refus("total différent de la somme des lignes, ou nul"));
    }
    if Empreinte512::depuis_hex(&n.jeu_hash).is_err() {
        return Err(refus("racine de catalogue invalide"));
    }
    let nom = n.client.nom.trim();
    if nom.is_empty() || nom.chars().count() > 80 {
        return Err(refus("nom obligatoire, 80 caractères au plus"));
    }
    let telephone: String = n
        .client
        .telephone
        .chars()
        .filter(|c| !matches!(c, ' ' | '.' | '-' | '(' | ')'))
        .collect();
    let chiffres = telephone.strip_prefix('+').unwrap_or(&telephone);
    if !(6..=15).contains(&chiffres.len()) || !chiffres.bytes().all(|b| b.is_ascii_digit()) {
        return Err(refus("téléphone invalide"));
    }
    Ok(ClientWeb {
        nom: nom.to_owned(),
        telephone,
    })
}

impl DepotPg {
    /// Crée un site ou en ajoute une version (paramètres et règles de créneaux entières) ; JET
    /// `PARAM_MODIFIE` de la chaîne serveur dans la même transaction (TECH-JET-01).
    pub async fn definir_site(
        &self,
        serveur: &ChaineServeur,
        definition: &DefinitionSite,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<SiteWeb, ErreurDepot> {
        self.definir_site_depuis(serveur, definition, None, auteur, maintenant)
            .await
    }

    /// Comme [`DepotPg::definir_site`], seulement si la version courante est `attendue` (0 : site
    /// absent) ; sinon [`ErreurDepot::VersionPerimee`]. `None` : aucun contrôle.
    pub async fn definir_site_depuis(
        &self,
        serveur: &ChaineServeur,
        definition: &DefinitionSite,
        attendue: Option<u32>,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<SiteWeb, ErreurDepot> {
        controler_definition(definition)?;
        let libelle = definition.libelle.trim();
        let regles: Vec<serde_json::Value> = definition
            .creneaux
            .iter()
            .map(|r| {
                serde_json::json!({
                    "jour_semaine": r.jour_semaine, "debut_min": r.debut_min,
                    "fin_min": r.fin_min, "duree_min": r.duree_min,
                    "capacite": r.capacite, "delai_min": r.delai_min,
                })
            })
            .collect();
        let contenu = serde_json::json!({
            "site": definition.site,
            "etablissement": definition.etablissement,
            "libelle": libelle,
            "actif": definition.actif,
            "fuseau": "Europe/Paris",
            "creneaux": regles,
        });
        let hash_contenu = sha512(contenu.to_string().as_bytes()).en_hex();
        let mut tx = self.pool.begin().await?;
        // Le verrou de la chaîne serveur sérialise aussi les versions du site.
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let precedente: Option<(i32, String)> = sqlx::query_as(
            "SELECT version, etablissement FROM web.site WHERE site = $1 \
             ORDER BY version DESC LIMIT 1",
        )
        .bind(&definition.site)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((_, e)) = &precedente
            && *e != definition.etablissement
        {
            return Err(refus(format!(
                "le site {} est rattaché à {e} : son établissement est figé",
                definition.site
            )));
        }
        let courante = precedente.as_ref().map_or(0, |(v, _)| *v);
        crate::exiger_version(
            || format!("site {}", definition.site),
            attendue,
            u32::try_from(courante).map_err(donnee)?,
        )?;
        let version = courante
            .checked_add(1)
            .ok_or_else(|| donnee("version de site hors plage"))?;
        let operation = if precedente.is_some() {
            "MODIFICATION"
        } else {
            "CREATION"
        };
        let nb_regles = i64::try_from(definition.creneaux.len()).map_err(donnee)?;
        let mut evenement = serveur.evenement(
            CodeJet::ParamModifie,
            maintenant,
            vec![
                ("domaine", ValeurCanonique::chaine("PARAMETRE")),
                ("table", ValeurCanonique::chaine(TABLE_SITE)),
                ("id", ValeurCanonique::chaine(&definition.site)),
                ("version", ValeurCanonique::Entier(i64::from(version))),
                ("hash_contenu", ValeurCanonique::chaine(&hash_contenu)),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([
                        ("operation", ValeurCanonique::chaine(operation)),
                        (
                            "etablissement",
                            ValeurCanonique::chaine(&definition.etablissement),
                        ),
                        ("libelle", ValeurCanonique::chaine(libelle)),
                        (
                            "actif",
                            ValeurCanonique::chaine(if definition.actif { "OUI" } else { "NON" }),
                        ),
                        ("nb_regles_creneaux", ValeurCanonique::Entier(nb_regles)),
                    ])]),
                ),
                ("auteur", auteur.en_valeur()),
            ],
        )?;
        evenement.operateur = Some(operateur(auteur));
        let enr = self
            .jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        let jet_seq = enr.en_tete.seq.get();
        sqlx::query(
            "INSERT INTO web.site (site, version, etablissement, libelle, actif, fuseau, \
             hash_contenu, cree_le, auteur, jet_seq) \
             VALUES ($1, $2, $3, $4, $5, 'Europe/Paris', $6, $7::timestamptz, $8, $9)",
        )
        .bind(&definition.site)
        .bind(version)
        .bind(&definition.etablissement)
        .bind(libelle)
        .bind(definition.actif)
        .bind(&hash_contenu)
        .bind(maintenant.en_rfc3339())
        .bind(auteur.libelle())
        .bind(crate::vers_i64(jet_seq)?)
        .execute(&mut *tx)
        .await?;
        for (rang, r) in (1_i32..).zip(&definition.creneaux) {
            sqlx::query(
                "INSERT INTO web.creneau_regle (site, version, rang, jour_semaine, debut_min, \
                 fin_min, duree_min, capacite, delai_min) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(&definition.site)
            .bind(version)
            .bind(rang)
            .bind(i16::from(r.jour_semaine))
            .bind(i32::from(r.debut_min))
            .bind(i32::from(r.fin_min))
            .bind(i32::from(r.duree_min))
            .bind(i32::from(r.capacite))
            .bind(i32::from(r.delai_min))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        tracing::info!(site = %definition.site, version, jet_seq, "site défini (JET PARAM_MODIFIE)");
        Ok(SiteWeb {
            definition: DefinitionSite {
                libelle: libelle.to_owned(),
                ..definition.clone()
            },
            version: u32::try_from(version).map_err(donnee)?,
            jet_seq,
        })
    }

    /// Créneaux ouverts du site au jour local `jour`, avec leurs places restantes.
    pub async fn creneaux_libres(
        &self,
        site: &str,
        jour: DateMetier,
        maintenant: Horodatage,
    ) -> Result<Vec<CreneauLibre>, ErreurDepot> {
        sqlx::query(CRENEAUX)
            .bind(site)
            .bind(jour.en_texte())
            .bind(maintenant.en_rfc3339())
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(creneau_depuis)
            .collect()
    }

    /// Commande déjà reçue sous cette clé ; `None` si la clé est nouvelle pour ce site. À
    /// consulter avant le calcul : un renvoi reste reconnu même si la carte a changé.
    pub async fn commande_web_deja_recue(
        &self,
        site: &str,
        cle: &CleCommandeWeb,
    ) -> Result<Option<ReceptionCommandeWeb>, ErreurDepot> {
        let connue: Option<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT commande_id::text, contenu_hash FROM web.commande \
             WHERE site = $1 AND cle_client = $2::uuid",
        )
        .bind(site)
        .bind(&cle.cle)
        .fetch_optional(&self.pool)
        .await?;
        let Some((id, contenu)) = connue else {
            return Ok(None);
        };
        if contenu != cle.contenu.octets() {
            return Ok(Some(ReceptionCommandeWeb::CleReutilisee));
        }
        self.commande_web(site, &id)
            .await?
            .map(|c| Some(ReceptionCommandeWeb::DejaRecue(c)))
            .ok_or_else(|| donnee("commande enregistrée introuvable"))
    }

    /// Enregistre une commande et réserve sa place dans le créneau, ou rien. Renvoi de la même
    /// clé : commande d'origine, sans seconde réservation.
    pub async fn creer_commande_web(
        &self,
        nouvelle: &NouvelleCommandeWeb,
    ) -> Result<ReceptionCommandeWeb, ErreurDepot> {
        let client = controler_commande(nouvelle)?;
        let commande_id = uuid_v4()?;
        let instant = nouvelle.recue_le.en_rfc3339();
        let mut tx = self.pool.begin().await?;
        // Renvois simultanés d'une même clé sérialisés.
        let cle = format!("{}:{}", nouvelle.site, nouvelle.cle.cle);
        verrouiller(&mut tx, "cle", &cle).await?;
        let connue: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM web.commande WHERE site = $1 AND cle_client = $2::uuid)",
        )
        .bind(&nouvelle.site)
        .bind(&nouvelle.cle.cle)
        .fetch_one(&mut *tx)
        .await?;
        if connue {
            tx.rollback().await?;
            return self
                .commande_web_deja_recue(&nouvelle.site, &nouvelle.cle)
                .await?
                .ok_or_else(|| donnee("commande enregistrée introuvable"));
        }
        let site: Option<(i32, String, bool)> = sqlx::query_as(
            "SELECT version, etablissement, actif FROM web.site WHERE site = $1 \
             ORDER BY version DESC LIMIT 1",
        )
        .bind(&nouvelle.site)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((version, etablissement, true)) = site else {
            return Err(refus(format!("site {} inconnu ou fermé", nouvelle.site)));
        };
        // Places de l'établissement comptées et prises sous le même verrou.
        verrouiller(&mut tx, "creneaux", &etablissement).await?;
        let jour: String = sqlx::query_scalar(
            "SELECT to_char($2::timestamptz AT TIME ZONE fuseau, 'YYYY-MM-DD') FROM web.site \
             WHERE site = $1 AND version = $3",
        )
        .bind(&nouvelle.site)
        .bind(nouvelle.creneau_debut.en_rfc3339())
        .bind(version)
        .fetch_one(&mut *tx)
        .await?;
        if self.trop_de_commandes(&mut tx, nouvelle, &client).await? {
            tracing::warn!(site = %nouvelle.site, "commande en ligne refusée : limite atteinte");
            return Ok(ReceptionCommandeWeb::Limite);
        }
        let creneau = sqlx::query(CRENEAUX)
            .bind(&nouvelle.site)
            .bind(&jour)
            .bind(&instant)
            .fetch_all(&mut *tx)
            .await?
            .iter()
            .map(creneau_depuis)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .find(|c| c.creneau.debut == nouvelle.creneau_debut);
        let Some(CreneauLibre { creneau, .. }) = creneau else {
            return Ok(ReceptionCommandeWeb::CreneauIndisponible);
        };
        sqlx::query(
            "INSERT INTO web.commande (commande_id, site, site_version, etablissement, \
             mode_paiement, lignes, total_ttc, jeu_hash, recue_le, tz_min, cle_client, \
             contenu_hash) VALUES ($1::uuid, $2, $3, $4, $5, $6::jsonb, $7, $8, $9::timestamptz, \
             $10, $11::uuid, $12)",
        )
        .bind(&commande_id)
        .bind(&nouvelle.site)
        .bind(version)
        .bind(&etablissement)
        .bind(nouvelle.mode.code())
        .bind(serde_json::to_string(&nouvelle.lignes).map_err(donnee)?)
        .bind(nouvelle.total_ttc)
        .bind(&nouvelle.jeu_hash)
        .bind(&instant)
        .bind(nouvelle.tz_min)
        .bind(&nouvelle.cle.cle)
        .bind(nouvelle.cle.contenu.octets().as_slice())
        .execute(&mut *tx)
        .await?;
        let premier = match nouvelle.mode {
            ModePaiementWeb::EnLigne => EtatCommandeWeb::EnPaiement,
            ModePaiementWeb::AuRetrait => EtatCommandeWeb::PayeeARetirer,
        };
        sqlx::query(
            "INSERT INTO web.commande_etat (commande_id, rang, etat, horodatage, acteur) \
             VALUES ($1::uuid, 1, $2, $3::timestamptz, $4)",
        )
        .bind(&commande_id)
        .bind(premier.code())
        .bind(&instant)
        .bind(format!("SITE:{}", nouvelle.site))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO web.creneau_reservation (commande_id, etablissement, debut, fin) \
             VALUES ($1::uuid, $2, $3::timestamptz, $4::timestamptz)",
        )
        .bind(&commande_id)
        .bind(&etablissement)
        .bind(creneau.debut.en_rfc3339())
        .bind(creneau.fin.en_rfc3339())
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO web.commande_client (commande_id, nom, telephone) \
             VALUES ($1::uuid, $2, $3)",
        )
        .bind(&commande_id)
        .bind(&client.nom)
        .bind(&client.telephone)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.commande_web(&nouvelle.site, &commande_id)
            .await?
            .map(ReceptionCommandeWeb::Nouvelle)
            .ok_or_else(|| donnee("commande enregistrée introuvable"))
    }

    /// Bornes des commandes non payées, comptées sous le verrou des créneaux de l'établissement.
    async fn trop_de_commandes(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        n: &NouvelleCommandeWeb,
        client: &ClientWeb,
    ) -> Result<bool, ErreurDepot> {
        let (du_mode, du_telephone): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE c.mode_paiement = $2), \
                    count(*) FILTER (WHERE k.telephone = $3) \
             FROM web.commande c JOIN web.creneau_reservation r ON r.commande_id = c.commande_id \
             LEFT JOIN web.commande_client k ON k.commande_id = c.commande_id \
             WHERE c.site = $1 AND r.fin > $4::timestamptz \
               AND r.debut > $4::timestamptz - interval '5 hours' \
               AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                     WHERE e.commande_id = c.commande_id \
                       AND e.etat IN ('PAYEE','RETIREE','EXPIREE','ANNULEE'))",
        )
        .bind(&n.site)
        .bind(n.mode.code())
        .bind(&client.telephone)
        .bind(n.recue_le.en_rfc3339())
        .fetch_one(&mut **tx)
        .await?;
        let max = match n.mode {
            ModePaiementWeb::EnLigne => EN_PAIEMENT_MAX,
            ModePaiementWeb::AuRetrait => AU_RETRAIT_MAX,
        };
        if du_mode.saturating_mul(5) >= max.saturating_mul(4) {
            tracing::warn!(site = %n.site, mode = n.mode.code(), en_cours = du_mode, plafond = max,
                "commandes non payées proches du plafond du site : vérifier qu'elles sont réelles");
        }
        Ok(du_mode >= max || du_telephone >= PAR_TELEPHONE_MAX)
    }

    /// Commande d'un site (jamais celle d'un autre site).
    pub async fn commande_web(
        &self,
        site: &str,
        commande_id: &str,
    ) -> Result<Option<CommandeWeb>, ErreurDepot> {
        if !uuid_valide(commande_id) {
            return Ok(None);
        }
        let sql = format!("{SELECTION_COMMANDE} WHERE c.commande_id = $1::uuid AND c.site = $2");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(commande_id)
            .bind(site)
            .fetch_optional(&self.pool)
            .await?
            .as_ref()
            .map(commande_depuis)
            .transpose()
    }

    /// Ajoute un état **non fiscal** (préparation, retrait, expiration, annulation motivée d'une
    /// commande à payer au retrait). `None` : commande inconnue de ce site. Le même état est
    /// accepté sans écriture (relance).
    ///
    /// `PAYEE`, et l'annulation d'une commande payée en ligne, sont refusés ici : ils
    /// s'inscrivent avec leur ticket scellé, dans la même transaction (LEG-INALT-02). La remise
    /// d'une commande à payer au retrait aussi ([`DepotPg::encaisser_retrait`]).
    pub async fn changer_etat_commande_web(
        &self,
        site: &str,
        commande_id: &str,
        suivant: EtatCommandeWeb,
        acteur: &str,
        motif: Option<&str>,
        maintenant: Horodatage,
    ) -> Result<Option<CommandeWeb>, ErreurDepot> {
        if suivant == EtatCommandeWeb::Payee {
            return Err(refus(
                "PAYEE ne s'inscrit qu'avec le ticket scellé de la vente en ligne",
            ));
        }
        let motif = motif.map(str::trim).filter(|m| !m.is_empty());
        if motif.is_some_and(|m| m.chars().count() > 200)
            || (suivant == EtatCommandeWeb::Annulee && motif.is_none())
        {
            return Err(refus(
                "motif obligatoire pour une annulation, 200 caractères au plus",
            ));
        }
        let mut tx = self.pool.begin().await?;
        let Some(commande) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.site == site)
        else {
            return Ok(None);
        };
        if commande.etat == suivant {
            return Ok(Some(commande));
        }
        if suivant == EtatCommandeWeb::Annulee && commande.mode == ModePaiementWeb::EnLigne {
            return Err(refus(
                "commande payée en ligne : l'annulation exige un ticket d'annulation scellé",
            ));
        }
        if commande.mode == ModePaiementWeb::AuRetrait {
            if suivant == EtatCommandeWeb::Retiree {
                return Err(refus(
                    "commande à payer au retrait : la remise cite le ticket du poste",
                ));
            }
            if suivant == EtatCommandeWeb::Annulee {
                if commande.ticket.is_some() {
                    return Err(refus(
                        "commande encaissée par un poste : la vente s'y annule",
                    ));
                }
                crate::retrait_web::exiger_non_reservee(&mut tx, &commande).await?;
            }
        }
        // Débit accepté, vente pas encore scellée : la commande est payée, sa place reste prise.
        if suivant == EtatCommandeWeb::Expiree && debit_accepte(&mut tx, commande_id).await? {
            return Err(refus(format!(
                "commande n° {} payée : sa vente reste à sceller",
                commande.numero
            )));
        }
        ajouter_etat(&mut tx, &commande, suivant, acteur, motif, None, maintenant).await?;
        tx.commit().await?;
        self.commande_web(site, commande_id).await
    }

    /// Commandes `EN_PAIEMENT` dont le dernier paiement a été ouvert (à défaut, la commande reçue)
    /// depuis [`EXPIRATION_PAIEMENT_MS`] : couples (site, commande), des plus anciennes aux plus
    /// récentes. L'appelant interroge le prestataire avant d'inscrire `EXPIREE`. Une commande dont
    /// un débit est accepté n'expire pas : elle est payée, sa vente reste à sceller.
    pub async fn commandes_web_a_expirer(
        &self,
        maintenant: Horodatage,
    ) -> Result<Vec<(String, String)>, ErreurDepot> {
        let limite = maintenant
            .ms_unix()
            .checked_sub(EXPIRATION_PAIEMENT_MS)
            .and_then(|ms| Horodatage::depuis_ms_unix(ms).ok())
            .ok_or_else(|| donnee("instant hors plage"))?;
        // `EN_PAIEMENT` est toujours le premier état, jamais un suivant ; les rangs se suivent.
        Ok(sqlx::query_as(
            "WITH ouvertes AS MATERIALIZED (SELECT c.* FROM web.commande c \
               WHERE c.mode_paiement = 'EN_LIGNE' \
                 AND NOT EXISTS (SELECT 1 FROM web.commande_etat e \
                       WHERE e.commande_id = c.commande_id AND e.rang = 2)) \
             SELECT c.site, c.commande_id::text FROM ouvertes c \
             WHERE NOT EXISTS (SELECT 1 FROM web.paiement a \
                     WHERE a.commande_id = c.commande_id AND a.phase = 'ACCEPTEE' \
                       AND a.sens = 'DEBIT') \
               AND coalesce((SELECT max(p.horodatage) FROM web.paiement p \
                             WHERE p.commande_id = c.commande_id AND p.phase = 'INITIEE' \
                               AND p.sens = 'DEBIT'), \
                            c.recue_le) <= $1::timestamptz \
             ORDER BY c.recue_le, c.numero LIMIT $2",
        )
        .bind(limite.en_rfc3339())
        .bind(EXPIRATIONS_MAX)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Commandes de l'établissement qui occupent la cuisine, tous sites confondus : créneau
    /// réservé, pas encore prêtes. Une commande jamais retirée cesse de compter douze heures après
    /// son créneau.
    pub async fn commandes_web_en_cuisine(
        &self,
        etablissement: &str,
        maintenant: Horodatage,
    ) -> Result<Vec<CommandeWeb>, ErreurDepot> {
        self.lire_commandes(
            "r.debut > $2::timestamptz - interval '17 hours'",
            "s.etat IN ('EN_PAIEMENT','PAYEE','PAYEE_A_RETIRER','EN_PREPARATION') \
             AND s.creneau_fin::timestamptz > $2::timestamptz - interval '12 hours' \
             ORDER BY s.creneau_debut, s.numero LIMIT 500",
            etablissement,
            maintenant,
        )
        .await
    }

    /// Cinquante dernières commandes honorées ou en cours, reçues depuis `depuis`.
    pub async fn commandes_web_recentes(
        &self,
        etablissement: &str,
        depuis: Horodatage,
    ) -> Result<Vec<CommandeWeb>, ErreurDepot> {
        // Un créneau ne commence jamais avant la réception de sa commande.
        self.lire_commandes(
            "r.debut >= $2::timestamptz",
            "s.etat NOT IN ('EN_PAIEMENT','EXPIREE','ANNULEE') \
             AND s.recue_le::timestamptz >= $2::timestamptz \
             ORDER BY s.recue_le DESC, s.numero DESC LIMIT 50",
            etablissement,
            depuis,
        )
        .await
    }

    /// `creneaux` borne la lecture par l'index des créneaux ; `filtre` porte sur l'état calculé.
    async fn lire_commandes(
        &self,
        creneaux: &'static str,
        filtre: &'static str,
        etablissement: &str,
        instant: Horodatage,
    ) -> Result<Vec<CommandeWeb>, ErreurDepot> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT * FROM ({SELECTION_COMMANDE} \
               WHERE c.etablissement = $1 AND r.etablissement = $1 AND {creneaux}) s \
             WHERE {filtre}"
        )))
        .bind(etablissement)
        .bind(instant.en_rfc3339())
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(commande_depuis)
        .collect()
    }

    /// Efface les coordonnées d'une commande close (RGPD) ; la commande, ses états et la vente
    /// scellée restent. `false` : rien à effacer. Refusé tant que la commande est en cours.
    pub async fn effacer_client_web(
        &self,
        site: &str,
        commande_id: &str,
    ) -> Result<bool, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let Some(commande) = commande_verrouillee(&mut tx, commande_id)
            .await?
            .filter(|c| c.site == site)
        else {
            return Ok(false);
        };
        if !commande.etat.est_close() {
            return Err(refus(
                "coordonnées nécessaires au retrait : commande en cours",
            ));
        }
        let effacees = sqlx::query("DELETE FROM web.commande_client WHERE commande_id = $1::uuid")
            .bind(commande_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        tx.commit().await?;
        Ok(effacees > 0)
    }
}
