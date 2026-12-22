// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation et reporting fiscal **en lecture seule** (F-BO-01, F-BO-03, F-BO-07, F-FIS-04,
//! F-ADM-07) : lignes de listes décodées en Rust depuis les canons relus par
//! `tilo_store_pg::consultation` (tickets, clôtures, JET filtrable, archives) et état de
//! synchronisation des sources. Aucune écriture : ni SQL fiscal ici, ni appel d'écriture du dépôt
//! (LEG-INALT-01, CLAUDE.md règle 1). Les montants sont formatés en Rust ; React n'affiche que.

use std::collections::BTreeMap;

use serde::Serialize;
use tilo_fiscal::archive::ArchiveCanonV1;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::cloture::ClotureCanonV1;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::numerotation::{NumDoc, SourceId};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{TicketCanonV1, numero_document};
use tilo_store_pg::archivage::CODES_ARCHIVAGE;
use tilo_store_pg::consultation::{EtatSource, LIMITE_BALAYAGE, LigneCanon, Selection};
use tilo_store_pg::{DepotPg, ErreurDepot};

use crate::services::format;

/// Marque d'un canon illisible (intégrité à vérifier : le détail recalcule l'empreinte).
pub const ILLISIBLE: &str = "ILLISIBLE";

/// Codes JET de synchronisation et d'intégrité (rapport « trous et anomalies », F-BO-07).
pub const CODES_ANOMALIES: [CodeJet; 9] = [
    CodeJet::TrouDetecte,
    CodeJet::ForkDetecte,
    CodeJet::RollbackDetecte,
    CodeJet::SourceBloquee,
    CodeJet::SourceDebloquee,
    CodeJet::AnomalieIntegrite,
    CodeJet::RetourExcedentaire,
    CodeJet::HorlogeAnomalie,
    CodeJet::SyncEchec,
];

/// Événements de l'un des `codes`, du plus récent au plus ancien, et leur nombre total : lus par
/// leur code, ils ne disparaissent pas derrière des événements plus récents d'une autre nature.
pub async fn evenements(
    depot: &DepotPg,
    codes: &[CodeJet],
    limite: u32,
) -> Result<(Vec<LigneCanon>, u64), ErreurDepot> {
    let tout = Selection::default();
    Ok((
        depot.lister_jets_par_code(codes, &tout, limite, 0).await?,
        depot.compter_jets_par_code(codes, &tout).await?,
    ))
}

/// Une page de liste.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageListe<T> {
    /// Lignes de la page.
    pub elements: Vec<T>,
    /// Nombre total de lignes correspondant aux critères.
    pub total: u64,
    /// Vrai si le filtrage en Rust a atteint [`LIMITE_BALAYAGE`] (total minoré).
    pub tronque: bool,
}

/// Charge une page : pagination SQL sans filtre de contenu, sinon balayage borné puis filtrage
/// en Rust sur le canon décodé (jamais en SQL, TECH-JET-01).
pub async fn page<T>(
    depot: &DepotPg,
    type_enr: &str,
    selection: &Selection<'_>,
    filtre_contenu: bool,
    (limite, decalage): (u32, u32),
    vue: impl Fn(&LigneCanon) -> Option<T>,
) -> Result<PageListe<T>, ErreurDepot> {
    if !filtre_contenu {
        let lignes = depot
            .lister_canons(type_enr, selection, limite, decalage)
            .await?;
        let total = depot.compter_selection(type_enr, selection).await?;
        return Ok(PageListe {
            elements: lignes.iter().filter_map(&vue).collect(),
            total,
            tronque: false,
        });
    }
    let lignes = depot
        .lister_canons(type_enr, selection, LIMITE_BALAYAGE, 0)
        .await?;
    let tronque = lignes.len() >= usize::try_from(LIMITE_BALAYAGE).unwrap_or(usize::MAX);
    let retenues: Vec<T> = lignes.iter().filter_map(&vue).collect();
    let total = u64::try_from(retenues.len()).unwrap_or(u64::MAX);
    let debut = usize::try_from(decalage).unwrap_or(usize::MAX);
    let taille = usize::try_from(limite).unwrap_or(usize::MAX);
    Ok(PageListe {
        elements: retenues.into_iter().skip(debut).take(taille).collect(),
        total,
        tronque,
    })
}

/// Numéro imprimé d'un enregistrement.
#[must_use]
pub fn numero(source: &str, num_doc: u64) -> String {
    match (SourceId::nouveau(source), NumDoc::depuis_lecture(num_doc)) {
        (Ok(s), Ok(n)) => numero_document(&s, n),
        _ => format!("{source}-{num_doc}"),
    }
}

fn empreinte_courte(l: &LigneCanon) -> String {
    l.resume.hash_hex.chars().take(16).collect()
}

/// Date `AAAA-MM-JJ` saisie, ou `None` (vide ou invalide).
#[must_use]
pub fn date(saisie: Option<&str>) -> Option<DateMetier> {
    saisie
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| DateMetier::depuis_texte(s).ok())
}

// ---------------------------------------------------------------------------------------------
// Tickets (F-BO-01)
// ---------------------------------------------------------------------------------------------

/// Ligne de la liste des tickets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueLigneTicket {
    /// Source.
    pub source_id: String,
    /// Position.
    pub seq: u64,
    /// Numéro imprimé.
    pub numero: String,
    /// Journée commerciale.
    pub date_metier: Option<String>,
    /// Horodatage d'émission.
    pub horodatage: Option<String>,
    /// Nature (`VENTE`, `ANNULATION`, `RETOUR`) ou [`ILLISIBLE`].
    pub nature: String,
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Total TTC formaté.
    pub ttc: String,
    /// Début de l'empreinte.
    pub empreinte: String,
}

/// Ligne de ticket (un canon illisible reste listé, marqué [`ILLISIBLE`]).
#[must_use]
pub fn ligne_ticket(l: &LigneCanon) -> VueLigneTicket {
    let (nature, mode, ttc) = match TicketCanonV1::depuis_canon(&l.canon) {
        Ok(t) => (
            t.nature.code().to_owned(),
            t.mode.code().to_owned(),
            format::montant(t.totaux.ttc),
        ),
        Err(_) => (ILLISIBLE.to_owned(), String::new(), String::new()),
    };
    VueLigneTicket {
        source_id: l.resume.source_id.clone(),
        seq: l.resume.seq,
        numero: numero(&l.resume.source_id, l.resume.num_doc),
        date_metier: l.resume.date_metier.clone(),
        horodatage: l.resume.horodatage.clone(),
        nature,
        mode,
        ttc,
        empreinte: empreinte_courte(l),
    }
}

// ---------------------------------------------------------------------------------------------
// Clôtures Z / M / exercice et grand total perpétuel (F-BO-03)
// ---------------------------------------------------------------------------------------------

/// Ligne de la liste des clôtures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueLigneCloture {
    /// Source.
    pub source_id: String,
    /// Position.
    pub seq: u64,
    /// Numéro imprimé.
    pub numero: String,
    /// Niveau (`J`, `M`, `A`) ou [`ILLISIBLE`].
    pub niveau: String,
    /// Périmètre.
    pub perimetre: String,
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Premier jour couvert.
    pub date_debut: String,
    /// Dernier jour couvert.
    pub date_fin: String,
    /// CA TTC de la période.
    pub ca_ttc: String,
    /// Grand total perpétuel TTC.
    pub perpetuel_ttc: String,
    /// Début de l'empreinte.
    pub empreinte: String,
}

/// Ligne de clôture si elle correspond au niveau demandé (`None` : tous).
#[must_use]
pub fn ligne_cloture(l: &LigneCanon, niveau: Option<&str>) -> Option<VueLigneCloture> {
    let base = |niveau: String| VueLigneCloture {
        source_id: l.resume.source_id.clone(),
        seq: l.resume.seq,
        numero: numero(&l.resume.source_id, l.resume.num_doc),
        niveau,
        perimetre: String::new(),
        mode: String::new(),
        date_debut: String::new(),
        date_fin: String::new(),
        ca_ttc: String::new(),
        perpetuel_ttc: String::new(),
        empreinte: empreinte_courte(l),
    };
    match ClotureCanonV1::depuis_canon(&l.canon) {
        Ok(c) => {
            if niveau.is_some_and(|n| n != c.niveau.code()) {
                return None;
            }
            Some(VueLigneCloture {
                perimetre: c.perimetre.code().to_owned(),
                mode: c.mode.code().to_owned(),
                date_debut: c.date_debut.en_texte(),
                date_fin: c.date_fin.en_texte(),
                ca_ttc: format::montant(c.agregats.ca.ttc),
                perpetuel_ttc: format::montant(c.perpetuel.ttc),
                ..base(c.niveau.code().to_owned())
            })
        }
        Err(_) => niveau.is_none().then(|| base(ILLISIBLE.to_owned())),
    }
}

/// Dernier grand total perpétuel connu, par source et par mode (lu sur la clôture la plus
/// récemment reçue ; jamais recalculé, LEG-CLOT-03).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VuePerpetuel {
    /// Source.
    pub source_id: String,
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Numéro de la clôture qui le porte.
    pub numero: String,
    /// Position de cette clôture.
    pub seq: u64,
    /// Dernier jour couvert.
    pub date_fin: String,
    /// Grand total perpétuel HT.
    pub ht: String,
    /// TVA.
    pub tva: String,
    /// TTC.
    pub ttc: String,
}

/// Derniers grands totaux perpétuels, à partir de lignes triées de la plus récente à la plus
/// ancienne.
#[must_use]
pub fn perpetuels(lignes: &[LigneCanon]) -> Vec<VuePerpetuel> {
    let mut vus: BTreeMap<(String, String), VuePerpetuel> = BTreeMap::new();
    for l in lignes {
        let Ok(c) = ClotureCanonV1::depuis_canon(&l.canon) else {
            continue;
        };
        let cle = (l.resume.source_id.clone(), c.mode.code().to_owned());
        vus.entry(cle).or_insert_with(|| VuePerpetuel {
            source_id: l.resume.source_id.clone(),
            mode: c.mode.code().to_owned(),
            numero: numero(&l.resume.source_id, l.resume.num_doc),
            seq: l.resume.seq,
            date_fin: c.date_fin.en_texte(),
            ht: format::montant(c.perpetuel.ht),
            tva: format::montant(c.perpetuel.tva),
            ttc: format::montant(c.perpetuel.ttc),
        });
    }
    vus.into_values().collect()
}

// ---------------------------------------------------------------------------------------------
// JET filtrable (F-FIS-04, F-BO-07)
// ---------------------------------------------------------------------------------------------

/// Critères de contenu d'un événement du JET.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FiltreJet {
    /// Codes retenus (vide : tous).
    pub codes: Vec<CodeJet>,
    /// Gravité exacte (`INFO`, `ALERTE`, `CRITIQUE`).
    pub gravite: Option<String>,
}

impl FiltreJet {
    /// Vrai si un critère de contenu est posé.
    #[must_use]
    pub fn actif(&self) -> bool {
        !self.codes.is_empty() || self.gravite.is_some()
    }
}

/// Ligne de la liste du JET.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueLigneJet {
    /// Source.
    pub source_id: String,
    /// Position.
    pub seq: u64,
    /// Numéro imprimé.
    pub numero: String,
    /// Journée commerciale.
    pub date_metier: Option<String>,
    /// Horodatage d'émission.
    pub horodatage: Option<String>,
    /// Code du catalogue ou [`ILLISIBLE`].
    pub code: String,
    /// Déclencheur (libellé du catalogue).
    pub libelle: String,
    /// Gravité.
    pub gravite: String,
    /// Opérateur.
    pub operateur: Option<String>,
    /// Détails textuels utiles à l'affichage (`nom`, `motif`, `source`…).
    pub resume_details: String,
    /// Début de l'empreinte.
    pub empreinte: String,
}

fn texte(v: &ValeurCanonique) -> String {
    match v {
        ValeurCanonique::Chaine(s) => s.clone(),
        ValeurCanonique::Entier(n) => n.to_string(),
        ValeurCanonique::Booleen(b) => b.to_string(),
        ValeurCanonique::Tableau(_) | ValeurCanonique::Objet(_) => "…".to_owned(),
    }
}

/// Ligne du JET si l'événement satisfait `filtre` (un canon illisible n'est listé que sans
/// critère de contenu).
#[must_use]
pub fn ligne_jet(l: &LigneCanon, filtre: &FiltreJet) -> Option<VueLigneJet> {
    let base = VueLigneJet {
        source_id: l.resume.source_id.clone(),
        seq: l.resume.seq,
        numero: numero(&l.resume.source_id, l.resume.num_doc),
        date_metier: l.resume.date_metier.clone(),
        horodatage: l.resume.horodatage.clone(),
        code: ILLISIBLE.to_owned(),
        libelle: String::new(),
        gravite: String::new(),
        operateur: None,
        resume_details: String::new(),
        empreinte: empreinte_courte(l),
    };
    let Ok(e) = EvenementJet::depuis_canon(&l.canon) else {
        return (!filtre.actif()).then_some(base);
    };
    if !filtre.codes.is_empty() && !filtre.codes.contains(&e.code) {
        return None;
    }
    if filtre
        .gravite
        .as_deref()
        .is_some_and(|g| g != e.gravite.code())
    {
        return None;
    }
    let resume_details = ["nom", "etape", "motif", "source", "resultat", "nature"]
        .iter()
        .filter_map(|k| e.details.get(*k).map(|v| format!("{k} : {}", texte(v))))
        .collect::<Vec<_>>()
        .join(" ; ");
    Some(VueLigneJet {
        code: e.code.nom().to_owned(),
        libelle: e.code.declencheur().to_owned(),
        gravite: e.gravite.code().to_owned(),
        operateur: e.operateur.as_ref().map(|o| o.nom_affiche.clone()),
        resume_details,
        ..base
    })
}

/// Codes du catalogue JET proposés au filtre.
#[must_use]
pub fn codes_jet() -> Vec<&'static str> {
    CodeJet::TOUS.iter().map(|c| c.nom()).collect()
}

// ---------------------------------------------------------------------------------------------
// Synchronisation des sources (F-ADM-07, F-SYN-04, F-BO-04)
// ---------------------------------------------------------------------------------------------

/// État affiché d'une source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueSource {
    /// Source.
    pub source_id: String,
    /// Nature.
    pub nature: String,
    /// Libellé.
    pub libelle: String,
    /// Enrôlement.
    pub enrole_le: String,
    /// Dernière position acceptée.
    pub dernier_seq: u64,
    /// Dernière réception.
    pub dernier_recu_le: Option<String>,
    /// Dernier horodatage d'émission.
    pub dernier_horodatage: Option<String>,
    /// Heures écoulées depuis la dernière réception.
    pub retard_heures: Option<i64>,
    /// `BLOQUEE`, `EN_RETARD`, `JAMAIS`, `A_JOUR` ou `SERVEUR` (chaîne du serveur).
    pub statut: String,
    /// Motif du dernier blocage.
    pub motif_blocage: Option<String>,
    /// Lots en quarantaine.
    pub quarantaines: u64,
}

/// Millisecondes par heure.
const HEURE_MS: i64 = 3_600_000;

/// État affiché d'une source à l'instant `maintenant_ms`, avec le seuil de retard en heures.
#[must_use]
pub fn source(e: &EtatSource, maintenant_ms: i64, seuil_heures: i64) -> VueSource {
    let retard_heures = e
        .dernier_recu_ms
        .map(|r| maintenant_ms.saturating_sub(r).max(0) / HEURE_MS);
    let serveur = e.nature.starts_with("SRV_");
    let statut = if e.bloquee {
        "BLOQUEE"
    } else if serveur {
        "SERVEUR"
    } else {
        match retard_heures {
            None => "JAMAIS",
            Some(h) if h >= seuil_heures => "EN_RETARD",
            Some(_) => "A_JOUR",
        }
    };
    VueSource {
        source_id: e.source_id.clone(),
        nature: e.nature.clone(),
        libelle: e.libelle.clone(),
        enrole_le: e.enrole_le.clone(),
        dernier_seq: e.dernier_seq,
        dernier_recu_le: e.dernier_recu_le.clone(),
        dernier_horodatage: e.dernier_horodatage.clone(),
        retard_heures,
        statut: statut.to_owned(),
        motif_blocage: e.motif_blocage.clone(),
        quarantaines: e.quarantaines,
    }
}

// ---------------------------------------------------------------------------------------------
// Archives (F-FIS-08)
// ---------------------------------------------------------------------------------------------

/// Archive inscrite dans la chaîne `SRV-A`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VueArchive {
    /// Source (`SRV-A`).
    pub source_id: String,
    /// Position de l'enregistrement `ARCHIVE`.
    pub seq: u64,
    /// Numéro (rang de l'archive).
    pub numero: String,
    /// Nom du ZIP.
    pub nom: String,
    /// Nature.
    pub nature: String,
    /// `REEL` ou `FORMATION`.
    pub mode: String,
    /// Exercice.
    pub exercice: String,
    /// Période métier couverte.
    pub periode: String,
    /// Sources couvertes (`source seq_debut-seq_fin`).
    pub couverture: Vec<String>,
    /// SHA-512 du ZIP.
    pub zip_sha512: String,
    /// Taille du ZIP (octets).
    pub zip_taille: u64,
    /// Jetons d'horodatage RFC 3161.
    pub jetons_tsa: usize,
    /// Fin de rétention.
    pub retain_until: String,
    /// Destinations prévues.
    pub destinations: Vec<String>,
    /// Émission.
    pub horodatage: String,
    /// Dernier état connu par le JET `SRV-A` : `INSCRITE`, `DEPOSEE`, `VERIFIEE`,
    /// `NON_CONFORME` ou `ECHEC`.
    pub statut: String,
}

/// Codes JET de la procédure d'archivage (avec le miroir `ARCHIVE`).
#[must_use]
pub fn codes_archivage() -> Vec<CodeJet> {
    let mut codes = CODES_ARCHIVAGE.to_vec();
    codes.push(CodeJet::Archive);
    codes
}

/// Archives décodées ; leur statut est déduit des événements JET d'archivage (lignes de la plus
/// récente à la plus ancienne, comme les archives).
#[must_use]
pub fn archives(archives: &[LigneCanon], jet: &[LigneCanon]) -> Vec<VueArchive> {
    let mut statuts: BTreeMap<String, &'static str> = BTreeMap::new();
    for l in jet.iter().rev() {
        let Ok(e) = EvenementJet::depuis_canon(&l.canon) else {
            continue;
        };
        let Some(nom) = e.details.get("nom").map(texte) else {
            continue;
        };
        let statut = match e.code {
            CodeJet::ArchiveDeposee => "DEPOSEE",
            CodeJet::ArchiveVerifiee => {
                if e.details.get("resultat").map(texte).as_deref() == Some("CONFORME") {
                    "VERIFIEE"
                } else {
                    "NON_CONFORME"
                }
            }
            CodeJet::ArchiveEchec => "ECHEC",
            _ => continue,
        };
        statuts.insert(nom, statut);
    }
    archives
        .iter()
        .filter_map(|l| {
            let a = ArchiveCanonV1::depuis_canon(&l.canon).ok()?;
            Some(VueArchive {
                source_id: l.resume.source_id.clone(),
                seq: l.resume.seq,
                numero: numero(&l.resume.source_id, l.resume.num_doc),
                statut: statuts
                    .get(&a.nom)
                    .copied()
                    .unwrap_or("INSCRITE")
                    .to_owned(),
                nom: a.nom,
                nature: a.nature,
                mode: a.mode.code().to_owned(),
                exercice: format!("{} → {}", a.exercice.0.en_texte(), a.exercice.1.en_texte()),
                periode: format!(
                    "{} → {}",
                    a.periode_metier.0.en_texte(),
                    a.periode_metier.1.en_texte()
                ),
                couverture: a
                    .couverture
                    .iter()
                    .map(|c| format!("{} {}-{}", c.source_id, c.seq_debut.get(), c.seq_fin.get()))
                    .collect(),
                zip_sha512: a.zip_sha512.en_hex(),
                zip_taille: a.zip_taille,
                jetons_tsa: a.jetons_tsa.len(),
                retain_until: a.retain_until.en_texte(),
                destinations: a.destinations,
                horodatage: a.horodatage.en_rfc3339(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn etat(nature: &str, recu: Option<i64>, bloquee: bool) -> EtatSource {
        EtatSource {
            source_id: "P-E01-P01".to_owned(),
            nature: nature.to_owned(),
            libelle: "Caisse 1".to_owned(),
            enrole_le: "2026-12-01T00:00:00.000Z".to_owned(),
            dernier_seq: 3,
            bloquee,
            motif_blocage: None,
            dernier_recu_le: None,
            dernier_recu_ms: recu,
            dernier_horodatage: None,
            quarantaines: 0,
        }
    }

    #[test]
    fn statut_de_synchronisation() {
        let maintenant = 100 * HEURE_MS;
        assert_eq!(
            source(&etat("POSTE", None, false), maintenant, 24).statut,
            "JAMAIS"
        );
        assert_eq!(
            source(&etat("POSTE", Some(99 * HEURE_MS), false), maintenant, 24).statut,
            "A_JOUR"
        );
        let retard = source(&etat("POSTE", Some(50 * HEURE_MS), false), maintenant, 24);
        assert_eq!(retard.statut, "EN_RETARD");
        assert_eq!(retard.retard_heures, Some(50));
        assert_eq!(
            source(&etat("POSTE", Some(99 * HEURE_MS), true), maintenant, 24).statut,
            "BLOQUEE"
        );
        assert_eq!(
            source(&etat("SRV_ASSUJETTI", None, false), maintenant, 24).statut,
            "SERVEUR"
        );
    }

    #[test]
    fn les_codes_d_anomalie_sont_au_catalogue() {
        let codes = codes_jet();
        for c in CODES_ANOMALIES {
            assert!(codes.contains(&c.nom()));
        }
        assert!(codes_archivage().contains(&CodeJet::Archive));
    }

    #[test]
    fn dates_saisies() {
        assert!(date(Some("2026-12-19")).is_some());
        assert!(date(Some(" ")).is_none());
        assert!(date(Some("19/12/2026")).is_none());
        assert!(date(None).is_none());
    }
}
