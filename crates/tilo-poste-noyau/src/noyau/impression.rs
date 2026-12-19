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
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::impression::{
    CanalImpression, ImpressionCanonV1, NatureImpression, identifiant_impression,
};
use tilo_fiscal::jet::{CodeJet, RoleRef};
use tilo_fiscal::session::MOYEN_ESPECES;
use tilo_fiscal::ticket::RefDocument;
use tilo_peripheriques::rendu::{ContexteRendu, MentionDuplicata, rendre_ticket};
use tilo_peripheriques::transport::CaptureSimulee;
use tilo_scellement::moteur::ModeCloture;

use super::PosteNoyau;
use crate::chaine::{Chaine, EntreeTicket, Lot};
use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{ModePoste, VueImpression, VueTicket};
use crate::operations::{Ctx, entier};
use crate::peripheriques::{Peripheriques, PiloteTiroirEscpos, Reglages};
use crate::services::Operateur;
use crate::vues::vue_ticket;

/// Type du document remis (seuls les tickets sont imprimés pour l'instant).
const TYPE_DOCUMENT: &str = "TICKET";

/// Longueur maximale d'un texte recopié (erreur, motif libre).
const LONGUEUR_TEXTE: usize = 200;

/// Texte recopié : sans caractère de contrôle, espaces réduits, borné (MS § 4.1).
fn nettoyer(texte: &str) -> String {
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

fn peripherique(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Peripherique(e.to_string())
}

/// Remise à sceller.
struct Remise {
    nature: NatureImpression,
    rang: Option<u32>,
    motif_code: Option<String>,
    motif: Option<String>,
    erreur: Option<String>,
}

/// Scelle un enregistrement `IMPRESSION` dans le lot (gabarit cité, D-MET-14).
fn sceller_impression<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    entree: &EntreeTicket,
    r: &Reglages,
    remise: Remise,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let op = x.operateur.ok_or(ErreurNoyau::NonConnecte)?;
    let canon = ImpressionCanonV1 {
        mode: M::MODE,
        etablissement: x.cfg.etablissement.clone(),
        poste: lot.source.clone(),
        libelle_poste: x.cfg.libelle_poste.clone(),
        operateur: op.reference(),
        responsable: None,
        horodatage: x.inst.horodatage,
        tz_min: x.inst.tz_min,
        date_metier: x.inst.date_metier,
        document: RefDocument::depuis_enregistrement(&entree.enr),
        type_document: TYPE_DOCUMENT.to_owned(),
        nature: remise.nature,
        rang_duplicata: remise.rang,
        canal: CanalImpression::Imprimante,
        peripherique: Some(r.code.clone()),
        motif_code: remise.motif_code,
        motif: remise.motif,
        erreur: remise.erreur,
        gabarit: r.gabarit_ref.clone(),
        version_logicielle: x.cfg.version.clone(),
    };
    lot.ajouter(&x.meta(), |_, etat, p, s| {
        canon.sceller(etat, p, s).map_err(donnee)
    })
}

/// Miroir JET `DUPLICATA` de l'enregistrement `IMPRESSION` (INA § 6.4.5, D-INA-02).
fn miroir_duplicata<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    imp: &EnregistrementScelle,
    entree: &EntreeTicket,
    rang: u32,
    motif: &str,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let session = lot.moteur()?.session_ouverte().map(|s| s.reference.clone());
    let ev = lot
        .evenement(
            CodeJet::Duplicata,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            session,
        )
        .avec_ref(imp.reference(), RoleRef::MiroirDe)
        .avec_ref(entree.enr.reference(), RoleRef::Document)
        .avec_detail("impression_ref", objet_impression(imp))
        .avec_detail(
            "document_ref",
            objet_document(&RefDocument::depuis_enregistrement(&entree.enr)),
        )
        .avec_detail("type_document", ValeurCanonique::chaine(TYPE_DOCUMENT))
        .avec_detail("rang", entier(u64::from(rang)))
        .avec_detail("motif", ValeurCanonique::chaine(motif))
        .avec_detail(
            "canal",
            ValeurCanonique::chaine(CanalImpression::Imprimante.code()),
        );
    lot.ecrire_jet(&ev, &x.meta())
}

/// Miroir JET `ECHEC_IMPRESSION` (gravité ALERTE, INA § 6.4.5).
fn miroir_echec<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    imp: &EnregistrementScelle,
    entree: &EntreeTicket,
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
        .avec_ref(entree.enr.reference(), RoleRef::Document)
        .avec_detail(
            "document_ref",
            objet_document(&RefDocument::depuis_enregistrement(&entree.enr)),
        )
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

/// Duplicata : `IMPRESSION {DUPLICATA}` + JET `DUPLICATA` en un lot, puis rendu marqué.
fn dupliquer<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    motif: &str,
    r: &Reglages,
) -> Result<(VueTicket, Vec<u8>, Vec<String>), ErreurNoyau> {
    let op = x.operateur.ok_or(ErreurNoyau::NonConnecte)?;
    let entree = ticket(c, numero)?;
    let (motif_code, motif_texte) = motif_duplicata(motif)?;
    // Rang contigu par (document, source émettrice), sous le verrou de la source (INA § 8.2 r. 3).
    let rang = c
        .duplicatas
        .get(numero)
        .copied()
        .unwrap_or(0)
        .saturating_add(1);
    let motif_jet = nettoyer(motif);
    let imp = c.lot(|lot| {
        let imp = sceller_impression(
            lot,
            x,
            &entree,
            r,
            Remise {
                nature: NatureImpression::Duplicata,
                rang: Some(rang),
                motif_code: Some(motif_code),
                motif: motif_texte,
                erreur: None,
            },
        )?;
        miroir_duplicata(lot, x, &imp, &entree, rang, &motif_jet)?;
        Ok(imp)
    })?;
    let ctx = ContexteRendu {
        duplicata: Some(MentionDuplicata {
            rang,
            horodatage: x.inst.horodatage,
            tz_min: x.inst.tz_min,
            operateur: op.nom_affiche.clone(),
            poste: c.source.as_str().to_owned(),
            identifiant_impression: identifiant_impression(
                &imp.en_tete.source_id,
                imp.en_tete.num_doc,
            ),
        }),
    };
    let (octets, apercu) = rendre(&entree, r, &ctx)?;
    let vue = vue_ticket(&entree.enr, &entree.canon, &[format!("DUPLICATA {rang}")]);
    Ok((vue, octets, apercu))
}

/// Issue d'un envoi : `IMPRESSION {ORIGINAL}`, ou `IMPRESSION {ECHEC_IMPRESSION}` + miroir.
fn consigner_remise<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    r: &Reglages,
    original: bool,
    erreur: Option<&str>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let entree = ticket(c, numero)?;
    c.lot(|lot| match erreur {
        None if original => sceller_impression(
            lot,
            x,
            &entree,
            r,
            Remise {
                nature: NatureImpression::Original,
                rang: None,
                motif_code: None,
                motif: None,
                erreur: None,
            },
        ),
        None => Err(donnee("issue d'impression sans enregistrement à sceller")),
        Some(e) => {
            let e = nettoyer(e);
            let imp = sceller_impression(
                lot,
                x,
                &entree,
                r,
                Remise {
                    nature: NatureImpression::EchecImpression,
                    rang: None,
                    motif_code: None,
                    motif: None,
                    erreur: Some(e.clone()),
                },
            )?;
            miroir_echec(lot, x, &imp, &entree, &e)?;
            Ok(imp)
        }
    })
}

/// Travail d'impression préparé sous le verrou du cœur, envoyé hors de ce verrou.
struct Travail {
    mode: Mode,
    numero: String,
    operateur: Operateur,
    octets: Vec<u8>,
    apercu: Vec<String>,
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
                numero: numero.to_owned(),
                operateur,
                octets,
                apercu,
            }
        };
        let issue = self.peripheriques.envoyer(&travail.octets)?;
        let erreur = issue.err();
        let enr = self.consigner(&travail, &r, true, erreur.as_deref())?;
        let nature = if erreur.is_some() {
            NatureImpression::EchecImpression
        } else {
            NatureImpression::Original
        };
        Ok(VueImpression {
            identifiant: identifiant_impression(&enr.en_tete.source_id, enr.en_tete.num_doc),
            document: travail.numero,
            nature: nature.code().to_owned(),
            rang: None,
            imprime: erreur.is_none(),
            erreur,
            apercu: travail.apercu,
        })
    }

    /// Consigne l'issue d'un envoi dans la chaîne du travail (qui peut ne plus être celle du mode
    /// courant).
    fn consigner(
        &self,
        t: &Travail,
        r: &Reglages,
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
            Mode::Reel => consigner_remise(&mut coeur.reel, &x, &t.numero, r, original, erreur),
            Mode::Formation => {
                consigner_remise(&mut coeur.formation, &x, &t.numero, r, original, erreur)
            }
        }
    }

    /// Duplicata (opération `DUPLICATA`) : enregistrement et miroir scellés **avant** l'envoi ;
    /// un échec d'envoi est tracé puis signalé (`PERIPHERIQUE`), le duplicata restant compté.
    pub(crate) fn imprimer_duplicata(
        &self,
        numero: &str,
        motif: &str,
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
            let coeur = &mut *g;
            let mode = coeur.mode;
            let x = Ctx {
                cfg: &coeur.cfg,
                inst,
                operateur: Some(&operateur),
                hors_ligne: !coeur.sync.en_ligne,
            };
            let (vue, octets, apercu) = match mode {
                Mode::Reel => dupliquer(&mut coeur.reel, &x, numero, motif, &r)?,
                Mode::Formation => dupliquer(&mut coeur.formation, &x, numero, motif, &r)?,
            };
            let travail = Travail {
                mode,
                numero: numero.to_owned(),
                operateur: operateur.clone(),
                octets,
                apercu,
            };
            (vue, travail)
        };
        if let Err(e) = self.peripheriques.envoyer(&travail.octets)? {
            self.consigner(&travail, &r, false, Some(&e))?;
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
    pub(crate) fn tiroir_apres_especes(&self) {
        let actif = matches!(self.peripheriques.branches(), Ok(true))
            && self.peripheriques.reglages().is_ok_and(|r| r.tiroir.actif);
        if !actif {
            return;
        }
        match self.peripheriques.impulsion_tiroir() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(erreur = %e, "ouverture du tiroir en échec"),
            Err(e) => tracing::warn!(erreur = %e, "ouverture du tiroir impossible"),
        }
    }
}
