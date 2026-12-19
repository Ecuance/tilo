//! Chaîne fiscale d'une source (réelle ou formation) : base locale, moteur de clôture
//! reconstruit à partir des enregistrements stockés, index des tickets, écriture atomique.

use std::collections::BTreeMap;
use std::sync::Arc;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine};
use tilo_fiscal::cloture::{ClotureScellee, Exercice, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{CodeJet, EvenementJet, RefOperateur, VersionLogicielle, sceller_evenement};
use tilo_fiscal::numerotation::{Seq, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::Signataire;
use tilo_fiscal::ticket::{RefDocument, TicketCanonV1};
use tilo_fiscal::trousseau::CleVerification;
use tilo_scellement::moteur::{ModeCloture, MoteurCloture, ParametresMoteur};
use tilo_store_local::{
    Enrolement, FileEnvoi as _, Metadonnees, OptionsOuverture, StoreLocal, nom_fichier,
};

use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{EtatChaineDto, VueCloture, VueSession, VueTete};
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
    /// Version du dernier événement JET (INV-INALT-14).
    pub(crate) derniere_version_jet: Option<VersionLogicielle>,
    /// Code du dernier événement JET (arrêt anormal : dernier JET ≠ `ARRET`).
    pub(crate) dernier_code_jet: Option<CodeJet>,
    /// Nombre d'enregistrements relus et ajoutés.
    pub(crate) nb_enregistrements: u64,
    /// Blocage après une désynchronisation base / mémoire.
    pub(crate) bloque: Option<String>,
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
        enrole_le: tilo_fiscal::temps::Horodatage,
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
        // Idempotent pour les mêmes clés ; refusé si la source existe avec une autre genèse.
        store
            .enroler_source(&Enrolement {
                source_id: source.clone(),
                siren: cfg.etablissement.siren.clone(),
                etab_id: cfg.etab_id.clone(),
                libelle: cfg.libelle_poste.clone(),
                cle_pq: CleVerification::depuis_signataire(signataires.pq(), Some(source.clone())),
                cle_cl: CleVerification::depuis_signataire(signataires.cl(), Some(source.clone())),
                precedente: None,
                enrole_le,
            })
            .map_err(ErreurNoyau::depuis_store)?;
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
            derniere_version_jet: None,
            dernier_code_jet: None,
            nb_enregistrements: 0,
            bloque: None,
        };
        let premier = Seq::depuis_lecture(1).map_err(donnee)?;
        let enregistrements = chaine
            .store
            .lire_chaine(source, premier, usize::MAX)
            .map_err(ErreurNoyau::depuis_store)?;
        for e in &enregistrements {
            chaine.observer(e)?;
        }
        Ok(chaine)
    }

    /// Prend en compte un enregistrement validé durablement : moteur de clôture (contrôle de
    /// séquence, sessions, espèces, cumul des corrections), puis index.
    fn observer(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurNoyau> {
        self.moteur.observer(enr)?;
        self.nb_enregistrements = self.nb_enregistrements.saturating_add(1);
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
                && let Some(ValeurCanonique::Chaine(doc)) = ev.details.get("document_ref")
            {
                let n = self.duplicatas.entry(doc.clone()).or_insert(0);
                *n = n.saturating_add(1);
            }
            self.derniere_version_jet = Some(ev.version_logicielle);
            self.dernier_code_jet = Some(ev.code);
        } else if *t == TypeEnr::CLOTURE {
            let c = ClotureScellee::depuis_enregistrement(enr).map_err(donnee)?;
            if c.cloture.niveau == Niveau::A {
                let lendemain = c.cloture.exercice.fin.lendemain().map_err(donnee)?;
                if let Some(suivant) = self
                    .exercices_suivants
                    .iter()
                    .find(|e| e.debut == lendemain)
                    .cloned()
                {
                    self.moteur.ouvrir_exercice(suivant)?;
                }
            }
        }
        Ok(())
    }

    /// Scelle et ajoute **atomiquement** un enregistrement (`BEGIN IMMEDIATE`, tête relue sous
    /// verrou, ADR 0002), puis le fait observer. La fonction `sceller` reçoit le moteur, l'état
    /// de la chaîne lu sous verrou, la politique et les deux signataires. Un échec avant la
    /// validation ne consomme aucun numéro (CLAUDE.md règle 8).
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
        if let Some(b) = &self.bloque {
            return Err(ErreurNoyau::Bloque(b.clone()));
        }
        let enr = {
            let Chaine {
                store,
                moteur,
                source,
                signataires,
                politique,
                ..
            } = &mut *self;
            let signataires: [&dyn Signataire; 2] = [signataires.pq(), signataires.cl()];
            store
                .sceller_et_ajouter(source, meta, |etat| {
                    sceller(moteur, etat, politique, &signataires)
                })
                .map_err(ErreurNoyau::depuis_store)?
        };
        if let Err(e) = self.observer(&enr) {
            let motif = format!(
                "seq {} écrit mais non pris en compte : {e}",
                enr.en_tete.seq
            );
            tracing::error!(source = %self.source, %motif, "désynchronisation du noyau");
            self.bloque = Some(motif.clone());
            return Err(ErreurNoyau::Bloque(motif));
        }
        Ok(enr)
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
        self.ajouter(meta, |_, etat, politique, signataires| {
            Ok(sceller_evenement(etat, ev, politique, signataires)?)
        })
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
