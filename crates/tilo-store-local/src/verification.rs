// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vérification d'intégrité **par tranches** (F-FIS-06, LEG-INALT-06) : même contrôle que
//! [`StoreLocal::verifier_integrite`], découpé pour que la caisse ne soit jamais bloquée pendant
//! le recalcul des empreintes et des signatures.
//!
//! 1. [`StoreLocal::preparer_verification`] (base tenue) : contrôles structurels, genèses,
//!    trousseaux, et **tête figée** de chaque chaîne ;
//! 2. pour chaque tranche : [`StoreLocal::lire_tranche`] (base tenue, lecture seule), puis
//!    [`VerificationEnCours::verifier_tranche`] (**sans** la base : tout le calcul) ;
//! 3. [`StoreLocal::conclure_verification`] (base tenue) : cohérence des accusés.
//!
//! L'instantané est cohérent sans copie : les enregistrements jusqu'à la tête figée sont en
//! ajout seul, donc immuables ; chaque tranche reprend à l'état recalculé par la précédente et
//! la dernière doit aboutir exactement à la tête figée. Une ligne modifiée ou retirée pendant
//! la vérification rompt ce calcul et est signalée comme elle l'aurait été d'un seul tenant.

use tilo_fiscal::chaine::{
    ContexteVerification, EnregistrementScelle, EtatChaine, TeteAttendue, verifier_chaine,
};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::politique::RegistrePolitiques;
use tilo_fiscal::signature::{Verificateur, verificateurs_croises};
use tilo_fiscal::trousseau::Trousseau;

use crate::depot::{StoreLocal, lire_enregistrements};
use crate::erreurs::{Alteration, ErreurStoreLocal};

/// Enregistrements lus et vérifiés par tranche.
const TRANCHE: usize = 200;

struct SourceEnCours {
    source: SourceId,
    trousseau: Trousseau,
    /// État recalculé jusqu'à la dernière tranche vérifiée.
    etat: EtatChaine,
    /// Tête de la chaîne à la préparation.
    tete: Option<(Seq, Empreinte512)>,
    verifies: usize,
}

impl SourceEnCours {
    fn prochain(&self) -> u64 {
        self.etat
            .tete()
            .map_or(1, |(s, _)| s.get().saturating_add(1))
    }

    fn reste(&self) -> usize {
        let fin = self.tete.map_or(0, |(s, _)| s.get());
        usize::try_from(fin.saturating_add(1).saturating_sub(self.prochain())).unwrap_or(usize::MAX)
    }
}

/// Vérification en cours : ne retient pas la base entre deux tranches.
pub struct VerificationEnCours {
    sources: Vec<SourceEnCours>,
    politiques: RegistrePolitiques,
}

impl core::fmt::Debug for VerificationEnCours {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VerificationEnCours")
            .field("sources", &self.sources.len())
            .finish_non_exhaustive()
    }
}

/// Tranche d'enregistrements lue sous le verrou, à vérifier sans lui.
#[derive(Debug)]
pub struct Tranche {
    indice: usize,
    enregistrements: Vec<EnregistrementScelle>,
}

impl VerificationEnCours {
    /// Vérifie une tranche (chaînage, empreintes, double signature par deux implémentations) et
    /// avance l'état recalculé. Aucun accès à la base.
    pub fn verifier_tranche(&mut self, tranche: &Tranche) -> Result<(), ErreurStoreLocal> {
        let croises = verificateurs_croises();
        let verificateurs: Vec<&dyn Verificateur> =
            croises.iter().map(|v| v as &dyn Verificateur).collect();
        let Some(s) = self.sources.get_mut(tranche.indice) else {
            return Ok(());
        };
        let derniere = tranche.enregistrements.len() >= s.reste();
        let attendue = s
            .tete
            .filter(|_| derniere)
            .map(|(seq, hash)| TeteAttendue { seq, hash });
        let rapport = verifier_chaine(
            &s.etat,
            &tranche.enregistrements,
            &ContexteVerification {
                politiques: &self.politiques,
                trousseau: &s.trousseau,
                verificateurs: &verificateurs,
            },
            attendue.as_ref(),
        );
        // Une tranche incomplète avant la tête figée : enregistrements retirés entre-temps.
        if !rapport.est_valide() || tranche.enregistrements.is_empty() {
            return Err(ErreurStoreLocal::BaseAlteree(Alteration::Chaine {
                source_id: s.source.as_str().to_owned(),
                rapport: Box::new(rapport),
            }));
        }
        for e in &tranche.enregistrements {
            let politique = self
                .politiques
                .obtenir(&e.en_tete.politique_id)
                .ok_or_else(|| {
                    ErreurStoreLocal::PolitiqueInconnue(e.en_tete.politique_id.as_str().to_owned())
                })?;
            s.etat.avancer(e, politique)?;
        }
        s.verifies = s.verifies.saturating_add(tranche.enregistrements.len());
        Ok(())
    }
}

impl StoreLocal {
    /// Contrôles structurels de la base, genèses recalculées et têtes figées.
    pub fn preparer_verification(&self) -> Result<VerificationEnCours, ErreurStoreLocal> {
        self.controler_base()?;
        let mut sources = Vec::new();
        for source in self.sources()? {
            let (etat, trousseau) = self.depart_verification(&source)?;
            sources.push(SourceEnCours {
                tete: self.etat_chaine(&source)?.tete(),
                source,
                trousseau,
                etat,
                verifies: 0,
            });
        }
        Ok(VerificationEnCours {
            sources,
            politiques: self.politiques().clone(),
        })
    }

    /// Tranche suivante, `None` quand toutes les chaînes ont atteint leur tête figée.
    pub fn lire_tranche(
        &self,
        v: &VerificationEnCours,
    ) -> Result<Option<Tranche>, ErreurStoreLocal> {
        let Some((indice, s)) = v.sources.iter().enumerate().find(|(_, s)| s.reste() > 0) else {
            return Ok(None);
        };
        Ok(Some(Tranche {
            indice,
            enregistrements: lire_enregistrements(
                &self.conn,
                &s.source,
                s.prochain(),
                s.reste().min(TRANCHE),
            )?,
        }))
    }

    /// Termine une vérification dont toutes les tranches sont vérifiées : accusés cohérents avec
    /// les enregistrements. Rend le nombre d'enregistrements vérifiés.
    pub fn conclure_verification(&self, v: &VerificationEnCours) -> Result<u64, ErreurStoreLocal> {
        if let Some(s) = v.sources.iter().find(|s| s.reste() > 0) {
            return Err(crate::erreurs::donnee(format!(
                "vérification de {} inachevée",
                s.source
            )));
        }
        self.controler_accuses()?;
        Ok(v.sources.iter().map(|s| s.verifies as u64).sum())
    }
}
