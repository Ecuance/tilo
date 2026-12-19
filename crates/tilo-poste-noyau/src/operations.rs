//! Opérations fiscales génériques sur la chaîne du mode courant (`Chaine<Reel>` ou
//! `Chaine<Formation>`) : sessions, ventes, corrections, clôtures, duplicatas, JET.

use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Quantite};
use tilo_domain::vente::{DemandeRetour, ReferenceDocument, TicketValide};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, Declenchement};
use tilo_fiscal::jet::{CodeJet, Gravite, RefSession, RoleRef, VersionLogicielle};
use tilo_fiscal::session::{
    Comptage, ContexteSession, MotifFermeture, MouvementEspecesCanonV1, NatureMouvement,
    SessionOuvertureCanonV1,
};
use tilo_fiscal::ticket::{Correction, FormeTicket, RefDocument, TypeCorrection};
use tilo_scellement::conversion::ContexteTicket;
use tilo_scellement::moteur::{ContexteCloture, ModeCloture};
use tilo_store_local::Metadonnees;

use crate::chaine::{Chaine, meta};
use crate::erreurs::{ErreurNoyau, donnee, metier};
use crate::ipc::{VueFermeture, VueSession, VueTicket};
use crate::reconstruction::{cumul_retours, reconstruire_vente};
use crate::services::{ConfigPoste, InstantPoste, Operateur};
use crate::vues::{code_niveau, vue_ticket};

/// Contexte d'une opération : configuration, instant, opérateur, état réseau.
pub(crate) struct Ctx<'a> {
    pub(crate) cfg: &'a ConfigPoste,
    pub(crate) inst: InstantPoste,
    pub(crate) operateur: Option<&'a Operateur>,
    pub(crate) hors_ligne: bool,
}

impl Ctx<'_> {
    pub(crate) fn meta(&self) -> Metadonnees {
        meta(&self.inst, &self.cfg.version)
    }

    fn operateur(&self) -> Result<&Operateur, ErreurNoyau> {
        self.operateur.ok_or(ErreurNoyau::NonConnecte)
    }

    fn session<M: ModeCloture>(&self, c: &Chaine<M>) -> ContexteSession {
        ContexteSession {
            mode: M::MODE,
            etablissement: self.cfg.etablissement.clone(),
            poste: c.source.clone(),
            libelle_poste: self.cfg.libelle_poste.clone(),
            operateur: self.operateur.map(Operateur::reference),
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            date_metier: self.inst.date_metier,
            version_logicielle: self.cfg.version.clone(),
        }
    }

    fn ticket<M: ModeCloture>(
        &self,
        c: &Chaine<M>,
        correction: Option<Correction>,
    ) -> ContexteTicket {
        ContexteTicket {
            etablissement: self.cfg.etablissement.clone(),
            poste: c.source.clone(),
            libelle_poste: self.cfg.libelle_poste.clone(),
            operateur: self.operateur.map(Operateur::reference),
            session: c.moteur.session_ouverte().map(|s| s.reference.clone()),
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            date_metier: self.inst.date_metier,
            forme: FormeTicket::Ticket,
            correction,
            lien: None,
            client_ref: None,
            version_logicielle: self.cfg.version.clone(),
            hors_ligne: self.hors_ligne,
        }
    }

    fn cloture(&self, declenchement: Declenchement) -> ContexteCloture {
        ContexteCloture {
            declenchement,
            operateur: self.operateur.map(Operateur::reference),
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            version_logicielle: self.cfg.version.clone(),
            referentiel_hash: None,
        }
    }
}

/// Entier canonique depuis un compteur non signé (borné).
pub(crate) fn entier(n: u64) -> ValeurCanonique {
    ValeurCanonique::Entier(i64::try_from(n).unwrap_or(i64::MAX))
}

/// Écrit un événement JET de la chaîne avec ses détails (INV-INALT-08 vérifié au scellement).
pub(crate) fn jet<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    code: CodeJet,
    details: Vec<(&str, ValeurCanonique)>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let mut ev = c.evenement(
        code,
        &x.inst,
        &x.cfg.version,
        x.operateur.map(Operateur::reference),
    );
    for (cle, v) in details {
        ev = ev.avec_detail(cle, v);
    }
    c.ecrire_jet(&ev, &x.meta())
}

/// `VERSION_LOGICIEL` : justifie un changement de version logicielle dans la chaîne
/// (INV-INALT-14, CLAUDE.md règle 10).
pub(crate) fn justifier_version<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    ancienne: &VersionLogicielle,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let nouvelle = &x.cfg.version;
    let majeure = |v: &VersionLogicielle| v.semver().split('.').next().map(str::to_owned);
    let est_majeure = majeure(ancienne) != majeure(nouvelle);
    let build = nouvelle
        .as_str()
        .split_once('+')
        .map_or("INCONNU", |(_, b)| b)
        .to_owned();
    let mut ev = c
        .evenement(CodeJet::VersionLogiciel, &x.inst, nouvelle, None)
        .avec_detail("ancienne", ValeurCanonique::chaine(ancienne.as_str()))
        .avec_detail("nouvelle", ValeurCanonique::chaine(nouvelle.as_str()))
        .avec_detail("build_hash_sha512", ValeurCanonique::chaine(&build))
        .avec_detail("majeure", ValeurCanonique::Booleen(est_majeure))
        .avec_detail("perimetre_fiscal_modifie", ValeurCanonique::Booleen(false))
        .avec_detail(
            "empreinte_version_majeure",
            ValeurCanonique::chaine("NON_APPLICABLE"),
        )
        .avec_detail(
            "justification_ref",
            ValeurCanonique::chaine(
                x.cfg
                    .justification_version
                    .as_deref()
                    .unwrap_or("A_ETABLIR"),
            ),
        );
    if est_majeure {
        ev.gravite = Gravite::Alerte;
    }
    c.ecrire_jet(&ev, &x.meta())
}

fn session_ouverte<M: ModeCloture>(c: &Chaine<M>) -> Result<RefSession, ErreurNoyau> {
    c.moteur
        .session_ouverte()
        .map(|s| s.reference.clone())
        .ok_or(ErreurNoyau::SessionRequise)
}

/// Ouverture d'une session de caisse avec fond compté (CL § 3.4, INV-CLO-14).
pub(crate) fn ouvrir_session<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    fond: Comptage,
) -> Result<VueSession, ErreurNoyau> {
    x.operateur()?;
    if c.moteur.session_ouverte().is_some() {
        return Err(ErreurNoyau::Interdit(
            "une session de caisse est déjà ouverte".to_owned(),
        ));
    }
    let o = SessionOuvertureCanonV1 {
        contexte: x.session(c),
        fond,
        ntp_synchronise: false,
        referentiel_hash: None,
    };
    c.ajouter(
        &x.meta(),
        |m, e, p, s| Ok(m.sceller_ouverture(e, &o, p, s)?),
    )?;
    c.session().ok_or(ErreurNoyau::SessionRequise)
}

/// Mouvement d'espèces de la session ouverte.
pub(crate) fn mouvement<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    nature: NatureMouvement,
    montant: i64,
    motif_code: String,
    motif: Option<String>,
    justificatif: Option<String>,
) -> Result<VueSession, ErreurNoyau> {
    x.operateur()?;
    let session = session_ouverte(c)?;
    let canon = MouvementEspecesCanonV1 {
        contexte: x.session(c),
        session,
        nature,
        sens: None,
        montant,
        motif_code,
        motif,
        justificatif,
        session_cible: None,
        correction_de: None,
        responsable: None,
    };
    c.ajouter(&x.meta(), |m, e, p, s| {
        Ok(m.sceller_mouvement(e, &canon, p, s)?)
    })?;
    c.session().ok_or(ErreurNoyau::SessionRequise)
}

/// Fermeture de la session par l'opérateur, avec comptage (écart au-delà du seuil : motif exigé,
/// D-INA-06).
pub(crate) fn fermer_session<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    comptage: Comptage,
    motif_ecart: Option<String>,
) -> Result<VueFermeture, ErreurNoyau> {
    x.operateur()?;
    session_ouverte(c)?;
    let f = c.moteur.preparer_fermeture(
        x.session(c),
        MotifFermeture::Operateur,
        Some(comptage),
        x.cfg.seuil_ecart,
        motif_ecart,
    )?;
    let enr = c.ajouter(
        &x.meta(),
        |m, e, p, s| Ok(m.sceller_fermeture(e, &f, p, s)?),
    )?;
    Ok(VueFermeture {
        attendu: f.especes.attendu,
        compte: f.especes.compte,
        ecart: f.especes.ecart,
        nb_tickets: f.nb_tickets,
        seq: enr.en_tete.seq.get(),
    })
}

/// Scelle un ticket validé (vente ou correction) et le stocke atomiquement ; il entre de fait
/// dans la file d'envoi (outbox = base locale, MS § 3.7).
pub(crate) fn vendre<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    ticket: &TicketValide,
    correction: Option<Correction>,
) -> Result<VueTicket, ErreurNoyau> {
    x.operateur()?;
    session_ouverte(c)?;
    let ctx = x.ticket(c, correction);
    let enr = c.ajouter(&x.meta(), |m, e, p, s| {
        Ok(m.sceller_vente(e, ticket, &ctx, p, s)?.1)
    })?;
    let numero = RefDocument::depuis_enregistrement(&enr).numero;
    let entree = c
        .tickets
        .get(&numero)
        .ok_or_else(|| donnee(format!("ticket {numero} non indexé")))?;
    Ok(vue_ticket(&entree.enr, &entree.canon, &[]))
}

fn correction<M: ModeCloture>(
    c: &Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    type_correction: TypeCorrection,
    motif_code: String,
    motif: Option<String>,
) -> Result<(TicketValide, Correction), ErreurNoyau> {
    let op = x.operateur()?;
    let entree = c
        .tickets
        .get(numero)
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(numero.to_owned()))?;
    let original = reconstruire_vente(&entree.canon, &x.cfg.moyens)?;
    let origine_periode_close = c
        .moteur
        .date_close()
        .is_some_and(|d| entree.canon.date_metier <= d);
    Ok((
        original,
        Correction {
            type_correction,
            origine: RefDocument::depuis_enregistrement(&entree.enr),
            motif_code,
            motif,
            responsable: Some(op.reference()),
            origine_periode_close,
        },
    ))
}

/// Annulation totale : contre-passation exacte, nouvelle écriture qui référence l'original
/// (LEG-INALT-02, INV-INALT-05/06). Jamais de suppression.
pub(crate) fn annuler<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    motif_code: String,
    motif: Option<String>,
) -> Result<VueTicket, ErreurNoyau> {
    let (original, corr) = correction(
        c,
        x,
        numero,
        TypeCorrection::AnnulationTotale,
        motif_code,
        motif,
    )?;
    let annulation = original
        .annulation(ReferenceDocument(corr.origine.numero.clone()))
        .map_err(metier)?;
    vendre(c, x, &annulation, Some(corr))
}

/// Retour partiel au prorata, cumul des retours antérieurs rejoué et vérifié (INV-INALT-06).
pub(crate) fn retourner<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    demandes: &[DemandeRetour],
    remboursements: &[ReglementSaisi],
    motif_code: String,
    motif: Option<String>,
) -> Result<VueTicket, ErreurNoyau> {
    let (original, corr) = correction(
        c,
        x,
        numero,
        TypeCorrection::RetourPartiel,
        motif_code,
        motif,
    )?;
    let anterieures: Vec<_> = c
        .corrections
        .get(numero)
        .map(|v| {
            v.iter()
                .filter_map(|n| c.tickets.get(n).map(|e| &e.canon))
                .collect()
        })
        .unwrap_or_default();
    let cumul = cumul_retours(&original, numero, &anterieures, &x.cfg.moyens)?;
    let retour = original
        .retour(
            ReferenceDocument(corr.origine.numero.clone()),
            demandes,
            &cumul,
            remboursements,
            &x.cfg.moyens,
        )
        .map_err(metier)?;
    vendre(c, x, &retour, Some(corr))
}

/// Demande de retour depuis l'IPC.
pub(crate) fn demande_retour(num: u32, quantite_milli: i64) -> Result<DemandeRetour, ErreurNoyau> {
    Ok(DemandeRetour {
        num,
        quantite: Quantite::depuis_milliemes(quantite_milli).map_err(metier)?,
    })
}

/// Clôture Z de la journée courante, précédée de la fermeture d'office de la session ouverte
/// (motif `Z`, sans comptage, CL § 4.2), puis M et A en cascade **immédiate** (hypothèse de
/// `tilo-scellement` : aucun enregistrement intercalé, garanti par le verrou du noyau), puis
/// miroir JET `CLOTURE_EFFECTUEE` (LEG-CLOT-01 à 05).
pub(crate) fn cloture_z<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    cascade_mensuelle: Option<bool>,
) -> Result<Vec<ClotureScellee>, ErreurNoyau> {
    x.operateur()?;
    let date = x.inst.date_metier;
    if c.moteur.session_ouverte().is_some() {
        let f = c.moteur.preparer_fermeture(
            x.session(c),
            MotifFermeture::Z,
            None,
            x.cfg.seuil_ecart,
            None,
        )?;
        c.ajouter(
            &x.meta(),
            |m, e, p, s| Ok(m.sceller_fermeture(e, &f, p, s)?),
        )?;
    }
    let mut clotures = Vec::new();
    let ctx_z = x.cloture(Declenchement::Manuel);
    let z = c.ajouter(&x.meta(), |m, e, p, s| {
        let cl = m.preparer_z(e, date, &ctx_z)?;
        Ok(m.sceller(e, &cl, p, s)?)
    })?;
    clotures.push(ClotureScellee::depuis_enregistrement(&z).map_err(donnee)?);
    if cascade_mensuelle.unwrap_or(date == date.dernier_du_mois()) {
        let ctx_c = x.cloture(Declenchement::Cascade);
        let fin_exercice = c.moteur.exercice().fin;
        let em = c.ajouter(&x.meta(), |m, e, p, s| {
            let cl = m.preparer_m(e, &ctx_c)?;
            Ok(m.sceller(e, &cl, p, s)?)
        })?;
        let mensuelle = ClotureScellee::depuis_enregistrement(&em).map_err(donnee)?;
        let fin_atteinte = mensuelle.cloture.date_fin == fin_exercice;
        clotures.push(mensuelle);
        if fin_atteinte {
            // L'exercice suivant (s'il est configuré) est ouvert à l'observation de la A.
            let ea = c.ajouter(&x.meta(), |m, e, p, s| {
                let cl = m.preparer_a(e, &ctx_c)?;
                Ok(m.sceller(e, &cl, p, s)?)
            })?;
            clotures.push(ClotureScellee::depuis_enregistrement(&ea).map_err(donnee)?);
        }
    }
    let liste = clotures
        .iter()
        .map(|cl| {
            ValeurCanonique::chaine(&format!(
                "{}-{}",
                code_niveau(cl.cloture.niveau),
                cl.cloture.numero_niveau
            ))
        })
        .collect();
    let mut ev = c
        .evenement(
            CodeJet::ClotureEffectuee,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
        )
        .avec_detail("clotures", ValeurCanonique::Tableau(liste))
        .avec_detail("declenchement", ValeurCanonique::chaine("MANUEL"));
    for cl in &clotures {
        ev = ev.avec_ref(cl.reference.clone(), RoleRef::MiroirDe);
    }
    c.ecrire_jet(&ev, &x.meta())?;
    Ok(clotures)
}

/// Duplicata : JET `DUPLICATA` (rang croissant) et vue marquée « DUPLICATA ».
pub(crate) fn duplicata<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    motif: &str,
) -> Result<VueTicket, ErreurNoyau> {
    x.operateur()?;
    let entree = c
        .tickets
        .get(numero)
        .cloned()
        .ok_or_else(|| ErreurNoyau::DocumentInconnu(numero.to_owned()))?;
    let rang = c
        .duplicatas
        .get(numero)
        .copied()
        .unwrap_or(0)
        .saturating_add(1);
    // Hypothèse : en l'absence d'enregistrement IMPRESSION, le miroir cite le document dupliqué.
    let ev = c
        .evenement(
            CodeJet::Duplicata,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
        )
        .avec_ref(entree.enr.reference(), RoleRef::MiroirDe)
        .avec_detail(
            "impression_ref",
            ValeurCanonique::chaine(&format!("DUP-{numero}-{rang}")),
        )
        .avec_detail("document_ref", ValeurCanonique::chaine(numero))
        .avec_detail("type_document", ValeurCanonique::chaine("TICKET"))
        .avec_detail("rang", entier(u64::from(rang)))
        .avec_detail("motif", ValeurCanonique::chaine(motif))
        .avec_detail("canal", ValeurCanonique::chaine("IMPRESSION"));
    c.ecrire_jet(&ev, &x.meta())?;
    Ok(vue_ticket(
        &entree.enr,
        &entree.canon,
        &[format!("DUPLICATA {rang}")],
    ))
}

/// Code de motif optionnel.
pub(crate) fn code_motif(motif: Option<&str>) -> Result<Option<Code>, ErreurNoyau> {
    motif.map(Code::nouveau).transpose().map_err(metier)
}
