// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rapports du poste (CL § 10) : **rapport X** (non fiscal, sans remise à zéro, consultation
//! tracée par le JET `RAPPORT_X`), liste et **impression des clôtures** Z / M / A rendues depuis
//! leur canon scellé (gabarit versionné, mentions de conformité), et traçabilité des pannes de
//! périphériques (JET `PERIPHERIQUE_ERREUR`, sans bloquer la vente : TECH-JET-01, INA § 10.4).
//!
//! - X : intervalle ouvert `[seq(dernier Z) + 1, tête]` agrégé par le **même moteur** que le Z
//!   (`tilo_fiscal::cloture::agreger`, contre-preuve INV-CLO-16) ; JET `RAPPORT_X {seq_fin_couvert,
//!   ca_ttc, sha512_contenu}` à chaque affichage ou impression (INA § 6.4, CL § 10.3) ; aucun
//!   enregistrement fiscal, jamais de duplicata.
//! - Clôtures : première remise = `IMPRESSION {ORIGINAL}` (`type_document = CLOTURE`) ; ensuite
//!   duplicata (`IMPRESSION {DUPLICATA}` + JET `DUPLICATA` scellés **avant** le rendu, motif
//!   obligatoire, responsable dès le 2ᵉ : D-INA-06, LEG-TICKET-04) ; échec d'envoi tracé
//!   (`IMPRESSION {ECHEC_IMPRESSION}` + JET `ECHEC_IMPRESSION`).

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureCanonV1, ClotureScellee, MOTEUR_V, Niveau, agreger};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::impression::{NatureImpression, identifiant_impression};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::{Seq, TypeEnr};
use tilo_fiscal::ticket::TicketCanonV1;
use tilo_peripheriques::rendu::ContexteRendu;
use tilo_peripheriques::rendu::cloture::{DonneesRapportX, rendre_cloture, rendre_rapport_x};
use tilo_scellement::moteur::ModeCloture;
use tilo_store_local::FiltreConsultation;

use super::impression::{
    DocRemis, Travail, nettoyer, peripherique, rang_duplicata, sceller_duplicata,
};
use super::{Coeur, PosteNoyau};
use crate::chaine::Chaine;
use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{
    AutorisationDto, MontantsDto, VueCloture, VueEspecesX, VueImpression, VueMoyenX, VueNatureX,
    VueRapportX, VueTva,
};
use crate::operations::{self as op, Ctx, entier};
use crate::peripheriques::Reglages;
use crate::services::{Operateur, RoleOperateur};
use crate::vues::{marquages, mode_poste, vue_cloture};

/// Type d'une clôture remise (`IMPRESSION.type_document`).
const TYPE_CLOTURE: &str = "CLOTURE";

/// Rang de duplicata à partir duquel l'accord d'un responsable est exigé (D-INA-06 : dès le 2ᵉ
/// duplicata d'un même document par une même source).
pub(crate) const RANG_DUPLICATA_RESPONSABLE: u32 = 2;

/// Clôtures listées par défaut et au plus.
const LIMITE_CLOTURES: (u32, u32) = (20, 200);

/// Rapport X calculé et rendu, avant journalisation.
struct RapportCalcule {
    vue: VueRapportX,
    octets: Vec<u8>,
}

/// Calcule, rend et trace (JET `RAPPORT_X`) le rapport X de la chaîne.
fn rapport_x_chaine<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    r: &Reglages,
) -> Result<RapportCalcule, ErreurNoyau> {
    let dernier_z = c.moteur.derniere(Niveau::J).cloned();
    let debut = dernier_z
        .as_ref()
        .map_or(1, |z| z.reference.seq.get().saturating_add(1));
    let tete = c.tete()?.seq;
    let enrs: Vec<EnregistrementScelle> = if debut > tete {
        Vec::new()
    } else {
        c.store
            .lire_chaine(
                &c.source,
                Seq::depuis_lecture(debut).map_err(donnee)?,
                usize::MAX,
            )
            .map_err(ErreurNoyau::depuis_store)?
    };
    let tickets = enrs
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::TICKET)
        .map(|e| TicketCanonV1::depuis_enregistrement(e).map_err(donnee))
        .collect::<Result<Vec<_>, _>>()?;
    // Moteur unique des totaux, celui du Z (INV-CLO-16).
    let agregats = agreger(MOTEUR_V, &tickets).map_err(donnee)?;
    // Attendu recalculé à l'instant (fond + encaissé net + mouvements, CL § 3.4) : le cumul de
    // la session en cours ne le tient pas à jour entre deux opérations.
    let especes = c
        .moteur
        .session_ouverte()
        .map(|s| s.especes.recalculer())
        .transpose()
        .map_err(donnee)?;
    let nb = u64::try_from(enrs.len()).unwrap_or(u64::MAX);
    let seq_debut = enrs.first().map(|e| e.en_tete.seq.get());
    let donnees = DonneesRapportX {
        mode: M::MODE,
        etablissement: &x.cfg.etablissement,
        poste: &c.source,
        libelle_poste: &x.cfg.libelle_poste,
        horodatage: x.inst.horodatage,
        tz_min: x.inst.tz_min,
        date_metier: x.inst.date_metier,
        operateur: x.operateur.map(|o| o.nom_affiche.as_str()),
        seq_debut,
        seq_fin_couvert: tete,
        nb_enregistrements: nb,
        agregats: &agregats,
        especes: especes.as_ref(),
        dernier_z: dernier_z
            .as_ref()
            .map(|z| (z.cloture.numero_niveau, z.reference.hash.en_hex())),
        version_logicielle: &x.cfg.version,
    };
    let doc = rendre_rapport_x(&donnees, &r.gabarit_cloture).map_err(peripherique)?;
    let contenu = sha512(doc.en_texte().as_bytes()).en_hex();
    let octets = doc.en_escpos(r.page).map_err(peripherique)?;
    let jet = op::jet(
        c,
        x,
        CodeJet::RapportX,
        vec![
            ("seq_fin_couvert", entier(tete)),
            ("ca_ttc", ValeurCanonique::Entier(agregats.ca.ttc)),
            ("sha512_contenu", ValeurCanonique::chaine(&contenu)),
        ],
    )?;
    let vue = VueRapportX {
        mode: mode_poste(M::MODE),
        marquages: marquages(M::MODE),
        horodatage: x.inst.horodatage.en_rfc3339(),
        date_metier: x.inst.date_metier.en_texte(),
        seq_debut,
        seq_fin_couvert: tete,
        nb_enregistrements: nb,
        ca: MontantsDto {
            ht: agregats.ca.ht,
            tva: agregats.ca.tva,
            ttc: agregats.ca.ttc,
        },
        tva: agregats
            .tva
            .iter()
            .map(|(bp, t)| VueTva {
                taux_bp: *bp,
                montants: MontantsDto {
                    ht: t.base_ht,
                    tva: t.tva,
                    ttc: t.ttc,
                },
            })
            .collect(),
        natures: agregats
            .natures
            .iter()
            .map(|(n, t)| VueNatureX {
                nature: n.code().to_owned(),
                nb: t.nb,
                ttc: t.montants.ttc,
            })
            .collect(),
        moyens: agregats
            .reglements
            .iter()
            .map(|(m, t)| VueMoyenX {
                moyen: m.clone(),
                nb: t.nb,
                encaisse: t.encaisse,
                rendu: t.rendu,
                net: t.net,
            })
            .collect(),
        remises_lignes: agregats.remises.lignes,
        remises_ticket: agregats.remises.globales_ttc,
        tickets_hors_ligne: agregats.compteurs.tickets_hors_ligne,
        especes: especes.map(|e| VueEspecesX {
            fond: e.fond_ouverture,
            encaisse_net: e.encaisse_net,
            apports: e.apports,
            prelevements: e.prelevements,
            depenses: e.depenses,
            attendu: e.attendu,
        }),
        sha512_contenu: contenu,
        jet_seq: jet.en_tete.seq.get(),
        imprime: false,
        erreur_impression: None,
        apercu: doc.lignes_texte(),
    };
    Ok(RapportCalcule { vue, octets })
}

/// Clôture scellée de la chaîne à la position `seq`.
fn lire_cloture<M: ModeCloture>(
    c: &Chaine<M>,
    seq: u64,
) -> Result<(EnregistrementScelle, ClotureCanonV1), ErreurNoyau> {
    let s = Seq::depuis_lecture(seq).map_err(donnee)?;
    let enr = c
        .store
        .lire_chaine(&c.source, s, 1)
        .map_err(ErreurNoyau::depuis_store)?
        .into_iter()
        .next()
        .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(format!("clôture au seq {seq}")))?;
    let cl = ClotureScellee::depuis_enregistrement(&enr).map_err(donnee)?;
    Ok((enr, cl.cloture))
}

/// Clôtures scellées de la chaîne, de la plus récente à la plus ancienne.
fn lister_clotures<M: ModeCloture>(
    c: &Chaine<M>,
    limite: usize,
) -> Result<Vec<VueCloture>, ErreurNoyau> {
    let enrs = c
        .store
        .consulter(
            &c.source,
            &FiltreConsultation {
                type_enr: TypeEnr::CLOTURE,
                date_du: None,
                date_au: None,
                avant_seq: None,
                limite,
            },
        )
        .map_err(ErreurNoyau::depuis_store)?;
    enrs.iter()
        .map(|e| {
            let cl = ClotureScellee::depuis_enregistrement(e).map_err(donnee)?;
            let mut v = vue_cloture(&cl);
            let numero = DocRemis::depuis(e, TYPE_CLOTURE).cle;
            v.remise = c.impressions.est_remis(&numero);
            Ok(v)
        })
        .collect()
}

/// Rendu d'une clôture (octets ESC/POS et aperçu).
fn rendre_doc_cloture(
    canon: &ClotureCanonV1,
    doc: &DocRemis,
    r: &Reglages,
    ctx: &ContexteRendu,
) -> Result<(Vec<u8>, Vec<String>), ErreurNoyau> {
    let d = rendre_cloture(canon, &doc.reference, &r.gabarit_cloture, ctx).map_err(peripherique)?;
    Ok((d.en_escpos(r.page).map_err(peripherique)?, d.lignes_texte()))
}

impl Coeur {
    /// Accord d'un responsable pour un duplicata de rang `rang` (D-INA-06 : dès le 2ᵉ) : rend le
    /// responsable à citer, `None` s'il n'est pas exigé ou si l'opérateur est lui-même
    /// responsable (le canon exige un responsable distinct de l'opérateur).
    pub(super) fn autoriser_duplicata(
        &self,
        operateur: &Operateur,
        rang: u32,
        autorisation: Option<AutorisationDto>,
    ) -> Result<Option<Operateur>, ErreurNoyau> {
        if rang < RANG_DUPLICATA_RESPONSABLE {
            return Ok(None);
        }
        let Some(a) = autorisation else {
            if operateur.role == RoleOperateur::Responsable {
                return Ok(None);
            }
            return Err(ErreurNoyau::Habilitation(format!(
                "duplicata n° {rang} : l'accord d'un responsable est exigé dès le 2e duplicata \
                 d'un même document (D-INA-06)"
            )));
        };
        let r = self
            .services
            .authentificateur
            .verifier(&a.responsable_id, &a.pin)
            .ok_or(ErreurNoyau::AuthentificationRefusee)?;
        if r.role != RoleOperateur::Responsable {
            return Err(ErreurNoyau::Habilitation(
                "le duplicata exige l'accord d'un responsable".to_owned(),
            ));
        }
        Ok((r.id != operateur.id).then_some(r))
    }

    /// JET `PERIPHERIQUE_ERREUR` (gravité ALERTE, non bloquant) dans la chaîne du mode donné ;
    /// un échec d'écriture est seulement journalisé (`tracing`) : la vente n'est jamais bloquée.
    pub(crate) fn journaliser_peripherique(&mut self, mode: Mode, code: &str, erreur: &str) {
        let inst = match self.maintenant() {
            Ok(i) => i,
            Err(e) => {
                tracing::warn!(erreur = %e, "horloge : PERIPHERIQUE_ERREUR non journalisé");
                return;
            }
        };
        let details = vec![
            ("peripherique", ValeurCanonique::chaine(code)),
            ("erreur", ValeurCanonique::chaine(&nettoyer(erreur))),
            ("bloquant", ValeurCanonique::Booleen(false)),
        ];
        let x = Ctx {
            cfg: &self.cfg,
            inst,
            operateur: self.operateur.as_ref(),
            hors_ligne: !self.sync.en_ligne,
        };
        let ecrit = match mode {
            Mode::Reel => op::jet(&mut self.reel, &x, CodeJet::PeripheriqueErreur, details),
            Mode::Formation => op::jet(
                &mut self.formation,
                &x,
                CodeJet::PeripheriqueErreur,
                details,
            ),
        };
        if let Err(e) = ecrit {
            tracing::warn!(erreur = %e, "PERIPHERIQUE_ERREUR non journalisé");
        }
    }
}

impl PosteNoyau {
    /// Rapport X du mode courant (non fiscal, sans remise à zéro) : JET `RAPPORT_X` puis, si
    /// demandé, impression ; un échec de l'imprimante est tracé (`PERIPHERIQUE_ERREUR`) et
    /// signalé dans la vue, sans erreur.
    // F-SES-05 : Rapport X.
    pub fn rapport_x(&self, imprimer: bool) -> Result<VueRapportX, ErreurNoyau> {
        let _file = self
            .peripheriques
            .travaux
            .lock()
            .map_err(|_| ErreurNoyau::Verrou)?;
        let r = self.peripheriques.reglages()?;
        let (mut calcule, mode) = {
            let mut g = self.verrou()?;
            let operateur = g.exiger_operateur()?.clone();
            let inst = g.maintenant()?;
            let coeur = &mut *g;
            let mode = coeur.mode;
            let x = Ctx {
                cfg: &coeur.cfg,
                inst,
                operateur: Some(&operateur),
                hors_ligne: !coeur.sync.en_ligne,
            };
            let calcule = match mode {
                Mode::Reel => rapport_x_chaine(&mut coeur.reel, &x, &r)?,
                Mode::Formation => rapport_x_chaine(&mut coeur.formation, &x, &r)?,
            };
            (calcule, mode)
        };
        if imprimer {
            match self.peripheriques.envoyer(&calcule.octets)? {
                Ok(()) => calcule.vue.imprime = true,
                Err(e) => {
                    self.verrou()?.journaliser_peripherique(mode, &r.code, &e);
                    calcule.vue.erreur_impression = Some(e);
                }
            }
        }
        Ok(calcule.vue)
    }

    /// Clôtures scellées du mode courant (20 par défaut, 200 au plus), de la plus récente à la
    /// plus ancienne, avec leur état de remise.
    pub fn clotures(&self, limite: Option<u32>) -> Result<Vec<VueCloture>, ErreurNoyau> {
        let n = usize::try_from(
            limite
                .unwrap_or(LIMITE_CLOTURES.0)
                .clamp(1, LIMITE_CLOTURES.1),
        )
        .unwrap_or(20);
        let g = self.verrou()?;
        g.exiger_operateur()?;
        match g.mode {
            Mode::Reel => lister_clotures(&g.reel, n),
            Mode::Formation => lister_clotures(&g.formation, n),
        }
    }

    /// Imprime une clôture scellée du mode courant, rendue depuis son canon : original à la
    /// première remise, sinon duplicata (motif obligatoire, responsable dès le 2ᵉ, D-INA-06).
    pub fn imprimer_cloture(
        &self,
        seq: u64,
        motif: Option<&str>,
        responsable: Option<AutorisationDto>,
    ) -> Result<VueImpression, ErreurNoyau> {
        let _file = self
            .peripheriques
            .travaux
            .lock()
            .map_err(|_| ErreurNoyau::Verrou)?;
        let r = self.peripheriques.reglages()?;
        let (travail, mention) = {
            let mut g = self.verrou()?;
            let operateur = g.exiger_operateur()?.clone();
            let inst = g.maintenant()?;
            let mode = g.mode;
            let (enr, canon) = match mode {
                Mode::Reel => lire_cloture(&g.reel, seq)?,
                Mode::Formation => lire_cloture(&g.formation, seq)?,
            };
            let doc = DocRemis::depuis(&enr, TYPE_CLOTURE);
            let (remis, rang) = match mode {
                Mode::Reel => (
                    g.reel.impressions.est_remis(&doc.cle),
                    rang_duplicata(&g.reel, &doc.cle),
                ),
                Mode::Formation => (
                    g.formation.impressions.est_remis(&doc.cle),
                    rang_duplicata(&g.formation, &doc.cle),
                ),
            };
            let mention = if remis {
                let motif = motif
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .ok_or_else(|| {
                        ErreurNoyau::Metier(
                            "clôture déjà remise : un duplicata exige un motif (LEG-TICKET-04)"
                                .to_owned(),
                        )
                    })?;
                let autorisant = g
                    .autoriser_duplicata(&operateur, rang, responsable)?
                    .map(|o| o.reference());
                let coeur = &mut *g;
                let x = Ctx {
                    cfg: &coeur.cfg,
                    inst,
                    operateur: Some(&operateur),
                    hors_ligne: !coeur.sync.en_ligne,
                };
                let (gab, code) = (&r.gabarit_cloture_ref, r.code.as_str());
                Some(match mode {
                    Mode::Reel => {
                        sceller_duplicata(&mut coeur.reel, &x, &doc, motif, gab, code, autorisant)?
                    }
                    Mode::Formation => sceller_duplicata(
                        &mut coeur.formation,
                        &x,
                        &doc,
                        motif,
                        gab,
                        code,
                        autorisant,
                    )?,
                })
            } else {
                None
            };
            let ctx = ContexteRendu {
                duplicata: mention.clone(),
            };
            let (octets, apercu) = rendre_doc_cloture(&canon, &doc, &r, &ctx)?;
            let travail = Travail {
                mode,
                doc,
                gabarit: r.gabarit_cloture_ref.clone(),
                operateur,
                octets,
                apercu,
            };
            (travail, mention)
        };
        let erreur = self.peripheriques.envoyer(&travail.octets)?.err();
        let document = travail.doc.reference.numero.clone();
        match mention {
            None => {
                let enr = self.consigner(&travail, &r.code, true, erreur.as_deref())?;
                let nature = if erreur.is_some() {
                    NatureImpression::EchecImpression
                } else {
                    NatureImpression::Original
                };
                Ok(VueImpression {
                    identifiant: identifiant_impression(
                        &enr.en_tete.source_id,
                        enr.en_tete.num_doc,
                    ),
                    document,
                    nature: nature.code().to_owned(),
                    rang: None,
                    imprime: erreur.is_none(),
                    erreur,
                    apercu: travail.apercu,
                })
            }
            Some(m) => {
                if let Some(e) = &erreur {
                    // Le duplicata reste compté ; l'échec est tracé (D-INA-07).
                    self.consigner(&travail, &r.code, false, Some(e))?;
                }
                Ok(VueImpression {
                    identifiant: m.identifiant_impression,
                    document,
                    nature: NatureImpression::Duplicata.code().to_owned(),
                    rang: Some(m.rang),
                    imprime: erreur.is_none(),
                    erreur,
                    apercu: travail.apercu,
                })
            }
        }
    }

    /// Duplicata d'un ticket avec l'accord éventuel d'un responsable (exigé dès le 2ᵉ duplicata
    /// d'un même ticket, D-INA-06).
    pub fn duplicata_autorise(
        &self,
        numero: &str,
        motif: &str,
        responsable: Option<AutorisationDto>,
    ) -> Result<crate::ipc::VueTicket, ErreurNoyau> {
        self.imprimer_duplicata(numero, motif, responsable)
    }
}

/// Clé de registre d'une clôture (tests).
#[cfg(test)]
fn cle_cloture(numero: &str) -> String {
    crate::peripheriques::cle_document(TYPE_CLOTURE, numero)
}

#[cfg(test)]
mod tests {
    use super::cle_cloture;

    #[test]
    fn cles_distinctes_ticket_et_cloture() {
        assert_eq!(cle_cloture("E01-P01-00000003"), "CLOTURE:E01-P01-00000003");
        assert_eq!(
            crate::peripheriques::cle_document("TICKET", "E01-P01-00000003"),
            "E01-P01-00000003"
        );
    }
}
