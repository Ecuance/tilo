// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Catalogue maître du serveur (schema-catalogue-prix § 5, sous-ensemble MVP) et publication des
//! jeux (§ 6.3, § 6.4 étape 1, D-CAT-20).
//!
//! - [`DepotPg::importer_catalogue`] : insère des versions en **ajout seul** ; chaque version est
//!   accompagnée, dans la même transaction, d'un JET `PARAM_MODIFIE` (ou `PARAM_FISCAL_MODIFIE`
//!   avec deux validateurs pour les classes, taux et matrice) de la chaîne serveur, que la ligne
//!   cite (CAT § 8.1 règle 1). Une version déjà présente avec le même contenu est ignorée
//!   (import idempotent) ; avec un autre contenu, l'import est refusé (jamais de réécriture).
//! - [`DepotPg::publier_catalogue`] : calcule le jeu de l'établissement de la chaîne serveur
//!   (`SRV-<etab>`), refuse un jeu incohérent (instantané `tilo-domain` à chaque bascule) ou une
//!   réduction annoncée dont le prix de référence a baissé avant son début (LEG-CAT-11), puis
//!   inscrit le jeu et le JET `REFERENTIEL_PUBLIE` doublement signé dans la même transaction.
//! - lecture pour l'API : publication courante, manifeste, versions par clé (empreinte revérifiée
//!   à chaque lecture).
//!
//! Écart provisoire : la conception range les objets de portée assujetti dans la chaîne `SRV-A`
//! (CAT § 8.1 règle 2) ; tant que le serveur ne tient qu'une chaîne, tout est inscrit dans
//! `SRV-<etab>`.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{Postgres, Row, Transaction};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::referentiel::{PublicationJeu, decoder_manifeste};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::edition::{derniere_version, etablissements_connus, references_en_baisse};
use tilo_referentiel::modele::{Contenu, Domaine, ValeurPromotion};
use tilo_referentiel::{JeuCatalogue, VersionScellee};

use crate::{
    ChaineServeur, DepotPg, ErreurDepot, charger_enregistrement, donnee, empreinte, operateur,
    vers_i64, vers_u64,
};

/// Bilan d'un import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BilanImport {
    /// Versions insérées (avec leur JET).
    pub inserees: usize,
    /// Versions déjà présentes à l'identique (ignorées).
    pub deja_presentes: usize,
    /// Position (`seq`) du premier JET inscrit dans la chaîne serveur, s'il y en a un.
    pub jet_premier: Option<u64>,
    /// Position (`seq`) du dernier JET inscrit dans la chaîne serveur, s'il y en a un.
    pub jet_dernier: Option<u64>,
}

/// Mention inscrite au JET d'une validation par mandat (D-MCP-02).
pub const MENTION_MANDAT: &str = "validation par mandat (politique AGENT_MANDATE)";

/// Validation par mandat d'un agent (D-MCP-02, REF § 1.5) : le compte de service qui a proposé
/// les versions fiscales les valide lui-même, parce que l'exploitant a activé la politique
/// `AGENT_MANDATE`. Le chemin d'écriture est inchangé (ajout seul, JET `PARAM_FISCAL_MODIFIE`
/// dans la même transaction) ; seul le contrôle « deux validateurs distincts » est remplacé par
/// la trace du mandat (champ `validation` du JET).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MandatValidation {
    /// Auteur inscrit comme unique validateur (`MCP:<compte>`).
    pub mandataire: String,
    /// Politique en vigueur (`AGENT_MANDATE`).
    pub politique: String,
    /// Version de la politique de validation.
    pub politique_v: u32,
    /// Empreinte (SHA-512 hexadécimal) de la proposition validée, par empreinte de version.
    pub empreintes_proposition: BTreeMap<String, String>,
}

/// Mode de validation des versions fiscales d'un import.
#[derive(Clone, Copy, Debug)]
pub enum ValidationFiscale<'a> {
    /// Double validation : deux identifiants distincts (REF § 1.5, D-STO-10).
    Validateurs(&'a [String]),
    /// Validation par mandat d'un agent (D-MCP-02).
    Mandat(&'a MandatValidation),
}

/// Version d'un objet que l'auteur avait sous les yeux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionAttendue {
    /// Domaine de l'objet.
    pub domaine: Domaine,
    /// Identifiant.
    pub id: String,
    /// Dernière version connue (0 : objet absent).
    pub version: u32,
}

/// Conditions d'un import, contrôlées sous le verrou qui sérialise les versions.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConditionsImport<'a> {
    /// Versions courantes exigées ; sinon [`ErreurDepot::VersionPerimee`].
    pub attendues: &'a [VersionAttendue],
    /// Propositions acceptées par cet import (un lot, D-MCP-02) : leurs décisions `VALIDEE` sont
    /// inscrites dans la même transaction ; [`ErreurDepot::PropositionDecidee`] si l'une est déjà
    /// décidée.
    pub propositions: &'a [String],
}

/// Décision inscrite d'une proposition de paramètres (migration 0020).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionProposition {
    /// Référence choisie par l'appelant.
    pub reference: String,
    /// Vrai : acceptée, versions inscrites ; faux : refusée.
    pub validee: bool,
    /// Compte qui a décidé.
    pub auteur: String,
    /// Instant.
    pub decidee_le: Horodatage,
    /// Premier et dernier JET des versions inscrites (source, positions).
    pub jets: Option<(String, u64, u64)>,
}

/// Aperçu (lecture seule) du jeu que publierait [`DepotPg::publier_catalogue`] à un instant :
/// rien n'est inscrit, ni jeu ni JET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApercuCatalogue {
    /// Racine du jeu calculé.
    pub jeu_hash: Empreinte512,
    /// Vrai si le jeu est identique au jeu publié courant (aucune publication nécessaire).
    pub identique: bool,
    /// Versions du jeu.
    pub nb_versions: usize,
    /// Versions absentes du jeu publié courant (domaine, objet, version).
    pub nouvelles: Vec<(String, String, u32)>,
    /// Bascules futures détaillées.
    pub bascules: Vec<tilo_fiscal::referentiel::Bascule>,
    /// Nombre total de bascules futures.
    pub nb_bascules: u64,
    /// Résultat du contrôle de cohérence (`Err` : motif du refus qu'opposerait la publication).
    pub coherence: Result<(), String>,
}

/// Publication d'un jeu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationCatalogue {
    /// Racine du jeu.
    pub jeu_hash: Empreinte512,
    /// JET `REFERENTIEL_PUBLIE` scellé.
    pub enregistrement: EnregistrementScelle,
    /// Vrai si une nouvelle publication a été inscrite (faux : jeu identique au courant).
    pub nouvelle: bool,
    /// Versions du jeu.
    pub nb_versions: usize,
}

const VALIDEE: &str = "VALIDEE";

/// Inscrit la même décision pour chaque proposition d'un lot, dans l'ordre des références : deux
/// lots qui se recoupent ne s'attendent jamais l'un l'autre.
async fn inscrire_decisions(
    tx: &mut Transaction<'_, Postgres>,
    references: &[String],
    validee: bool,
    auteur: &AuteurAction,
    maintenant: Horodatage,
    jets: Option<(String, u64, u64)>,
) -> Result<(), ErreurDepot> {
    for reference in references.iter().collect::<BTreeSet<_>>() {
        inscrire_decision(tx, reference, validee, auteur, maintenant, jets.clone()).await?;
    }
    Ok(())
}

/// Inscrit la décision d'une proposition, une seule fois : la clé primaire départage deux
/// décisions simultanées, la seconde attend la fin de la première.
async fn inscrire_decision(
    tx: &mut Transaction<'_, Postgres>,
    reference: &str,
    validee: bool,
    auteur: &AuteurAction,
    maintenant: Horodatage,
    jets: Option<(String, u64, u64)>,
) -> Result<(), ErreurDepot> {
    if reference.is_empty() || reference.chars().count() > 200 {
        return Err(refus("référence de proposition : 1 à 200 caractères"));
    }
    let (source, premier, dernier) = match jets {
        Some((s, p, d)) => (Some(s), Some(vers_i64(p)?), Some(vers_i64(d)?)),
        None => (None, None, None),
    };
    let inscrite = sqlx::query(
        "INSERT INTO referentiel.decision_proposition (reference, decision, auteur, decidee_le, \
         jet_source_id, jet_premier, jet_dernier) VALUES ($1, $2, $3, $4::timestamptz, $5, $6, $7) \
         ON CONFLICT (reference) DO NOTHING",
    )
    .bind(reference)
    .bind(if validee { VALIDEE } else { "REFUSEE" })
    .bind(auteur.libelle())
    .bind(maintenant.en_rfc3339())
    .bind(source)
    .bind(premier)
    .bind(dernier)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if inscrite == 1 {
        return Ok(());
    }
    let decision: String = sqlx::query_scalar(
        "SELECT decision FROM referentiel.decision_proposition WHERE reference = $1",
    )
    .bind(reference)
    .fetch_one(&mut **tx)
    .await?;
    Err(ErreurDepot::PropositionDecidee {
        reference: reference.to_owned(),
        decision,
    })
}

fn refus(m: impl Into<String>) -> ErreurDepot {
    ErreurDepot::Referentiel(m.into())
}

fn date_serveur(maintenant: Horodatage) -> Result<DateMetier, ErreurDepot> {
    maintenant
        .en_rfc3339()
        .get(..10)
        .and_then(|d| DateMetier::depuis_texte(d).ok())
        .ok_or_else(|| donnee("horodatage serveur illisible"))
}

/// Établissement d'une chaîne serveur `SRV-<etab>`.
fn etablissement(serveur: &ChaineServeur) -> Result<String, ErreurDepot> {
    serveur
        .source_id
        .as_str()
        .strip_prefix("SRV-")
        .filter(|e| *e != "A")
        .map(str::to_owned)
        .ok_or_else(|| refus("publication réservée à une chaîne SRV-<etab>"))
}

/// Contenu interne (objet JSON) d'une version, pour les colonnes typées.
fn contenu_json(v: &VersionScellee) -> Result<String, ErreurDepot> {
    let valeur = serde_json::to_value(&v.version.contenu).map_err(donnee)?;
    valeur
        .as_object()
        .and_then(|o| o.values().next())
        .map(ToString::to_string)
        .ok_or_else(|| donnee("contenu de version illisible"))
}

const COMMUNES: &str =
    "id, version, valide_depuis, effet_au, hash_contenu, canon, jet_source_id, jet_seq";
const VALEURS: &str = "$1::uuid, $2, $3::timestamptz, $4::date, $5, $6, $7, $8";

impl DepotPg {
    /// Importe des versions de catalogue (ajout seul, JET par version, même transaction).
    /// `auteur` : compte qui inscrit les versions (import, édition, validation d'une proposition),
    /// avec son rôle, son origine et le second facteur (LEG-INALT-02), inscrit au JET.
    /// `validateurs` : deux identifiants distincts, exigés si une version est fiscale (double
    /// validation, REF § 1.5 ; pour une proposition : son auteur puis le validateur).
    pub async fn importer_catalogue(
        &self,
        serveur: &ChaineServeur,
        versions: &[VersionScellee],
        auteur: &AuteurAction,
        validateurs: &[String],
        maintenant: Horodatage,
    ) -> Result<BilanImport, ErreurDepot> {
        self.importer_catalogue_valide(
            serveur,
            versions,
            auteur,
            ValidationFiscale::Validateurs(validateurs),
            maintenant,
        )
        .await
    }

    /// Comme [`DepotPg::importer_catalogue`], avec le mode de validation explicite : double
    /// validation, ou mandat d'un agent (D-MCP-02) inscrit au JET de chaque version fiscale
    /// (`validation` : mode, politique, mention, empreinte de la proposition).
    // F-CAT-12 : Désactivation sans suppression.
    pub async fn importer_catalogue_valide(
        &self,
        serveur: &ChaineServeur,
        versions: &[VersionScellee],
        auteur: &AuteurAction,
        validation: ValidationFiscale<'_>,
        maintenant: Horodatage,
    ) -> Result<BilanImport, ErreurDepot> {
        self.importer_catalogue_sous_conditions(
            serveur,
            versions,
            auteur,
            validation,
            ConditionsImport::default(),
            maintenant,
        )
        .await
    }

    /// Comme [`DepotPg::importer_catalogue_valide`], sous [`ConditionsImport`] : tout est écrit
    /// (versions, JET, décision), ou rien.
    pub async fn importer_catalogue_sous_conditions(
        &self,
        serveur: &ChaineServeur,
        versions: &[VersionScellee],
        auteur: &AuteurAction,
        validation: ValidationFiscale<'_>,
        conditions: ConditionsImport<'_>,
        maintenant: Horodatage,
    ) -> Result<BilanImport, ErreurDepot> {
        let mut triees: Vec<&VersionScellee> = versions.iter().collect();
        triees.sort_by(|a, b| {
            (a.version.domaine(), &a.version.id, a.version.version).cmp(&(
                b.version.domaine(),
                &b.version.id,
                b.version.version,
            ))
        });
        let fiscal = triees.iter().any(|v| v.version.domaine().est_fiscal());
        let validateurs: Vec<String> = match validation {
            ValidationFiscale::Validateurs(v) => {
                if fiscal && (v.len() != 2 || v.first() == v.get(1)) {
                    return Err(refus(
                        "donnée fiscale : deux validateurs distincts exigés (REF § 1.5)",
                    ));
                }
                v.to_vec()
            }
            ValidationFiscale::Mandat(m) => {
                if m.mandataire.trim().is_empty() || m.politique != "AGENT_MANDATE" {
                    return Err(refus(
                        "validation par mandat : mandataire et politique AGENT_MANDATE exigés \
                         (D-MCP-02)",
                    ));
                }
                if let Some(v) = triees.iter().find(|v| {
                    v.version.domaine().est_fiscal()
                        && !m.empreintes_proposition.contains_key(&v.hash.en_hex())
                }) {
                    return Err(refus(format!(
                        "validation par mandat : {} {} v{} sans proposition (D-MCP-02)",
                        v.version.domaine().code(),
                        v.version.id,
                        v.version.version
                    )));
                }
                vec![m.mandataire.clone()]
            }
        };
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        for a in conditions.attendues {
            let courante: i32 = sqlx::query_scalar(
                "SELECT coalesce(max(version), 0) FROM referentiel.version_canon \
                 WHERE domaine = $1 AND objet_id = $2",
            )
            .bind(a.domaine.code())
            .bind(&a.id)
            .fetch_one(&mut *tx)
            .await?;
            crate::exiger_version(
                || format!("{} {}", a.domaine.code(), a.id),
                Some(a.version),
                u32::try_from(courante).map_err(donnee)?,
            )?;
        }
        let mut bilan = BilanImport::default();
        for v in triees {
            let dom = v.version.domaine();
            let existant: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT hash_contenu FROM referentiel.version_canon \
                 WHERE domaine = $1 AND objet_id = $2 AND version = $3",
            )
            .bind(dom.code())
            .bind(&v.version.id)
            .bind(i32::try_from(v.version.version).map_err(donnee)?)
            .fetch_optional(&mut *tx)
            .await?;
            match existant {
                Some(h) if h == v.hash.octets().as_slice() => {
                    bilan.deja_presentes = bilan.deja_presentes.saturating_add(1);
                    continue;
                }
                Some(_) => {
                    return Err(refus(format!(
                        "{} {} v{} déjà publiée avec un autre contenu : créer une nouvelle version \
                         (ajout seul, LEG-INALT-01)",
                        dom.code(),
                        v.version.id,
                        v.version.version
                    )));
                }
                None => {}
            }
            let operation = if v.version.version == 1 {
                "CREATION"
            } else {
                "MODIFICATION"
            };
            let mut details = vec![
                ("domaine", ValeurCanonique::chaine(dom.domaine_jet())),
                ("table", ValeurCanonique::chaine(dom.table())),
                ("id", ValeurCanonique::chaine(&v.version.id)),
                (
                    "version",
                    ValeurCanonique::Entier(i64::from(v.version.version)),
                ),
                ("hash_contenu", ValeurCanonique::chaine(&v.hash.en_hex())),
                (
                    "resume_diff",
                    ValeurCanonique::Tableau(vec![ValeurCanonique::objet([(
                        "operation",
                        ValeurCanonique::chaine(operation),
                    )])]),
                ),
                ("auteur", auteur.en_valeur()),
            ];
            let code = if dom.est_fiscal() {
                details.push(("effet_au", ValeurCanonique::chaine(&v.version.effet)));
                details.push((
                    "validateurs",
                    ValeurCanonique::Tableau(
                        validateurs
                            .iter()
                            .map(|x| ValeurCanonique::chaine(x))
                            .collect(),
                    ),
                ));
                if let ValidationFiscale::Mandat(m) = validation {
                    let empreinte = m
                        .empreintes_proposition
                        .get(&v.hash.en_hex())
                        .map(String::as_str)
                        .unwrap_or_default();
                    details.push((
                        "validation",
                        ValeurCanonique::objet([
                            ("mode", ValeurCanonique::chaine("MANDAT")),
                            ("politique", ValeurCanonique::chaine(&m.politique)),
                            (
                                "politique_v",
                                ValeurCanonique::Entier(i64::from(m.politique_v)),
                            ),
                            ("mention", ValeurCanonique::chaine(MENTION_MANDAT)),
                            ("empreinte_proposition", ValeurCanonique::chaine(empreinte)),
                        ]),
                    ));
                }
                CodeJet::ParamFiscalModifie
            } else {
                CodeJet::ParamModifie
            };
            let ev = serveur.evenement(code, maintenant, details)?;
            let jet = self.jet_serveur(&mut tx, serveur, &mut etat, &ev).await?;
            inserer_version(
                &mut tx,
                v,
                serveur.source_id.as_str(),
                vers_i64(jet.en_tete.seq.get())?,
            )
            .await?;
            bilan.inserees = bilan.inserees.saturating_add(1);
            let seq = jet.en_tete.seq.get();
            bilan.jet_premier.get_or_insert(seq);
            bilan.jet_dernier = Some(seq);
        }
        let jets = bilan
            .jet_premier
            .zip(bilan.jet_dernier)
            .map(|(p, d)| (serveur.source_id.as_str().to_owned(), p, d));
        let acceptees = conditions.propositions;
        inscrire_decisions(&mut tx, acceptees, true, auteur, maintenant, jets).await?;
        tx.commit().await?;
        tracing::info!(
            inserees = bilan.inserees,
            deja = bilan.deja_presentes,
            "catalogue importé"
        );
        Ok(bilan)
    }

    /// Refuse les propositions d'un lot, toutes ou aucune. [`ErreurDepot::PropositionDecidee`] si
    /// l'une est déjà décidée, y compris par une acceptation simultanée : ses versions sont alors
    /// en vigueur.
    pub async fn refuser_propositions(
        &self,
        references: &[String],
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<(), ErreurDepot> {
        let mut tx = self.pool.begin().await?;
        inscrire_decisions(&mut tx, references, false, auteur, maintenant, None).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Décision inscrite d'une proposition ; `None` : pas encore décidée. Permet au back-office de
    /// réparer sa propre copie après une interruption.
    pub async fn decision_proposition(
        &self,
        reference: &str,
    ) -> Result<Option<DecisionProposition>, ErreurDepot> {
        let ligne = sqlx::query(concat!(
            "SELECT reference, decision, auteur, ",
            crate::vente_en_ligne::utc!("decidee_le"),
            " AS decidee_le, jet_source_id, jet_premier, jet_dernier \
             FROM referentiel.decision_proposition WHERE reference = $1"
        ))
        .bind(reference)
        .fetch_optional(&self.pool)
        .await?;
        ligne
            .map(|l| {
                let decision: String = l.try_get("decision")?;
                let source: Option<String> = l.try_get("jet_source_id")?;
                let premier: Option<i64> = l.try_get("jet_premier")?;
                let dernier: Option<i64> = l.try_get("jet_dernier")?;
                let jets = match (source, premier, dernier) {
                    (Some(s), Some(p), Some(d)) => Some((s, vers_u64(p)?, vers_u64(d)?)),
                    _ => None,
                };
                Ok(DecisionProposition {
                    reference: l.try_get("reference")?,
                    validee: decision == VALIDEE,
                    auteur: l.try_get("auteur")?,
                    decidee_le: crate::vente_en_ligne::horodatage(&l, "decidee_le")?,
                    jets,
                })
            })
            .transpose()
    }

    /// Publie le jeu courant de l'établissement de `serveur` (`SRV-<etab>`) pour `perimetre`
    /// (`POSTE` ou `SITE`) : jeu filtré (CAT § 6.3), cohérence vérifiée à chaque bascule,
    /// JET `REFERENTIEL_PUBLIE` (avec son `auteur` : compte, rôle, origine, second facteur ;
    /// LEG-INALT-02) et ligne `referentiel.jeu` dans la même transaction. Un jeu identique au jeu
    /// courant n'est pas republié.
    pub async fn publier_catalogue(
        &self,
        serveur: &ChaineServeur,
        perimetre: &str,
        maintenant: Horodatage,
        version_logicielle_min: Option<&str>,
        auteur: &AuteurAction,
    ) -> Result<PublicationCatalogue, ErreurDepot> {
        let etab = etablissement(serveur)?;
        self.publier_catalogue_etablissement(
            serveur,
            &etab,
            perimetre,
            maintenant,
            version_logicielle_min,
            auteur,
        )
        .await
    }

    /// Comme [`Self::publier_catalogue`], pour un établissement explicite `etab` (code
    /// `[A-Z0-9]{1,16}`) : jeu filtré pour cet établissement (listes de prix et promotions qui le
    /// visent), JET `REFERENTIEL_PUBLIE` inscrit dans la chaîne `serveur`, qui doit être la chaîne
    /// de publication de l'établissement (`SRV-<etab>`, CAT § 8.1 règle 2) : sinon refus.
    pub async fn publier_catalogue_etablissement(
        &self,
        serveur: &ChaineServeur,
        etab: &str,
        perimetre: &str,
        maintenant: Horodatage,
        version_logicielle_min: Option<&str>,
        auteur: &AuteurAction,
    ) -> Result<PublicationCatalogue, ErreurDepot> {
        auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        if !(1..=16).contains(&etab.len())
            || !etab
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err(refus(format!(
                "établissement {etab} invalide ([A-Z0-9]{{1,16}})"
            )));
        }
        // Les postes n'acceptent que la publication de la chaîne SRV-<etab> (schema-catalogue-prix
        // § 6.4 étape 5 a) : une autre chaîne publierait un jeu inutilisable.
        let attendue =
            tilo_fiscal::referentiel::source_publication(etab).map_err(|e| refus(e.to_string()))?;
        if serveur.source_id != attendue {
            return Err(refus(format!(
                "le jeu de l'établissement {etab} se publie dans la chaîne {attendue}, pas dans {}",
                serveur.source_id
            )));
        }
        let etab = etab.to_owned();
        let aujourd_hui = date_serveur(maintenant)?;
        let t = maintenant.ms_unix();
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let lignes = sqlx::query(
            "SELECT domaine, objet_id, version, canon, hash_contenu FROM referentiel.version_canon",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut versions = Vec::with_capacity(lignes.len());
        for l in lignes {
            versions.push(lire_version(&l)?);
        }
        let (jeu, coherence) = jeu_a_publier(versions, &etab, t, aujourd_hui)?;
        coherence.map_err(refus)?;
        let jeu_hash = jeu.jeu_hash();
        let precedent = sqlx::query(
            "SELECT jeu_hash, manifeste, jet_source_id, jet_seq FROM referentiel.jeu \
             WHERE etablissement = $1 AND perimetre = $2 AND jet_source_id = $3 \
             ORDER BY jet_seq DESC LIMIT 1",
        )
        .bind(&etab)
        .bind(perimetre)
        .bind(serveur.source_id.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let mut jeu_precedent = None;
        let mut membres_precedents = BTreeSet::new();
        if let Some(p) = precedent {
            let h: Vec<u8> = p.try_get("jeu_hash")?;
            let h = empreinte(&h)?;
            if h == jeu_hash {
                let source: String = p.try_get("jet_source_id")?;
                let seq: i64 = p.try_get("jet_seq")?;
                let enregistrement = charger_enregistrement(&mut tx, &source, seq).await?;
                tx.commit().await?;
                return Ok(PublicationCatalogue {
                    jeu_hash,
                    enregistrement,
                    nouvelle: false,
                    nb_versions: jeu.versions().len(),
                });
            }
            let manifeste: Vec<u8> = p.try_get("manifeste")?;
            membres_precedents = decoder_manifeste(&manifeste)
                .map_err(donnee)?
                .into_iter()
                .collect();
            jeu_precedent = Some(h);
        }
        let nb_nouvelles = jeu
            .membres()
            .iter()
            .filter(|m| !membres_precedents.contains(*m))
            .count();
        let (bascules, nb_bascules) = jeu.bascules_futures(t, aujourd_hui);
        let publication = PublicationJeu {
            perimetre: perimetre.to_owned(),
            etablissement: etab.clone(),
            jeu_hash,
            jeu_precedent,
            nb_versions: u64::try_from(jeu.versions().len()).map_err(donnee)?,
            nb_nouvelles: u64::try_from(nb_nouvelles).map_err(donnee)?,
            bascules_futures: bascules,
            bascules_futures_nb: nb_bascules,
            version_logicielle_min: version_logicielle_min.map(str::to_owned),
            auteur: Some(auteur.clone()),
        };
        let mut ev = serveur.evenement(
            CodeJet::ReferentielPublie,
            maintenant,
            publication.details().map_err(|e| refus(e.to_string()))?,
        )?;
        ev.operateur = Some(operateur(auteur));
        let enregistrement = self.jet_serveur(&mut tx, serveur, &mut etat, &ev).await?;
        let manifeste = jeu.manifeste().map_err(|e| refus(e.to_string()))?;
        sqlx::query(
            "INSERT INTO referentiel.jeu (jet_source_id, jet_seq, jeu_hash, perimetre, \
             etablissement, manifeste, nb_versions, jeu_precedent, version_logicielle_min, \
             publie_le) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::timestamptz)",
        )
        .bind(serveur.source_id.as_str())
        .bind(vers_i64(enregistrement.en_tete.seq.get())?)
        .bind(jeu_hash.octets().as_slice())
        .bind(perimetre)
        .bind(&etab)
        .bind(manifeste.as_slice())
        .bind(i32::try_from(jeu.versions().len()).map_err(donnee)?)
        .bind(jeu_precedent.map(|h| h.octets().to_vec()))
        .bind(version_logicielle_min)
        .bind(maintenant.en_rfc3339())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(etablissement = %etab, jeu = %jeu_hash.en_hex(), "jeu de référentiel publié");
        Ok(PublicationCatalogue {
            jeu_hash,
            enregistrement,
            nouvelle: true,
            nb_versions: jeu.versions().len(),
        })
    }

    /// Aperçu du jeu de `etablissement` pour `perimetre` à `maintenant` (même calcul que
    /// [`Self::publier_catalogue`], en lecture seule) : versions nouvelles, bascules futures et
    /// contrôle de cohérence, à relire avant de publier.
    pub async fn apercu_catalogue(
        &self,
        etablissement: &str,
        perimetre: &str,
        maintenant: Horodatage,
    ) -> Result<ApercuCatalogue, ErreurDepot> {
        let aujourd_hui = date_serveur(maintenant)?;
        let t = maintenant.ms_unix();
        let lignes = sqlx::query(
            "SELECT domaine, objet_id, version, canon, hash_contenu FROM referentiel.version_canon",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut versions = Vec::with_capacity(lignes.len());
        for l in lignes {
            versions.push(lire_version(&l)?);
        }
        let (jeu, coherence) = jeu_a_publier(versions, etablissement, t, aujourd_hui)?;
        let jeu_hash = jeu.jeu_hash();
        let source = tilo_fiscal::referentiel::source_publication(etablissement)
            .map_err(|e| refus(e.to_string()))?;
        let precedent = sqlx::query(
            "SELECT jeu_hash, manifeste FROM referentiel.jeu \
             WHERE etablissement = $1 AND perimetre = $2 AND jet_source_id = $3 \
             ORDER BY jet_seq DESC LIMIT 1",
        )
        .bind(etablissement)
        .bind(perimetre)
        .bind(source.as_str())
        .fetch_optional(&self.pool)
        .await?;
        let mut membres_precedents = BTreeSet::new();
        let mut identique = false;
        if let Some(p) = precedent {
            let h: Vec<u8> = p.try_get("jeu_hash")?;
            identique = empreinte(&h)? == jeu_hash;
            let manifeste: Vec<u8> = p.try_get("manifeste")?;
            membres_precedents = decoder_manifeste(&manifeste)
                .map_err(donnee)?
                .into_iter()
                .collect();
        }
        let nouvelles = jeu
            .versions()
            .iter()
            .filter(|v| !membres_precedents.contains(&v.membre()))
            .map(|v| {
                (
                    v.version.domaine().code().to_owned(),
                    v.version.id.clone(),
                    v.version.version,
                )
            })
            .collect();
        let (bascules, nb_bascules) = jeu.bascules_futures(t, aujourd_hui);
        Ok(ApercuCatalogue {
            jeu_hash,
            identique,
            nb_versions: jeu.versions().len(),
            nouvelles,
            bascules,
            nb_bascules,
            coherence,
        })
    }

    /// Publication courante d'un établissement (JET `REFERENTIEL_PUBLIE` scellé).
    pub async fn publication_courante(
        &self,
        etablissement: &str,
        perimetre: &str,
    ) -> Result<Option<(Empreinte512, EnregistrementScelle)>, ErreurDepot> {
        // Seule la chaîne SRV-<etab> publie pour l'établissement (les positions de chaînes
        // différentes ne sont pas comparables).
        let Ok(source) = tilo_fiscal::referentiel::source_publication(etablissement) else {
            return Ok(None);
        };
        let mut tx = self.pool.begin().await?;
        let ligne = sqlx::query(
            "SELECT jeu_hash, jet_source_id, jet_seq FROM referentiel.jeu \
             WHERE etablissement = $1 AND perimetre = $2 AND jet_source_id = $3 \
             ORDER BY jet_seq DESC LIMIT 1",
        )
        .bind(etablissement)
        .bind(perimetre)
        .bind(source.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let resultat = match ligne {
            Some(l) => {
                let h: Vec<u8> = l.try_get("jeu_hash")?;
                let source: String = l.try_get("jet_source_id")?;
                let seq: i64 = l.try_get("jet_seq")?;
                Some((
                    empreinte(&h)?,
                    charger_enregistrement(&mut tx, &source, seq).await?,
                ))
            }
            None => None,
        };
        tx.commit().await?;
        Ok(resultat)
    }

    /// Manifeste d'un jeu publié pour un établissement (un poste ne lit que les jeux de son
    /// établissement).
    pub async fn manifeste_jeu(
        &self,
        etablissement: &str,
        jeu_hash: &Empreinte512,
    ) -> Result<Option<Vec<u8>>, ErreurDepot> {
        Ok(sqlx::query_scalar(
            "SELECT manifeste FROM referentiel.jeu WHERE jeu_hash = $1 AND etablissement = $2 \
             ORDER BY jet_seq DESC LIMIT 1",
        )
        .bind(jeu_hash.octets().as_slice())
        .bind(etablissement)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Canons des versions demandées (les clés inconnues sont omises) ; l'empreinte de chaque
    /// canon est revérifiée à la lecture.
    pub async fn versions_catalogue(
        &self,
        cles: &[(String, String, u32)],
    ) -> Result<Vec<(String, String, u32, Vec<u8>)>, ErreurDepot> {
        let mut resultat = Vec::with_capacity(cles.len());
        for (domaine, objet_id, version) in cles {
            let ligne = sqlx::query(
                "SELECT domaine, objet_id, version, canon, hash_contenu \
                 FROM referentiel.version_canon \
                 WHERE domaine = $1 AND objet_id = $2 AND version = $3",
            )
            .bind(domaine)
            .bind(objet_id)
            .bind(i32::try_from(*version).map_err(donnee)?)
            .fetch_optional(&self.pool)
            .await?;
            if let Some(l) = ligne {
                let v = lire_version(&l)?;
                resultat.push((domaine.clone(), objet_id.clone(), *version, v.canon));
            }
        }
        Ok(resultat)
    }
}

/// Jeu de l'établissement et motif qui empêcherait sa publication : jeu incohérent, ou réduction
/// annoncée dont le prix de référence a baissé avant son début (LEG-CAT-11, TECH-CAT-11).
fn jeu_a_publier(
    versions: Vec<VersionScellee>,
    etab: &str,
    t: i64,
    aujourd_hui: DateMetier,
) -> Result<(JeuCatalogue, Result<(), String>), ErreurDepot> {
    let complet = JeuCatalogue::construire(versions).map_err(|e| refus(e.to_string()))?;
    let jeu = complet
        .pour_etablissement(etab, t, aujourd_hui)
        .map_err(|e| refus(e.to_string()))?;
    let verdict = match jeu.verifier_coherence(etab, t, aujourd_hui) {
        Err(e) => Err(format!("jeu incohérent, publication refusée : {e}")),
        Ok(()) => references_a_jour(&complet, &jeu, etab, t),
    };
    Ok((jeu, verdict))
}

/// Les prix des 30 jours passés ne sont que dans l'historique `complet` ; seules les promotions
/// publiées dans `jeu` comptent.
fn references_a_jour(
    complet: &JeuCatalogue,
    jeu: &JeuCatalogue,
    etab: &str,
    t: i64,
) -> Result<(), String> {
    let connus = etablissements_connus(complet.versions(), Some(etab));
    let baisses = references_en_baisse(complet, &connus, t).map_err(|e| e.to_string())?;
    let dernier = |domaine: Domaine, id: &str| derniere_version(complet.versions(), domaine, id);
    let motifs: Vec<String> = baisses
        .iter()
        .filter(|b| {
            jeu.versions().iter().any(|v| {
                v.version.domaine() == Domaine::ReglePrix
                    && v.version.id == b.promotion_id
                    && v.version.version == b.version
            })
        })
        .map(|b| {
            let article = match dernier(Domaine::Article, &b.article).map(|v| &v.version.contenu) {
                Some(Contenu::Article(a)) => a.code.as_str(),
                _ => b.article.as_str(),
            };
            b.to_string().replace(&b.article, article)
        })
        .collect();
    if motifs.is_empty() {
        return Ok(());
    }
    Err(format!("publication refusée : {}", motifs.join(" ; ")))
}

/// Relit une version de la vue `version_canon` : canon strict, empreinte et clé revérifiées.
pub(crate) fn lire_version(l: &sqlx::postgres::PgRow) -> Result<VersionScellee, ErreurDepot> {
    let domaine: String = l.try_get("domaine")?;
    let objet_id: String = l.try_get("objet_id")?;
    let version: i32 = l.try_get("version")?;
    let canon: Vec<u8> = l.try_get("canon")?;
    let hash: Vec<u8> = l.try_get("hash_contenu")?;
    if sha512(&canon).octets().as_slice() != hash.as_slice() {
        return Err(donnee(format!(
            "{domaine} {objet_id} v{version} : empreinte du canon différente (altération)"
        )));
    }
    let v = VersionScellee::depuis_canon(&canon).map_err(donnee)?;
    if v.version.domaine().code() != domaine
        || v.version.id != objet_id
        || i64::from(v.version.version) != i64::from(version)
    {
        return Err(donnee(format!(
            "{domaine} {objet_id} v{version} : clé différente du canon (altération)"
        )));
    }
    Ok(v)
}

/// Insère une version et ses lignes filles ; colonnes typées dérivées du contenu canonique.
async fn inserer_version(
    tx: &mut Transaction<'_, Postgres>,
    v: &VersionScellee,
    jet_source: &str,
    jet_seq: i64,
) -> Result<(), ErreurDepot> {
    let contenu = contenu_json(v)?;
    let (colonnes, expressions) = match &v.version.contenu {
        Contenu::Categorie(_) => ("code, parent_id", "c->>'code', (c->>'parent')::uuid"),
        Contenu::ClasseFiscale(_) => ("code, actif", "c->>'code', (c->>'actif')::boolean"),
        Contenu::Article(_) => (
            "code, libelle, libelle_ticket, categorie_id, classe_fiscale_id, nature, \
             nature_operation, unite, mode_quantite, prix_libre, actif",
            "c->>'code', c->>'libelle', c->>'libelle_ticket', (c->>'categorie')::uuid, \
             (c->>'classe_fiscale')::uuid, c->>'nature', c->>'nature_operation', c->>'unite', \
             c->>'mode_quantite', (c->>'prix_libre')::boolean, (c->>'actif')::boolean",
        ),
        Contenu::TauxTva(_) => ("code_taux, territoire", "c->>'code_taux', c->>'territoire'"),
        Contenu::RegleTva(_) => (
            "portee, territoire, actif",
            "c->>'portee', c->>'territoire', (c->>'actif')::boolean",
        ),
        Contenu::ListePrix(_) => (
            "code, type_liste, base_prix, priorite, actif, etablissements",
            "c->>'code', c->>'type_liste', c->>'base_prix', (c->>'priorite')::integer, \
             (c->>'actif')::boolean, \
             ARRAY(SELECT jsonb_array_elements_text(coalesce(c->'etablissements', '[]'::jsonb)))",
        ),
        Contenu::Prix(_) => (
            "liste_id, article_id, actif",
            "(c->>'liste')::uuid, (c->>'article')::uuid, (c->>'actif')::boolean",
        ),
        Contenu::ReglePrix(_) => (
            "code, libelle, valeur_type, valeur, periode, etablissements, quantite_min, \
             cumulable, priorite, actif",
            "c->>'code', c->>'libelle', $10, $11, \
             tstzrange((c->>'debut')::timestamptz, (c->>'fin')::timestamptz, '[)'), \
             ARRAY(SELECT jsonb_array_elements_text(coalesce(c->'etablissements', '[]'::jsonb))), \
             (c->>'quantite_min_milli')::bigint, (c->>'cumulable')::boolean, \
             (c->>'priorite')::integer, (c->>'actif')::boolean",
        ),
    };
    let requete = format!(
        "INSERT INTO referentiel.{} ({COMMUNES}, {colonnes}) SELECT {VALEURS}, {expressions} \
         FROM (SELECT $9::jsonb AS c) AS s",
        v.version.domaine().table()
    );
    let version = i32::try_from(v.version.version).map_err(donnee)?;
    let mut q = sqlx::query(sqlx::AssertSqlSafe(requete))
        .bind(&v.version.id)
        .bind(version)
        .bind(&v.version.valide_depuis)
        .bind(&v.version.effet)
        .bind(v.hash.octets().as_slice())
        .bind(v.canon.as_slice())
        .bind(jet_source)
        .bind(jet_seq)
        .bind(&contenu);
    if let Contenu::ReglePrix(r) = &v.version.contenu {
        let (nature, valeur) = match r.valeur {
            ValeurPromotion::PrixFixe(m) => ("PRIX_FIXE", m),
            ValeurPromotion::RemisePourcent(bp) => ("REMISE_POURCENT", i64::from(bp)),
            ValeurPromotion::RemiseMontant(m) => ("REMISE_MONTANT", m),
        };
        q = q.bind(nature).bind(valeur);
    }
    q.execute(&mut **tx).await?;

    let enfants: Option<(&str, &str)> = match &v.version.contenu {
        Contenu::TauxTva(_) => Some((
            "INSERT INTO referentiel.taux_tva_periode (taux_id, version, periode, taux_bp, \
             categorie, vatex, mention) SELECT $1::uuid, $2, \
             daterange((p->>'debut')::date, (p->>'fin')::date, '[)'), (p->>'taux_bp')::integer, \
             p->>'categorie', p->>'vatex', p->>'mention' \
             FROM jsonb_array_elements(($3::jsonb)->'periodes') AS p",
            "",
        )),
        Contenu::RegleTva(_) => Some((
            "INSERT INTO referentiel.regle_tva_entree (regle_id, version, classe_id, regime, \
             periode, code_taux, vatex, mention) SELECT $1::uuid, $2, (e->>'classe')::uuid, \
             e->>'regime', daterange((e->>'debut')::date, (e->>'fin')::date, '[)'), \
             e->>'code_taux', e->>'vatex', e->>'mention' \
             FROM jsonb_array_elements(($3::jsonb)->'entrees') AS e",
            "",
        )),
        Contenu::Prix(_) => Some((
            "INSERT INTO referentiel.prix_periode (prix_id, version, palier, periode, montant) \
             SELECT $1::uuid, $2, (p->>'palier_milli')::bigint, \
             tstzrange((p->>'debut')::timestamptz, (p->>'fin')::timestamptz, '[)'), \
             (p->>'montant')::bigint FROM jsonb_array_elements(($3::jsonb)->'periodes') AS p",
            "",
        )),
        // D-CAT-31 : portée d'établissements de l'article (colonne dérivée du canon).
        Contenu::Article(_) => Some((
            "INSERT INTO referentiel.article_etablissement (article_id, version, etablissement) \
             SELECT $1::uuid, $2, e FROM jsonb_array_elements_text(\
             coalesce(($3::jsonb)->'etablissements', '[]'::jsonb)) AS e",
            "",
        )),
        _ => None,
    };
    if let Some((requete, _)) = enfants {
        sqlx::query(requete)
            .bind(&v.version.id)
            .bind(version)
            .bind(&contenu)
            .execute(&mut **tx)
            .await?;
    }
    if let Contenu::ReglePrix(r) = &v.version.contenu {
        use tilo_referentiel::modele::CiblePromotion;
        let toutes = r
            .cibles
            .iter()
            .map(|c| (c, false))
            .chain(r.exclusions.iter().map(|c| (c, true)));
        for (c, exclusion) in toutes {
            let (nature, cible) = match c {
                CiblePromotion::Article(a) => ("ARTICLE", a),
                CiblePromotion::Categorie(k) => ("CATEGORIE", k),
            };
            sqlx::query(
                "INSERT INTO referentiel.regle_prix_cible (regle_id, version, nature, cible_id, \
                 exclusion) VALUES ($1::uuid, $2, $3, $4::uuid, $5)",
            )
            .bind(&v.version.id)
            .bind(version)
            .bind(nature)
            .bind(cible)
            .bind(exclusion)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}
