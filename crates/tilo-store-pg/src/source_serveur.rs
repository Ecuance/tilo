// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Écriture d'une source **tenue par le serveur** : poste virtuel `WEB-<site>` (MS § 7.6,
//! LEG-CHAMP-04).
//!
//! Une [`EcritureSource`] est une transaction qui tient le verrou de tête de la source, de la
//! lecture à l'insertion (ADR 0002). Les enregistrements, scellés par l'appelant avec les clés de
//! la source, passent par **les mêmes contrôles que le lot d'un poste** (chaînage, double
//! signature, chronologie, contenu, recalcul des clôtures), puis par les mêmes triggers. L'état
//! d'une commande payée ou annulée s'inscrit dans la même transaction, et seulement avec un
//! ticket qu'elle vient d'inscrire. Abandonnée avant [`EcritureSource::valider`], elle ne laisse
//! rien : ni enregistrement, ni numéro consommé (INV-INALT-02).
//!
//! Ordre des verrous : tête `WEB-<site>`, puis commande, puis tête `SRV-*`.

use sqlx::{Postgres, Transaction};
use tilo_domain::commandes_table::RefTicketDto;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::{NatureSource, SourceId, TypeEnr};
use tilo_fiscal::paiement::PaiementTentativeCanonV1;
use tilo_fiscal::referentiel::source_publication;
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::RefDocument;

use crate::vente_en_ligne::{self, CommandeWeb, EtatCommandeWeb};
use crate::{
    ChaineServeur, DepotPg, Enrolement, ErreurDepot, charger_enregistrement, donnee, empreinte,
    inserer, lire_tete, vers_i64, vers_u64,
};

/// Enregistrements relus par page.
const PAGE: i64 = 1000;

fn refus(detail: impl Into<String>) -> ErreurDepot {
    vente_en_ligne::refus(detail)
}

fn exiger_web(source: &SourceId) -> Result<(), ErreurDepot> {
    if source.nature() == NatureSource::Web {
        Ok(())
    } else {
        Err(ErreurDepot::Enrolement(format!(
            "{source} n'est pas tenue par le serveur (WEB-<site> attendu)"
        )))
    }
}

/// Transaction d'écriture sur une source tenue par le serveur, verrou de tête compris.
pub struct EcritureSource<'d> {
    depot: &'d DepotPg,
    tx: Transaction<'d, Postgres>,
    source: SourceId,
    etat: EtatChaine,
    tete: (u64, Empreinte512),
    /// Documents inscrits par cette transaction.
    inscrits: Vec<RefDocument>,
}

impl DepotPg {
    /// Enrôle une source tenue par le serveur si elle ne l'est pas encore, avec le JET
    /// `CLE_ENROLEMENT` de la chaîne serveur dans la même transaction ; sinon vérifie que ses clés
    /// sont exactement celles enrôlées. Renvoie le hash de genèse.
    pub async fn enroler_source_serveur(
        &self,
        serveur: &ChaineServeur,
        demande: &Enrolement,
        maintenant: Horodatage,
    ) -> Result<Empreinte512, ErreurDepot> {
        exiger_web(&demande.source_id)?;
        let (pq, cl, genese) = Self::cles_et_genese(demande)?;
        let mut tx = self.pool.begin().await?;
        // Le verrou de la chaîne serveur sérialise deux premiers démarrages ; la tête WEB
        // n'existe pas encore, ou n'est lue que sans verrou.
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let connue: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT genese_hash FROM fiscal.source WHERE source_id = $1")
                .bind(demande.source_id.as_str())
                .fetch_optional(&mut *tx)
                .await?;
        if let Some(connue) = connue {
            // La genèse lie le SIREN, la source et ses deux clés.
            if empreinte(&connue)? != genese {
                return Err(ErreurDepot::Enrolement(format!(
                    "les clés de {} ne sont pas celles enrôlées",
                    demande.source_id
                )));
            }
            return Ok(genese);
        }
        Self::enroler_dans(&mut tx, demande, &pq, &cl, genese).await?;
        let key_ids = [pq.key_id(), cl.key_id()]
            .map(|k| ValeurCanonique::chaine(&Empreinte512::depuis_octets(*k.octets()).en_hex()));
        let evenement = serveur.evenement(
            CodeJet::CleEnrolement,
            maintenant,
            vec![
                (
                    "source",
                    ValeurCanonique::chaine(demande.source_id.as_str()),
                ),
                ("key_ids", ValeurCanonique::Tableau(key_ids.to_vec())),
                (
                    "empreinte_attestation",
                    ValeurCanonique::chaine("AUCUNE_ATTESTATION_MATERIELLE"),
                ),
            ],
        )?;
        self.jet_serveur(&mut tx, serveur, &mut etat, &evenement)
            .await?;
        tx.commit().await?;
        tracing::info!(source = %demande.source_id, "source tenue par le serveur enrôlée");
        Ok(genese)
    }

    /// Ouvre une écriture sur la source : verrou de tête pris (attente bornée à 5 s), état de
    /// chaîne lu sous ce verrou. Refusée pour une source d'une autre nature, inconnue ou bloquée.
    pub async fn ecrire_source(
        &self,
        source: &SourceId,
    ) -> Result<EcritureSource<'_>, ErreurDepot> {
        exiger_web(source)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET LOCAL lock_timeout = '5s'")
            .execute(&mut *tx)
            .await?;
        let Some((seq, hash, bloquee)) = lire_tete(&mut tx, source.as_str(), true).await? else {
            return Err(ErreurDepot::Enrolement(format!("{source} non enrôlée")));
        };
        if bloquee {
            return Err(ErreurDepot::Scellement(format!(
                "source {source} bloquée : intervention requise"
            )));
        }
        let etat = self.etat_chaine(&mut tx, source, seq, hash).await?;
        Ok(EcritureSource {
            depot: self,
            tx,
            source: source.clone(),
            etat,
            tete: (seq, hash),
            inscrits: Vec::new(),
        })
    }
}

impl EcritureSource<'_> {
    /// Tête verrouillée : dernière position (0 : chaîne vide) et son hash (genèse si vide).
    #[must_use]
    pub const fn tete(&self) -> (u64, Empreinte512) {
        self.tete
    }

    /// État de chaîne à la tête verrouillée.
    #[must_use]
    pub const fn etat(&self) -> &EtatChaine {
        &self.etat
    }

    /// Hash inscrit à la position `seq`.
    pub async fn hash_a(&mut self, seq: u64) -> Result<Option<Empreinte512>, ErreurDepot> {
        let hash: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT hash FROM fiscal.chaine_index WHERE source_id = $1 AND seq = $2",
        )
        .bind(self.source.as_str())
        .bind(vers_i64(seq)?)
        .fetch_optional(&mut *self.tx)
        .await?;
        hash.as_deref().map(empreinte).transpose()
    }

    /// Page d'enregistrements qui suivent `apres` (sans leurs signatures), hash recalculés et
    /// positions contiguës ; vide à la tête.
    pub async fn lire_apres(
        &mut self,
        apres: u64,
    ) -> Result<Vec<EnregistrementScelle>, ErreurDepot> {
        let a = apres.saturating_add(vers_u64(PAGE)?).min(self.tete.0);
        crate::controle::charger_intervalle(&mut self.tx, &self.source, apres.saturating_add(1), a)
            .await
    }

    /// Plus récente publication (JET `REFERENTIEL_PUBLIE`, signatures comprises) du jeu de racine
    /// `jeu` pour l'établissement et le périmètre donnés. L'appelant la vérifie.
    pub async fn publication_du_jeu(
        &mut self,
        etablissement: &str,
        perimetre: &str,
        jeu: &Empreinte512,
    ) -> Result<Option<EnregistrementScelle>, ErreurDepot> {
        let source = source_publication(etablissement).map_err(donnee)?;
        let seq: Option<i64> = sqlx::query_scalar(
            "SELECT jet_seq FROM referentiel.jeu WHERE jeu_hash = $1 \
             AND etablissement = $2 AND perimetre = $3 AND jet_source_id = $4 \
             ORDER BY jet_seq DESC LIMIT 1",
        )
        .bind(jeu.octets().as_slice())
        .bind(etablissement)
        .bind(perimetre)
        .bind(source.as_str())
        .fetch_optional(&mut *self.tx)
        .await?;
        match seq {
            Some(seq) => Ok(Some(
                charger_enregistrement(&mut self.tx, source.as_str(), seq).await?,
            )),
            None => Ok(None),
        }
    }

    /// Commande du site de cette source, relue sous son verrou.
    pub async fn commande(
        &mut self,
        commande_id: &str,
    ) -> Result<Option<CommandeWeb>, ErreurDepot> {
        Ok(
            vente_en_ligne::commande_verrouillee(&mut self.tx, commande_id)
                .await?
                .filter(|c| self.source.as_str() == format!("WEB-{}", c.site)),
        )
    }

    /// Enregistrement complet de la source.
    pub async fn enregistrement(&mut self, seq: u64) -> Result<EnregistrementScelle, ErreurDepot> {
        charger_enregistrement(&mut self.tx, self.source.as_str(), vers_i64(seq)?).await
    }

    /// Contrôle et inscrit des enregistrements contigus à la tête, comme le lot d'un poste. Les
    /// tentatives de paiement sont aussi rattachées à la commande qu'elles citent.
    pub async fn inscrire(&mut self, nouveaux: &[EnregistrementScelle]) -> Result<(), ErreurDepot> {
        let Some(dernier) = nouveaux.last() else {
            return Ok(());
        };
        if nouveaux.iter().any(|e| e.en_tete.source_id != self.source) {
            return Err(ErreurDepot::Scellement(
                "enregistrement d'une autre source (INV-INALT-03)".to_owned(),
            ));
        }
        if let Some(r) = self
            .depot
            .refus_des_nouveaux(&mut self.tx, &self.source, self.tete, nouveaux)
            .await?
        {
            return Err(ErreurDepot::Scellement(format!(
                "{} seq {} refusé ({}) : {}",
                self.source,
                r.seq.unwrap_or_default(),
                r.invariant,
                r.motif
            )));
        }
        for enr in nouveaux {
            inserer(&mut self.tx, enr).await?;
            if enr.en_tete.type_enr == TypeEnr::TICKET {
                self.inscrits.push(RefDocument::depuis_enregistrement(enr));
            } else if enr.en_tete.type_enr == TypeEnr::PAIEMENT_TENTATIVE {
                self.rattacher(enr).await?;
            }
        }
        self.tete = (dernier.en_tete.seq.get(), dernier.hash);
        self.etat = self
            .depot
            .etat_chaine(&mut self.tx, &self.source, self.tete.0, self.tete.1)
            .await?;
        Ok(())
    }

    async fn rattacher(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurDepot> {
        let t = PaiementTentativeCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
        let commande = t
            .commande
            .as_deref()
            .ok_or_else(|| refus("tentative de paiement en ligne sans commande"))?;
        sqlx::query(
            "INSERT INTO web.paiement (transaction_id, phase, sens, commande_id, montant, \
             source_id, seq, horodatage) \
             VALUES ($1, $2, $3, $4::uuid, $5, $6, $7, $8::timestamptz)",
        )
        .bind(&t.transaction_id)
        .bind(t.phase.code())
        .bind(t.sens.code())
        .bind(commande)
        .bind(t.montant)
        .bind(self.source.as_str())
        .bind(vers_i64(enr.en_tete.seq.get())?)
        .bind(t.horodatage.en_rfc3339())
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    /// Ajoute l'état `PAYEE` ou `ANNULEE` d'une vente en ligne avec le ticket qui le prouve, inscrit
    /// par cette même transaction.
    pub async fn changer_etat_vente(
        &mut self,
        commande: &CommandeWeb,
        suivant: EtatCommandeWeb,
        ticket: &RefDocument,
        acteur: &str,
        motif: Option<&str>,
        maintenant: Horodatage,
    ) -> Result<RefTicketDto, ErreurDepot> {
        if !matches!(suivant, EtatCommandeWeb::Payee | EtatCommandeWeb::Annulee) {
            return Err(refus(format!("état {} sans ticket fiscal", suivant.code())));
        }
        if !self.inscrits.contains(ticket) {
            return Err(refus(format!(
                "ticket {} non inscrit par cette transaction",
                ticket.numero
            )));
        }
        let reference = RefTicketDto {
            source_id: ticket.source_id.as_str().to_owned(),
            seq: ticket.seq.get(),
            numero: ticket.numero.clone(),
            hash: ticket.hash.en_hex(),
        };
        vente_en_ligne::ajouter_etat(
            &mut self.tx,
            commande,
            suivant,
            acteur,
            motif,
            Some(&reference),
            maintenant,
        )
        .await?;
        Ok(reference)
    }

    /// Valide la transaction ; sans cet appel, rien n'est écrit.
    pub async fn valider(self) -> Result<(), ErreurDepot> {
        self.tx.commit().await?;
        Ok(())
    }
}
