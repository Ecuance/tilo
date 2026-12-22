// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Factures sur demande et avoirs (F-DOC-01, F-DOC-02, F-CLI-02, TECH-EINV-02) et préparation
//! de l'e-reporting B2C (F-INT-03, TECH-EINV-04).
//!
//! - [`DepotPg::emettre_facture`] : dans **une** transaction, verrou de la tête de la chaîne
//!   serveur `SRV-<etab>` (série `FACTURE` continue, D-FAC-02), relecture des tickets (empreinte
//!   recalculée, INV-INALT-01), refus d'un ticket déjà facturé, corrigé (annulation, retour) ou
//!   de formation, construction normative par `tilo-facturation` (aucun recalcul de TVA),
//!   scellement doublement signé, projections `fiscal.facture` / `fiscal.facture_ticket` et
//!   nouvelle version de la fiche client si elle change.
//! - [`DepotPg::emettre_avoir`] : avoir total (D-FAC-06), suivi immédiatement de son miroir JET
//!   `CONTRE_PASSATION` (INV-INALT-04) ; les tickets redeviennent facturables.
//! - [`DepotPg::preparer_ereporting`] : lecture seule ; clôtures `J` et tickets de la période,
//!   rapprochement exact par `tilo-facturation::ereporting`.
//!
//! Aucune fonction de modification ni de suppression (LEG-INALT-01).

use sqlx::{Postgres, Row as _, Transaction};
use tilo_facturation::cii::{Avertissement, controler_en16931};
use tilo_facturation::construction::{
    DemandeAvoir, DemandeFacture, TicketAFacturer, construire_avoir, construire_facture,
};
use tilo_facturation::ereporting::{DemandeEreporting, LotEreporting, preparer_ereporting};
use tilo_facturation::{FactureCanonV1, NatureFacture, Partie};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, RefEnregistrement, hash_enregistrement};
use tilo_fiscal::cloture::ClotureCanonV1;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::{CodeJet, RoleRef};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{TicketCanonV1, numero_document};

use crate::{
    ChaineServeur, DepotPg, ErreurDepot, charger_enregistrement, donnee, operateur, vers_i64,
};

/// Nombre maximal de tickets sur une facture.
pub const TICKETS_MAX: usize = 200;

fn refus(detail: impl ToString) -> ErreurDepot {
    ErreurDepot::Facturation(detail.to_string())
}

/// Référence d'un ticket à facturer (source et position, ou numéro imprimé).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefTicket {
    /// Source et position dans la chaîne du poste.
    Position(String, u64),
    /// Numéro imprimé (`<etab>-<poste>-<sequence>`).
    Numero(String),
}

/// Demande de facture.
#[derive(Clone, Debug)]
pub struct DemandeFacturePg {
    /// SIREN du client.
    pub client_siren: String,
    /// Identité complète du client ; `None` : dernière fiche connue (F-CLI-02).
    pub client: Option<Partie>,
    /// Tickets à facturer.
    pub tickets: Vec<RefTicket>,
    /// Option pour la TVA d'après les débits (mention).
    pub option_debits: bool,
    /// Auteur.
    pub auteur: AuteurAction,
}

/// Facture ou avoir émis.
#[derive(Clone, Debug)]
pub struct FactureEmise {
    /// Enregistrement scellé.
    pub enregistrement: EnregistrementScelle,
    /// Canon.
    pub facture: FactureCanonV1,
    /// Écarts aux règles EN 16931 calculables (D-FAC-09), sans effet bloquant.
    pub avertissements: Vec<Avertissement>,
}

/// Facture relue (consultation).
#[derive(Clone, Debug)]
pub struct FactureLue {
    /// Enregistrement scellé (empreinte recalculée).
    pub enregistrement: EnregistrementScelle,
    /// Canon.
    pub facture: FactureCanonV1,
    /// Numéro de l'avoir qui l'annule, le cas échéant.
    pub avoir: Option<String>,
}

/// Ligne de liste des factures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeFacture {
    /// Numéro.
    pub numero: String,
    /// Nature (`FACTURE` ou `AVOIR`).
    pub nature: String,
    /// Date d'émission.
    pub date_emission: String,
    /// SIREN du client.
    pub client_siren: String,
    /// Nom du client.
    pub client_nom: String,
    /// Totaux (centimes).
    pub total_ht: i64,
    /// TVA.
    pub total_tva: i64,
    /// TTC.
    pub total_ttc: i64,
    /// Numéro de l'avoir (facture annulée) ou de la facture d'origine (avoir).
    pub lien: Option<String>,
}

/// Fuseau d'une chaîne serveur sans fiche d'établissement (établissement métropolitain).
const FUSEAU_DEFAUT: &str = "Europe/Paris";

/// Date civile de `maintenant` dans le fuseau de l'établissement émetteur (LEG-EINV-05) : une
/// facture émise à 00:30 porte la date du jour local, pas celle de la veille en UTC. Conversion
/// par la base de fuseaux de PostgreSQL (heure d'été comprise).
async fn date_civile(
    tx: &mut Transaction<'_, Postgres>,
    serveur: &ChaineServeur,
    maintenant: Horodatage,
) -> Result<DateMetier, ErreurDepot> {
    let source = serveur.source_id().as_str();
    let fuseau: Option<String> = sqlx::query_scalar(
        "SELECT fuseau FROM referentiel.etablissement_version \
         WHERE id = $1 AND valide_depuis <= $2::timestamptz \
         AND effet_au <= ($2::timestamptz AT TIME ZONE 'UTC')::date \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(source.strip_prefix("SRV-").unwrap_or(source))
    .bind(maintenant.en_rfc3339())
    .fetch_optional(&mut **tx)
    .await?;
    let fuseau = fuseau.unwrap_or_else(|| FUSEAU_DEFAUT.to_owned());
    let jour: String =
        sqlx::query_scalar("SELECT ($1::timestamptz AT TIME ZONE $2::text)::date::text")
            .bind(maintenant.en_rfc3339())
            .bind(&fuseau)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| match &e {
                // 22023 : fuseau inconnu de la base.
                sqlx::Error::Database(d) if d.code().as_deref() == Some("22023") => refus(format!(
                    "fuseau {fuseau} de l'établissement inconnu : corriger sa fiche"
                )),
                _ => e.into(),
            })?;
    DateMetier::depuis_texte(&jour).map_err(donnee)
}

/// Relit un enregistrement dans la transaction et revérifie son empreinte (INV-INALT-01).
async fn relire(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    seq: i64,
) -> Result<EnregistrementScelle, ErreurDepot> {
    let enr = charger_enregistrement(tx, source, seq).await?;
    let recalcule = hash_enregistrement(&enr.en_tete, &enr.canon).map_err(donnee)?;
    if recalcule != enr.hash {
        return Err(donnee(format!(
            "{source} seq {seq} : empreinte recalculée différente (altération, INV-INALT-01)"
        )));
    }
    Ok(enr)
}

/// Position d'un ticket désigné par son numéro imprimé.
async fn position_ticket(
    tx: &mut Transaction<'_, Postgres>,
    r: &RefTicket,
) -> Result<(String, i64), ErreurDepot> {
    match r {
        RefTicket::Position(s, q) => Ok((s.clone(), vers_i64(*q)?)),
        RefTicket::Numero(numero) => {
            // `E01-P01-00000042` → source `P-E01-P01` (ou `F-E01-P01` en formation), n° 42.
            let (prefixe, num) = numero
                .rsplit_once('-')
                .ok_or_else(|| refus(format!("numéro de ticket {numero} illisible")))?;
            let num: i64 = num
                .parse()
                .map_err(|_| refus(format!("numéro de ticket {numero} illisible")))?;
            let source = if prefixe.starts_with("F-") {
                prefixe.to_owned()
            } else {
                format!("P-{prefixe}")
            };
            let seq: Option<i64> = sqlx::query_scalar(
                "SELECT seq FROM fiscal.chaine_index WHERE source_id = $1 AND type_enr = 'TICKET' \
                 AND num_doc = $2",
            )
            .bind(&source)
            .bind(num)
            .fetch_optional(&mut **tx)
            .await?;
            let seq = seq.ok_or_else(|| refus(format!("ticket {numero} inconnu")))?;
            Ok((source, seq))
        }
    }
}

/// Vrai si un ticket de correction (annulation, retour) référence ce ticket. Projection indexée
/// `fiscal.ticket_correction`, alimentée dans la transaction d'ingestion : toute correction
/// validée avant cette lecture est vue, sans décoder les tickets sous le verrou de tête.
async fn ticket_corrige(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    seq: i64,
) -> Result<bool, ErreurDepot> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal.ticket_correction \
         WHERE origine_source_id = $1 AND origine_seq = $2)",
    )
    .bind(source)
    .bind(seq)
    .fetch_one(&mut **tx)
    .await?)
}

/// INV-INALT-09, TECH-HORO-01 : pas d'écriture antérieure au dernier enregistrement de la chaîne.
async fn controler_chronologie(
    tx: &mut Transaction<'_, Postgres>,
    serveur: &ChaineServeur,
    maintenant: Horodatage,
) -> Result<(), ErreurDepot> {
    let dernier: Option<String> = sqlx::query_scalar(
        "SELECT to_char(max(horodatage) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         FROM fiscal.enregistrement WHERE source_id = $1",
    )
    .bind(serveur.source_id().as_str())
    .fetch_one(&mut **tx)
    .await?;
    if let Some(d) = dernier
        && let Ok(d) = Horodatage::depuis_rfc3339(&d)
        && maintenant < d
    {
        return Err(refus(format!(
            "horloge antérieure au dernier enregistrement de {} (INV-INALT-09)",
            serveur.source_id()
        )));
    }
    Ok(())
}

/// Dernière fiche client connue.
async fn fiche_client(
    tx: &mut Transaction<'_, Postgres>,
    siren: &str,
) -> Result<Option<(i32, Partie)>, ErreurDepot> {
    let ligne = sqlx::query(
        "SELECT version, canon FROM referentiel.client_pro_version WHERE id = $1 \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(siren)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(l) = ligne else {
        return Ok(None);
    };
    let version: i32 = l.try_get("version")?;
    let canon: Vec<u8> = l.try_get("canon")?;
    let v = canon::decoder(&canon).map_err(donnee)?;
    Ok(Some((version, Partie::depuis_valeur(v).map_err(donnee)?)))
}

async fn inserer_projection(
    tx: &mut Transaction<'_, Postgres>,
    enr: &EnregistrementScelle,
    f: &FactureCanonV1,
) -> Result<(), ErreurDepot> {
    let source = enr.en_tete.source_id.as_str();
    let seq = vers_i64(enr.en_tete.seq.get())?;
    let origine = f
        .origine
        .as_ref()
        .map(|o| Ok::<_, ErreurDepot>((o.source_id.as_str().to_owned(), vers_i64(o.seq.get())?)))
        .transpose()?;
    sqlx::query(
        "INSERT INTO fiscal.facture (source_id, seq, numero, nature, mode, date_emission, \
         client_siren, client_nom, total_ht, total_tva, total_ttc, origine_source_id, origine_seq) \
         VALUES ($1, $2, $3, $4, $5, $6::date, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(source)
    .bind(seq)
    .bind(&f.numero)
    .bind(f.nature.code())
    .bind(f.mode.code())
    .bind(f.date_emission.en_texte())
    .bind(&f.client.siren)
    .bind(&f.client.nom)
    .bind(f.totaux.ht)
    .bind(f.totaux.tva)
    .bind(f.totaux.ttc)
    .bind(origine.as_ref().map(|o| o.0.clone()))
    .bind(origine.as_ref().map(|o| o.1))
    .execute(&mut **tx)
    .await?;
    for t in &f.tickets {
        sqlx::query(
            "INSERT INTO fiscal.facture_ticket (facture_source_id, facture_seq, ticket_source_id, \
             ticket_seq, nature) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(source)
        .bind(seq)
        .bind(t.source_id.as_str())
        .bind(vers_i64(t.seq.get())?)
        .bind(f.nature.code())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

impl DepotPg {
    /// Émet une facture sur demande pour un ou plusieurs tickets de vente (F-DOC-01).
    pub async fn emettre_facture(
        &self,
        serveur: &ChaineServeur,
        demande: &DemandeFacturePg,
        maintenant: Horodatage,
    ) -> Result<FactureEmise, ErreurDepot> {
        demande
            .auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        if demande.tickets.is_empty() || demande.tickets.len() > TICKETS_MAX {
            return Err(refus(format!("1 à {TICKETS_MAX} tickets par facture")));
        }
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        controler_chronologie(&mut tx, serveur, maintenant).await?;

        // Client : identité fournie, sinon dernière fiche (zéro ressaisie, F-CLI-02).
        let fiche = fiche_client(&mut tx, &demande.client_siren).await?;
        let client = match (&demande.client, &fiche) {
            (Some(c), _) => c.normaliser(),
            (None, Some((_, c))) => c.clone(),
            (None, None) => {
                return Err(refus(format!(
                    "client {} inconnu : raison sociale et adresse exigées",
                    demande.client_siren
                )));
            }
        };
        if client.siren != demande.client_siren {
            return Err(refus("SIREN du client incohérent"));
        }
        client.valider().map_err(refus)?;

        // Tickets : relus, vérifiés, disponibles.
        let mut tickets = Vec::with_capacity(demande.tickets.len());
        for r in &demande.tickets {
            let (source, seq) = position_ticket(&mut tx, r).await?;
            let present: Option<String> = sqlx::query_scalar(
                "SELECT type_enr FROM fiscal.chaine_index WHERE source_id = $1 AND seq = $2",
            )
            .bind(&source)
            .bind(seq)
            .fetch_optional(&mut *tx)
            .await?;
            if present.as_deref() != Some(TypeEnr::TICKET.as_str()) {
                return Err(refus(format!("{source} seq {seq} : pas un ticket")));
            }
            let enr = relire(&mut tx, &source, seq).await?;
            let ticket = TicketCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
            let numero = numero_document(&enr.en_tete.source_id, enr.en_tete.num_doc);
            let deja: Option<String> = sqlx::query_scalar(
                "SELECT f.numero FROM fiscal.facture_ticket ft JOIN fiscal.facture f \
                 ON f.source_id = ft.facture_source_id AND f.seq = ft.facture_seq \
                 WHERE ft.ticket_source_id = $1 AND ft.ticket_seq = $2 AND ft.nature = 'FACTURE' \
                 AND NOT EXISTS (SELECT 1 FROM fiscal.facture a WHERE a.origine_source_id = f.source_id \
                 AND a.origine_seq = f.seq) LIMIT 1",
            )
            .bind(&source)
            .bind(seq)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(f) = deja {
                return Err(refus(format!("ticket {numero} déjà facturé ({f})")));
            }
            if ticket_corrige(&mut tx, &source, seq).await? {
                return Err(refus(format!(
                    "ticket {numero} corrigé (annulation ou retour) : non facturable"
                )));
            }
            tickets.push(TicketAFacturer {
                source_id: enr.en_tete.source_id.clone(),
                seq: enr.en_tete.seq,
                numero,
                hash: enr.hash,
                ticket,
            });
        }

        let facture = construire_facture(DemandeFacture {
            mode: serveur.source_id().mode(),
            numero: FactureCanonV1::numero_suivant(&etat).map_err(refus)?,
            date_emission: date_civile(&mut tx, serveur, maintenant).await?,
            horodatage: maintenant,
            client: client.clone(),
            tickets,
            conditions: None,
            option_debits: demande.option_debits,
            auteur: demande.auteur.clone(),
            version_logicielle: serveur.version().clone(),
        })
        .map_err(refus)?;
        let enr = facture
            .sceller(&etat, &serveur.politique, &serveur.signataires())
            .map_err(refus)?;
        self.ajouter_serveur(&mut tx, serveur, &mut etat, &enr)
            .await?;
        inserer_projection(&mut tx, &enr, &facture).await?;

        // Nouvelle version de la fiche client si l'identité change.
        if fiche.as_ref().is_none_or(|(_, c)| *c != facture.client) {
            let canon_client = canon::encoder(&facture.client.en_valeur()).map_err(donnee)?;
            let version = fiche.as_ref().map_or(1, |(v, _)| v + 1);
            sqlx::query(
                "INSERT INTO referentiel.client_pro_version (id, version, valide_depuis, nom, \
                 siret, tva_intra, hash_contenu, canon, facture_source_id, facture_seq) \
                 VALUES ($1, $2, $3::timestamptz, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(&facture.client.siren)
            .bind(version)
            .bind(maintenant.en_rfc3339())
            .bind(&facture.client.nom)
            .bind(facture.client.siret.as_deref())
            .bind(facture.client.tva_intra.as_deref())
            .bind(sha512(&canon_client).octets().as_slice())
            .bind(canon_client.as_slice())
            .bind(enr.en_tete.source_id.as_str())
            .bind(vers_i64(enr.en_tete.seq.get())?)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        let avertissements = controler_en16931(&facture);
        Ok(FactureEmise {
            enregistrement: enr,
            facture,
            avertissements,
        })
    }

    /// Émet l'avoir total d'une facture (F-DOC-02, LEG-EINV-06), suivi de son miroir JET
    /// `CONTRE_PASSATION` dans la même transaction.
    pub async fn emettre_avoir(
        &self,
        serveur: &ChaineServeur,
        numero_facture: &str,
        motif: &str,
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<FactureEmise, ErreurDepot> {
        auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        let motif = canon::normaliser_texte(motif.trim());
        if motif.is_empty() {
            return Err(refus("motif de l'avoir exigé (LEG-EINV-06)"));
        }
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        controler_chronologie(&mut tx, serveur, maintenant).await?;
        let ligne = sqlx::query(
            "SELECT source_id, seq, nature, EXISTS (SELECT 1 FROM fiscal.facture a \
             WHERE a.origine_source_id = f.source_id AND a.origine_seq = f.seq) AS annulee \
             FROM fiscal.facture f WHERE numero = $1",
        )
        .bind(numero_facture)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| refus(format!("facture {numero_facture} inconnue")))?;
        let source: String = ligne.try_get("source_id")?;
        let seq: i64 = ligne.try_get("seq")?;
        let annulee: bool = ligne.try_get("annulee")?;
        if annulee {
            return Err(refus(format!(
                "facture {numero_facture} déjà annulée par un avoir"
            )));
        }
        let origine_enr = relire(&mut tx, &source, seq).await?;
        let origine = FactureCanonV1::depuis_enregistrement(&origine_enr).map_err(refus)?;
        if origine.nature != NatureFacture::Facture {
            return Err(refus("pas d'avoir sur un avoir"));
        }
        let avoir = construire_avoir(DemandeAvoir {
            origine,
            origine_source_id: origine_enr.en_tete.source_id.clone(),
            origine_seq: origine_enr.en_tete.seq,
            origine_hash: origine_enr.hash,
            numero: FactureCanonV1::numero_suivant(&etat).map_err(refus)?,
            date_emission: date_civile(&mut tx, serveur, maintenant).await?,
            horodatage: maintenant,
            motif: motif.clone(),
            auteur: auteur.clone(),
            version_logicielle: serveur.version().clone(),
        })
        .map_err(refus)?;
        let enr = avoir
            .sceller(&etat, &serveur.politique, &serveur.signataires())
            .map_err(refus)?;
        self.ajouter_serveur(&mut tx, serveur, &mut etat, &enr)
            .await?;

        // Miroir JET (INV-INALT-04) : correction = l'avoir, origine = la facture.
        let doc = |e: &EnregistrementScelle, numero: &str| {
            ValeurCanonique::objet([
                (
                    "source_id",
                    ValeurCanonique::chaine(e.en_tete.source_id.as_str()),
                ),
                (
                    "seq",
                    ValeurCanonique::Entier(i64::try_from(e.en_tete.seq.get()).unwrap_or(i64::MAX)),
                ),
                ("numero", ValeurCanonique::chaine(numero)),
                ("hash", ValeurCanonique::chaine(&e.hash.en_hex())),
            ])
        };
        let details: Vec<(&str, ValeurCanonique)> = vec![
            ("correction_ref", doc(&enr, &avoir.numero)),
            ("origine_ref", doc(&origine_enr, numero_facture)),
            (
                "nature",
                ValeurCanonique::chaine(NatureFacture::Avoir.code()),
            ),
            (
                "type_correction",
                ValeurCanonique::chaine("ANNULATION_TOTALE"),
            ),
            ("montant_ttc", ValeurCanonique::Entier(avoir.totaux.ttc)),
            ("motif_code", ValeurCanonique::chaine("AVOIR_FACTURE")),
            ("motif", ValeurCanonique::chaine(&motif)),
            ("origine_periode_close", ValeurCanonique::Booleen(false)),
        ];
        let mut ev = serveur.evenement(CodeJet::ContrePassation, maintenant, details)?;
        ev = ev.avec_ref(enr.reference(), RoleRef::MiroirDe).avec_ref(
            RefEnregistrement {
                source_id: origine_enr.en_tete.source_id.clone(),
                seq: origine_enr.en_tete.seq,
                hash: origine_enr.hash,
            },
            RoleRef::Origine,
        );
        ev.operateur = Some(operateur(auteur));
        self.jet_serveur(&mut tx, serveur, &mut etat, &ev).await?;
        inserer_projection(&mut tx, &enr, &avoir).await?;
        tx.commit().await?;
        let avertissements = controler_en16931(&avoir);
        Ok(FactureEmise {
            enregistrement: enr,
            facture: avoir,
            avertissements,
        })
    }

    /// Factures et avoirs, du plus récent au plus ancien.
    pub async fn factures(
        &self,
        client_siren: Option<&str>,
        limite: u32,
        decalage: u32,
    ) -> Result<Vec<ResumeFacture>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT f.numero, f.nature, f.date_emission::text AS date_emission, f.client_siren, \
             f.client_nom, f.total_ht, f.total_tva, f.total_ttc, \
             coalesce(o.numero, (SELECT a.numero FROM fiscal.facture a \
               WHERE a.origine_source_id = f.source_id AND a.origine_seq = f.seq)) AS lien \
             FROM fiscal.facture f LEFT JOIN fiscal.facture o \
               ON o.source_id = f.origine_source_id AND o.seq = f.origine_seq \
             WHERE ($1::text IS NULL OR f.client_siren = $1) \
             ORDER BY f.date_emission DESC, f.source_id, f.seq DESC LIMIT $2 OFFSET $3",
        )
        .bind(client_siren)
        .bind(i64::from(limite.min(500)))
        .bind(i64::from(decalage))
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                Ok(ResumeFacture {
                    numero: l.try_get("numero")?,
                    nature: l.try_get("nature")?,
                    date_emission: l.try_get("date_emission")?,
                    client_siren: l.try_get("client_siren")?,
                    client_nom: l.try_get("client_nom")?,
                    total_ht: l.try_get("total_ht")?,
                    total_tva: l.try_get("total_tva")?,
                    total_ttc: l.try_get("total_ttc")?,
                    lien: l.try_get("lien")?,
                })
            })
            .collect()
    }

    /// Nombre de factures et d'avoirs.
    pub async fn compter_factures(&self, client_siren: Option<&str>) -> Result<u64, ErreurDepot> {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM fiscal.facture WHERE ($1::text IS NULL OR client_siren = $1)",
        )
        .bind(client_siren)
        .fetch_one(&self.pool)
        .await?;
        u64::try_from(n).map_err(|_| donnee("compte négatif"))
    }

    /// Relit une facture par son numéro (empreinte recalculée).
    pub async fn facture(&self, numero: &str) -> Result<Option<FactureLue>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let ligne = sqlx::query(
            "SELECT source_id, seq, (SELECT a.numero FROM fiscal.facture a \
             WHERE a.origine_source_id = f.source_id AND a.origine_seq = f.seq) AS avoir \
             FROM fiscal.facture f WHERE numero = $1",
        )
        .bind(numero)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(l) = ligne else {
            tx.commit().await?;
            return Ok(None);
        };
        let source: String = l.try_get("source_id")?;
        let seq: i64 = l.try_get("seq")?;
        let avoir: Option<String> = l.try_get("avoir")?;
        let enr = relire(&mut tx, &source, seq).await?;
        tx.commit().await?;
        let facture = FactureCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
        facture.valider().map_err(donnee)?;
        Ok(Some(FactureLue {
            enregistrement: enr,
            facture,
            avoir,
        }))
    }

    /// Dernière fiche d'un client professionnel.
    pub async fn client_pro(&self, siren: &str) -> Result<Option<Partie>, ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        let fiche = fiche_client(&mut tx, siren).await?;
        tx.commit().await?;
        Ok(fiche.map(|(_, p)| p))
    }

    /// Prépare le lot d'e-reporting B2C (transactions et paiements) de la période, en lecture
    /// seule (F-INT-03, TECH-EINV-04). Aucune transmission (D-FAC-05).
    pub async fn preparer_ereporting(
        &self,
        siren: &str,
        du: DateMetier,
        au: DateMetier,
        maintenant: Horodatage,
        version: &tilo_fiscal::jet::VersionLogicielle,
    ) -> Result<LotEreporting, ErreurDepot> {
        // Un Z journalier est scellé le jour même ou après : balayage borné par l'horodatage,
        // filtrage sur la journée en Rust (TECH-JET-01).
        let canons_z: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT canon FROM fiscal.enregistrement WHERE type_enr = 'CLOTURE' \
             AND horodatage >= ($1::date - 1)::timestamptz ORDER BY source_id, seq",
        )
        .bind(du.en_texte())
        .fetch_all(&self.pool)
        .await?;
        let mut clotures = Vec::new();
        for c in canons_z {
            clotures.push(ClotureCanonV1::depuis_canon(&c).map_err(donnee)?);
        }
        let mut tickets = Vec::new();
        for c in self.canons_tickets(du, au).await? {
            tickets.push(TicketCanonV1::depuis_canon(&c).map_err(donnee)?);
        }
        preparer_ereporting(&DemandeEreporting {
            siren: siren.to_owned(),
            du,
            au,
            clotures,
            tickets,
            horodatage: maintenant,
            version_logicielle: version.clone(),
        })
        .map_err(refus)
    }
}
