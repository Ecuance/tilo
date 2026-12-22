// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Source figée et **source successeur** (ADR 0002, D-INA-10, TECH-NUM-01).
//!
//! Une base restaurée dont la tête n'est pas prouvée égale à celle de la base perdue a pu perdre
//! des tickets déjà remis : reprendre sa numérotation donnerait le même numéro à deux tickets
//! différents. La source restaurée est donc **figée** : plus aucune écriture, consultation
//! seulement. La vente reprend sur une source successeur (`P03` → `P03B`), numérotée à partir de
//! 1, dont la genèse engage la dernière tête connue de l'ancienne ; la restauration et les
//! perpétuels de l'ancienne sont inscrits au JET de la nouvelle chaîne, dans la transaction de
//! son enrôlement.
//!
//! L'état est porté par `source-figee-<source>.json` (écriture durable), à côté des bases : une
//! coupure à toute étape laisse la source figée, jamais une source en service deux fois.
//!
//! Un poste **local** (sans synchronisation) choisit lui-même l'identifiant du successeur. Un
//! poste synchronisé ouvre celui que l'administration a enrôlé (`SOURCE_REMPLACEE`,
//! `PERTE_DONNEES` au JET du serveur) : [`SuccesseurEnrole`] impose alors l'identifiant et la
//! tête connue du serveur, qui doit être la même des deux côtés de la genèse.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::cloture::{ClotureScellee, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, Gravite, RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::{Seq, SourceId, TypeEnr};
use tilo_scellement::moteur::ModeCloture;
use tilo_store_local::{
    OptionsOuverture, SourcePrecedente, StoreLocal, ecrire_durable, nom_fichier,
};

use super::exploitation::{
    DernierAccuse, MarqueurRestauration, derniere_sauvegarde, io, marqueur_effectif, source_connue,
    tetes_canon,
};
use super::texte;
use crate::acces::RegistreAcces;
use crate::chaine::{Lot, meta};
use crate::erreurs::{ErreurNoyau, donnee};
use crate::operations::entier;
use crate::services::{Authentificateur, InstantPoste, RoleOperateur};

const PREFIXE: &str = "source-figee-";

/// Tête connue d'une source : numéro et empreinte (hexadécimal).
type Tete = (u64, String);

/// Dernier Z connu d'une source figée (CL § 4.6 ; centimes TTC).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DernierZ {
    /// Numéro du Z.
    pub numero: u64,
    /// Date métier (`AAAA-MM-JJ`).
    pub date: String,
    /// Hash du Z (hexadécimal).
    pub hash: String,
    /// Grand total perpétuel.
    pub perpetuel_ttc: i64,
    /// Grand total perpétuel en valeur absolue.
    pub perpetuel_abs_ttc: i64,
    /// Tickets depuis l'origine.
    pub nb_tickets: i64,
}

/// Source remplacée, telle que le serveur la connaît (`source_precedente` du dossier de poste).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredecesseurEnrole {
    /// Source remplacée.
    pub source_id: String,
    /// Numéro de sa tête au serveur (0 : aucun enregistrement reçu).
    pub seq: u64,
    /// Hash de cette tête, engagé dans la genèse du successeur (hexadécimal).
    pub hash: String,
    /// Motif du remplacement.
    pub motif: String,
    /// Responsable qui l'a déclaré.
    pub responsable: String,
    /// Dernier Z reçu par le serveur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dernier_z: Option<DernierZ>,
}

/// Source successeur enrôlée au serveur par l'administration.
#[derive(Clone, Copy, Debug)]
pub struct SuccesseurEnrole<'a> {
    /// Source successeur.
    pub source: &'a SourceId,
    /// Source qu'elle remplace.
    pub predecesseur: &'a PredecesseurEnrole,
}

/// Source figée : plus aucune écriture, remplacée ou à remplacer par une source successeur.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFigee {
    /// Source figée.
    pub source_id: String,
    /// Raison lisible.
    pub motif: String,
    /// Source qui la remplace, une fois désignée.
    #[serde(default)]
    pub successeur: Option<String>,
    /// Dernière tête connue, engagée dans la genèse du successeur (aucune si rien n'est lisible).
    tete: Option<Tete>,
    dernier_z: Option<DernierZ>,
    /// Restauration à inscrire au JET du successeur.
    restauration: Option<MarqueurRestauration>,
    responsable_id: String,
    responsable_nom: String,
    figee_le_ms: i64,
}

fn chemin(repertoire: &Path, source: &str) -> PathBuf {
    repertoire.join(format!("{PREFIXE}{source}.json"))
}

fn lire_fichier(chemin: &Path) -> Result<Option<SourceFigee>, ErreurNoyau> {
    match std::fs::read(chemin) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
        Ok(o) => serde_json::from_slice(&o)
            .map(Some)
            .map_err(|e| io(format!("{} illisible : {e}", chemin.display()))),
    }
}

impl SourceFigee {
    fn ecrire(&self, repertoire: &Path) -> Result<(), ErreurNoyau> {
        let json = serde_json::to_vec_pretty(self).map_err(io)?;
        ecrire_durable(&chemin(repertoire, &self.source_id), &json).map_err(io)
    }

    /// Dernier numéro d'enregistrement connu (0 si aucun).
    #[must_use]
    pub fn seq(&self) -> u64 {
        self.tete.as_ref().map_or(0, |(s, _)| *s)
    }

    fn refus(&self) -> ErreurNoyau {
        ErreurNoyau::SourceFigee {
            source_id: self.source_id.clone(),
            detail: match &self.successeur {
                Some(s) => format!("elle est remplacée par la source {s}"),
                None => self.motif.clone(),
            },
        }
    }

    /// Reprend la tête connue du serveur, engagée dans la genèse qu'il a enregistrée, et le plus
    /// récent des derniers Z connus. Refusé si la base locale porte un autre enregistrement à ce
    /// numéro : les deux chaînes auraient divergé.
    fn reprendre_serveur(
        &mut self,
        repertoire: &Path,
        source: &SourceId,
        p: &PredecesseurEnrole,
    ) -> Result<(), ErreurNoyau> {
        if p.source_id != self.source_id {
            return Err(ErreurNoyau::Interdit(format!(
                "le dossier installé remplace {}, pas {}",
                p.source_id, self.source_id
            )));
        }
        Empreinte512::depuis_hex(&p.hash).map_err(donnee)?;
        if p.seq > 0
            && let Some(hash) = hash_local(repertoire, source, p.seq)
            && hash != p.hash
        {
            return Err(donnee(format!(
                "l'enregistrement n° {} de {source} diffère de celui du serveur : prévenir \
                 l'administration",
                p.seq
            )));
        }
        self.tete = Some((p.seq, p.hash.clone()));
        let numero = |z: &Option<DernierZ>| z.as_ref().map_or(0, |z| z.numero);
        if numero(&p.dernier_z) > numero(&self.dernier_z) {
            self.dernier_z.clone_from(&p.dernier_z);
        }
        Ok(())
    }

    /// Enregistrements de la source que le serveur n'a pas acquittés (0 si elle est remplacée).
    #[must_use]
    pub fn non_transmis(&self, repertoire: &Path) -> u64 {
        if self.successeur.is_some() {
            return 0;
        }
        let acquitte = SourceId::nouveau(&self.source_id)
            .ok()
            .and_then(|s| DernierAccuse::lire(repertoire, &s).ok().flatten())
            .map_or(0, |a| a.seq);
        self.seq().saturating_sub(acquitte)
    }

    /// Prédécesseur à engager dans la genèse du successeur.
    pub(crate) fn precedente(&self) -> Result<Option<SourcePrecedente>, ErreurNoyau> {
        self.tete
            .as_ref()
            .map(|(_, hash)| {
                Ok(SourcePrecedente {
                    source_id: SourceId::nouveau(&self.source_id).map_err(donnee)?,
                    tete: Empreinte512::depuis_hex(hash).map_err(donnee)?,
                })
            })
            .transpose()
    }

    /// JET de la chaîne successeur, dans la transaction de son enrôlement : `RESTAURATION` (si
    /// une sauvegarde a été restaurée) et `COMPTEURS_REPORT` (CL § 4.6).
    pub(crate) fn journaliser<M: ModeCloture>(
        &self,
        lot: &mut Lot<'_, M>,
        inst: &InstantPoste,
        version: &VersionLogicielle,
    ) -> Result<(), ErreurNoyau> {
        let responsable = RefOperateur {
            id: self.responsable_id.clone(),
            nom_affiche: self.responsable_nom.clone(),
        };
        if let Some(m) = &self.restauration {
            let mut ev = lot
                .evenement(CodeJet::Restauration, inst, version, None, None)
                .avec_detail("nature", texte("SAUVEGARDE_POSTE"))
                .avec_detail("point_restaure", tetes_canon(&m.point_restaure))
                .avec_detail(
                    "tetes_avant",
                    tetes_canon(m.tetes_avant.as_deref().unwrap_or_default()),
                )
                .avec_detail(
                    "dernier_ancrage",
                    texte(if m.plancher_inconnu {
                        "AUCUN"
                    } else {
                        "ACCUSES_SERVEUR_LOCAUX"
                    }),
                )
                .avec_detail(
                    "decision",
                    texte(&format!(
                        "SOURCE {} FIGEE, SOURCE SUCCESSEUR OUVERTE ({})",
                        self.source_id, m.motif
                    )),
                )
                .avec_detail("lecture_seule", ValeurCanonique::Booleen(true));
            ev.gravite = Gravite::Critique;
            ev.responsable = Some(responsable.clone());
            lot.ecrire_jet(&ev, &meta(inst, version))?;
        }
        let tete = match &self.tete {
            Some((s, h)) => ValeurCanonique::objet([
                ("source_id", texte(&self.source_id)),
                ("seq", entier(*s)),
                ("hash", texte(h)),
            ]),
            None => ValeurCanonique::objet([
                ("source_id", texte(&self.source_id)),
                ("tete", texte("INCONNUE")),
            ]),
        };
        let perpetuel = match &self.dernier_z {
            Some(z) => ValeurCanonique::objet([
                ("z_numero", entier(z.numero)),
                ("z_date", texte(&z.date)),
                ("z_hash", texte(&z.hash)),
                ("ttc", ValeurCanonique::Entier(z.perpetuel_ttc)),
                ("abs_ttc", ValeurCanonique::Entier(z.perpetuel_abs_ttc)),
                ("nb_tickets", ValeurCanonique::Entier(z.nb_tickets)),
            ]),
            None => texte("AUCUN_Z_CONNU"),
        };
        let mut ev = lot
            .evenement(CodeJet::CompteursReport, inst, version, None, None)
            .avec_detail("nature", texte("SOURCE_SUCCESSEUR"))
            .avec_detail("source_precedente", tete)
            .avec_detail("perpetuel_reporte", perpetuel)
            .avec_detail("declare_par", texte(&self.responsable_id));
        ev.responsable = Some(responsable);
        lot.ecrire_jet(&ev, &meta(inst, version))?;
        Ok(())
    }
}

/// Source figée de cet identifiant, si elle l'est.
pub fn source_figee(
    repertoire: &Path,
    source: &SourceId,
) -> Result<Option<SourceFigee>, ErreurNoyau> {
    lire_fichier(&chemin(repertoire, source.as_str()))
}

/// Source figée que `source` remplace, si `source` est une source successeur.
pub fn source_remplacee(
    repertoire: &Path,
    source: &SourceId,
) -> Result<Option<SourceFigee>, ErreurNoyau> {
    let Ok(entrees) = std::fs::read_dir(repertoire) else {
        return Ok(None);
    };
    for e in entrees.flatten() {
        let nom = e.file_name();
        let Some(nom) = nom.to_str() else { continue };
        if nom.starts_with(PREFIXE)
            && nom.ends_with(".json")
            && let Some(f) = lire_fichier(&e.path())?
            && f.successeur.as_deref() == Some(source.as_str())
        {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// Tête et dernier Z de `source` lus dans une base ou une sauvegarde **vérifiée** ; `None` si le
/// fichier est absent, illisible ou altéré. Lu sur une copie : le fichier reste intact.
fn etat_connu(
    repertoire: &Path,
    fichier: &Path,
    source: &SourceId,
) -> Option<(Tete, Option<DernierZ>)> {
    let copie = repertoire.join(format!("lecture-{}.db", source.as_str()));
    let effacer = || {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", copie.display()));
        }
    };
    effacer();
    let lire = || -> Result<Option<(Tete, Option<DernierZ>)>, ErreurNoyau> {
        for s in ["", "-wal"] {
            let de = PathBuf::from(format!("{}{s}", fichier.display()));
            if de.exists() {
                std::fs::copy(&de, format!("{}{s}", copie.display())).map_err(io)?;
            }
        }
        let store = StoreLocal::ouvrir(&copie, source.mode(), OptionsOuverture::default())
            .map_err(ErreurNoyau::depuis_store)?;
        store
            .verifier_integrite()
            .map_err(ErreurNoyau::depuis_store)?;
        let Some(t) = store
            .tetes()
            .map_err(ErreurNoyau::depuis_store)?
            .into_iter()
            .find(|t| t.source_id == source.as_str() && t.seq > 0)
        else {
            return Ok(None);
        };
        let mut z = None;
        for e in store
            .lire_chaine(source, Seq::PREMIER, usize::MAX)
            .map_err(ErreurNoyau::depuis_store)?
            .iter()
            .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        {
            let c = ClotureScellee::depuis_enregistrement(e).map_err(donnee)?;
            if c.cloture.niveau == Niveau::J {
                z = Some(DernierZ {
                    numero: c.cloture.numero_niveau,
                    date: c.cloture.date_fin.en_texte(),
                    hash: e.hash.en_hex(),
                    perpetuel_ttc: c.cloture.perpetuel.ttc,
                    perpetuel_abs_ttc: c.cloture.perpetuel.abs_ttc,
                    nb_tickets: c.cloture.perpetuel.nb_tickets,
                });
            }
        }
        Ok(Some(((t.seq, t.hash), z)))
    };
    let r = lire();
    effacer();
    r.unwrap_or_else(|e| {
        tracing::warn!(fichier = %fichier.display(), erreur = %e, "base illisible");
        None
    })
}

/// Vrai si la base de la source peut continuer : intègre, et portant le dernier enregistrement
/// acquitté par le serveur.
fn base_utilisable(repertoire: &Path, source: &SourceId) -> Result<bool, ErreurNoyau> {
    let base = repertoire.join(nom_fichier(source));
    if !super::base_intacte(repertoire, source) {
        return Ok(false);
    }
    let Some(a) = DernierAccuse::lire(repertoire, source)? else {
        return Ok(true);
    };
    let store = StoreLocal::ouvrir(&base, source.mode(), OptionsOuverture::default())
        .map_err(ErreurNoyau::depuis_store)?;
    let seq = Seq::depuis_lecture(a.seq).map_err(donnee)?;
    Ok(store
        .lire_chaine(source, seq, 1)
        .map_err(ErreurNoyau::depuis_store)?
        .first()
        .is_some_and(|e| e.en_tete.seq == seq && e.hash.en_hex() == a.hash))
}

/// Hash (hexadécimal) de l'enregistrement `seq` de la base locale, si elle est lisible et le porte.
fn hash_local(repertoire: &Path, source: &SourceId, seq: u64) -> Option<String> {
    if !super::base_intacte(repertoire, source) {
        return None;
    }
    let base = repertoire.join(nom_fichier(source));
    let store = StoreLocal::ouvrir(&base, source.mode(), OptionsOuverture::default()).ok()?;
    let seq = Seq::depuis_lecture(seq).ok()?;
    let lu = store.lire_chaine(source, seq, 1).ok()?;
    lu.first()
        .filter(|e| e.en_tete.seq == seq)
        .map(|e| e.hash.en_hex())
}

/// Machine neuve : le dossier d'un successeur est ouvert directement, sans la base de l'ancienne
/// source. Retient ce qu'il remplace, d'après le serveur, pour que la genèse et le JET
/// `COMPTEURS_REPORT` soient les mêmes que sur l'ancienne machine. Sans effet si c'est déjà connu.
pub fn adopter_successeur(
    repertoire: &Path,
    enrole: &SuccesseurEnrole<'_>,
    maintenant_ms: i64,
) -> Result<(), ErreurNoyau> {
    if source_remplacee(repertoire, enrole.source)?.is_some() {
        return Ok(());
    }
    let p = enrole.predecesseur;
    let ancienne = SourceId::nouveau(&p.source_id).map_err(donnee)?;
    if source_figee(repertoire, &ancienne)?.is_some()
        || repertoire.join(nom_fichier(&ancienne)).exists()
    {
        return Err(ErreurNoyau::Interdit(format!(
            "{ancienne} est encore présente dans ce répertoire : la remplacer par « Ouvrir la \
             nouvelle numérotation »"
        )));
    }
    let mut f = SourceFigee {
        source_id: p.source_id.clone(),
        motif: p.motif.clone(),
        successeur: Some(enrole.source.as_str().to_owned()),
        tete: None,
        dernier_z: None,
        restauration: None,
        responsable_id: p.responsable.clone(),
        responsable_nom: p.responsable.clone(),
        figee_le_ms: maintenant_ms,
    };
    f.reprendre_serveur(repertoire, &ancienne, p)?;
    f.ecrire(repertoire)
}

/// Avant toute ouverture : refuse une source figée, et fige celle qui vient d'être restaurée
/// sans preuve que sa tête est bien la dernière émise. Rien n'est écrit dans sa chaîne.
pub(super) fn controler_source_figee(
    repertoire: &Path,
    source: &SourceId,
) -> Result<(), ErreurNoyau> {
    if let Some(f) = source_figee(repertoire, source)? {
        return Err(f.refus());
    }
    let Some(m) = marqueur_effectif(repertoire, source)? else {
        return Ok(());
    };
    // Seule preuve : la base remplacée était lisible, intègre, et de même tête.
    if m.tetes_avant.as_deref() == Some(m.point_restaure.as_slice()) {
        return Ok(());
    }
    let base = repertoire.join(nom_fichier(source));
    let connu = etat_connu(repertoire, &base, source);
    let f = SourceFigee {
        source_id: source.as_str().to_owned(),
        motif: format!(
            "la sauvegarde restaurée s'arrête à l'enregistrement n° {} et des tickets émis \
             ensuite ont pu être perdus : leurs numéros ne seront pas réutilisés",
            connu.as_ref().map_or(0, |((s, _), _)| *s)
        ),
        successeur: None,
        dernier_z: connu.as_ref().and_then(|(_, z)| z.clone()),
        tete: connu.map(|(t, _)| t),
        responsable_id: m.responsable_id.clone(),
        responsable_nom: m.responsable_nom.clone(),
        figee_le_ms: m.restaure_le_ms,
        restauration: Some(m),
    };
    f.ecrire(repertoire)?;
    tracing::error!(source = %source, "source restaurée figée : source successeur requise");
    Err(f.refus())
}

/// Désignation d'une source successeur (poste arrêté).
#[derive(Clone, Copy, Debug)]
pub struct DemandeSuccesseur<'a> {
    /// Répertoire de données du poste.
    pub repertoire: &'a Path,
    /// Source à remplacer.
    pub source: &'a SourceId,
    /// Instant de la demande (ms Unix).
    pub maintenant_ms: i64,
    /// Successeur enrôlé au serveur (poste synchronisé) ; `None` : le poste local en choisit un.
    pub enrole: Option<SuccesseurEnrole<'a>>,
}

/// Désigne la source successeur d'une source figée, ou d'une source dont la base est perdue ou
/// a reculé, sur accord d'un responsable. Idempotent : une nouvelle demande rend la même source.
/// Refusée tant que la base de la source peut continuer.
pub fn designer_successeur(
    demande: &DemandeSuccesseur<'_>,
    authentificateur: &dyn Authentificateur,
    responsable_id: &str,
    pin: &str,
) -> Result<SourceId, ErreurNoyau> {
    let DemandeSuccesseur {
        repertoire,
        source,
        maintenant_ms,
        enrole,
    } = *demande;
    let r = RegistreAcces::ouvrir(repertoire, source.as_str()).authentifier(
        authentificateur,
        responsable_id,
        pin,
        maintenant_ms,
    )?;
    if r.role != RoleOperateur::Responsable {
        return Err(ErreurNoyau::Habilitation(
            "source successeur : un responsable est exigé".to_owned(),
        ));
    }
    if source.mode() != Mode::Reel {
        return Err(ErreurNoyau::Interdit(
            "source successeur : source réelle attendue".to_owned(),
        ));
    }
    // Base tout juste restaurée, pas encore redémarrée : la figer si elle doit l'être.
    match controler_source_figee(repertoire, source) {
        Ok(()) | Err(ErreurNoyau::SourceFigee { .. }) => {}
        Err(e) => return Err(e),
    }
    let mut f = match source_figee(repertoire, source)? {
        Some(f) => f,
        None if base_utilisable(repertoire, source)? => {
            return Err(ErreurNoyau::Interdit(format!(
                "la base de {source} est intègre : la source reste en service"
            )));
        }
        None => base_perdue(repertoire, source, maintenant_ms)?,
    };
    r.id.clone_into(&mut f.responsable_id);
    r.nom_affiche.clone_into(&mut f.responsable_nom);
    let successeur = match (&f.successeur, enrole) {
        (Some(s), Some(e)) if s != e.source.as_str() => {
            return Err(ErreurNoyau::Interdit(format!(
                "{source} est déjà remplacée par {s}"
            )));
        }
        (_, Some(e)) => {
            f.reprendre_serveur(repertoire, source, e.predecesseur)?;
            f.successeur = Some(e.source.as_str().to_owned());
            e.source.clone()
        }
        (Some(s), None) => SourceId::nouveau(s).map_err(donnee)?,
        (None, None) => {
            let s = identifiant_successeur(repertoire, source)?;
            f.successeur = Some(s.as_str().to_owned());
            s
        }
    };
    f.ecrire(repertoire)?;
    tracing::warn!(source = %source, successeur = %successeur, "source successeur désignée");
    Ok(successeur)
}

/// Constat d'une base perdue : la plus haute tête connue entre la dernière sauvegarde, la base
/// qui a reculé et le dernier accusé du serveur.
fn base_perdue(
    repertoire: &Path,
    source: &SourceId,
    maintenant_ms: i64,
) -> Result<SourceFigee, ErreurNoyau> {
    let mut tete: Option<Tete> = None;
    let mut dernier_z = None;
    let base = repertoire.join(nom_fichier(source));
    for fichier in [Some(base), derniere_sauvegarde(repertoire, source)]
        .into_iter()
        .flatten()
        .filter(|f| f.exists())
    {
        if let Some((t, z)) = etat_connu(repertoire, &fichier, source)
            && tete.as_ref().is_none_or(|a| a.0 < t.0)
        {
            tete = Some(t);
            dernier_z = z;
        }
    }
    if let Some(a) = DernierAccuse::lire(repertoire, source)?
        && tete.as_ref().is_none_or(|t| t.0 < a.seq)
    {
        tete = Some((a.seq, a.hash));
    }
    Ok(SourceFigee {
        source_id: source.as_str().to_owned(),
        motif: "base perdue ou antérieure au dernier état connu".to_owned(),
        successeur: None,
        tete,
        dernier_z,
        restauration: None,
        responsable_id: String::new(),
        responsable_nom: String::new(),
        figee_le_ms: maintenant_ms,
    })
}

/// `P-E01-P03` → `P-E01-P03B`, puis `P-E01-P03C`… : premier identifiant jamais employé ici.
fn identifiant_successeur(repertoire: &Path, source: &SourceId) -> Result<SourceId, ErreurNoyau> {
    let texte = source.as_str();
    let (racine, premiere) = if source_remplacee(repertoire, source)?.is_some() {
        // Déjà un successeur : la lettre de génération avance.
        let mut c = texte.chars();
        let lettre = c.next_back().and_then(|l| u8::try_from(l).ok());
        (c.as_str(), lettre.unwrap_or(b'A').saturating_add(1))
    } else {
        (texte, b'B')
    };
    for lettre in premiere..=b'Z' {
        let id = SourceId::nouveau(&format!("{racine}{}", char::from(lettre))).map_err(donnee)?;
        if !source_connue(repertoire, &id)
            && !repertoire.join(nom_fichier(&id)).exists()
            && source_figee(repertoire, &id)?.is_none()
        {
            return Ok(id);
        }
    }
    Err(ErreurNoyau::Configuration(format!(
        "aucun identifiant de source successeur disponible après {source}"
    )))
}
