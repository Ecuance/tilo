// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Impression des justificatifs depuis le canon scellé et tiroir après encaissement
//! (MS § 3.4.5, INA § 8, § 9.1 ; D-MET-14 ; LEG-TICKET-04, TECH-TICKET-01) :
//!
//! - **original** (`IMPRIMER`, ou automatique si `imprimer_apres_vente`) : rendu, envoi, puis
//!   enregistrement `IMPRESSION {ORIGINAL}` (transaction suivante, INA § 9.1) ; refusé si le
//!   document a déjà été remis (un duplicata s'impose) ;
//! - **duplicata** : `IMPRESSION {DUPLICATA, rang, motif}` puis JET `DUPLICATA` (miroir qui
//!   référence l'enregistrement `IMPRESSION`) dans **une** transaction, **puis** rendu et envoi ;
//! - **échec** de l'envoi : `IMPRESSION {ECHEC_IMPRESSION}` + JET miroir `ECHEC_IMPRESSION` ; le
//!   duplicata reste compté, une nouvelle tentative prend le rang suivant (D-INA-07) ;
//! - **tiroir** : impulsion après la validation d'un ticket réel réglé en espèces ou d'un
//!   mouvement d'espèces (jamais en formation, D-12), si les périphériques sont branchés.
//!
//! Ordre des verrous : file des travaux → cœur ; file des travaux → appareil ; jamais appareil
//! → cœur (voir `crate::peripheriques`).

use std::sync::Arc;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, RefEnregistrement};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::impression::{
    CanalImpression, GabaritRef, ImpressionCanonV1, NatureImpression, identifiant_impression,
};
use tilo_fiscal::jet::{CodeJet, RefOperateur, RoleRef};
use tilo_fiscal::session::MOYEN_ESPECES;
use tilo_fiscal::ticket::RefDocument;
use tilo_peripheriques::rendu::{ContexteRendu, MentionDuplicata, rendre_ticket};
use tilo_peripheriques::transport::CaptureSimulee;
use tilo_scellement::moteur::ModeCloture;

use super::PosteNoyau;
use crate::chaine::{Chaine, EntreeTicket, Lot};
use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{AutorisationDto, ModePoste, VueImpression, VueTicket};
use crate::operations::{Ctx, entier};
use crate::peripheriques::{Peripheriques, PiloteTiroirEscpos, Reglages, cle_document};
use crate::services::Operateur;
use crate::vues::vue_ticket;

/// Type d'un ticket remis (`IMPRESSION.type_document`).
pub(crate) const TYPE_DOCUMENT: &str = "TICKET";

/// Longueur maximale d'un texte recopié (erreur, motif libre).
const LONGUEUR_TEXTE: usize = 200;

/// Texte recopié : sans caractère de contrôle, espaces réduits, borné (MS § 4.1).
pub(crate) fn nettoyer(texte: &str) -> String {
    let sans_controle: String = texte
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let t: String = sans_controle
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(LONGUEUR_TEXTE)
        .collect();
    if t.is_empty() {
        "erreur inconnue".to_owned()
    } else {
        t
    }
}

/// Motif d'un duplicata : code de la liste fermée (`[A-Z0-9_]`, 1 à 32), sinon `AUTRE` + texte
/// (INA § 8.2 règle 4).
fn motif_duplicata(motif: &str) -> Result<(String, Option<String>), ErreurNoyau> {
    let m = motif.trim();
    if m.is_empty() {
        return Err(ErreurNoyau::Metier(
            "motif obligatoire pour un duplicata (LEG-TICKET-04)".to_owned(),
        ));
    }
    let code = (1..=32).contains(&m.len())
        && m.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    Ok(if code {
        (m.to_owned(), None)
    } else {
        ("AUTRE".to_owned(), Some(nettoyer(m)))
    })
}

fn objet_document(r: &RefDocument) -> ValeurCanonique {
    ValeurCanonique::objet([
        ("source_id", ValeurCanonique::chaine(r.source_id.as_str())),
        ("seq", entier(r.seq.get())),
        ("numero", ValeurCanonique::chaine(&r.numero)),
        ("hash", ValeurCanonique::chaine(&r.hash.en_hex())),
    ])
}

fn objet_impression(imp: &EnregistrementScelle) -> ValeurCanonique {
    ValeurCanonique::objet([
        (
            "source_id",
            ValeurCanonique::chaine(imp.en_tete.source_id.as_str()),
        ),
        ("seq", entier(imp.en_tete.seq.get())),
        (
            "numero",
            ValeurCanonique::chaine(&identifiant_impression(
                &imp.en_tete.source_id,
                imp.en_tete.num_doc,
            )),
        ),
        ("hash", ValeurCanonique::chaine(&imp.hash.en_hex())),
    ])
}

pub(crate) fn peripherique(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Peripherique(e.to_string())
}

/// Remise à sceller.
struct Remise {
    nature: NatureImpression,
    rang: Option<u32>,
    motif_code: Option<String>,
    motif: Option<String>,
    erreur: Option<String>,
    /// Responsable ayant autorisé (duplicata à partir du 2ᵉ, D-INA-06).
    responsable: Option<RefOperateur>,
}

impl Remise {
    fn simple(nature: NatureImpression, erreur: Option<String>) -> Self {
        Remise {
            nature,
            rang: None,
            motif_code: None,
            motif: None,
            erreur,
            responsable: None,
        }
    }
}

/// Document remis (ticket ou clôture) : référence cryptographique, type et clé des registres de
/// la chaîne (les compteurs `num_doc` sont propres à chaque type).
#[derive(Clone, Debug)]
pub(crate) struct DocRemis {
    pub(crate) reference: RefDocument,
    pub(crate) enr: RefEnregistrement,
    pub(crate) type_document: &'static str,
    pub(crate) cle: String,
}

impl DocRemis {
    pub(crate) fn depuis(enr: &EnregistrementScelle, type_document: &'static str) -> Self {
        let reference = RefDocument::depuis_enregistrement(enr);
        let cle = cle_document(type_document, &reference.numero);
        DocRemis {
            reference,
            enr: enr.reference(),
            type_document,
            cle,
        }
    }
}

/// Scelle un enregistrement `IMPRESSION` dans le lot (gabarit cité, D-MET-14).
fn sceller_impression<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    doc: &DocRemis,
    gabarit: &GabaritRef,
    peripherique: &str,
    remise: Remise,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let op = x.operateur.ok_or(ErreurNoyau::NonConnecte)?;
    let canon = ImpressionCanonV1 {
        mode: M::MODE,
        etablissement: x.cfg.etablissement.clone(),
        poste: lot.source.clone(),
        libelle_poste: x.cfg.libelle_poste.clone(),
        operateur: op.reference(),
        responsable: remise.responsable,
        horodatage: x.inst.horodatage,
        tz_min: x.inst.tz_min,
        date_metier: x.inst.date_metier,
        document: doc.reference.clone(),
        type_document: doc.type_document.to_owned(),
        nature: remise.nature,
        rang_duplicata: remise.rang,
        canal: CanalImpression::Imprimante,
        peripherique: Some(peripherique.to_owned()),
        motif_code: remise.motif_code,
        motif: remise.motif,
        erreur: remise.erreur,
        gabarit: gabarit.clone(),
        version_logicielle: x.cfg.version.clone(),
    };
    lot.ajouter(&x.meta(), |_, etat, p, s| {
        canon.sceller(etat, p, s).map_err(donnee)
    })
}

/// Miroir JET `DUPLICATA` de l'enregistrement `IMPRESSION` (INA § 6.4.5, D-INA-02), avec le
/// responsable qui l'a autorisé (D-INA-06).
fn miroir_duplicata<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    imp: &EnregistrementScelle,
    doc: &DocRemis,
    rang: u32,
    motif: &str,
    responsable: Option<RefOperateur>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let session = lot.moteur()?.session_ouverte().map(|s| s.reference.clone());
    let mut ev = lot
        .evenement(
            CodeJet::Duplicata,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            session,
        )
        .avec_ref(imp.reference(), RoleRef::MiroirDe)
        .avec_ref(doc.enr.clone(), RoleRef::Document)
        .avec_detail("impression_ref", objet_impression(imp))
        .avec_detail("document_ref", objet_document(&doc.reference))
        .avec_detail("type_document", ValeurCanonique::chaine(doc.type_document))
        .avec_detail("rang", entier(u64::from(rang)))
        .avec_detail("motif", ValeurCanonique::chaine(motif))
        .avec_detail(
            "canal",
            ValeurCanonique::chaine(CanalImpression::Imprimante.code()),
        );
    ev.responsable = responsable;
    lot.ecrire_jet(&ev, &x.meta())
}

/// Miroir JET `ECHEC_IMPRESSION` (gravité ALERTE, INA § 6.4.5).
fn miroir_echec<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    imp: &EnregistrementScelle,
    doc: &DocRemis,
    erreur: &str,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let session = lot.moteur()?.session_ouverte().map(|s| s.reference.clone());
    let ev = lot
        .evenement(
            CodeJet::EchecImpression,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            session,
        )
        .avec_ref(imp.reference(), RoleRef::MiroirDe)
        .avec_ref(doc.enr.clone(), RoleRef::Document)
        .avec_detail("document_ref", objet_document(&doc.reference))
        .avec_detail(
            "nature",
            ValeurCanonique::chaine(NatureImpression::EchecImpression.code()),
        )
        .avec_detail(
            "canal",
            ValeurCanonique::chaine(CanalImpression::Imprimante.code()),
        )
        .avec_detail("erreur", ValeurCanonique::chaine(erreur));
    lot.ecrire_jet(&ev, &x.meta())
}

fn ticket<M: ModeCloture>(c: &Chaine<M>, numero: &str) -> Result<EntreeTicket, ErreurNoyau> {
    c.tickets
        .get(numero)
        .cloned()
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(numero.to_owned()))
}

/// Rendu depuis le canon scellé : octets ESC/POS et aperçu texte.
fn rendre(
    entree: &EntreeTicket,
    r: &Reglages,
    ctx: &ContexteRendu,
) -> Result<(Vec<u8>, Vec<String>), ErreurNoyau> {
    let doc = rendre_ticket(
        &entree.canon,
        &RefDocument::depuis_enregistrement(&entree.enr),
        &r.gabarit,
        ctx,
    )
    .map_err(peripherique)?;
    let octets = doc.en_escpos(r.page).map_err(peripherique)?;
    Ok((octets, doc.lignes_texte()))
}

/// Duplicata à sceller : `IMPRESSION {DUPLICATA}` + JET `DUPLICATA` en un lot ; rend la mention
/// de duplicata à imprimer (INA § 8.2 règles 2 et 3).
pub(crate) fn sceller_duplicata<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    doc: &DocRemis,
    motif: &str,
    gabarit: &GabaritRef,
    peripherique: &str,
    responsable: Option<RefOperateur>,
) -> Result<MentionDuplicata, ErreurNoyau> {
    let op = x.operateur.ok_or(ErreurNoyau::NonConnecte)?;
    let (motif_code, motif_texte) = motif_duplicata(motif)?;
    // Rang contigu par (document, source émettrice), sous le verrou de la source (INA § 8.2 r. 3).
    let rang = rang_duplicata(c, &doc.cle);
    let motif_jet = nettoyer(motif);
    let imp = c.lot(|lot| {
        let imp = sceller_impression(
            lot,
            x,
            doc,
            gabarit,
            peripherique,
            Remise {
                nature: NatureImpression::Duplicata,
                rang: Some(rang),
                motif_code: Some(motif_code),
                motif: motif_texte,
                erreur: None,
                responsable: responsable.clone(),
            },
        )?;
        miroir_duplicata(lot, x, &imp, doc, rang, &motif_jet, responsable)?;
        Ok(imp)
    })?;
    Ok(MentionDuplicata {
        rang,
        horodatage: x.inst.horodatage,
        tz_min: x.inst.tz_min,
        operateur: op.nom_affiche.clone(),
        poste: c.source.as_str().to_owned(),
        identifiant_impression: identifiant_impression(&imp.en_tete.source_id, imp.en_tete.num_doc),
    })
}

/// Rang du prochain duplicata d'un document de la chaîne.
pub(crate) fn rang_duplicata<M: ModeCloture>(c: &Chaine<M>, cle: &str) -> u32 {
    c.duplicatas
        .get(cle)
        .copied()
        .unwrap_or(0)
        .saturating_add(1)
}

/// Duplicata d'un ticket : scellement puis rendu marqué.
fn dupliquer<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    motif: &str,
    r: &Reglages,
    responsable: Option<RefOperateur>,
) -> Result<(VueTicket, DocRemis, Vec<u8>, Vec<String>), ErreurNoyau> {
    let entree = ticket(c, numero)?;
    let doc = DocRemis::depuis(&entree.enr, TYPE_DOCUMENT);
    let mention = sceller_duplicata(c, x, &doc, motif, &r.gabarit_ref, &r.code, responsable)?;
    let rang = mention.rang;
    let ctx = ContexteRendu {
        duplicata: Some(mention),
    };
    let (octets, apercu) = rendre(&entree, r, &ctx)?;
    let vue = vue_ticket(&entree.enr, &entree.canon, &[format!("DUPLICATA {rang}")]);
    Ok((vue, doc, octets, apercu))
}

/// Issue d'un envoi : `IMPRESSION {ORIGINAL}`, ou `IMPRESSION {ECHEC_IMPRESSION}` + miroir.
pub(crate) fn consigner_remise<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    doc: &DocRemis,
    gabarit: &GabaritRef,
    peripherique: &str,
    original: bool,
    erreur: Option<&str>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    c.lot(|lot| match erreur {
        None if original => sceller_impression(
            lot,
            x,
            doc,
            gabarit,
            peripherique,
            Remise::simple(NatureImpression::Original, None),
        ),
        None => Err(donnee("issue d'impression sans enregistrement à sceller")),
        Some(e) => {
            let e = nettoyer(e);
            let imp = sceller_impression(
                lot,
                x,
                doc,
                gabarit,
                peripherique,
                Remise::simple(NatureImpression::EchecImpression, Some(e.clone())),
            )?;
            miroir_echec(lot, x, &imp, doc, &e)?;
            Ok(imp)
        }
    })
}

/// Travail d'impression préparé sous le verrou du cœur, envoyé hors de ce verrou.
pub(crate) struct Travail {
    pub(crate) mode: Mode,
    pub(crate) doc: DocRemis,
    pub(crate) gabarit: GabaritRef,
    pub(crate) operateur: Operateur,
    pub(crate) octets: Vec<u8>,
    pub(crate) apercu: Vec<String>,
}

impl PosteNoyau {
    /// Branche les périphériques du poste (remplace les précédents) : imprimante, et pilote du
    /// tiroir ([`crate::noyau::CommandeTiroir`]) s'il est actif. Sans cet appel, l'imprimante est
    /// **simulée** et le tiroir n'est pas piloté.
    pub fn brancher_peripheriques(&self, p: Peripheriques) -> Result<(), ErreurNoyau> {
        let tiroir = p.config().tiroir.actif;
        self.peripheriques.remplacer(p)?;
        if tiroir {
            self.brancher_tiroir(Arc::new(PiloteTiroirEscpos(self.peripheriques.clone())))?;
        }
        Ok(())
    }

    /// Capture du transport simulé (tests, développement), s'il est simulé.
    pub fn capture_impression(&self) -> Result<Option<CaptureSimulee>, ErreurNoyau> {
        self.peripheriques.capture()
    }

    /// Imprime l'**original** d'un ticket du mode courant (première remise) : rendu depuis le
    /// canon, envoi, puis `IMPRESSION {ORIGINAL}` ; en cas d'échec, `IMPRESSION
    /// {ECHEC_IMPRESSION}` + JET `ECHEC_IMPRESSION` (la vue l'indique). Refusé si le ticket a
    /// déjà été remis : demander un duplicata (motif obligatoire).
    pub fn imprimer(&self, numero: &str) -> Result<VueImpression, ErreurNoyau> {
        self.imprimer_original(None, numero)
    }

    fn imprimer_original(
        &self,
        mode: Option<Mode>,
        numero: &str,
    ) -> Result<VueImpression, ErreurNoyau> {
        let _file = self
            .peripheriques
            .travaux
            .lock()
            .map_err(|_| ErreurNoyau::Verrou)?;
        let r = self.peripheriques.reglages()?;
        let travail = {
            let g = self.verrou()?;
            let mode = mode.unwrap_or(g.mode);
            let operateur = g.exiger_operateur()?.clone();
            let (entree, remis) = match mode {
                Mode::Reel => (
                    ticket(&g.reel, numero)?,
                    g.reel.impressions.est_remis(numero),
                ),
                Mode::Formation => (
                    ticket(&g.formation, numero)?,
                    g.formation.impressions.est_remis(numero),
                ),
            };
            if remis {
                return Err(ErreurNoyau::Interdit(format!(
                    "le ticket {numero} a déjà été remis : imprimer un duplicata (motif \
                     obligatoire)"
                )));
            }
            let (octets, apercu) = rendre(&entree, &r, &ContexteRendu::default())?;
            Travail {
                mode,
                doc: DocRemis::depuis(&entree.enr, TYPE_DOCUMENT),
                gabarit: r.gabarit_ref.clone(),
                operateur,
                octets,
                apercu,
            }
        };
        let issue = self.peripheriques.envoyer(&travail.octets)?;
        let erreur = issue.err();
        let enr = self.consigner(&travail, &r.code, true, erreur.as_deref())?;
        let nature = if erreur.is_some() {
            NatureImpression::EchecImpression
        } else {
            NatureImpression::Original
        };
        Ok(VueImpression {
            identifiant: identifiant_impression(&enr.en_tete.source_id, enr.en_tete.num_doc),
            document: travail.doc.reference.numero.clone(),
            nature: nature.code().to_owned(),
            rang: None,
            imprime: erreur.is_none(),
            erreur,
            apercu: travail.apercu,
        })
    }

    /// Consigne l'issue d'un envoi dans la chaîne du travail (qui peut ne plus être celle du mode
    /// courant).
    pub(crate) fn consigner(
        &self,
        t: &Travail,
        peripherique: &str,
        original: bool,
        erreur: Option<&str>,
    ) -> Result<EnregistrementScelle, ErreurNoyau> {
        let mut g = self.verrou()?;
        let inst = g.maintenant()?;
        let coeur = &mut *g;
        let x = Ctx {
            cfg: &coeur.cfg,
            inst,
            operateur: Some(&t.operateur),
            hors_ligne: !coeur.sync.en_ligne,
        };
        match t.mode {
            Mode::Reel => consigner_remise(
                &mut coeur.reel,
                &x,
                &t.doc,
                &t.gabarit,
                peripherique,
                original,
                erreur,
            ),
            Mode::Formation => consigner_remise(
                &mut coeur.formation,
                &x,
                &t.doc,
                &t.gabarit,
                peripherique,
                original,
                erreur,
            ),
        }
    }

    /// Duplicata (opération `DUPLICATA`) : enregistrement et miroir scellés **avant** l'envoi ;
    /// un échec d'envoi est tracé puis signalé (`PERIPHERIQUE`), le duplicata restant compté.
    /// Dès le 2ᵉ duplicata d'un même ticket, l'accord d'un responsable est exigé (D-INA-06) ;
    /// il est cité dans l'`IMPRESSION` et le JET `DUPLICATA`.
    // F-FIS-05 : Duplicata tracé.
    pub(crate) fn imprimer_duplicata(
        &self,
        numero: &str,
        motif: &str,
        responsable: Option<AutorisationDto>,
    ) -> Result<VueTicket, ErreurNoyau> {
        let _file = self
            .peripheriques
            .travaux
            .lock()
            .map_err(|_| ErreurNoyau::Verrou)?;
        let r = self.peripheriques.reglages()?;
        let (vue, travail) = {
            let mut g = self.verrou()?;
            let inst = g.maintenant()?;
            let operateur = g.exiger_operateur()?.clone();
            let rang = match g.mode {
                Mode::Reel => rang_duplicata(&g.reel, numero),
                Mode::Formation => rang_duplicata(&g.formation, numero),
            };
            let autorisant = g
                .autoriser_duplicata(&operateur, rang, responsable)?
                .map(|o| o.reference());
            let coeur = &mut *g;
            let mode = coeur.mode;
            let x = Ctx {
                cfg: &coeur.cfg,
                inst,
                operateur: Some(&operateur),
                hors_ligne: !coeur.sync.en_ligne,
            };
            let (vue, doc, octets, apercu) = match mode {
                Mode::Reel => dupliquer(&mut coeur.reel, &x, numero, motif, &r, autorisant)?,
                Mode::Formation => {
                    dupliquer(&mut coeur.formation, &x, numero, motif, &r, autorisant)?
                }
            };
            let travail = Travail {
                mode,
                doc,
                gabarit: r.gabarit_ref.clone(),
                operateur: operateur.clone(),
                octets,
                apercu,
            };
            (vue, travail)
        };
        if let Err(e) = self.peripheriques.envoyer(&travail.octets)? {
            self.consigner(&travail, &r.code, false, Some(&e))?;
            return Err(ErreurNoyau::Peripherique(e));
        }
        tracing::debug!(lignes = travail.apercu.len(), "duplicata imprimé");
        Ok(vue)
    }

    /// Après la validation d'un ticket (vente ou correction) : tiroir si règlement en espèces
    /// (réel seulement), puis original si `imprimer_apres_vente`. Les échecs sont tracés
    /// (`IMPRESSION {ECHEC_IMPRESSION}`) ou journalisés (`tracing`) sans annuler la vente.
    pub(crate) fn apres_encaissement(&self, vue: &VueTicket) {
        let r = match self.peripheriques.reglages() {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(erreur = %e, "périphériques indisponibles");
                return;
            }
        };
        let especes = vue
            .reglements
            .iter()
            .any(|g| g.moyen == MOYEN_ESPECES && g.montant != 0);
        if vue.mode == ModePoste::Reel && especes {
            self.tiroir_apres_especes();
        }
        if r.imprimer_apres_vente {
            let mode = match vue.mode {
                ModePoste::Reel => Mode::Reel,
                ModePoste::Formation => Mode::Formation,
            };
            match self.imprimer_original(Some(mode), &vue.numero) {
                Ok(v) if !v.imprime => {
                    tracing::warn!(erreur = ?v.erreur, numero = %vue.numero, "impression en échec (tracée)");
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(erreur = %e, numero = %vue.numero, "impression impossible")
                }
            }
        }
    }

    /// Impulsion du tiroir après un encaissement ou un mouvement d'espèces **réel** validé (la
    /// commande suit toujours l'écriture qui la justifie, INA § 10.4) ; seulement si les
    /// périphériques sont branchés et le tiroir actif.
    // F-PER-02 : Tiroir-caisse.
    pub(crate) fn tiroir_apres_especes(&self) {
        let actif = matches!(self.peripheriques.branches(), Ok(true))
            && self.peripheriques.reglages().is_ok_and(|r| r.tiroir.actif);
        if !actif {
            return;
        }
        let erreur = match self.peripheriques.impulsion_tiroir() {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(e) => e.to_string(),
        };
        tracing::warn!(erreur = %erreur, "ouverture du tiroir en échec");
        // Tracé au JET sans bloquer la vente déjà scellée (TECH-JET-01).
        match self.verrou() {
            Ok(mut g) => g.journaliser_peripherique(Mode::Reel, "TIROIR", &erreur),
            Err(e) => tracing::warn!(erreur = %e, "PERIPHERIQUE_ERREUR non journalisé"),
        }
    }
}
