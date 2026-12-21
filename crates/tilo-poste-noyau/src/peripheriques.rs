// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Périphériques du poste branchés sur le noyau (`tilo-peripheriques`) : imprimante ESC/POS et
//! tiroir-caisse. Le noyau garde la **traçabilité fiscale** des remises : chaque impression d'un
//! original ou d'un duplicata produit un enregistrement `IMPRESSION` chaîné (MS § 3.4.5,
//! D-MET-14), le duplicata et l'échec avec leur miroir JET dans la même transaction (D-INA-02).
//!
//! Verrous : la file des travaux d'impression ([`PeripheriquesPoste`]) est prise **avant** le
//! verrou du cœur ; le verrou de l'appareil n'est jamais pris en tenant celui du cœur depuis
//! l'impression, et jamais l'inverse (le pilote du tiroir l'est sous le verrou du cœur : ordre
//! cœur → appareil seulement).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::impression::{GabaritRef, ImpressionCanonV1};
use tilo_peripheriques::codepage::PageCode;
use tilo_peripheriques::config::{ConfigPeripheriques, ConfigTiroir};
use tilo_peripheriques::escpos::commande_tiroir;
use tilo_peripheriques::gabarit::Gabarit;
use tilo_peripheriques::rendu::cloture::GabaritCloture;
use tilo_peripheriques::transport::{CaptureSimulee, Transport, TransportSimule};

use crate::erreurs::{ErreurNoyau, donnee};
use crate::noyau::{CommandeTiroir, PermisTiroir};

/// Imprimante et tiroir du poste, avec leur configuration et le gabarit validé.
pub struct Peripheriques {
    config: ConfigPeripheriques,
    gabarit: Gabarit,
    gabarit_ref: GabaritRef,
    gabarit_cloture: GabaritCloture,
    gabarit_cloture_ref: GabaritRef,
    transport: Box<dyn Transport>,
    capture: Option<CaptureSimulee>,
}

impl core::fmt::Debug for Peripheriques {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Peripheriques")
            .field("transport", &self.transport.description())
            .field("gabarit", &self.gabarit_ref.id)
            .finish_non_exhaustive()
    }
}

impl Peripheriques {
    /// Périphériques décrits par la configuration (transport ouvert à chaque envoi).
    pub fn depuis_config(config: ConfigPeripheriques) -> Result<Self, ErreurNoyau> {
        let (transport, capture) = config.imprimante.transport.ouvrir();
        let mut p = Self::avec_transport(config, transport)?;
        p.capture = capture;
        Ok(p)
    }

    /// Périphériques avec un transport fourni (tests, transport spécifique).
    pub fn avec_transport(
        config: ConfigPeripheriques,
        transport: Box<dyn Transport>,
    ) -> Result<Self, ErreurNoyau> {
        let gabarit = config.imprimante.gabarit_effectif();
        let gabarit_ref = gabarit
            .reference()
            .map_err(|e| ErreurNoyau::Configuration(e.to_string()))?;
        // Gabarit des clôtures et du rapport X : même support, même mention de certification.
        let gabarit_cloture = GabaritCloture {
            mention_certification: gabarit.mention_certification.clone(),
            ..GabaritCloture::livre(gabarit.support)
        };
        let gabarit_cloture_ref = gabarit_cloture
            .reference()
            .map_err(|e| ErreurNoyau::Configuration(e.to_string()))?;
        Ok(Peripheriques {
            config,
            gabarit,
            gabarit_ref,
            gabarit_cloture,
            gabarit_cloture_ref,
            transport,
            capture: None,
        })
    }

    /// Imprimante simulée (configuration par défaut) et sa capture.
    pub fn simules() -> Result<(Self, CaptureSimulee), ErreurNoyau> {
        let (t, c) = TransportSimule::nouveau();
        let mut p = Self::avec_transport(ConfigPeripheriques::default(), Box::new(t))?;
        p.capture = Some(c.clone());
        Ok((p, c))
    }

    /// Configuration.
    #[must_use]
    pub fn config(&self) -> &ConfigPeripheriques {
        &self.config
    }

    /// Capture du transport simulé, le cas échéant.
    #[must_use]
    pub fn capture(&self) -> Option<CaptureSimulee> {
        self.capture.clone()
    }
}

/// Réglages copiés hors du verrou de l'appareil pour préparer un travail.
#[derive(Clone, Debug)]
pub(crate) struct Reglages {
    pub(crate) gabarit: Gabarit,
    pub(crate) gabarit_ref: GabaritRef,
    pub(crate) gabarit_cloture: GabaritCloture,
    pub(crate) gabarit_cloture_ref: GabaritRef,
    pub(crate) page: PageCode,
    pub(crate) code: String,
    pub(crate) imprimer_apres_vente: bool,
    pub(crate) tiroir: ConfigTiroir,
}

/// Périphériques partagés par les poignées du noyau.
#[derive(Debug)]
pub(crate) struct PeripheriquesPoste {
    /// File des travaux d'impression (un à la fois : rang des duplicatas, unicité de l'original).
    pub(crate) travaux: Mutex<()>,
    appareil: Mutex<Peripheriques>,
    /// Vrai après `brancher_peripheriques` : le tiroir est alors commandé après les encaissements
    /// en espèces (sinon seule l'imprimante simulée par défaut est active).
    branches: Mutex<bool>,
}

fn verrou<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, ErreurNoyau> {
    m.lock().map_err(|_| ErreurNoyau::Verrou)
}

impl PeripheriquesPoste {
    pub(crate) fn nouveau(p: Peripheriques) -> Self {
        PeripheriquesPoste {
            travaux: Mutex::new(()),
            appareil: Mutex::new(p),
            branches: Mutex::new(false),
        }
    }

    pub(crate) fn remplacer(&self, p: Peripheriques) -> Result<(), ErreurNoyau> {
        *verrou(&self.appareil)? = p;
        *verrou(&self.branches)? = true;
        Ok(())
    }

    pub(crate) fn branches(&self) -> Result<bool, ErreurNoyau> {
        Ok(*verrou(&self.branches)?)
    }

    pub(crate) fn reglages(&self) -> Result<Reglages, ErreurNoyau> {
        let a = verrou(&self.appareil)?;
        Ok(Reglages {
            gabarit: a.gabarit.clone(),
            gabarit_ref: a.gabarit_ref.clone(),
            gabarit_cloture: a.gabarit_cloture.clone(),
            gabarit_cloture_ref: a.gabarit_cloture_ref.clone(),
            page: a.config.imprimante.page_code,
            code: a.config.imprimante.code.clone(),
            imprimer_apres_vente: a.config.imprimer_apres_vente,
            tiroir: a.config.tiroir.clone(),
        })
    }

    pub(crate) fn capture(&self) -> Result<Option<CaptureSimulee>, ErreurNoyau> {
        Ok(verrou(&self.appareil)?.capture.clone())
    }

    /// Envoie un flux à l'imprimante ; l'erreur est un message français (tracé par l'appelant).
    pub(crate) fn envoyer(&self, octets: &[u8]) -> Result<Result<(), String>, ErreurNoyau> {
        let mut a = verrou(&self.appareil)?;
        Ok(a.transport.envoyer(octets).map_err(|e| e.to_string()))
    }

    /// Impulsion d'ouverture du tiroir (`ESC p`) si le tiroir est branché.
    pub(crate) fn impulsion_tiroir(&self) -> Result<Result<(), String>, ErreurNoyau> {
        let mut a = verrou(&self.appareil)?;
        if !a.config.tiroir.actif {
            return Ok(Err("tiroir non branché (configuration)".to_owned()));
        }
        let c = commande_tiroir(a.config.tiroir.broche, a.config.tiroir.impulsion_ms);
        Ok(a.transport.envoyer(&c).map_err(|e| e.to_string()))
    }
}

/// Pilote du tiroir par l'imprimante ESC/POS (point d'extension [`CommandeTiroir`], INA § 10.4) :
/// appelé par le noyau après la validation du JET `TIROIR_SANS_VENTE`.
pub(crate) struct PiloteTiroirEscpos(pub(crate) Arc<PeripheriquesPoste>);

impl CommandeTiroir for PiloteTiroirEscpos {
    fn ouvrir(&self, _permis: &PermisTiroir) -> Result<(), String> {
        match self.0.impulsion_tiroir() {
            Ok(r) => r,
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Documents déjà remis d'une chaîne (original, duplicata ou envoi réussi, INA § 8.1).
#[derive(Clone, Debug, Default)]
pub(crate) struct RegistreImpressions {
    remis: BTreeSet<String>,
}

impl RegistreImpressions {
    /// Prend en compte un enregistrement `IMPRESSION` validé.
    pub(crate) fn observer(&mut self, enr: &EnregistrementScelle) -> Result<(), ErreurNoyau> {
        let i = ImpressionCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
        if i.nature.est_remise() {
            self.remis
                .insert(cle_document(&i.type_document, &i.document.numero));
        }
        Ok(())
    }

    /// Marque un document remis (JET `DUPLICATA` antérieur aux enregistrements `IMPRESSION`).
    pub(crate) fn marquer_remis(&mut self, numero: &str) {
        self.remis.insert(numero.to_owned());
    }

    /// Le document a-t-il déjà été remis ?
    pub(crate) fn est_remis(&self, numero: &str) -> bool {
        self.remis.contains(numero)
    }
}

/// Clé d'un document dans les registres d'une chaîne (remises, duplicatas) : le numéro pour un
/// ticket, `<TYPE>:<numéro>` pour un autre type (les compteurs `num_doc` sont propres à chaque
/// type : le ticket n° 3 et la clôture n° 3 ont le même numéro).
pub(crate) fn cle_document(type_document: &str, numero: &str) -> String {
    if type_document == "TICKET" {
        numero.to_owned()
    } else {
        format!("{type_document}:{numero}")
    }
}

/// Clé du document cité par un JET `DUPLICATA` (détails `type_document`, `TICKET` par défaut,
/// et `document_ref`).
pub(crate) fn cle_document_ref(details: &BTreeMap<String, ValeurCanonique>) -> Option<String> {
    let numero = numero_document_ref(details)?;
    let type_document = match details.get("type_document") {
        Some(ValeurCanonique::Chaine(t)) => t.as_str(),
        _ => "TICKET",
    };
    Some(cle_document(type_document, &numero))
}

/// Numéro du document cité par le détail `document_ref` d'un JET `DUPLICATA` : objet
/// `{source_id, seq, numero, hash}`, ou chaîne (chaînes écrites avant l'enregistrement
/// `IMPRESSION`).
pub(crate) fn numero_document_ref(details: &BTreeMap<String, ValeurCanonique>) -> Option<String> {
    match details.get("document_ref")? {
        ValeurCanonique::Chaine(n) => Some(n.clone()),
        ValeurCanonique::Objet(o) => match o.get("numero")? {
            ValeurCanonique::Chaine(n) => Some(n.clone()),
            _ => None,
        },
        _ => None,
    }
}
