// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! JET `SYNC_OK` **agrégé** (INA § 6.3 règle 5, § 6.4.8 ; D-INA-09) : au plus un par heure et par
//! source, plus un à chaque Z, et **seulement** quand des lots ont été acquittés par le serveur.
//! Un cycle vide (rien à envoyer) n'écrit rien ; un cycle qui n'acquitte que le `SYNC_OK`
//! précédent non plus (sinon chaque `SYNC_OK` en appellerait un autre).

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::jet::CodeJet;
use tilo_store_local::FileEnvoi as _;
use tilo_sync::BilanSync;

use super::Coeur;
use crate::erreurs::ErreurNoyau;
use crate::operations::{self as op, Ctx, entier};
use crate::services::InstantPoste;

/// Période minimale entre deux `SYNC_OK` hors Z (D-INA-09 : une heure).
const PERIODE_SYNC_OK_MS: i64 = 3_600_000;

/// Acquittements cumulés depuis le dernier `SYNC_OK` écrit.
#[derive(Debug, Default)]
pub(crate) struct AgregatSyncOk {
    lots: u32,
    seq_de: Option<u64>,
    seq_a: Option<u64>,
    /// Instant (ms UNIX) du dernier `SYNC_OK` écrit depuis le démarrage.
    dernier_ecrit_ms: Option<i64>,
    /// `seq` du dernier `SYNC_OK` écrit (son propre acquittement n'est pas recompté).
    seq_dernier: Option<u64>,
}

impl AgregatSyncOk {
    /// Cumule un bilan de synchronisation réussie.
    fn cumuler(&mut self, b: &BilanSync) {
        let (Some(de), Some(a)) = (b.seq_de, b.seq_a) else {
            return;
        };
        if b.lots == 0 || (de == a && Some(de) == self.seq_dernier) {
            return;
        }
        self.lots = self.lots.saturating_add(b.lots);
        self.seq_de = Some(self.seq_de.map_or(de, |x| x.min(de)));
        self.seq_a = Some(self.seq_a.map_or(a, |x| x.max(a)));
    }

    fn en_attente(&self) -> bool {
        self.lots > 0
    }
}

impl Coeur {
    /// Prend en compte une synchronisation réussie et écrit le `SYNC_OK` agrégé s'il est dû
    /// (premier acquittement depuis le démarrage, ou une heure après le précédent).
    pub(crate) fn journaliser_sync_ok(&mut self, bilan: &BilanSync, inst: InstantPoste) {
        self.sync.sync_ok.cumuler(bilan);
        let du =
            self.sync.sync_ok.en_attente()
                && self.sync.sync_ok.dernier_ecrit_ms.is_none_or(|d| {
                    inst.horodatage.ms_unix().saturating_sub(d) >= PERIODE_SYNC_OK_MS
                });
        if du && let Err(e) = self.ecrire_sync_ok(inst) {
            tracing::warn!(erreur = %e, "JET SYNC_OK non écrit");
        }
    }

    /// Avant un Z de la chaîne réelle : écrit le `SYNC_OK` des acquittements en attente, quelle
    /// que soit l'heure du précédent (« plus un à chaque Z »).
    pub(crate) fn vider_sync_ok(&mut self, inst: InstantPoste) -> Result<(), ErreurNoyau> {
        if self.sync.sync_ok.en_attente() {
            self.ecrire_sync_ok(inst)?;
        }
        Ok(())
    }

    fn ecrire_sync_ok(&mut self, inst: InstantPoste) -> Result<(), ErreurNoyau> {
        let agg = &self.sync.sync_ok;
        let (Some(de), Some(a)) = (agg.seq_de, agg.seq_a) else {
            return Ok(());
        };
        let lots = agg.lots;
        let dernier_ack = self
            .reel
            .store
            .dernier_acquitte(&self.reel.source)
            .map_err(ErreurNoyau::depuis_store)?
            .map_or_else(
                || ValeurCanonique::chaine("AUCUN"),
                |(s, h)| {
                    ValeurCanonique::objet([
                        ("lot_seq", entier(s.get())),
                        ("hash", ValeurCanonique::chaine(&h.en_hex())),
                    ])
                },
            );
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: None,
            hors_ligne: !self.sync.en_ligne,
        };
        let enr = op::jet(
            &mut self.reel,
            &x,
            CodeJet::SyncOk,
            vec![
                ("lots", entier(u64::from(lots))),
                ("seq_de", entier(de)),
                ("seq_a", entier(a)),
                ("dernier_ack", dernier_ack),
            ],
        )?;
        self.sync.sync_ok = AgregatSyncOk {
            dernier_ecrit_ms: Some(inst.horodatage.ms_unix()),
            seq_dernier: Some(enr.en_tete.seq.get()),
            ..AgregatSyncOk::default()
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bilan(lots: u32, de: u64, a: u64) -> BilanSync {
        BilanSync {
            lots,
            seq_de: Some(de),
            seq_a: Some(a),
            renvois: 0,
            tentatives_reprises: 0,
        }
    }

    #[test]
    fn cycle_vide_et_auto_acquittement_ignores() {
        let mut a = AgregatSyncOk::default();
        a.cumuler(&BilanSync::default());
        assert!(!a.en_attente());
        a.seq_dernier = Some(12);
        a.cumuler(&bilan(1, 12, 12));
        assert!(
            !a.en_attente(),
            "le seul acquittement du SYNC_OK précédent est ignoré"
        );
        a.cumuler(&bilan(1, 12, 14));
        a.cumuler(&bilan(2, 15, 20));
        assert_eq!((a.lots, a.seq_de, a.seq_a), (3, Some(12), Some(20)));
    }
}
