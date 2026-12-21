// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Modèles d'affichage des enregistrements fiscaux (tickets, clôtures, JET), construits en Rust
//! depuis les canons relus et vérifiés par `tilo-store-pg` / `tilo-fiscal` : React n'affiche
//! que des chaînes déjà formatées (ADR 0004 § 1). Lecture seule (LEG-INALT-01).

use std::collections::BTreeMap;

use serde::Serialize;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{Agregats, ClotureCanonV1};
use tilo_fiscal::jet::EvenementJet;
use tilo_fiscal::numerotation::{NumDoc, SourceId};
use tilo_fiscal::ticket::{TicketCanonV1, numero_document};
use tilo_store_pg::consultation::ResumeEnregistrement;

use crate::services::format;
use crate::services::tableau::VueTaux;

/// Ligne d'une liste d'enregistrements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueResume {
    /// Source.
    pub source_id: String,
    /// Position dans la chaîne.
    pub seq: u64,
    /// Numéro imprimé (`E01-P03-00012345`).
    pub numero: String,
    /// Journée commerciale.
    pub date_metier: Option<String>,
    /// Horodatage d'émission.
    pub horodatage: Option<String>,
    /// Début de l'empreinte SHA-512.
    pub empreinte: String,
}

/// Résumé d'une ligne de liste.
#[must_use]
pub fn resume(r: &ResumeEnregistrement) -> VueResume {
    VueResume {
        source_id: r.source_id.clone(),
        seq: r.seq,
        numero: numero(&r.source_id, r.num_doc),
        date_metier: r.date_metier.clone(),
        horodatage: r.horodatage.clone(),
        empreinte: r.hash_hex.chars().take(16).collect(),
    }
}

fn numero(source: &str, num_doc: u64) -> String {
    match (SourceId::nouveau(source), NumDoc::depuis_lecture(num_doc)) {
        (Ok(s), Ok(n)) => numero_document(&s, n),
        _ => format!("{source}-{num_doc}"),
    }
}

/// Signature d'un enregistrement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueSignature {
    /// Algorithme (`ML-DSA-87`, `ECDSA-P384`…).
    pub algorithme: String,
    /// Identifiant de clé.
    pub cle: String,
    /// Rôle.
    pub role: String,
}

/// En-tête et preuves d'un enregistrement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueEnregistrement {
    /// Source.
    pub source_id: String,
    /// Position.
    pub seq: u64,
    /// Type.
    pub type_enr: String,
    /// Numéro imprimé.
    pub numero: String,
    /// Empreinte SHA-512 (vérifiée à la relecture).
    pub empreinte: String,
    /// Empreinte de l'enregistrement précédent de la chaîne.
    pub precedent: String,
    /// Politique de vérification.
    pub politique: String,
    /// Signatures (au moins ML-DSA-87 + ECDSA P-384).
    pub signatures: Vec<VueSignature>,
    /// Canon décodé (données brutes, montants en centimes).
    pub canon: serde_json::Value,
}

/// Vue générique d'un enregistrement scellé.
#[must_use]
pub fn enregistrement(enr: &EnregistrementScelle) -> VueEnregistrement {
    let t = &enr.en_tete;
    VueEnregistrement {
        source_id: t.source_id.to_string(),
        seq: t.seq.get(),
        type_enr: t.type_enr.to_string(),
        numero: numero_document(&t.source_id, t.num_doc),
        empreinte: enr.hash.en_hex(),
        precedent: t.prev_hash.en_hex(),
        politique: t.politique_id.to_string(),
        signatures: enr
            .signatures
            .iter()
            .map(|s| VueSignature {
                algorithme: s.alg_id.to_string(),
                cle: s.key_id.to_string(),
                role: s.role.code().to_owned(),
            })
            .collect(),
        canon: canon::decoder(&enr.canon)
            .map(|v| json(&v))
            .unwrap_or(serde_json::Value::Null),
    }
}

fn json(v: &ValeurCanonique) -> serde_json::Value {
    match v {
        ValeurCanonique::Booleen(b) => serde_json::Value::Bool(*b),
        ValeurCanonique::Entier(n) => serde_json::Value::from(*n),
        ValeurCanonique::Chaine(s) => serde_json::Value::String(s.clone()),
        ValeurCanonique::Tableau(a) => serde_json::Value::Array(a.iter().map(json).collect()),
        ValeurCanonique::Objet(o) => {
            serde_json::Value::Object(o.iter().map(|(k, v)| (k.clone(), json(v))).collect())
        }
    }
}

/// Montants formatés.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueMontants {
    /// HT.
    pub ht: String,
    /// TVA.
    pub tva: String,
    /// TTC.
    pub ttc: String,
}

fn montants(ht: i64, tva: i64, ttc: i64) -> VueMontants {
    VueMontants {
        ht: format::montant(ht),
        tva: format::montant(tva),
        ttc: format::montant(ttc),
    }
}

/// Ligne de ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueLigne {
    /// Numéro.
    pub num: u32,
    /// Code article.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Quantité.
    pub quantite: String,
    /// Prix unitaire.
    pub pu: String,
    /// Remise de ligne.
    pub remise: Option<String>,
    /// Taux.
    pub taux: Option<String>,
    /// Net TTC.
    pub net_ttc: String,
}

/// Règlement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueReglement {
    /// Moyen.
    pub moyen: String,
    /// Montant.
    pub montant: String,
    /// Rendu.
    pub rendu: Option<String>,
}

/// Ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueTicket {
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`).
    pub nature: String,
    /// Correction : type, document d'origine et motif.
    pub correction: Option<String>,
    /// Établissement.
    pub etablissement: String,
    /// Poste.
    pub poste: String,
    /// Opérateur.
    pub operateur: Option<String>,
    /// Journée commerciale.
    pub date_metier: String,
    /// Horodatage.
    pub horodatage: String,
    /// Lignes.
    pub lignes: Vec<VueLigne>,
    /// Ventilation de TVA.
    pub tva: Vec<VueTaux>,
    /// Totaux.
    pub totaux: VueMontants,
    /// Règlements.
    pub reglements: Vec<VueReglement>,
    /// Émis hors ligne.
    pub hors_ligne: bool,
    /// Version logicielle.
    pub version_logicielle: String,
}

/// Vue d'un ticket.
pub fn ticket(enr: &EnregistrementScelle) -> Result<VueTicket, String> {
    let t = TicketCanonV1::depuis_enregistrement(enr).map_err(|e| e.to_string())?;
    Ok(VueTicket {
        mode: t.mode.code().to_owned(),
        nature: t.nature.code().to_owned(),
        correction: t.correction.as_ref().map(|c| {
            format!(
                "{} de {} (motif {})",
                c.type_correction.code(),
                c.origine.numero,
                c.motif.clone().unwrap_or_else(|| c.motif_code.clone())
            )
        }),
        etablissement: format!("{} — SIRET {}", t.etablissement.nom, t.etablissement.siret),
        poste: format!("{} ({})", t.libelle_poste, t.poste),
        operateur: t.operateur.as_ref().map(|o| o.nom_affiche.clone()),
        date_metier: t.date_metier.en_texte(),
        horodatage: t.horodatage.en_rfc3339(),
        lignes: t
            .lignes
            .iter()
            .map(|l| VueLigne {
                num: l.num,
                code: l.code_article.clone(),
                libelle: l.libelle.clone(),
                quantite: format::quantite(l.quantite_milli),
                pu: format::montant(l.pu),
                remise: (l.remise != 0).then(|| format::montant(l.remise)),
                taux: l.taux_tva_bp.map(format::taux),
                net_ttc: format::montant(l.net.ttc),
            })
            .collect(),
        tva: t
            .tva
            .iter()
            .map(|v| VueTaux {
                taux_bp: v.taux_tva_bp,
                taux: format::taux(v.taux_tva_bp),
                base_ht: format::montant(v.montants.ht),
                tva: format::montant(v.montants.tva),
                ttc: format::montant(v.montants.ttc),
            })
            .collect(),
        totaux: montants(t.totaux.ht, t.totaux.tva, t.totaux.ttc),
        reglements: t
            .reglements
            .iter()
            .map(|r| VueReglement {
                moyen: r.moyen.clone(),
                montant: format::montant(r.montant),
                rendu: (r.rendu != 0).then(|| format::montant(r.rendu)),
            })
            .collect(),
        hors_ligne: t.hors_ligne,
        version_logicielle: t.version_logicielle.as_str().to_owned(),
    })
}

/// Clôture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueCloture {
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Niveau (`J`, `M`, `A`).
    pub niveau: String,
    /// Périmètre.
    pub perimetre: String,
    /// Numéro par niveau.
    pub numero_niveau: u64,
    /// Premier jour couvert.
    pub date_debut: String,
    /// Dernier jour couvert.
    pub date_fin: String,
    /// Horodatage.
    pub horodatage: String,
    /// Nombre de tickets.
    pub nb_tickets: Option<i64>,
    /// CA de la période.
    pub ca: VueMontants,
    /// Ventilation par taux.
    pub tva: Vec<VueTaux>,
    /// Grand total de la période.
    pub gt_periode: VueMontants,
    /// Grand total perpétuel.
    pub perpetuel: VueMontants,
    /// Version logicielle.
    pub version_logicielle: String,
}

/// Vue d'une clôture.
pub fn cloture(enr: &EnregistrementScelle) -> Result<VueCloture, String> {
    let c = ClotureCanonV1::depuis_canon(&enr.canon).map_err(|e| e.to_string())?;
    Ok(VueCloture {
        mode: c.mode.code().to_owned(),
        niveau: c.niveau.code().to_owned(),
        perimetre: c.perimetre.code().to_owned(),
        numero_niveau: c.numero_niveau,
        date_debut: c.date_debut.en_texte(),
        date_fin: c.date_fin.en_texte(),
        horodatage: c.horodatage.en_rfc3339(),
        nb_tickets: c.agregats.nb_tickets().ok(),
        ca: montants(c.agregats.ca.ht, c.agregats.ca.tva, c.agregats.ca.ttc),
        tva: taux_agregats(&c.agregats),
        gt_periode: montants(c.gt_periode.ht, c.gt_periode.tva, c.gt_periode.ttc),
        perpetuel: montants(c.perpetuel.ht, c.perpetuel.tva, c.perpetuel.ttc),
        version_logicielle: c.version_logicielle.as_str().to_owned(),
    })
}

fn taux_agregats(a: &Agregats) -> Vec<VueTaux> {
    a.tva
        .iter()
        .map(|(bp, t)| VueTaux {
            taux_bp: *bp,
            taux: format::taux(*bp),
            base_ht: format::montant(t.base_ht),
            tva: format::montant(t.tva),
            ttc: format::montant(t.ttc),
        })
        .collect()
}

/// Événement du JET.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueJet {
    /// Code du catalogue.
    pub code: String,
    /// Gravité.
    pub gravite: String,
    /// Source et libellé.
    pub source: String,
    /// Journée commerciale.
    pub date_metier: String,
    /// Horodatage.
    pub horodatage: String,
    /// Opérateur.
    pub operateur: Option<String>,
    /// Mode.
    pub mode: String,
    /// Détails propres au code (valeurs canoniques brutes).
    pub details: BTreeMap<String, serde_json::Value>,
    /// Version logicielle.
    pub version_logicielle: String,
}

/// Vue d'un événement du JET.
pub fn jet(enr: &EnregistrementScelle) -> Result<VueJet, String> {
    let e = EvenementJet::depuis_canon(&enr.canon).map_err(|e| e.to_string())?;
    Ok(VueJet {
        code: e.code.nom().to_owned(),
        gravite: e.gravite.code().to_owned(),
        source: format!("{} ({})", e.libelle_source, e.source_id),
        date_metier: e.date_metier.en_texte(),
        horodatage: e.horodatage.en_rfc3339(),
        operateur: e
            .operateur
            .as_ref()
            .map(|o| format!("{} ({})", o.nom_affiche, o.id)),
        mode: e.mode.code().to_owned(),
        details: e
            .details
            .iter()
            .map(|(k, v)| (k.clone(), json(v)))
            .collect(),
        version_logicielle: e.version_logicielle.as_str().to_owned(),
    })
}
