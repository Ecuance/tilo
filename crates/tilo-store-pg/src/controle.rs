// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Contrôle du **contenu** d'un lot avant insertion (MS § 7.2 étape 4, CL § 9), après la
//! vérification cryptographique de la chaîne : un enregistrement bien signé peut venir d'un
//! logiciel altéré ou bogué.
//!
//! - chaque type connu est décodé strictement et validé par `tilo-fiscal` ;
//! - chaque clôture est **recalculée** à partir des enregistrements qu'elle couvre et des clôtures
//!   précédentes (INV-CLO-01 à 14, code normatif `verifier_z` / `verifier_cloture_superieure`).
//!   Seuls la couverture du Z et les dernières clôtures sont relus, jamais toute la chaîne ;
//! - ce que cette version du serveur ne connaît pas (type, code JET, politique, moteur de totaux)
//!   est refusé **sans** être qualifié d'altération : le poste a pu être mis à jour avant le
//!   serveur, et le lot sera accepté tel quel après la mise à jour.
//!
//! Le serveur ne corrige jamais rien (CL § 9).

use sqlx::{Postgres, Row, Transaction};
use tilo_fiscal::attestation_export::ExportCanonV1;
use tilo_fiscal::canon::CANON_V;
use tilo_fiscal::chaine::{Anomalie, NatureAnomalie};
use tilo_fiscal::chaine::{EnregistrementScelle, hash_enregistrement};
use tilo_fiscal::cloture::{
    ClotureScellee, MOTEURS_PRIS_EN_CHARGE, Niveau, verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::impression::ImpressionCanonV1;
use tilo_fiscal::jet::{ErreurJet, EvenementJet};
use tilo_fiscal::numerotation::{SourceId, TypeEnr};
use tilo_fiscal::paiement::PaiementTentativeCanonV1;
use tilo_fiscal::session::{
    ComptageCanonV1, MouvementEspecesCanonV1, SessionFermetureCanonV1, SessionOuvertureCanonV1,
};
use tilo_fiscal::signature::{AlgId, RoleSignature};
use tilo_fiscal::ticket::TicketCanonV1;

use crate::{ErreurDepot, donnee, enregistrement_sans_signatures, vers_i64};

/// Suite donnée à un refus de contenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Suite {
    /// Quarantaine et JET `ANOMALIE_INTEGRITE`.
    Invalide,
    /// Clôture signée mais incohérente : en plus, la source est bloquée (CL § 9).
    Bloquer,
    /// Inconnu de cette version : quarantaine seulement.
    NonPrisEnCharge,
}

/// Premier refus de contenu d'un lot.
#[derive(Clone, Debug)]
pub(crate) struct RefusContenu {
    pub seq: Option<u64>,
    pub motif: String,
    pub invariant: &'static str,
    pub suite: Suite,
}

impl RefusContenu {
    fn de(
        enr: &EnregistrementScelle,
        suite: Suite,
        invariant: &'static str,
        motif: String,
    ) -> Self {
        RefusContenu {
            seq: Some(enr.en_tete.seq.get()),
            motif,
            invariant,
            suite,
        }
    }
}

/// Refus tiré des anomalies de chaîne : la première, sauf si **toutes** ne traduisent qu'une
/// nouveauté inconnue de cette version dans des enregistrements correctement signés.
pub(crate) fn refus_de_chaine(
    anomalies: &[Anomalie],
    lot: &[EnregistrementScelle],
) -> Option<RefusContenu> {
    let premiere = anomalies.first()?;
    let nouveaute = anomalies
        .iter()
        .all(|a| lot.get(a.index).is_some_and(|e| est_nouveaute(a, e)));
    Some(RefusContenu {
        seq: premiere.seq,
        motif: premiere.nature.to_string(),
        invariant: premiere.nature.invariant(),
        suite: if nouveaute {
            Suite::NonPrisEnCharge
        } else {
            Suite::Invalide
        },
    })
}

fn est_nouveaute(a: &Anomalie, enr: &EnregistrementScelle) -> bool {
    match &a.nature {
        // Sans politique connue, l'exigence des deux signatures n'a pas été contrôlée.
        NatureAnomalie::PolitiqueInconnue { .. } => [AlgId::ML_DSA_87, AlgId::ECDSA_P384_SHA384]
            .iter()
            .all(|alg| {
                enr.signatures
                    .iter()
                    .any(|s| s.alg_id == *alg && s.role == RoleSignature::Emetteur)
            }),
        NatureAnomalie::CanonVNonAdmise { canon_v } => *canon_v > CANON_V,
        NatureAnomalie::JetNonConforme { .. } => matches!(
            EvenementJet::depuis_canon(&enr.canon),
            Err(ErreurJet::CodeInconnu(_) | ErreurJet::CodeVNonPrise(_))
        ),
        _ => false,
    }
}

/// Décode et valide un enregistrement selon son type.
fn controler_type(enr: &EnregistrementScelle) -> Result<(), RefusContenu> {
    fn lu<E: core::fmt::Display>(
        enr: &EnregistrementScelle,
        invariant: &'static str,
        resultat: Result<(), E>,
    ) -> Result<(), RefusContenu> {
        resultat.map_err(|e| {
            let motif = format!("{} invalide : {e}", enr.en_tete.type_enr);
            RefusContenu::de(enr, Suite::Invalide, invariant, motif)
        })
    }
    let t = &enr.en_tete.type_enr;
    if *t == TypeEnr::JET {
        Ok(()) // Catalogue déjà contrôlé par la vérification de chaîne (INV-INALT-08).
    } else if *t == TypeEnr::TICKET {
        lu(
            enr,
            "INV-04",
            TicketCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::SESSION_OUVERTURE {
        lu(
            enr,
            "INV-CLO-14",
            SessionOuvertureCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::SESSION_FERMETURE {
        lu(
            enr,
            "INV-CLO-14",
            SessionFermetureCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::COMPTAGE {
        lu(
            enr,
            "INV-CLO-14",
            ComptageCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::MOUVEMENT_ESPECES {
        lu(
            enr,
            "INV-CLO-14",
            MouvementEspecesCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::IMPRESSION {
        lu(
            enr,
            "I-INA-08",
            ImpressionCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::PAIEMENT_TENTATIVE {
        lu(
            enr,
            "TECH-PAI-01",
            PaiementTentativeCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::EXPORT {
        lu(
            enr,
            "F-FIS-13",
            ExportCanonV1::depuis_enregistrement(enr).and_then(|x| x.valider()),
        )
    } else if *t == TypeEnr::CLOTURE {
        let c = ClotureScellee::depuis_enregistrement(enr);
        if let Ok(c) = &c
            && !MOTEURS_PRIS_EN_CHARGE.contains(&c.cloture.moteur_v)
        {
            return Err(RefusContenu::de(
                enr,
                Suite::NonPrisEnCharge,
                "INV-CLO-01",
                format!(
                    "moteur de totaux v{} non pris en charge",
                    c.cloture.moteur_v
                ),
            ));
        }
        // Cohérence : recalcul complet, voir `controler_clotures`.
        lu(enr, "CL-8.2", c.map(|_| ()))
    } else {
        Err(RefusContenu::de(
            enr,
            Suite::NonPrisEnCharge,
            "MS § 7.2",
            format!("type {t} non pris en charge à l'ingestion par cette version du serveur"),
        ))
    }
}

/// Contrôle tout le contenu des enregistrements `nouveaux` (contigus, à la suite de
/// `dernier_seq`), sous le verrou de la tête de la source. Rend le premier refus.
pub(crate) async fn controler_contenu(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
    dernier_seq: u64,
    nouveaux: &[EnregistrementScelle],
) -> Result<Option<RefusContenu>, ErreurDepot> {
    let mut connues = CloturesConnues::nouvelles(source);
    for (i, enr) in nouveaux.iter().enumerate() {
        if let Err(refus) = controler_type(enr) {
            return Ok(Some(refus));
        }
        if enr.en_tete.type_enr != TypeEnr::CLOTURE {
            continue;
        }
        let cloture = ClotureScellee::depuis_enregistrement(enr).map_err(donnee)?;
        let avant = nouveaux.get(..i).unwrap_or_default();
        let ecarts = recalculer(tx, &mut connues, dernier_seq, avant, &cloture).await?;
        if let Some(premier) = ecarts.first() {
            let details: Vec<String> = ecarts
                .iter()
                .take(3)
                .map(|e| format!("{} : {}", e.invariant, e.detail))
                .collect();
            return Ok(Some(RefusContenu::de(
                enr,
                Suite::Bloquer,
                premier.invariant,
                format!("clôture incohérente ({})", details.join(" ; ")),
            )));
        }
        connues.liste.push(cloture);
    }
    Ok(None)
}

async fn recalculer(
    tx: &mut Transaction<'_, Postgres>,
    connues: &mut CloturesConnues<'_>,
    dernier_seq: u64,
    avant: &[EnregistrementScelle],
    c: &ClotureScellee,
) -> Result<Vec<tilo_fiscal::cloture::IncoherenceCloture>, ErreurDepot> {
    let niveau = c.cloture.niveau;
    let debut = c.cloture.date_debut;
    let inferieur = match niveau {
        Niveau::J => None,
        Niveau::M => Some(Niveau::J),
        Niveau::A => Some(Niveau::M),
    };
    // Relire en arrière jusqu'à la clôture précédente du niveau et, pour une M ou une A, jusqu'à
    // la première clôture incluse possible (INV-CLO-08).
    while !connues.epuisees {
        let precedente = connues.precedente(niveau).is_some();
        let incluses = inferieur.is_none_or(|n| {
            connues
                .liste
                .iter()
                .any(|x| x.cloture.niveau == n && x.cloture.date_fin < debut)
        });
        if precedente && incluses {
            break;
        }
        connues.reculer(tx).await?;
    }
    let precedente = connues.precedente(niveau);
    let Some(inferieur) = inferieur else {
        // Couverture attendue : tout ce qui suit le Z précédent (INV-CLO-02), quelle que soit
        // celle que la clôture déclare.
        let de = precedente.map_or(1, |p| p.reference.seq.get().saturating_add(1));
        let mut couverts = charger_intervalle(tx, connues.source, de, dernier_seq).await?;
        couverts.extend(avant.iter().filter(|e| e.en_tete.seq.get() >= de).cloned());
        return Ok(verifier_z(c, &couverts, precedente));
    };
    let inclus: Vec<ClotureScellee> = connues
        .liste
        .iter()
        .filter(|x| {
            x.cloture.niveau == inferieur
                && x.cloture.date_debut >= debut
                && x.cloture.date_fin <= c.cloture.date_fin
        })
        .cloned()
        .collect();
    Ok(verifier_cloture_superieure(c, &inclus, precedente))
}

/// Clôtures déjà acceptées de la source, relues en arrière par pages, à la demande.
struct CloturesConnues<'s> {
    source: &'s SourceId,
    /// Dans l'ordre de la chaîne.
    liste: Vec<ClotureScellee>,
    /// `num_doc` de la plus ancienne clôture relue.
    avant: i64,
    epuisees: bool,
}

impl<'s> CloturesConnues<'s> {
    const PAGE: i64 = 50;

    const fn nouvelles(source: &'s SourceId) -> Self {
        CloturesConnues {
            source,
            liste: Vec::new(),
            avant: i64::MAX,
            epuisees: false,
        }
    }

    fn precedente(&self, niveau: Niveau) -> Option<&ClotureScellee> {
        self.liste.iter().rev().find(|x| x.cloture.niveau == niveau)
    }

    /// Relit la page précédente (index unique (source, type, num_doc) de `chaine_index`).
    async fn reculer(&mut self, tx: &mut Transaction<'_, Postgres>) -> Result<(), ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT e.source_id, e.seq, e.type_enr, e.num_doc, e.hash_alg, e.canon_v, \
             e.politique_id, e.prev_hash, e.prev_type_hash, e.hash, e.canon \
             FROM fiscal.chaine_index c \
             JOIN fiscal.enregistrement e ON e.source_id = c.source_id AND e.seq = c.seq \
             WHERE c.source_id = $1 AND c.type_enr = 'CLOTURE' AND c.num_doc < $2 \
             ORDER BY c.num_doc DESC LIMIT $3",
        )
        .bind(self.source.as_str())
        .bind(self.avant)
        .bind(Self::PAGE)
        .fetch_all(&mut **tx)
        .await?;
        self.epuisees = i64::try_from(lignes.len()).map_or(true, |n| n < Self::PAGE);
        let mut page = Vec::with_capacity(lignes.len());
        for ligne in &lignes {
            self.avant = ligne.try_get("num_doc")?;
            let enr = relire(ligne)?;
            page.push(ClotureScellee::depuis_enregistrement(&enr).map_err(donnee)?);
        }
        page.reverse();
        page.append(&mut self.liste);
        self.liste = page;
        Ok(())
    }
}

/// Enregistrement stocké, dont le hash est recalculé (signatures vérifiées à son ingestion).
fn relire(ligne: &sqlx::postgres::PgRow) -> Result<EnregistrementScelle, ErreurDepot> {
    let enr = enregistrement_sans_signatures(ligne)?;
    if hash_enregistrement(&enr.en_tete, &enr.canon).map_err(donnee)? != enr.hash {
        return Err(donnee(format!(
            "{} seq {} : hash recalculé différent du hash stocké (altération)",
            enr.en_tete.source_id, enr.en_tete.seq
        )));
    }
    Ok(enr)
}

/// Enregistrements stockés `[de, a]`, tous présents (sinon erreur, jamais un Z déclaré faux).
async fn charger_intervalle(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
    de: u64,
    a: u64,
) -> Result<Vec<EnregistrementScelle>, ErreurDepot> {
    if de > a {
        return Ok(Vec::new());
    }
    let lignes = sqlx::query(
        "SELECT source_id, seq, type_enr, num_doc, hash_alg, canon_v, politique_id, prev_hash, \
         prev_type_hash, hash, canon FROM fiscal.enregistrement \
         WHERE source_id = $1 AND seq BETWEEN $2 AND $3 ORDER BY seq",
    )
    .bind(source.as_str())
    .bind(vers_i64(de)?)
    .bind(vers_i64(a)?)
    .fetch_all(&mut **tx)
    .await?;
    let attendus = a.saturating_sub(de).saturating_add(1);
    if u64::try_from(lignes.len()).ok() != Some(attendus) {
        return Err(donnee(format!(
            "{source} : couverture {de} à {a} incomplète en base"
        )));
    }
    lignes.iter().map(relire).collect()
}

/// Empreinte de la pièce refusée (dédoublonnage de la quarantaine et du JET) : l'enregistrement
/// en cause tel que reçu, signatures comprises, ou tout le lot si aucun n'est désigné.
pub(crate) fn empreinte_piece(enr: Option<&EnregistrementScelle>, brut: &[u8]) -> Empreinte512 {
    let Some(enr) = enr else {
        return sha512(brut);
    };
    let mut o = Vec::with_capacity(enr.canon.len().saturating_add(8192));
    let mut champ = |octets: &[u8]| {
        o.extend_from_slice(
            &u64::try_from(octets.len())
                .unwrap_or(u64::MAX)
                .to_be_bytes(),
        );
        o.extend_from_slice(octets);
    };
    let h = &enr.en_tete;
    champ(h.source_id.as_str().as_bytes());
    champ(&h.seq.get().to_be_bytes());
    champ(h.type_enr.as_str().as_bytes());
    champ(&h.num_doc.get().to_be_bytes());
    champ(&h.hash_alg.code().to_be_bytes());
    champ(&h.canon_v.to_be_bytes());
    champ(h.politique_id.as_str().as_bytes());
    champ(h.prev_hash.octets());
    champ(
        h.prev_type_hash
            .as_ref()
            .map_or(&[], |p| p.octets().as_slice()),
    );
    champ(enr.hash.octets());
    champ(&enr.canon);
    for s in &enr.signatures {
        champ(s.role.code().as_bytes());
        champ(&s.alg_id.code().to_be_bytes());
        champ(s.key_id.octets());
        champ(&s.valeur);
    }
    sha512(&o)
}

/// Dernier JET de la chaîne `source`, par le registre des compteurs et l'index unique (source,
/// type, num_doc) : coût constant, l'appel se fait sous le verrou de la chaîne serveur (ADR 0002).
pub(crate) async fn dernier_jet(
    tx: &mut Transaction<'_, Postgres>,
    source: &SourceId,
) -> Result<Option<EvenementJet>, ErreurDepot> {
    let canon: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT e.canon FROM fiscal.tete_compteur t \
         JOIN fiscal.chaine_index c ON c.source_id = t.source_id AND c.type_enr = t.type_enr \
          AND c.num_doc = t.dernier_num_doc \
         JOIN fiscal.enregistrement e ON e.source_id = c.source_id AND e.seq = c.seq \
         WHERE t.source_id = $1 AND t.type_enr = 'JET'",
    )
    .bind(source.as_str())
    .fetch_optional(&mut **tx)
    .await?;
    canon
        .map(|c| EvenementJet::depuis_canon(&c).map_err(donnee))
        .transpose()
}
