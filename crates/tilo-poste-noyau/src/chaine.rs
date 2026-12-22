// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Chaîne fiscale d'une source (réelle ou formation) : base locale, moteur de clôture
//! reconstruit à partir des enregistrements stockés, index des tickets, écriture atomique.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::chronologie::{
    ReculHorloge, controler_horodatage, est_heure_corrigee, horodatage_canon,
};
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::cloture::{ClotureScellee, Exercice, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::en_hex;
use tilo_fiscal::jet::{
    CodeJet, EvenementJet, RefOperateur, RefSession, VersionLogicielle, sceller_evenement,
};
use tilo_fiscal::numerotation::{Seq, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::referentiel::ApplicationJeu;
use tilo_fiscal::session::SessionFermetureCanonV1;
use tilo_fiscal::signature::Signataire;
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::{RefDocument, TicketCanonV1};
use tilo_fiscal::trousseau::CleVerification;
use tilo_scellement::moteur::{ModeCloture, MoteurCloture, ParametresMoteur};
use tilo_store_local::{
    Enrolement, FileEnvoi as _, LotEcriture, Metadonnees, OptionsOuverture, StoreLocal, nom_fichier,
};

use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{EtatChaineDto, VueCloture, VueSession, VueTete};
use crate::noyau::{SourceFigee, tentative_citee};
use crate::services::{ConfigPoste, InstantPoste, JeuSignataires};
use crate::vues::{vue_cloture, vue_session};

/// Ticket scellé de la chaîne et son canon décodé.
#[derive(Clone, Debug)]
pub(crate) struct EntreeTicket {
    /// Enregistrement scellé (référence cryptographique).
    pub(crate) enr: EnregistrementScelle,
    /// Canon décodé.
    pub(crate) canon: TicketCanonV1,
}

/// Métadonnées d'exploitation d'un enregistrement (MS § 3.7).
pub(crate) fn meta(inst: &InstantPoste, version: &VersionLogicielle) -> Metadonnees {
    Metadonnees {
        date_metier: inst.date_metier,
        horodatage: inst.horodatage,
        tz_min: inst.tz_min,
        version_logicielle: version.clone(),
    }
}

/// Chaîne d'une source pour le mode `M` (CLAUDE.md règle 4 : le mode est porté par le type).
pub(crate) struct Chaine<M: ModeCloture> {
    pub(crate) store: StoreLocal,
    pub(crate) moteur: MoteurCloture<M>,
    pub(crate) source: SourceId,
    pub(crate) libelle: String,
    signataires: Arc<dyn JeuSignataires>,
    politique: PolitiqueVerification,
    exercices_suivants: Vec<Exercice>,
    /// Tickets par numéro de document.
    pub(crate) tickets: BTreeMap<String, EntreeTicket>,
    /// Corrections (numéros, dans l'ordre de la chaîne) par numéro d'original de la source.
    pub(crate) corrections: BTreeMap<String, Vec<String>>,
    /// Duplicatas émis par numéro de document.
    pub(crate) duplicatas: BTreeMap<String, u32>,
    /// Documents déjà remis (enregistrements `IMPRESSION`, INA § 8.1).
    pub(crate) impressions: crate::peripheriques::RegistreImpressions,
    /// Version du dernier événement JET (INV-INALT-14).
    pub(crate) derniere_version_jet: Option<VersionLogicielle>,
    /// Dernière `VERSION_LOGICIEL` de la chaîne (empreinte du périmètre, TECH-VERS-01).
    pub(crate) derniere_version_logiciel: Option<tilo_version::VersionPrecedente>,
    /// Code du dernier événement JET (arrêt anormal : dernier JET ≠ `ARRET`).
    pub(crate) dernier_code_jet: Option<CodeJet>,
    /// Nombre d'enregistrements relus et ajoutés.
    pub(crate) nb_enregistrements: u64,
    /// Blocage après une désynchronisation base / mémoire.
    pub(crate) bloque: Option<String>,
    /// Espèces comptées à la dernière fermeture avec comptage (écart de fond, JET
    /// `SESSION_OUVERTE`).
    pub(crate) dernier_compte_especes: Option<i64>,
    /// Horodatage (canon) du dernier enregistrement horodaté de la chaîne : référence du
    /// contrôle de recul d'horloge (INV-INALT-09, TECH-HORO-01).
    pub(crate) dernier_horodatage: Option<Horodatage>,
    /// Recul d'horloge en cours, déjà inscrit au JET (`HORLOGE_ANOMALIE {BLOCAGE}`) : la caisse
    /// reste bloquée tant que l'horloge n'est pas revenue au-delà de `dernier_horodatage`.
    pub(crate) recul_horloge: Option<ReculHorloge>,
    /// Dernière application du référentiel (JET `REFERENTIEL_APPLIQUE`) et son horodatage.
    pub(crate) dernier_referentiel: Option<(ApplicationJeu, Horodatage)>,
    /// Vrai dès qu'une tentative de paiement au TPE est scellée (F-PAI-04).
    pub(crate) a_des_tentatives: bool,
    /// Tentatives de paiement citées par le règlement d'un ticket.
    pub(crate) tentatives_citees: BTreeSet<String>,
    /// Journée du dernier `CLOTURE_DIFFEREE` (un seul par journée, CL § 5.3).
    pub(crate) derniere_differee: Option<String>,
    /// Dernier `SYNC_OK` : son `seq` et le dernier `seq` acquitté qu'il résume (D-INA-09).
    pub(crate) dernier_sync_ok: Option<(u64, u64)>,
    /// Version logicielle du poste (événements émis par la chaîne elle-même).
    version: VersionLogicielle,
}

/// Contrôle de recul d'horloge d'une écriture (INV-INALT-09, TECH-HORO-01) : l'horodatage
/// `candidat` ne précède pas `reference` de plus que la tolérance de la politique. Seul un
/// `HEURE_CORRIGEE` peut reculer (le poste n'en émet pas sans responsable). Aucune date n'est
/// corrigée : l'écriture est refusée.
fn controler_recul(
    reference: Option<Horodatage>,
    candidat: Horodatage,
    politique: &PolitiqueVerification,
) -> Result<(), ErreurNoyau> {
    controler_horodatage(reference, candidat, politique.tolerance_horloge_ms())
        .map_err(ErreurNoyau::HorlogeReculee)
}

/// Contrôle de l'enregistrement scellé (horodatage **du canon**, celui que vérifient le serveur
/// et `tilo-verify`).
fn controler_recul_scelle(
    reference: Option<Horodatage>,
    enr: &EnregistrementScelle,
    politique: &PolitiqueVerification,
) -> Result<(), ErreurNoyau> {
    match horodatage_canon(enr) {
        Some(h) if !est_heure_corrigee(enr) => controler_recul(reference, h, politique),
        _ => Ok(()),
    }
}

/// Prend en compte un enregistrement dans le moteur de clôture, puis ouvre l'exercice suivant
/// configuré après une clôture d'exercice (D-CLO-08).
fn observer_moteur<M: ModeCloture>(
    moteur: &mut MoteurCloture<M>,
    exercices_suivants: &[Exercice],
    enr: &EnregistrementScelle,
) -> Result<(), ErreurNoyau> {
    moteur.observer(enr)?;
    if enr.en_tete.type_enr == TypeEnr::CLOTURE {
        let c = ClotureScellee::depuis_enregistrement(enr).map_err(donnee)?;
        if c.cloture.niveau == Niveau::A {
            let lendemain = c.cloture.exercice.fin.lendemain().map_err(donnee)?;
            if let Some(suivant) = exercices_suivants
                .iter()
                .find(|e| e.debut == lendemain)
                .cloned()
            {
                moteur.ouvrir_exercice(suivant)?;
            }
        }
    }
    Ok(())
}

/// Lot d'écriture atomique sur la chaîne d'une source (D-INA-02, INA § 6.3 règle 1, CL § 6.3) :
/// une opération, ses miroirs JET, une cascade de clôtures… sont scellés et insérés dans **une
/// seule transaction** `BEGIN IMMEDIATE` de `tilo-store-local`, tout ou rien.
///
/// Chaque étape est scellée contre l'état de la chaîne **et** du moteur de clôture après les
/// étapes précédentes : le moteur est copié (copie de travail) à la première étape qui en a
/// besoin ; il n'est jamais modifié avant la validation du lot.
pub(crate) struct Lot<'c, M: ModeCloture> {
    ecriture: LotEcriture<'c>,
    base: &'c MoteurCloture<M>,
    travail: Option<MoteurCloture<M>>,
    /// Enregistrements du lot pas encore observés par la copie de travail.
    en_attente: Vec<EnregistrementScelle>,
    pub(crate) source: &'c SourceId,
    libelle: &'c str,
    politique: &'c PolitiqueVerification,
    signataires: [&'c dyn Signataire; 2],
    exercices_suivants: &'c [Exercice],
    /// Dernier horodatage de la chaîne vu par le lot (étapes précédentes comprises).
    reference: Option<Horodatage>,
}

impl<M: ModeCloture> Lot<'_, M> {
    /// Moteur de clôture tel qu'il sera après les étapes déjà ajoutées au lot.
    pub(crate) fn moteur(&mut self) -> Result<&MoteurCloture<M>, ErreurNoyau> {
        if !self.en_attente.is_empty() {
            let base = self.base;
            let travail = self.travail.get_or_insert_with(|| base.clone());
            for e in self.en_attente.drain(..) {
                observer_moteur(travail, self.exercices_suivants, &e)?;
            }
        }
        Ok(self.travail.as_ref().unwrap_or(self.base))
    }

    /// Scelle et ajoute un enregistrement au lot ; `sceller` reçoit le moteur (à jour des étapes
    /// précédentes), la tête de chaîne vue par le lot, la politique et les deux signataires.
    pub(crate) fn ajouter<F>(
        &mut self,
        meta: &Metadonnees,
        sceller: F,
    ) -> Result<EnregistrementScelle, ErreurNoyau>
    where
        F: FnOnce(
            &MoteurCloture<M>,
            &EtatChaine,
            &PolitiqueVerification,
            &[&dyn Signataire],
        ) -> Result<EnregistrementScelle, ErreurNoyau>,
    {
        // Recul d'horloge contrôlé avant tout autre refus (INV-INALT-09, TECH-HORO-01).
        controler_recul(self.reference, meta.horodatage, self.politique)?;
        self.moteur()?;
        let moteur = self.travail.as_ref().unwrap_or(self.base);
        let (politique, signataires, reference) =
            (self.politique, &self.signataires, self.reference);
        let enr = self
            .ecriture
            .sceller_et_ajouter(self.source, meta, |etat| -> Result<_, ErreurNoyau> {
                let enr = sceller(moteur, etat, politique, signataires)?;
                controler_recul_scelle(reference, &enr, politique)?;
                Ok(enr)
            })
            .map_err(ErreurNoyau::depuis_store)?;
        self.reference = horodatage_canon(&enr).or(self.reference);
        self.en_attente.push(enr.clone());
        Ok(enr)
    }

    /// Valide, scelle et ajoute un événement JET au lot (même chaîne que les ventes, TECH-JET-01).
    pub(crate) fn ecrire_jet(
        &mut self,
        ev: &EvenementJet,
        meta: &Metadonnees,
    ) -> Result<EnregistrementScelle, ErreurNoyau> {
        if ev.code != CodeJet::HeureCorrigee {
            controler_recul(self.reference, ev.horodatage, self.politique)?;
        }
        let (politique, signataires, reference) =
            (self.politique, &self.signataires, self.reference);
        let enr = self
            .ecriture
            .sceller_et_ajouter(self.source, meta, |etat| -> Result<_, ErreurNoyau> {
                let enr = sceller_evenement(etat, ev, politique, signataires)
                    .map_err(ErreurNoyau::from)?;
                controler_recul_scelle(reference, &enr, politique)?;
                Ok(enr)
            })
            .map_err(ErreurNoyau::depuis_store)?;
        self.reference = horodatage_canon(&enr).or(self.reference);
        self.en_attente.push(enr.clone());
        Ok(enr)
    }

    /// Événement JET de la source, avec la session donnée (celle que l'événement concerne).
    pub(crate) fn evenement(
        &self,
        code: CodeJet,
        inst: &InstantPoste,
        version: &VersionLogicielle,
        operateur: Option<RefOperateur>,
        session: Option<RefSession>,
    ) -> EvenementJet {
        let mut ev = EvenementJet::nouveau(
            code,
            inst.horodatage,
            inst.date_metier,
            self.source.clone(),
            self.libelle,
            version.clone(),
        );
        ev.tz_min = inst.tz_min;
        ev.operateur = operateur;
        ev.session = session;
        ev
    }

    /// Relie une référence d'exploitation à l'enregistrement `seq` du lot (même transaction) ;
    /// une référence déjà soldée fait échouer le lot (F-ENC-16).
    pub(crate) fn noter_encaissement(
        &mut self,
        reference: &str,
        seq: Seq,
    ) -> Result<(), ErreurNoyau> {
        self.ecriture
            .noter_encaissement(self.source, reference, seq)
            .map_err(ErreurNoyau::depuis_store)
    }

    /// Enrôle la source dans le lot (genèse et clés) ; `true` si elle vient d'être créée.
    pub(crate) fn enroler(&mut self, demande: &Enrolement) -> Result<bool, ErreurNoyau> {
        self.ecriture
            .enroler_source(demande)
            .map(|(_, nouvelle)| nouvelle)
            .map_err(ErreurNoyau::depuis_store)
    }
}

impl<M: ModeCloture> Chaine<M> {
    /// Ouvre la base de la source (vérification d'intégrité complète par `tilo-store-local` :
    /// refus de démarrer si elle est altérée), enrôle la source au premier démarrage (genèse
    /// calculée sur les clés des signataires), puis **reconstruit** le moteur de clôture et les
    /// index en observant chaque enregistrement stocké, dans l'ordre de la chaîne.
    pub(crate) fn ouvrir(
        cfg: &ConfigPoste,
        source: &SourceId,
        signataires: Arc<dyn JeuSignataires>,
        inst: &InstantPoste,
        remplacee: Option<&SourceFigee>,
    ) -> Result<Self, ErreurNoyau> {
        if source.mode() != M::MODE {
            return Err(ErreurNoyau::Configuration(format!(
                "source {source} incompatible avec le mode {}",
                M::MODE.code()
            )));
        }
        let chemin = cfg.repertoire.join(nom_fichier(source));
        let mut store = StoreLocal::ouvrir(&chemin, M::MODE, OptionsOuverture::default())
            .map_err(ErreurNoyau::depuis_store)?;
        let mut demande = Enrolement {
            source_id: source.clone(),
            siren: cfg.etablissement.siren.clone(),
            etab_id: cfg.etab_id.clone(),
            libelle: cfg.libelle_poste.clone(),
            cle_pq: CleVerification::depuis_signataire(signataires.pq(), Some(source.clone())),
            cle_cl: CleVerification::depuis_signataire(signataires.cl(), Some(source.clone())),
            precedente: remplacee
                .map(SourceFigee::precedente)
                .transpose()?
                .flatten(),
            enrole_le: inst.horodatage,
        };
        let enrolee = store
            .sources()
            .map_err(ErreurNoyau::depuis_store)?
            .contains(source);
        if enrolee {
            demande.precedente = store
                .source_precedente(source)
                .map_err(ErreurNoyau::depuis_store)?;
            // Idempotent pour les mêmes clés ; refusé si la source existe avec une autre genèse.
            store
                .enroler_source(&demande)
                .map_err(ErreurNoyau::depuis_store)?;
        }
        let politique = match M::MODE {
            Mode::Reel => PolitiqueVerification::pol_fr_2027_1(),
            Mode::Formation => PolitiqueVerification::pol_fr_ecole_2027_1(),
        };
        let moteur = MoteurCloture::<M>::nouveau(
            source.clone(),
            ParametresMoteur {
                etablissement: cfg.etablissement.clone(),
                exercice: cfg.exercice.clone(),
                mise_en_service: cfg.mise_en_service,
                parametres: cfg.parametres_cloture.clone(),
            },
        )?;
        let mut chaine = Chaine {
            store,
            moteur,
            source: source.clone(),
            libelle: cfg.libelle_poste.clone(),
            signataires,
            politique,
            exercices_suivants: cfg.exercices_suivants.clone(),
            tickets: BTreeMap::new(),
            corrections: BTreeMap::new(),
            duplicatas: BTreeMap::new(),
            impressions: crate::peripheriques::RegistreImpressions::default(),
            derniere_version_jet: None,
            derniere_version_logiciel: None,
            dernier_code_jet: None,
            nb_enregistrements: 0,
            bloque: None,
            dernier_compte_especes: None,
            dernier_horodatage: None,
            recul_horloge: None,
            dernier_referentiel: None,
            a_des_tentatives: false,
            tentatives_citees: BTreeSet::new(),
            derniere_differee: None,
            dernier_sync_ok: None,
            version: cfg.version.clone(),
        };
        let premier = Seq::depuis_lecture(1).map_err(donnee)?;
        let enregistrements = chaine
            .store
            .lire_chaine(source, premier, usize::MAX)
            .map_err(ErreurNoyau::depuis_store)?;
        for e in &enregistrements {
            chaine.observer(e)?;
        }
        if !enrolee {
            chaine.enroler(&demande, inst, &cfg.version, remplacee)?;
        }
        Ok(chaine)
    }

    /// Premier démarrage : enrôlement de la source et JET `CLE_ENROLEMENT` (premier
    /// enregistrement de la chaîne) dans **un seul lot** : jamais de source enrôlée sans trace
    /// (INA § 6.4.12, TECH-JET-01).
    fn enroler(
        &mut self,
        demande: &Enrolement,
        inst: &InstantPoste,
        version: &VersionLogicielle,
        remplacee: Option<&SourceFigee>,
    ) -> Result<(), ErreurNoyau> {
        let key_ids = ValeurCanonique::Tableau(
            [&demande.cle_pq, &demande.cle_cl]
                .iter()
                .map(|c| {
                    ValeurCanonique::objet([
                        (
                            "alg_id",
                            ValeurCanonique::Entier(i64::from(c.alg_id().code())),
                        ),
                        (
                            "key_id",
                            ValeurCanonique::chaine(&en_hex(c.key_id().octets())),
                        ),
                    ])
                })
                .collect(),
        );
        self.lot(|lot| {
            lot.enroler(demande)?;
            // Hypothèse : clés logicielles sans attestation matérielle (TPM/HSM à venir).
            let ev = lot
                .evenement(CodeJet::CleEnrolement, inst, version, None, None)
                .avec_detail(
                    "source",
                    ValeurCanonique::chaine(demande.source_id.as_str()),
                )
                .avec_detail("key_ids", key_ids)
                .avec_detail("empreinte_attestation", ValeurCanonique::chaine("AUCUNE"));
            lot.ecrire_jet(&ev, &meta(inst, version))?;
            // Source successeur : ce qu'elle remplace, dans la même transaction (ADR 0002).
            remplacee.map_or(Ok(()), |f| f.journaliser(lot, inst, version))
        })?;
        Ok(())
    }

    /// Prend en compte un enregistrement validé durablement : moteur de clôture (contrôle de
    /// séquence, sessions, espèces, cumul des corrections), puis index.
    fn observer(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurNoyau> {
        observer_moteur(&mut self.moteur, &self.exercices_suivants, enr)?;
        self.nb_enregistrements = self.nb_enregistrements.saturating_add(1);
        if let Some(h) = horodatage_canon(enr) {
            self.dernier_horodatage = Some(h);
        }
        let t = &enr.en_tete.type_enr;
        if *t == TypeEnr::TICKET {
            let canon = TicketCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
            let numero = RefDocument::depuis_enregistrement(enr).numero;
            if let Some(c) = canon
                .correction
                .as_ref()
                .filter(|c| c.origine.source_id == self.source)
            {
                self.corrections
                    .entry(c.origine.numero.clone())
                    .or_default()
                    .push(numero.clone());
            }
            self.tentatives_citees.extend(
                canon
                    .reglements
                    .iter()
                    .filter_map(|r| r.ref_externe.as_deref())
                    .filter_map(tentative_citee)
                    .map(str::to_owned),
            );
            self.tickets.insert(
                numero,
                EntreeTicket {
                    enr: enr.clone(),
                    canon,
                },
            );
        } else if *t == TypeEnr::JET {
            let ev = EvenementJet::depuis_canon(&enr.canon)?;
            if ev.code == CodeJet::Duplicata
                && let Some(doc) = crate::peripheriques::cle_document_ref(&ev.details)
            {
                self.impressions.marquer_remis(&doc);
                let n = self.duplicatas.entry(doc).or_insert(0);
                *n = n.saturating_add(1);
            }
            if ev.code == CodeJet::VersionLogiciel {
                self.derniere_version_logiciel =
                    Some(tilo_version::VersionPrecedente::depuis_details(&ev.details));
            }
            if ev.code == CodeJet::ReferentielApplique
                && let Ok(a) = ApplicationJeu::depuis_evenement(&ev)
            {
                self.dernier_referentiel = Some((a, ev.horodatage));
            }
            if ev.code == CodeJet::ClotureDifferee
                && let Some(ValeurCanonique::Chaine(j)) = ev.details.get("date_metier")
            {
                self.derniere_differee = Some(j.clone());
            }
            if ev.code == CodeJet::SyncOk
                && let Some(ValeurCanonique::Entier(a)) = ev.details.get("seq_a")
                && let Ok(a) = u64::try_from(*a)
            {
                self.dernier_sync_ok = Some((enr.en_tete.seq.get(), a));
            }
            self.derniere_version_jet = Some(ev.version_logicielle);
            self.dernier_code_jet = Some(ev.code);
        } else if *t == TypeEnr::PAIEMENT_TENTATIVE {
            self.a_des_tentatives = true;
        } else if *t == TypeEnr::IMPRESSION {
            self.impressions.observer(enr)?;
        } else if *t == TypeEnr::SESSION_FERMETURE {
            let f = SessionFermetureCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
            if let Some(compte) = f.especes.compte {
                self.dernier_compte_especes = Some(compte);
            }
        }
        Ok(())
    }

    /// Exécute `f` dans un **lot atomique** (une transaction `BEGIN IMMEDIATE`, tête relue sous
    /// verrou, ADR 0002), valide, puis fait observer chaque enregistrement écrit, dans l'ordre.
    /// Un échec avant la validation n'écrit rien et ne consomme aucun numéro (CLAUDE.md
    /// règle 8) ; une désynchronisation après la validation bloque le noyau.
    ///
    /// Recul d'horloge (INV-INALT-09, TECH-HORO-01) : une écriture datée avant le dernier
    /// enregistrement de la chaîne (au-delà de la tolérance de la politique) est **refusée**
    /// ([`ErreurNoyau::HorlogeReculee`]) ; le premier refus d'un épisode inscrit au JET
    /// `HORLOGE_ANOMALIE {reference: CHAINE, action: BLOCAGE}` ; la caisse reste bloquée jusqu'à
    /// ce que l'horloge dépasse de nouveau le dernier horodatage. Aucune date n'est corrigée.
    pub(crate) fn lot<T>(
        &mut self,
        f: impl FnOnce(&mut Lot<'_, M>) -> Result<T, ErreurNoyau>,
    ) -> Result<T, ErreurNoyau> {
        match self.lot_atomique(f) {
            Ok(v) => {
                if let Some(r) = self.recul_horloge.take() {
                    tracing::info!(source = %self.source, recul_ms = r.recul_ms, "horloge revenue : blocage levé");
                }
                Ok(v)
            }
            Err(ErreurNoyau::HorlogeReculee(recul)) => {
                self.signaler_recul(recul);
                Err(ErreurNoyau::HorlogeReculee(recul))
            }
            Err(e) => Err(e),
        }
    }

    /// Inscrit au JET le premier refus d'un épisode de recul d'horloge. L'événement est daté du
    /// **dernier horodatage de la chaîne** (jamais de l'heure reculée : la chaîne reste
    /// chronologique) ; l'heure constatée se déduit de `ecart_ms` (négatif). Un échec
    /// d'écriture est journalisé (`tracing`) : l'opération est de toute façon refusée.
    fn signaler_recul(&mut self, recul: ReculHorloge) {
        if self.recul_horloge.is_some() {
            return;
        }
        let Some(reference) = self.dernier_horodatage else {
            return;
        };
        let resultat = (|| -> Result<(), ErreurNoyau> {
            let etat = self
                .store
                .etat_chaine(&self.source)
                .map_err(ErreurNoyau::depuis_store)?;
            let Some((seq, _)) = etat.tete() else {
                return Ok(());
            };
            let derniere = self
                .store
                .lire_metadonnees(&self.source, seq)
                .map_err(ErreurNoyau::depuis_store)?
                .ok_or_else(|| donnee("métadonnées de la tête absentes"))?;
            let inst = InstantPoste {
                horodatage: reference,
                tz_min: derniere.tz_min,
                date_metier: derniere.date_metier,
            };
            // Heure constatée − dernier horodatage de la chaîne (négatif).
            let ecart = recul.candidat.ms_unix().saturating_sub(reference.ms_unix());
            let version = self.version.clone();
            let ev = self
                .evenement(CodeJet::HorlogeAnomalie, &inst, &version, None)
                .avec_detail("ecart_ms", ValeurCanonique::Entier(ecart))
                .avec_detail("reference", ValeurCanonique::chaine("CHAINE"))
                .avec_detail("action", ValeurCanonique::chaine("BLOCAGE"));
            let m = meta(&inst, &version);
            self.lot_atomique(|lot| lot.ecrire_jet(&ev, &m))?;
            Ok(())
        })();
        match resultat {
            Ok(()) => {
                tracing::warn!(source = %self.source, recul_ms = recul.recul_ms, "horloge reculée : caisse bloquée (HORLOGE_ANOMALIE)");
                self.recul_horloge = Some(recul);
            }
            Err(e) => {
                tracing::error!(source = %self.source, erreur = %e, "HORLOGE_ANOMALIE non journalisé");
            }
        }
    }

    fn lot_atomique<T>(
        &mut self,
        f: impl FnOnce(&mut Lot<'_, M>) -> Result<T, ErreurNoyau>,
    ) -> Result<T, ErreurNoyau> {
        if let Some(b) = &self.bloque {
            return Err(ErreurNoyau::Bloque(b.clone()));
        }
        let (resultat, ecrits) = {
            let Chaine {
                store,
                moteur,
                source,
                libelle,
                signataires,
                politique,
                exercices_suivants,
                dernier_horodatage,
                ..
            } = &mut *self;
            let ecriture = store.lot().map_err(ErreurNoyau::depuis_store)?;
            let mut lot = Lot {
                ecriture,
                base: moteur,
                travail: None,
                en_attente: Vec::new(),
                source,
                libelle,
                politique,
                signataires: [signataires.pq(), signataires.cl()],
                exercices_suivants,
                reference: *dernier_horodatage,
            };
            let resultat = f(&mut lot)?;
            if lot.travail.is_some() {
                // Copie de travail déjà faite : contrôle complet avant la validation.
                lot.moteur()?;
            }
            let ecrits = lot.ecriture.valider().map_err(ErreurNoyau::depuis_store)?;
            (resultat, ecrits)
        };
        for enr in &ecrits {
            if let Err(e) = self.observer(enr) {
                let motif = format!(
                    "seq {} écrit mais non pris en compte : {e}",
                    enr.en_tete.seq
                );
                tracing::error!(source = %self.source, %motif, "désynchronisation du noyau");
                self.bloque = Some(motif.clone());
                return Err(ErreurNoyau::Bloque(motif));
            }
        }
        Ok(resultat)
    }

    /// Événement JET de la source, avec l'instant, l'opérateur et la session en cours.
    pub(crate) fn evenement(
        &self,
        code: CodeJet,
        inst: &InstantPoste,
        version: &VersionLogicielle,
        operateur: Option<RefOperateur>,
    ) -> EvenementJet {
        let mut ev = EvenementJet::nouveau(
            code,
            inst.horodatage,
            inst.date_metier,
            self.source.clone(),
            &self.libelle,
            version.clone(),
        );
        ev.tz_min = inst.tz_min;
        ev.operateur = operateur;
        ev.session = self.moteur.session_ouverte().map(|s| s.reference.clone());
        ev
    }

    /// Valide, scelle et ajoute un événement du JET (même chaîne que les ventes, TECH-JET-01).
    pub(crate) fn ecrire_jet(
        &mut self,
        ev: &EvenementJet,
        meta: &Metadonnees,
    ) -> Result<EnregistrementScelle, ErreurNoyau> {
        self.lot(|lot| lot.ecrire_jet(ev, meta))
    }

    /// Recul de `candidat` par rapport au dernier enregistrement, au-delà de la tolérance de la
    /// politique (INV-INALT-09, TECH-HORO-01).
    pub(crate) fn horloge_en_recul(&self, candidat: Horodatage) -> Option<ReculHorloge> {
        controler_horodatage(
            self.dernier_horodatage,
            candidat,
            self.politique.tolerance_horloge_ms(),
        )
        .err()
    }

    /// Tête de la chaîne (genèse si vide).
    pub(crate) fn tete(&self) -> Result<VueTete, ErreurNoyau> {
        let etat = self
            .store
            .etat_chaine(&self.source)
            .map_err(ErreurNoyau::depuis_store)?;
        let (seq, hash) = match etat.tete() {
            Some((s, h)) => (s.get(), h.en_hex()),
            None => (0, etat.prev_hash_attendu().en_hex()),
        };
        Ok(VueTete {
            source_id: self.source.as_str().to_owned(),
            seq,
            hash,
        })
    }

    /// Enregistrements non acquittés par le serveur.
    pub(crate) fn en_attente(&self) -> Result<u64, ErreurNoyau> {
        self.store
            .nb_en_attente(&self.source)
            .map_err(ErreurNoyau::depuis_store)
    }

    /// Vrai si `reference` est déjà soldée par un ticket de la chaîne (F-ENC-16).
    pub(crate) fn encaisse(&self, reference: &str) -> Result<bool, ErreurNoyau> {
        self.store
            .encaissement(&self.source, reference)
            .map(|s| s.is_some())
            .map_err(ErreurNoyau::depuis_store)
    }

    /// Ticket qui a soldé `reference`.
    pub(crate) fn ticket_encaisse(
        &self,
        reference: &str,
    ) -> Result<Option<&EntreeTicket>, ErreurNoyau> {
        let seq = self
            .store
            .encaissement(&self.source, reference)
            .map_err(ErreurNoyau::depuis_store)?;
        Ok(seq.and_then(|s| self.tickets.values().find(|t| t.enr.en_tete.seq == s)))
    }

    /// Session ouverte (vue).
    pub(crate) fn session(&self) -> Option<VueSession> {
        self.moteur.session_ouverte().map(vue_session)
    }

    /// État fiscal reconstruit (identique après redémarrage, hors tête).
    pub(crate) fn etat(&self) -> Result<EtatChaineDto, ErreurNoyau> {
        let dernieres_clotures: Vec<VueCloture> = [Niveau::J, Niveau::M, Niveau::A]
            .into_iter()
            .filter_map(|n| self.moteur.derniere(n).map(vue_cloture))
            .collect();
        Ok(EtatChaineDto {
            tete: self.tete()?,
            session: self.session(),
            date_close: self.moteur.date_close().map(|d| d.en_texte()),
            dernieres_clotures,
            exercice: self.moteur.exercice().id.clone(),
            nb_tickets: u64::try_from(self.tickets.len()).unwrap_or(u64::MAX),
        })
    }
}
