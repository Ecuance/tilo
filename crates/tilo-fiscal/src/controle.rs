// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Contrôles **métier** par type d'enregistrement, après la vérification cryptographique des
//! chaînes (`chaine::verifier_chaine`) : c'est le moteur des contrôles de fond de `tilo-verify`
//! (archivage.md § 14.1 « moteur unique », § 14.2), partagé avec le poste et le serveur.
//!
//! Contrôles, sans aucune correction automatique (CLAUDE.md règle 1) :
//! - `TICKET` : relecture stricte et cohérence interne (totaux, ventilation de TVA, signes :
//!   INV-04, I-VEN-*) ; cumul des corrections sur l'original, toutes sources confondues
//!   (INV-INALT-05, INV-INALT-06, [`crate::cumul`]) ;
//! - `CLOTURE` : recalcul normatif du Z à partir des tickets, sessions et espèces de sa
//!   couverture, M = Σ des Z, exercice = Σ des M, grand total perpétuel, chaîne des clôtures
//!   (INV-CLO-01 à 14, [`crate::cloture::verifier_z`], [`crate::cloture::verifier_cloture_superieure`]) ;
//! - `SESSION_OUVERTURE`, `SESSION_FERMETURE`, `COMPTAGE`, `MOUVEMENT_ESPECES` : relecture,
//!   règles propres et suivi des espèces de la période ouverte (INV-CLO-14) ;
//! - `IMPRESSION` : règles du canon, document cité existant et identique (I-INA-08), aucun
//!   original après une première remise, duplicatas de rang contigu à partir de 1 par (document,
//!   source émettrice) (LEG-TICKET-04, TECH-TICKET-01, INA § 8.2) ;
//! - miroirs JET (INV-INALT-04) : chaque enregistrement à miroir est suivi de son miroir, et tout
//!   miroir cite un enregistrement existant ;
//! - `REFERENTIEL_PUBLIE` / `REFERENTIEL_APPLIQUE` : racine du jeu recalculée sur le manifeste
//!   et les canons exportés, publication citée présente et cohérente, enchaînement des jeux
//!   appliqués (D-CAT-20, schema-catalogue-prix § 6.4) ;
//! - `ACCUSE_RECEPTION` : canon, signataire, et tête acquittée égale à l'enregistrement de la
//!   source acquittée quand elle est exportée (INV-INALT-10 : troncature prouvée par l'accusé) ;
//! - `ARCHIVE` : couvertures recalculées et racine de Merkle de l'archive (AR § 8.2) ;
//!   continuité avec le segment qui suit une couverture antérieure (AR § 4.2) ;
//! - `EXPORT` : canon strict, miroir JET `EXPORT` aux détails identiques, et périmètre recoupé
//!   avec les chaînes exportées : la tête attestée de chaque source doit figurer, identique, dans
//!   la chaîne actuelle (réécriture ou troncature postérieure à l'export détectée, INV-INALT-10).
//!   L'enregistrement qui atteste un export n'est jamais dans cet export (instantané pris avant
//!   l'inscription, [`crate::attestation_export`]) : il est contrôlé dans les exports suivants ;
//! - `PAIEMENT_TENTATIVE` : canon, puis recoupement de chaque issue avec son initiale et de chaque
//!   débit accepté avec le règlement qui le cite (TECH-PAI-01, MS § 6.4) ;
//! - `FACTURE`, `POLITIQUE` : contenu **non contrôlé** (D-FAC-01), dit par un avertissement ; tout
//!   type hors du catalogue est rapporté `TYPE_INCONNU` (MS § 3.4) ;
//! - sources citées (accusé, `EXPORT`, `ARCHIVE`) mais absentes de l'export : listées dans
//!   [`BilanControle::sources_absentes`] (INV-INALT-10), l'appelant décide de la gravité.
//!
//! Chaque anomalie a une **gravité** : `Integrite` (falsification ou corruption, code 1 de
//! `tilo-verify`) ou `Incomplet` (élément nécessaire absent de l'export, code 2).

use std::collections::{BTreeMap, BTreeSet};

mod paiements;

use crate::accuse::{AccuseReception, TYPE_ACCUSE};
use crate::archive::{ArchiveCanonV1, CouvertureArchive, racine_archive};
use crate::attestation_export::ExportCanonV1;
use crate::chaine::{EnregistrementScelle, RefEnregistrement};
use crate::cloture::{
    ClotureScellee, Niveau, inclusions_omises, verifier_cloture_superieure, verifier_z,
};
use crate::cumul::{ErreurCumul, RegistreCorrections};
use crate::export::JeuExporte;
use crate::hachage::Empreinte512;
use crate::impression::{ImpressionCanonV1, NatureImpression};
use crate::jet::{CodeJet, EvenementJet, RoleRef};
use crate::numerotation::{Seq, SourceId, TypeEnr};
use crate::paiement::PaiementTentativeCanonV1;
use crate::referentiel::{ApplicationJeu, PublicationJeu, decoder_manifeste, verifier_jeu};
use crate::session::{
    ComptageCanonV1, MouvementEspecesCanonV1, SessionFermetureCanonV1, SessionOuvertureCanonV1,
    SuiviEspeces,
};
use crate::temps::DateMetier;
use crate::ticket::{ErreurTicket, NatureTicket, TicketCanonV1};

/// Gravité d'une anomalie de contrôle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GraviteControle {
    /// Falsification ou corruption avérée (code de sortie 1 de `tilo-verify`).
    Integrite,
    /// Élément nécessaire au contrôle absent de l'export (code de sortie 2).
    Incomplet,
}

impl GraviteControle {
    /// Code stable (`INTEGRITE`, `INCOMPLET`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            GraviteControle::Integrite => "INTEGRITE",
            GraviteControle::Incomplet => "INCOMPLET",
        }
    }
}

/// Anomalie de contrôle métier, localisée par source et `seq`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnomalieControle {
    /// Source de l'enregistrement en cause.
    pub source_id: String,
    /// Position de l'enregistrement en cause (absente pour un jeu de référentiel).
    pub seq: Option<u64>,
    /// Type de l'enregistrement en cause.
    pub type_enr: String,
    /// Code stable (ex. `CLOTURE_INCOHERENTE`).
    pub code: &'static str,
    /// Invariant ou exigence concerné.
    pub invariant: &'static str,
    /// Détail en français.
    pub detail: String,
    /// Gravité.
    pub gravite: GraviteControle,
}

/// Chaîne d'une source, déjà vérifiée cryptographiquement, dans l'ordre des `seq`.
#[derive(Clone, Copy, Debug)]
pub struct ChaineControlee<'a> {
    /// Enregistrements, dans l'ordre de la chaîne.
    pub enregistrements: &'a [EnregistrementScelle],
    /// Vrai si la chaîne part de la genèse (sinon : segment après reprise, dont le début manque).
    pub depuis_genese: bool,
}

/// Entrée des contrôles métier.
#[derive(Clone, Debug, Default)]
pub struct EntreeControle<'a> {
    /// Chaînes complètes (ou segments) par source.
    pub chaines: BTreeMap<SourceId, ChaineControlee<'a>>,
    /// Pièces isolées d'autres chaînes, citées par l'export (publications du serveur…).
    pub pieces: &'a [EnregistrementScelle],
    /// Jeux de référentiel exportés.
    pub jeux: &'a [JeuExporte],
    /// Archives (SHA-512 du ZIP) dont la couverture est vérifiée **ailleurs** : l'archive
    /// précédente d'une archive d'exercice, citée par son manifeste et vérifiée avec son propre
    /// ZIP (AR § 8.3, `tilo-verify dossier`). Une couverture de ces archives entièrement
    /// antérieure aux segments exportés n'est alors pas une entrée manquante ; la continuité
    /// avec le segment qui la suit reste contrôlée.
    pub archives_verifiees_ailleurs: &'a [Empreinte512],
    /// Périmètre volontairement partiel, déclaré par l'utilisateur : une couverture d'archive non
    /// recalculable parce que des **sources entières** manquent est un avertissement.
    pub perimetre_partiel: bool,
}

/// Compteurs par type d'enregistrement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompteType {
    /// Enregistrements examinés.
    pub examines: u64,
    /// Anomalies rattachées à ce type.
    pub anomalies: u64,
}

/// Source citée par un enregistrement de l'export, mais dont la chaîne n'y figure pas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CitationAbsente {
    /// Plus haute position citée.
    pub seq_max: u64,
    /// Types et sources des enregistrements qui la citent (ex. `ACCUSE_RECEPTION de SRV-E01`).
    pub cite_par: BTreeSet<String>,
}

/// Résultat des contrôles métier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BilanControle {
    /// Anomalies, par source puis dans l'ordre des contrôles.
    pub anomalies: Vec<AnomalieControle>,
    /// Compteurs par type d'enregistrement (et `REFERENTIEL_JEU` pour les jeux).
    pub par_type: BTreeMap<String, CompteType>,
    /// Avertissements (n'affectent pas la conformité, sauf code 3 de `tilo-verify`).
    pub avertissements: Vec<String>,
    /// Sources citées par un accusé, un `EXPORT` ou une `ARCHIVE` et absentes de l'export
    /// (INV-INALT-10). Une source entièrement couverte par une archive vérifiée ailleurs
    /// ([`EntreeControle::archives_verifiees_ailleurs`]) n'y figure pas.
    pub sources_absentes: BTreeMap<SourceId, CitationAbsente>,
    /// Dernière position couverte, par source, par les archives vérifiées ailleurs.
    pub sources_archivees: BTreeMap<SourceId, u64>,
}

/// Type pseudo-enregistrement des jeux de référentiel dans les compteurs.
pub const TYPE_JEU: &str = "REFERENTIEL_JEU";

/// Incohérence du contenu d'un enregistrement, indépendamment des autres enregistrements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncoherenceContenu {
    /// Code stable (ex. `TICKET_INCOHERENT`), identique à celui de [`AnomalieControle`].
    pub code: &'static str,
    /// Invariant ou exigence concerné.
    pub invariant: &'static str,
    /// Détail en français.
    pub detail: String,
    /// `Integrite`, ou `Incomplet` si cette version du logiciel ne sait pas contrôler le contenu
    /// (type d'enregistrement ou version du moteur de calcul inconnus).
    pub gravite: GraviteControle,
}

/// Contrôle **strict et pur** du contenu d'un enregistrement selon son type : relecture du canon
/// (schéma fermé, type et source égaux à ceux de l'en-tête quand le canon les porte) et règles
/// propres au type. Ne vérifie ni chaînage, ni hash, ni signature
/// ([`crate::chaine::verifier_chaine`]), ni les relations entre enregistrements ([`controler`],
/// [`crate::cloture::verifier_z`], [`RegistreCorrections`]). Utilisable à l'ingestion, avant
/// d'accepter un enregistrement.
pub fn controler_contenu(e: &EnregistrementScelle) -> Result<(), IncoherenceContenu> {
    fn integrite<E: std::fmt::Display>(
        code: &'static str,
        invariant: &'static str,
    ) -> impl Fn(E) -> IncoherenceContenu {
        move |err| IncoherenceContenu {
            code,
            invariant,
            detail: err.to_string(),
            gravite: GraviteControle::Integrite,
        }
    }
    let t = &e.en_tete.type_enr;
    let source = &e.en_tete.source_id;
    if *t == TypeEnr::TICKET {
        let ticket = TicketCanonV1::depuis_enregistrement(e)
            .map_err(integrite("TICKET_ILLISIBLE", "INV-04"))?;
        ticket.valider().map_err(|err| incoherence_ticket(&err))
    } else if *t == TypeEnr::CLOTURE {
        ClotureScellee::depuis_enregistrement(e)
            .map_err(integrite("CLOTURE_ILLISIBLE", "CL-8.2"))?
            .cloture
            .valider()
            .map_err(integrite("CLOTURE_INCOHERENTE", "CL-8.2"))
    } else if *t == TypeEnr::SESSION_OUVERTURE {
        SessionOuvertureCanonV1::depuis_enregistrement(e)
            .and_then(|s| s.valider())
            .map_err(integrite("SESSION_INCOHERENTE", "INV-CLO-14"))
    } else if *t == TypeEnr::SESSION_FERMETURE {
        SessionFermetureCanonV1::depuis_enregistrement(e)
            .and_then(|s| s.valider())
            .map_err(integrite("SESSION_INCOHERENTE", "INV-CLO-14"))
    } else if *t == TypeEnr::COMPTAGE {
        ComptageCanonV1::depuis_enregistrement(e)
            .and_then(|s| s.valider())
            .map_err(integrite("SESSION_INCOHERENTE", "INV-CLO-14"))
    } else if *t == TypeEnr::MOUVEMENT_ESPECES {
        MouvementEspecesCanonV1::depuis_enregistrement(e)
            .and_then(|s| s.valider())
            .map_err(integrite("SESSION_INCOHERENTE", "INV-CLO-14"))
    } else if *t == TypeEnr::IMPRESSION {
        ImpressionCanonV1::depuis_enregistrement(e)
            .and_then(|i| i.valider())
            .map_err(integrite("IMPRESSION_INCOHERENTE", "I-INA-08"))
    } else if *t == TypeEnr::PAIEMENT_TENTATIVE {
        // Cycle de vie et absence de numéro de carte complet (MS § 6.4, TECH-PAI-01).
        PaiementTentativeCanonV1::depuis_enregistrement(e)
            .and_then(|p| p.valider())
            .map_err(integrite("PAIEMENT_INCOHERENT", "TECH-PAI-01"))
    } else if *t == TypeEnr::JET {
        let non_conforme = "JET_NON_CONFORME";
        let ev = EvenementJet::depuis_canon(&e.canon)
            .map_err(integrite(non_conforme, "INV-INALT-08"))?;
        ev.valider()
            .map_err(integrite(non_conforme, "INV-INALT-08"))?;
        if ev.source_id == *source {
            Ok(())
        } else {
            Err(integrite(non_conforme, "INV-INALT-08")(
                "source du canon différente de celle de l'en-tête",
            ))
        }
    } else if *t == TypeEnr::EXPORT {
        let x = ExportCanonV1::depuis_enregistrement(e)
            .map_err(integrite("EXPORT_ILLISIBLE", "F-FIS-13"))?;
        x.valider()
            .map_err(integrite("EXPORT_ILLISIBLE", "F-FIS-13"))?;
        if x.mode == source.mode() {
            Ok(())
        } else {
            Err(integrite("EXPORT_INCOHERENT", "F-FIS-13")(
                "mode différent de celui de la source",
            ))
        }
    } else if *t == TypeEnr::ARCHIVE {
        ArchiveCanonV1::depuis_canon(&e.canon)
            .map_err(integrite("ARCHIVE_INCOHERENTE", "AR-9.5"))?
            .valider()
            .map_err(integrite("ARCHIVE_INCOHERENTE", "AR-9.5"))
    } else if t.as_str() == TYPE_ACCUSE {
        AccuseReception::depuis_canon(&e.canon)
            .map(|_| ())
            .map_err(integrite("ACCUSE_INCOHERENT", "INV-INALT-10"))
    } else {
        Err(IncoherenceContenu {
            code: "TYPE_INCONNU",
            invariant: "MS-3.4",
            detail: format!("type d'enregistrement {t} inconnu : contenu non contrôlé"),
            gravite: GraviteControle::Incomplet,
        })
    }
}

/// Refus d'un ticket : une version inconnue du moteur de calcul rend le contrôle incomplet.
fn incoherence_ticket(err: &ErreurTicket) -> IncoherenceContenu {
    let (code, gravite) = match err {
        ErreurTicket::MoteurInconnu(_) => ("TICKET_MOTEUR_INCONNU", GraviteControle::Incomplet),
        _ => ("TICKET_INCOHERENT", GraviteControle::Integrite),
    };
    IncoherenceContenu {
        code,
        invariant: "INV-04",
        detail: err.to_string(),
        gravite,
    }
}

/// Types du catalogue (MS § 3.4) dont le contenu n'est pas encore contrôlé : chaînage, hash et
/// signatures seulement (D-FAC-01 pour les factures).
const TYPES_SANS_CONTROLE: [TypeEnr; 2] = [TypeEnr::FACTURE, TypeEnr::POLITIQUE];

struct Contexte<'a> {
    entree: &'a EntreeControle<'a>,
    index: BTreeMap<(SourceId, Seq), &'a EnregistrementScelle>,
    /// Enregistrements au contenu non contrôlé, par source et type.
    non_controles: BTreeMap<(SourceId, TypeEnr), u64>,
    bilan: BilanControle,
}

impl<'a> Contexte<'a> {
    fn signaler(
        &mut self,
        e: &EnregistrementScelle,
        code: &'static str,
        invariant: &'static str,
        detail: impl Into<String>,
        gravite: GraviteControle,
    ) {
        self.bilan.anomalies.push(AnomalieControle {
            source_id: e.en_tete.source_id.as_str().to_owned(),
            seq: Some(e.en_tete.seq.get()),
            type_enr: e.en_tete.type_enr.as_str().to_owned(),
            code,
            invariant,
            detail: detail.into(),
            gravite,
        });
    }

    fn integrite(
        &mut self,
        e: &EnregistrementScelle,
        code: &'static str,
        invariant: &'static str,
        detail: impl Into<String>,
    ) {
        self.signaler(e, code, invariant, detail, GraviteControle::Integrite);
    }

    fn incomplet(
        &mut self,
        e: &EnregistrementScelle,
        code: &'static str,
        invariant: &'static str,
        detail: impl Into<String>,
    ) {
        self.signaler(e, code, invariant, detail, GraviteControle::Incomplet);
    }

    /// Enregistrement cité par une référence : `Ok(Some)` présent et identique, `Ok(None)`
    /// absent de l'export, `Err` présent mais différent (hash).
    fn cite(
        &self,
        source: &SourceId,
        seq: Seq,
        hash: &Empreinte512,
    ) -> Result<Option<&'a EnregistrementScelle>, ()> {
        match self.index.get(&(source.clone(), seq)) {
            None => Ok(None),
            Some(e) if e.hash == *hash => Ok(Some(*e)),
            Some(_) => Err(()),
        }
    }

    /// Contenu d'un type sans contrôle propre dans [`controler_source`] ou [`controler_piece`].
    fn autre_type(&mut self, e: &EnregistrementScelle) {
        let t = &e.en_tete.type_enr;
        if TYPES_SANS_CONTROLE.contains(t) {
            let n = self
                .non_controles
                .entry((e.en_tete.source_id.clone(), t.clone()))
                .or_default();
            *n = n.saturating_add(1);
        } else if let Err(x) = controler_contenu(e) {
            self.signaler(e, x.code, x.invariant, x.detail, x.gravite);
        }
    }

    /// `e` cite la source `source` jusqu'à la position `seq` : elle doit être dans l'export.
    fn citer_source(&mut self, e: &EnregistrementScelle, source: &SourceId, seq: u64) {
        if seq == 0 || self.entree.chaines.contains_key(source) {
            return;
        }
        let c = self
            .bilan
            .sources_absentes
            .entry(source.clone())
            .or_default();
        c.seq_max = c.seq_max.max(seq);
        c.cite_par
            .insert(format!("{} de {}", e.en_tete.type_enr, e.en_tete.source_id));
    }

    /// La position `(source, seq)` devrait-elle figurer dans l'export ? (source exportée depuis
    /// une position antérieure ou égale).
    fn attendu_dans_export(&self, source: &SourceId, seq: Seq) -> bool {
        self.entree.chaines.get(source).is_some_and(|c| {
            c.enregistrements
                .first()
                .is_some_and(|p| p.en_tete.seq <= seq)
        })
    }
}

/// Exécute tous les contrôles métier sur l'export.
#[must_use]
pub fn controler(entree: &EntreeControle<'_>) -> BilanControle {
    let mut index = BTreeMap::new();
    for e in entree.pieces {
        index.insert((e.en_tete.source_id.clone(), e.en_tete.seq), e);
    }
    for chaine in entree.chaines.values() {
        for e in chaine.enregistrements {
            index.insert((e.en_tete.source_id.clone(), e.en_tete.seq), e);
        }
    }
    let mut cx = Contexte {
        entree,
        index,
        non_controles: BTreeMap::new(),
        bilan: BilanControle::default(),
    };
    let jeux = controler_jeux(&mut cx);
    let mut tickets: Vec<(
        usize,
        RefEnregistrement,
        TicketCanonV1,
        &EnregistrementScelle,
    )> = Vec::new();
    for (rang, (source, chaine)) in entree.chaines.iter().enumerate() {
        controler_source(&mut cx, source, chaine, &jeux, rang, &mut tickets);
    }
    for e in entree.pieces {
        controler_piece(&mut cx, e, &jeux);
    }
    controler_cumuls(&mut cx, &tickets);
    controler_paiements(&mut cx, &tickets);
    for ((source, t), n) in std::mem::take(&mut cx.non_controles) {
        cx.bilan.avertissements.push(format!(
            "{source} : {n} enregistrement(s) {t} : chaînage, hash et signatures vérifiés, contenu non contrôlé par cette version de l'outil (MS § 3.4)"
        ));
    }
    let archivees = &cx.bilan.sources_archivees;
    cx.bilan
        .sources_absentes
        .retain(|s, c| archivees.get(s).is_none_or(|fin| c.seq_max > *fin));

    // Compteurs par type.
    let mut par_type: BTreeMap<String, CompteType> = BTreeMap::new();
    let tous = entree
        .chaines
        .values()
        .flat_map(|c| c.enregistrements.iter())
        .chain(entree.pieces.iter());
    for e in tous {
        let c = par_type
            .entry(e.en_tete.type_enr.as_str().to_owned())
            .or_default();
        c.examines = c.examines.saturating_add(1);
    }
    if !entree.jeux.is_empty() {
        let c = par_type.entry(TYPE_JEU.to_owned()).or_default();
        c.examines = u64::try_from(entree.jeux.len()).unwrap_or(u64::MAX);
    }
    for a in &cx.bilan.anomalies {
        let c = par_type.entry(a.type_enr.clone()).or_default();
        c.anomalies = c.anomalies.saturating_add(1);
    }
    cx.bilan.par_type = par_type;
    cx.bilan
}

// ------------------------------------------------------------------ référentiel

/// Jeux exportés vérifiés : racine → (nombre de versions, jeu cohérent ?).
type JeuxVerifies = BTreeMap<Empreinte512, (u64, bool)>;

fn controler_jeux(cx: &mut Contexte<'_>) -> JeuxVerifies {
    let mut jeux = BTreeMap::new();
    for j in cx.entree.jeux {
        let resultat = decoder_manifeste(&j.manifeste)
            .and_then(|membres| verifier_jeu(&membres, &j.versions, &j.jeu_hash).map(|()| membres));
        let (nb, ok) = match resultat {
            Ok(membres) => (u64::try_from(membres.len()).unwrap_or(u64::MAX), true),
            Err(e) => {
                cx.bilan.anomalies.push(AnomalieControle {
                    source_id: String::new(),
                    seq: None,
                    type_enr: TYPE_JEU.to_owned(),
                    code: "REFERENTIEL_JEU_INCOHERENT",
                    invariant: "D-CAT-20",
                    detail: format!("jeu {} : {e}", j.jeu_hash.en_hex()),
                    gravite: GraviteControle::Integrite,
                });
                (0, false)
            }
        };
        jeux.insert(j.jeu_hash, (nb, ok));
    }
    jeux
}

fn controler_publication(
    cx: &mut Contexte<'_>,
    e: &EnregistrementScelle,
    ev: &EvenementJet,
    jeux: &JeuxVerifies,
) {
    match PublicationJeu::depuis_evenement(ev) {
        Err(err) => cx.integrite(e, "REFERENTIEL_INCOHERENT", "D-CAT-20", err.to_string()),
        Ok(p) => match jeux.get(&p.jeu_hash) {
            None => cx.bilan.avertissements.push(format!(
                "{} seq {} : jeu publié {} non exporté (racine non recalculée)",
                e.en_tete.source_id,
                e.en_tete.seq,
                p.jeu_hash.en_hex()
            )),
            Some((nb, true)) if *nb != p.nb_versions => cx.integrite(
                e,
                "REFERENTIEL_INCOHERENT",
                "D-CAT-20",
                format!("nb_versions {} ≠ {nb} membres du jeu", p.nb_versions),
            ),
            Some(_) => {}
        },
    }
}

fn controler_application(
    cx: &mut Contexte<'_>,
    e: &EnregistrementScelle,
    ev: &EvenementJet,
    jeux: &JeuxVerifies,
    precedent: &mut Option<Option<Empreinte512>>,
) {
    let app = match ApplicationJeu::depuis_evenement(ev) {
        Ok(a) => a,
        Err(err) => {
            if ev.details.contains_key("publication_ref") {
                cx.integrite(e, "REFERENTIEL_INCOHERENT", "D-CAT-20", err.to_string());
            } else {
                cx.bilan.avertissements.push(format!(
                    "{} seq {} : REFERENTIEL_APPLIQUE sans publication_ref (forme abrégée, non recoupée)",
                    e.en_tete.source_id, e.en_tete.seq
                ));
            }
            return;
        }
    };
    // Enchaînement des jeux appliqués par la source.
    if let Some(attendu) = precedent.as_ref()
        && app.jeu_precedent != *attendu
    {
        cx.integrite(
            e,
            "REFERENTIEL_INCOHERENT",
            "D-CAT-20",
            "jeu_precedent ≠ dernier jeu appliqué par la source",
        );
    }
    *precedent = Some(Some(app.hash_jeu));
    // Publication citée.
    let r = &app.publication_ref;
    match cx.cite(&r.source_id, r.seq, &r.hash) {
        Err(()) => cx.integrite(
            e,
            "REFERENTIEL_INCOHERENT",
            "I-INA-06",
            format!(
                "publication citée {} seq {} différente de celle de l'export",
                r.source_id, r.seq
            ),
        ),
        Ok(None) => cx.incomplet(
            e,
            "REFERENTIEL_PUBLICATION_ABSENTE",
            "D-CAT-20",
            format!(
                "publication {} seq {} absente de l'export",
                r.source_id, r.seq
            ),
        ),
        Ok(Some(p)) => {
            let publication = EvenementJet::depuis_canon(&p.canon)
                .ok()
                .and_then(|ev| PublicationJeu::depuis_evenement(&ev).ok());
            match publication {
                None => cx.integrite(
                    e,
                    "REFERENTIEL_INCOHERENT",
                    "D-CAT-20",
                    "l'enregistrement cité n'est pas un REFERENTIEL_PUBLIE lisible",
                ),
                Some(p) if p.jeu_hash != app.hash_jeu || p.nb_versions != app.nb_versions => cx
                    .integrite(
                        e,
                        "REFERENTIEL_INCOHERENT",
                        "D-CAT-20",
                        "jeu appliqué différent du jeu publié (racine ou nombre de versions)",
                    ),
                Some(_) => {}
            }
        }
    }
    // Jeu appliqué : racine recalculée.
    match jeux.get(&app.hash_jeu) {
        None => cx.incomplet(
            e,
            "REFERENTIEL_JEU_ABSENT",
            "D-CAT-20",
            format!("jeu appliqué {} absent de l'export", app.hash_jeu.en_hex()),
        ),
        Some((nb, true)) if *nb != app.nb_versions => cx.integrite(
            e,
            "REFERENTIEL_INCOHERENT",
            "D-CAT-20",
            format!("nb_versions {} ≠ {nb} membres du jeu", app.nb_versions),
        ),
        Some(_) => {}
    }
}

// ------------------------------------------------------------------ exports

/// Enregistrement `EXPORT` (F-FIS-13, INA § 6.4.11) : canon, miroir et périmètre attesté.
fn controler_export(
    cx: &mut Contexte<'_>,
    e: &EnregistrementScelle,
    enrs: &[EnregistrementScelle],
) {
    let x = match ExportCanonV1::depuis_enregistrement(e).and_then(|x| x.valider().map(|()| x)) {
        Ok(x) => x,
        Err(err) => {
            cx.integrite(e, "EXPORT_ILLISIBLE", "F-FIS-13", err.to_string());
            return;
        }
    };
    let source = &e.en_tete.source_id;
    if x.mode != source.mode() {
        cx.integrite(
            e,
            "EXPORT_INCOHERENT",
            "F-FIS-13",
            "mode différent de celui de la source",
        );
    }
    // Miroir JET : détails recopiés de l'enregistrement (son absence est rapportée par
    // controler_miroirs, MIROIR_ABSENT).
    let suivant = enrs
        .iter()
        .find(|s| e.en_tete.seq.succ().ok() == Some(s.en_tete.seq));
    if let Some(ev) = suivant
        .filter(|s| s.en_tete.type_enr == TypeEnr::JET)
        .and_then(|s| EvenementJet::depuis_canon(&s.canon).ok())
        .filter(|ev| ev.code == CodeJet::Export && reflete(ev, e))
    {
        let attendus: BTreeMap<String, crate::canon::ValeurCanonique> = x
            .details_miroir()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        if ev.details != attendus {
            cx.integrite(
                e,
                "EXPORT_MIROIR_DIVERGENT",
                "INV-INALT-04",
                "détails du miroir JET EXPORT différents de l'enregistrement",
            );
        }
    }
    // Périmètre attesté : chaque tête doit être un préfixe de la chaîne actuelle.
    for p in &x.sources {
        if &p.source_id == source && p.seq_fin >= e.en_tete.seq.get() {
            cx.integrite(
                e,
                "EXPORT_INCOHERENT",
                "F-FIS-13",
                "périmètre de la source émettrice postérieur à l'enregistrement EXPORT",
            );
            continue;
        }
        cx.citer_source(e, &p.source_id, p.seq_fin);
        let Ok(seq) = Seq::depuis_lecture(p.seq_fin) else {
            continue; // chaîne vide dans l'instantané : rien à recouper
        };
        match cx.cite(&p.source_id, seq, &p.hash_fin) {
            Ok(Some(_)) => {}
            Err(()) => cx.integrite(
                e,
                "EXPORT_PERIMETRE_DIVERGENT",
                "INV-INALT-10",
                format!(
                    "{} seq {} : enregistrement différent de celui attesté par l'export {} \
                     (réécriture postérieure à l'export)",
                    p.source_id, p.seq_fin, x.nom
                ),
            ),
            Ok(None) if cx.attendu_dans_export(&p.source_id, seq) => cx.integrite(
                e,
                "EXPORT_PERIMETRE_DIVERGENT",
                "INV-INALT-10",
                format!(
                    "{} seq {} attesté par l'export {} mais absent de la chaîne actuelle \
                     (troncature)",
                    p.source_id, p.seq_fin, x.nom
                ),
            ),
            Ok(None) => {} // source absente (citer_source) ou segment postérieur : non recoupée
        }
    }
}

// ------------------------------------------------------------------ miroirs

/// Code du miroir JET exigé pour un enregistrement métier (INA § 6.3, D-INA-02).
fn miroir_exige(e: &EnregistrementScelle) -> Option<CodeJet> {
    let t = &e.en_tete.type_enr;
    if *t == TypeEnr::SESSION_OUVERTURE {
        Some(CodeJet::SessionOuverte)
    } else if *t == TypeEnr::SESSION_FERMETURE {
        Some(CodeJet::SessionFermee)
    } else if *t == TypeEnr::MOUVEMENT_ESPECES {
        Some(CodeJet::MouvementEspeces)
    } else if *t == TypeEnr::CLOTURE {
        Some(CodeJet::ClotureEffectuee)
    } else if *t == TypeEnr::EXPORT {
        Some(CodeJet::Export)
    } else if *t == TypeEnr::TICKET {
        TicketCanonV1::depuis_enregistrement(e)
            .ok()
            .filter(|x| matches!(x.nature, NatureTicket::Annulation | NatureTicket::Retour))
            .map(|_| CodeJet::ContrePassation)
    } else if *t == TypeEnr::IMPRESSION {
        match ImpressionCanonV1::depuis_enregistrement(e).ok()?.nature {
            NatureImpression::Duplicata => Some(CodeJet::Duplicata),
            NatureImpression::EchecImpression | NatureImpression::EchecEnvoi => {
                Some(CodeJet::EchecImpression)
            }
            _ => None,
        }
    } else {
        None
    }
}

fn reflete(ev: &EvenementJet, e: &EnregistrementScelle) -> bool {
    ev.refs.iter().any(|r| {
        r.role == RoleRef::MiroirDe
            && r.reference.source_id == e.en_tete.source_id
            && r.reference.seq == e.en_tete.seq
            && r.reference.hash == e.hash
    })
}

fn controler_miroirs(cx: &mut Contexte<'_>, enrs: &[EnregistrementScelle]) {
    for (i, e) in enrs.iter().enumerate() {
        let Some(code) = miroir_exige(e) else {
            continue;
        };
        // Pour une clôture, le miroir suit la cascade de clôtures qu'il résume.
        let suivant = enrs.iter().skip(i.saturating_add(1)).find(|x| {
            e.en_tete.type_enr != TypeEnr::CLOTURE || x.en_tete.type_enr != TypeEnr::CLOTURE
        });
        let ok = suivant.is_some_and(|s| {
            (e.en_tete.type_enr == TypeEnr::CLOTURE
                || e.en_tete.seq.succ().ok() == Some(s.en_tete.seq))
                && s.en_tete.type_enr == TypeEnr::JET
                && EvenementJet::depuis_canon(&s.canon)
                    .is_ok_and(|ev| ev.code == code && reflete(&ev, e))
        });
        if !ok {
            cx.integrite(
                e,
                "MIROIR_ABSENT",
                "INV-INALT-04",
                format!(
                    "miroir JET {} absent ou ne citant pas l'enregistrement",
                    code.nom()
                ),
            );
        }
    }
}

/// Un miroir cite des enregistrements existants, du type reflété, antérieurs (INV-INALT-04).
fn controler_miroir_cite(cx: &mut Contexte<'_>, e: &EnregistrementScelle, ev: &EvenementJet) {
    let types = ev.code.miroir_de();
    if types.is_empty() {
        return;
    }
    let cites: Vec<_> = ev
        .refs
        .iter()
        .filter(|r| r.role == RoleRef::MiroirDe)
        .map(|r| r.reference.clone())
        .collect();
    if cites.is_empty() {
        cx.integrite(
            e,
            "MIROIR_ORPHELIN",
            "INV-INALT-04",
            format!("miroir {} sans référence MIROIR_DE", ev.code.nom()),
        );
    }
    for r in cites {
        match cx.cite(&r.source_id, r.seq, &r.hash) {
            Ok(Some(x))
                if types.contains(&x.en_tete.type_enr.as_str())
                    && x.en_tete.seq < e.en_tete.seq => {}
            Ok(None) if !cx.attendu_dans_export(&r.source_id, r.seq) => cx.incomplet(
                e,
                "MIROIR_ORPHELIN",
                "INV-INALT-04",
                format!(
                    "enregistrement reflété {} seq {} hors export",
                    r.source_id, r.seq
                ),
            ),
            _ => cx.integrite(
                e,
                "MIROIR_ORPHELIN",
                "INV-INALT-04",
                format!(
                    "miroir {} : enregistrement reflété {} seq {} absent ou différent",
                    ev.code.nom(),
                    r.source_id,
                    r.seq
                ),
            ),
        }
    }
}

// ------------------------------------------------------------------ par source

/// Suivi des remises de justificatifs : (document, source émettrice) → (remis, dernier rang).
type Remises = BTreeMap<(SourceId, Seq, SourceId), (bool, u32)>;

/// Pièces de contexte d'un segment repris (archive d'exercice suivante, AR § 8.3) : pièces de la
/// même source antérieures au segment, dans l'ordre des `seq`. Une clôture de contexte ne sert de
/// précédente ou d'incluse que si une clôture du segment la cite par son hash (INV-CLO-08,
/// INV-CLO-11) ; ses hash et signatures sont vérifiés comme ceux de toute pièce.
fn pieces_de_contexte<'a>(
    entree: &EntreeControle<'a>,
    source: &SourceId,
    chaine: &ChaineControlee<'_>,
) -> Vec<&'a EnregistrementScelle> {
    let premier = chaine.enregistrements.first().map(|e| e.en_tete.seq);
    let Some(premier) = premier.filter(|_| !chaine.depuis_genese) else {
        return Vec::new();
    };
    let mut contexte: Vec<&'a EnregistrementScelle> = entree
        .pieces
        .iter()
        .filter(|p| &p.en_tete.source_id == source && p.en_tete.seq < premier)
        .collect();
    contexte.sort_by_key(|p| p.en_tete.seq);
    contexte.dedup_by_key(|p| p.en_tete.seq);
    contexte
}

#[allow(clippy::too_many_lines)]
fn controler_source<'a>(
    cx: &mut Contexte<'a>,
    source: &SourceId,
    chaine: &ChaineControlee<'a>,
    jeux: &JeuxVerifies,
    rang: usize,
    tickets: &mut Vec<(
        usize,
        RefEnregistrement,
        TicketCanonV1,
        &'a EnregistrementScelle,
    )>,
) {
    let enrs = chaine.enregistrements;
    let contexte = pieces_de_contexte(cx.entree, source, chaine);
    let mut clotures: Vec<ClotureScellee> = contexte
        .iter()
        .filter(|p| p.en_tete.type_enr == TypeEnr::CLOTURE)
        .filter_map(|p| ClotureScellee::depuis_enregistrement(p).ok())
        .collect();
    let mut remises: Remises = BTreeMap::new();
    // Dernier jeu appliqué (connu seulement depuis la genèse ; sinon, à partir du premier vu).
    let mut jeu_applique: Option<Option<Empreinte512>> = chaine.depuis_genese.then_some(None);

    for e in enrs {
        let t = &e.en_tete.type_enr;
        if *t == TypeEnr::TICKET {
            match TicketCanonV1::depuis_enregistrement(e) {
                Err(err) => cx.integrite(e, "TICKET_ILLISIBLE", "INV-04", err.to_string()),
                Ok(ticket) => {
                    if let Err(err) = ticket.valider() {
                        let x = incoherence_ticket(&err);
                        cx.signaler(e, x.code, x.invariant, x.detail, x.gravite);
                    }
                    tickets.push((rang, e.reference(), ticket, e));
                }
            }
        } else if *t == TypeEnr::CLOTURE {
            match ClotureScellee::depuis_enregistrement(e) {
                Err(err) => cx.integrite(e, "CLOTURE_ILLISIBLE", "CL-8.2", err.to_string()),
                Ok(c) => {
                    controler_cloture(cx, e, &c, &clotures, chaine, &contexte);
                    clotures.push(c);
                }
            }
        } else if *t == TypeEnr::IMPRESSION {
            controler_impression(cx, e, &mut remises);
        } else if *t == TypeEnr::JET {
            if let Ok(ev) = EvenementJet::depuis_canon(&e.canon) {
                controler_miroir_cite(cx, e, &ev);
                match ev.code {
                    CodeJet::ReferentielPublie => controler_publication(cx, e, &ev, jeux),
                    CodeJet::ReferentielApplique => {
                        controler_application(cx, e, &ev, jeux, &mut jeu_applique);
                    }
                    _ => {}
                }
            }
            // Un JET illisible est déjà rapporté par la vérification de chaîne (JET_NON_CONFORME).
        } else if t.as_str() == TYPE_ACCUSE {
            controler_accuse(cx, e);
        } else if *t == TypeEnr::ARCHIVE {
            controler_archive(cx, e);
        } else if *t == TypeEnr::EXPORT {
            controler_export(cx, e, enrs);
        } else {
            // Sessions, espèces, tentatives de paiement ; tout autre type est inconnu.
            cx.autre_type(e);
        }
    }
    signaler_clotures_manquantes(cx, source, enrs);
    controler_miroirs(cx, enrs);

    // Période ouverte (après le dernier Z) : sessions et espèces (INV-CLO-14).
    let dernier_z = clotures
        .iter()
        .rev()
        .find(|c| c.cloture.niveau == Niveau::J)
        .map(|c| c.reference.seq);
    // Un Z de contexte qui ne précède pas immédiatement le segment laisse un trou : les sessions
    // ouvertes dans ce trou sont inconnues, rien n'est alors contrôlé.
    let sans_trou = enrs.first().is_some_and(|p| {
        dernier_z.is_some_and(|z| z.succ().is_ok_and(|suivant| suivant >= p.en_tete.seq))
    });
    if sans_trou || chaine.depuis_genese {
        let mut suivi = SuiviEspeces::nouveau();
        for e in enrs
            .iter()
            .filter(|e| dernier_z.is_none_or(|z| e.en_tete.seq > z))
        {
            if let Err(err) = suivi.observer(e) {
                cx.integrite(e, "SESSION_INCOHERENTE", "INV-CLO-14", err.to_string());
                break;
            }
        }
    }
}

/// Journées ou mois écoulés sans leur clôture (LEG-CLOT-01). Avertissement seulement : une clôture
/// peut manquer sans altération des données (poste arrêté, clôture en retard).
fn signaler_clotures_manquantes(
    cx: &mut Contexte<'_>,
    source: &SourceId,
    enrs: &[EnregistrementScelle],
) {
    // Première journée vendue depuis le dernier Z ; premier mois clos par un Z depuis la dernière M.
    // Un seul avertissement par période sans clôture.
    let mut journee: Option<DateMetier> = None;
    let mut signalee = false;
    let mut mois: Option<DateMetier> = None;
    for e in enrs {
        if e.en_tete.type_enr == TypeEnr::CLOTURE {
            let Ok(c) = ClotureScellee::depuis_enregistrement(e) else {
                continue;
            };
            match c.cloture.niveau {
                Niveau::J => {
                    journee = None;
                    signalee = false;
                    mois = mois.or(Some(c.cloture.date_debut.premier_du_mois()));
                }
                Niveau::M => mois = mois.filter(|m| *m > c.cloture.date_fin),
                Niveau::A => {}
            }
        } else if e.en_tete.type_enr == TypeEnr::TICKET {
            let Ok(t) = TicketCanonV1::depuis_enregistrement(e) else {
                continue;
            };
            if let Some(j) = journee.filter(|j| !signalee && *j < t.date_metier) {
                cx.bilan.avertissements.push(format!(
                    "{source} seq {} : vente du {} alors que la journée du {} n'a pas de clôture journalière (LEG-CLOT-01)",
                    e.en_tete.seq,
                    t.date_metier.en_texte(),
                    j.en_texte()
                ));
                signalee = true;
            } else {
                journee = journee.or(Some(t.date_metier));
            }
            if let Some(m) = mois.filter(|m| *m < t.date_metier.premier_du_mois()) {
                cx.bilan.avertissements.push(format!(
                    "{source} seq {} : vente du {} alors que le mois commencé le {} n'a pas de clôture mensuelle (LEG-CLOT-01)",
                    e.en_tete.seq,
                    t.date_metier.en_texte(),
                    m.en_texte()
                ));
                mois = None;
            }
        }
    }
}

fn controler_cloture(
    cx: &mut Contexte<'_>,
    e: &EnregistrementScelle,
    c: &ClotureScellee,
    faites: &[ClotureScellee],
    chaine: &ChaineControlee<'_>,
    contexte: &[&EnregistrementScelle],
) {
    let niveau = c.cloture.niveau;
    let premier = chaine.enregistrements.first().map(|p| p.en_tete.seq);
    let hors_segment = |seq: Seq| !chaine.depuis_genese && premier.is_some_and(|p| seq < p);
    // INV-CLO-12 : une M ou une A ferme sa période.
    if let Some(close) = faites.iter().find(|x| {
        matches!(
            (niveau, x.cloture.niveau),
            (Niveau::J, Niveau::M | Niveau::A) | (Niveau::M, Niveau::A)
        ) && x.cloture.date_fin >= c.cloture.date_debut
    }) {
        cx.integrite(
            e,
            "CLOTURE_INCOHERENTE",
            "INV-CLO-12",
            format!(
                "période déjà close jusqu'au {} (clôture seq {})",
                close.cloture.date_fin.en_texte(),
                close.reference.seq
            ),
        );
    }
    // INV-CLO-08 : une clôture inférieure connue et omise est une altération, même si l'export est
    // partiel.
    let omises = inclusions_omises(c, faites);
    for i in &omises {
        cx.integrite(
            e,
            "CLOTURE_INCOHERENTE",
            "INV-CLO-08",
            format!(
                "clôture {} n° {} (seq {}) de la période absente des inclusions",
                i.niveau.code(),
                i.numero_niveau,
                i.seq
            ),
        );
    }
    // Une clôture de contexte n'est la précédente que si elle est à la position citée : sinon, la
    // vraie précédente est hors de l'export (AR § 8.3).
    let precedente = faites
        .iter()
        .rev()
        .find(|x| x.cloture.niveau == niveau)
        .filter(|x| {
            !hors_segment(x.reference.seq)
                || c.cloture
                    .precedente
                    .as_ref()
                    .is_none_or(|p| p.seq == x.reference.seq || !hors_segment(p.seq))
        });
    if precedente.is_none() && c.cloture.precedente.is_some() && !chaine.depuis_genese {
        cx.incomplet(
            e,
            "CLOTURE_HORS_EXPORT",
            "INV-CLO-11",
            "clôture précédente du même niveau antérieure au segment exporté : non recalculée",
        );
        return;
    }
    let ecarts = match niveau {
        Niveau::J => {
            let Some(cov) = c.cloture.couverture.as_ref() else {
                cx.integrite(e, "CLOTURE_INCOHERENTE", "INV-CLO-02", "couverture absente");
                return;
            };
            // Couverture : segment exporté, complété des pièces de contexte qui le précèdent.
            let couverts: Vec<EnregistrementScelle> = contexte
                .iter()
                .copied()
                .chain(chaine.enregistrements.iter())
                .filter(|x| x.en_tete.seq >= cov.seq_debut && x.en_tete.seq <= cov.seq_fin)
                .cloned()
                .collect();
            let attendus = cov
                .seq_fin
                .get()
                .checked_sub(cov.seq_debut.get())
                .and_then(|n| n.checked_add(1));
            if u64::try_from(couverts.len()).ok() != attendus {
                cx.incomplet(
                    e,
                    "CLOTURE_HORS_EXPORT",
                    "INV-CLO-02",
                    "début de la couverture du Z absent de l'export",
                );
                return;
            }
            verifier_z(c, &couverts, precedente)
        }
        Niveau::M | Niveau::A => {
            let inferieur = if niveau == Niveau::M {
                Niveau::J
            } else {
                Niveau::M
            };
            let liste = c
                .cloture
                .inclusions
                .as_ref()
                .map(|(l, _)| l.clone())
                .unwrap_or_default();
            let inclus: Vec<ClotureScellee> = faites
                .iter()
                .filter(|x| x.cloture.niveau == inferieur && liste.contains(&x.inclusion()))
                .cloned()
                .collect();
            // Seules des clôtures antérieures au segment, et inconnues, peuvent manquer.
            let absentes_expliquees = liste.iter().all(|i| {
                inclus.iter().any(|x| x.inclusion() == *i)
                    || (hors_segment(i.seq) && !faites.iter().any(|x| x.reference.seq == i.seq))
            });
            if inclus.len() < liste.len() && absentes_expliquees {
                cx.incomplet(
                    e,
                    "CLOTURE_HORS_EXPORT",
                    "INV-CLO-08",
                    "clôtures incluses antérieures au segment exporté : non recalculée",
                );
                return;
            }
            verifier_cloture_superieure(c, &inclus, precedente)
        }
    };
    for x in ecarts {
        cx.integrite(e, "CLOTURE_INCOHERENTE", x.invariant, x.detail);
    }
}

fn controler_impression(cx: &mut Contexte<'_>, e: &EnregistrementScelle, remises: &mut Remises) {
    let imp = match ImpressionCanonV1::depuis_enregistrement(e) {
        Err(err) => {
            cx.integrite(e, "IMPRESSION_INCOHERENTE", "I-INA-08", err.to_string());
            return;
        }
        Ok(i) => i,
    };
    if let Err(err) = imp.valider() {
        cx.integrite(e, "IMPRESSION_INCOHERENTE", "I-INA-08", err.to_string());
    }
    let d = &imp.document;
    // Document remis : présent, identique, du type déclaré, antérieur (I-INA-08).
    let connu = match cx.cite(&d.source_id, d.seq, &d.hash) {
        Err(()) => {
            cx.integrite(
                e,
                "DOCUMENT_IMPRIME_INCOHERENT",
                "I-INA-08",
                format!("document {} : hash différent de l'export", d.numero),
            );
            false
        }
        Ok(None) => {
            if cx.attendu_dans_export(&d.source_id, d.seq) {
                cx.integrite(
                    e,
                    "DOCUMENT_IMPRIME_INCOHERENT",
                    "I-INA-08",
                    format!("document {} absent de sa chaîne", d.numero),
                );
            } else {
                cx.incomplet(
                    e,
                    "DOCUMENT_IMPRIME_ABSENT",
                    "I-INA-08",
                    format!(
                        "document {} hors export : rang des duplicatas non recalculé",
                        d.numero
                    ),
                );
            }
            false
        }
        Ok(Some(doc)) => {
            if doc.en_tete.type_enr.as_str() != imp.type_document
                || (doc.en_tete.source_id == e.en_tete.source_id
                    && doc.en_tete.seq >= e.en_tete.seq)
            {
                cx.integrite(
                    e,
                    "DOCUMENT_IMPRIME_INCOHERENT",
                    "I-INA-08",
                    format!("document {} : type ou position incohérents", d.numero),
                );
            }
            true
        }
    };
    if !connu {
        return;
    }
    // Un seul original puis des duplicatas de rang contigu (LEG-TICKET-04, TECH-TICKET-01).
    let cle = (d.source_id.clone(), d.seq, imp.poste.clone());
    let etat = remises.entry(cle).or_insert((false, 0));
    match imp.nature {
        NatureImpression::Original | NatureImpression::EnvoiElectronique => {
            if etat.0 {
                cx.integrite(
                    e,
                    "DUPLICATA_NON_CONTIGU",
                    "LEG-TICKET-04",
                    format!("document {} : second original", d.numero),
                );
            }
            etat.0 = true;
        }
        NatureImpression::Duplicata => {
            let rang = imp.rang_duplicata.unwrap_or(0);
            let attendu = etat.1.saturating_add(1);
            // Un duplicata peut précéder tout enregistrement d'original (justificatif remis sans
            // impression tracée) : seul le rang est contrôlé, contigu à partir de 1 (INA § 8.2 r. 3).
            if rang != attendu {
                cx.integrite(
                    e,
                    "DUPLICATA_NON_CONTIGU",
                    "LEG-TICKET-04",
                    format!(
                        "document {} : duplicata de rang {rang} au lieu de {attendu} (duplicata manquant ou en double)",
                        d.numero
                    ),
                );
            }
            etat.0 = true;
            etat.1 = rang.max(etat.1);
        }
        NatureImpression::EchecImpression | NatureImpression::EchecEnvoi => {}
    }
}

fn controler_accuse(cx: &mut Contexte<'_>, e: &EnregistrementScelle) {
    let a = match AccuseReception::depuis_canon(&e.canon) {
        Err(err) => {
            cx.integrite(e, "ACCUSE_INCOHERENT", "MS-7.3", err.to_string());
            return;
        }
        Ok(a) => a,
    };
    if a.serveur_id != e.en_tete.source_id {
        cx.integrite(
            e,
            "ACCUSE_INCOHERENT",
            "MS-7.3",
            "serveur_id différent de la source de l'en-tête",
        );
    }
    let Some(chaine) = cx.entree.chaines.get(&a.source_id) else {
        cx.citer_source(e, &a.source_id, a.a_seq.get());
        return;
    };
    let premier = chaine.enregistrements.first().map(|p| p.en_tete.seq);
    let dernier = chaine.enregistrements.last().map(|p| p.en_tete.seq);
    match cx.index.get(&(a.source_id.clone(), a.a_seq)).copied() {
        Some(x) if x.hash == a.tete_hash => {}
        Some(_) => cx.integrite(
            e,
            "ACCUSE_INCOHERENT",
            "INV-INALT-10",
            format!(
                "tête acquittée {} seq {} différente de l'enregistrement exporté (divergence)",
                a.source_id, a.a_seq
            ),
        ),
        None if dernier.is_none_or(|d| a.a_seq > d) => cx.integrite(
            e,
            "ACCUSE_AU_DELA_DE_LA_TETE",
            "INV-INALT-10",
            format!(
                "{} acquittée jusqu'à seq {} mais l'export s'arrête avant (troncature)",
                a.source_id, a.a_seq
            ),
        ),
        None if premier.is_some_and(|p| a.a_seq < p) => {}
        None => cx.integrite(
            e,
            "ACCUSE_INCOHERENT",
            "INV-INALT-10",
            format!("{} seq {} acquitté mais absent", a.source_id, a.a_seq),
        ),
    }
}

fn controler_archive(cx: &mut Contexte<'_>, e: &EnregistrementScelle) {
    let a = match ArchiveCanonV1::depuis_canon(&e.canon) {
        Err(err) => {
            cx.integrite(e, "ARCHIVE_INCOHERENTE", "AR-9.5", err.to_string());
            return;
        }
        Ok(a) => a,
    };
    if let Err(err) = a.valider() {
        cx.integrite(e, "ARCHIVE_INCOHERENTE", "AR-9.5", err.to_string());
    }
    let mut couvertures = Vec::new();
    let mut complete = true;
    // Vrai tant que toute la couverture précède les segments exportés (archive antérieure).
    let mut anterieure = true;
    // Vrai si une source exportée ne contient pas sa part de la couverture (segment ou lacune).
    let mut segment_manquant = false;
    let ailleurs = cx
        .entree
        .archives_verifiees_ailleurs
        .contains(&a.zip_sha512);
    for c in &a.couverture {
        cx.citer_source(e, &c.source_id, c.seq_fin.get());
        if ailleurs {
            let fin = cx
                .bilan
                .sources_archivees
                .entry(c.source_id.clone())
                .or_default();
            *fin = c.seq_fin.get().max(*fin);
        }
        let chaine = cx.entree.chaines.get(&c.source_id);
        let premier = chaine.and_then(|ch| ch.enregistrements.first());
        if premier.is_none_or(|p| c.seq_fin < p.en_tete.seq) {
            complete = false;
            segment_manquant |= chaine.is_some();
            // Continuité entre archives (AR § 4.2) : un segment qui reprend juste après la
            // couverture doit chaîner sur son hash de sortie.
            if let Some(p) = premier
                && c.seq_fin.succ().ok() == Some(p.en_tete.seq)
                && p.en_tete.prev_hash != c.hash_sortie
            {
                cx.integrite(
                    e,
                    "ARCHIVE_CONTINUITE",
                    "AR-4.2",
                    format!(
                        "{} seq {} : prev_hash différent du hash de sortie de l'archive {} (rupture entre archives)",
                        c.source_id, p.en_tete.seq, a.nom
                    ),
                );
            }
            continue;
        }
        anterieure = false;
        let Some(chaine) = chaine else {
            complete = false;
            continue;
        };
        let couverts: Vec<EnregistrementScelle> = chaine
            .enregistrements
            .iter()
            .filter(|x| x.en_tete.seq >= c.seq_debut && x.en_tete.seq <= c.seq_fin)
            .cloned()
            .collect();
        let attendus = c
            .seq_fin
            .get()
            .checked_sub(c.seq_debut.get())
            .and_then(|n| n.checked_add(1));
        if u64::try_from(couverts.len()).ok() != attendus {
            complete = false;
            segment_manquant = true;
            continue;
        }
        match CouvertureArchive::depuis_enregistrements(&couverts) {
            Err(err) => cx.integrite(e, "ARCHIVE_INCOHERENTE", "AR-4.2", err.to_string()),
            Ok(cov) => {
                if cov.hash_sortie != c.hash_sortie {
                    cx.integrite(
                        e,
                        "ARCHIVE_INCOHERENTE",
                        "AR-4.2",
                        format!("hash de sortie de {} différent", c.source_id),
                    );
                }
                couvertures.push(cov);
            }
        }
    }
    if !complete {
        if anterieure && ailleurs {
            return;
        }
        if cx.entree.perimetre_partiel && !segment_manquant {
            cx.bilan.avertissements.push(format!(
                "{} seq {} : archive {} couvrant des sources hors du périmètre déclaré partiel : racine de Merkle non recalculée (AR § 8.2)",
                e.en_tete.source_id, e.en_tete.seq, a.nom
            ));
            return;
        }
        cx.incomplet(
            e,
            "ARCHIVE_COUVERTURE_ABSENTE",
            "AR-8.2",
            "couverture de l'archive partiellement exportée : racine de Merkle non recalculée",
        );
    } else if racine_archive(a.mode, &couvertures) != a.merkle_racine_archive {
        cx.integrite(
            e,
            "ARCHIVE_INCOHERENTE",
            "AR-8.2",
            "racine de Merkle de l'archive différente de la racine recalculée",
        );
    }
}

fn controler_piece(cx: &mut Contexte<'_>, e: &EnregistrementScelle, jeux: &JeuxVerifies) {
    if e.en_tete.type_enr == TypeEnr::JET
        && let Ok(ev) = EvenementJet::depuis_canon(&e.canon)
        && ev.code == CodeJet::ReferentielPublie
    {
        controler_publication(cx, e, &ev, jeux);
    } else if e.en_tete.type_enr.as_str() == TYPE_ACCUSE {
        controler_accuse(cx, e);
    } else if TYPES_SANS_CONTROLE.contains(&e.en_tete.type_enr) || type_inconnu(e) {
        cx.autre_type(e);
    }
}

/// Type hors du catalogue de cette version du logiciel (MS § 3.4).
fn type_inconnu(e: &EnregistrementScelle) -> bool {
    controler_contenu(e).is_err_and(|x| x.code == "TYPE_INCONNU")
}

// ------------------------------------------------------------------ paiements

/// Recoupe les tentatives de paiement de chaque source, une fois tous les tickets lus.
fn controler_paiements(
    cx: &mut Contexte<'_>,
    tickets: &[(
        usize,
        RefEnregistrement,
        TicketCanonV1,
        &EnregistrementScelle,
    )],
) {
    let isoles: Vec<TicketCanonV1> = cx
        .entree
        .pieces
        .iter()
        .filter(|p| p.en_tete.type_enr == TypeEnr::TICKET)
        .filter_map(|p| TicketCanonV1::depuis_enregistrement(p).ok())
        .collect();
    let citees =
        paiements::tentatives_citees(tickets.iter().map(|(_, _, t, _)| t).chain(isoles.iter()));
    let entree = cx.entree;
    for (source, chaine) in &entree.chaines {
        let contexte = pieces_de_contexte(entree, source, chaine);
        paiements::controler(
            cx,
            source,
            contexte.into_iter().chain(chaine.enregistrements),
            &citees,
        );
    }
}

// ------------------------------------------------------------------ cumuls

fn controler_cumuls(
    cx: &mut Contexte<'_>,
    tickets: &[(
        usize,
        RefEnregistrement,
        TicketCanonV1,
        &EnregistrementScelle,
    )],
) {
    let rangs: BTreeMap<&SourceId, usize> = cx
        .entree
        .chaines
        .keys()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    let mut registre = RegistreCorrections::nouveau();
    let mut differes = Vec::new();
    let mut vus: BTreeSet<usize> = BTreeSet::new();
    for (i, (rang, reference, t, e)) in tickets.iter().enumerate() {
        // Original d'une source traitée plus loin : différé (ordre inter-sources inconnu).
        if let Some(c) = &t.correction
            && rangs.get(&c.origine.source_id).is_some_and(|r| r > rang)
        {
            differes.push(i);
            continue;
        }
        vus.insert(i);
        enregistrer(cx, &mut registre, reference, t, e);
    }
    for i in differes {
        if let Some((_, reference, t, e)) = tickets.get(i) {
            enregistrer(cx, &mut registre, reference, t, e);
        }
    }
}

fn enregistrer(
    cx: &mut Contexte<'_>,
    registre: &mut RegistreCorrections,
    reference: &RefEnregistrement,
    t: &TicketCanonV1,
    e: &EnregistrementScelle,
) {
    match registre.enregistrer(reference, t) {
        Ok(()) => {}
        Err(ErreurCumul::OriginalInconnu { source_id, seq }) => {
            let present = SourceId::nouveau(&source_id).ok().is_some_and(|s| {
                Seq::depuis_lecture(seq).is_ok_and(|q| cx.attendu_dans_export(&s, q))
            });
            if present {
                cx.integrite(
                    e,
                    "CORRECTION_INCOHERENTE",
                    "INV-INALT-05",
                    format!("original {source_id} seq {seq} inexistant ou postérieur"),
                );
            } else {
                cx.incomplet(
                    e,
                    "ORIGINAL_ABSENT",
                    "INV-INALT-06",
                    format!("original {source_id} seq {seq} hors export : cumul non contrôlé"),
                );
            }
        }
        Err(err) => cx.integrite(e, "CORRECTION_INCOHERENTE", "INV-INALT-06", err.to_string()),
    }
}
