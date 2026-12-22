// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Opérations fiscales génériques sur la chaîne du mode courant (`Chaine<Reel>` ou
//! `Chaine<Formation>`) : sessions, ventes, corrections, clôtures, duplicatas, JET.

use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Quantite};
use tilo_domain::vente::{DemandeRetour, EvenementVente, ReferenceDocument, TicketValide};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, RefEnregistrement};
use tilo_fiscal::cloture::{ClotureScellee, Declenchement, Niveau};
use tilo_fiscal::jet::{CodeJet, Gravite, RefSession, RoleRef, VersionLogicielle};
use tilo_fiscal::session::{
    Comptage, ContexteSession, MotifFermeture, MouvementEspecesCanonV1, NatureMouvement,
    SessionFermetureCanonV1, SessionOuvertureCanonV1,
};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{Correction, FormeTicket, RefDocument, TicketCanonV1, TypeCorrection};
use tilo_scellement::conversion::ContexteTicket;
use tilo_scellement::moteur::{ContexteCloture, ModeCloture};
use tilo_store_local::Metadonnees;

use crate::chaine::{Chaine, Lot, meta};
use crate::erreurs::{ErreurNoyau, donnee, metier};
use crate::ipc::{VueFermeture, VueSession, VueTicket};
use crate::services::{ConfigPoste, InstantPoste, Operateur};
use tilo_scellement::reconstruction::{cumul_retours, reconstruire_vente};

/// Borne de sécurité du rattrapage en un lot (M de plusieurs exercices et leurs A).
const RATTRAPAGE_MAX: usize = 600;
use crate::vues::{code_niveau, vue_ticket};

/// Contexte d'une opération : configuration, instant, opérateur, état réseau.
pub(crate) struct Ctx<'a> {
    pub(crate) cfg: &'a ConfigPoste,
    pub(crate) inst: InstantPoste,
    pub(crate) operateur: Option<&'a Operateur>,
    pub(crate) hors_ligne: bool,
}

impl Ctx<'_> {
    /// Même contexte, rattaché à la journée commerciale `jour` (Z d'une journée en retard).
    fn pour_journee(&self, jour: DateMetier) -> Ctx<'_> {
        Ctx {
            cfg: self.cfg,
            inst: InstantPoste {
                date_metier: jour,
                ..self.inst
            },
            operateur: self.operateur,
            hors_ligne: self.hors_ligne,
        }
    }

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

fn texte(s: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(s)
}

/// Référence d'un document (avec son numéro imprimé et son hash, INA § 4.2).
fn objet_document(r: &RefDocument) -> ValeurCanonique {
    ValeurCanonique::objet([
        ("source_id", texte(r.source_id.as_str())),
        ("seq", entier(r.seq.get())),
        ("numero", texte(&r.numero)),
        ("hash", texte(&r.hash.en_hex())),
    ])
}

/// Montants par moyen `[{moyen, montant}]`.
fn par_moyen(lignes: &[(String, i64)]) -> ValeurCanonique {
    ValeurCanonique::Tableau(
        lignes
            .iter()
            .map(|(moyen, montant)| {
                ValeurCanonique::objet([
                    ("moyen", texte(moyen)),
                    ("montant", ValeurCanonique::Entier(*montant)),
                ])
            })
            .collect(),
    )
}

/// Miroir JET `SESSION_FERMEE` d'une fermeture de session, dans le lot de la fermeture
/// (D-INA-02, INA § 6.4.3) ; `forcee_par_z` pour la fermeture d'office qui précède le Z
/// (CL § 6.3 étape 3). Gravité ALERTE si fermeture forcée ou écart d'espèces au-delà du seuil.
fn miroir_fermeture<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    f: &SessionFermetureCanonV1,
    enr: &EnregistrementScelle,
    forcee_par_z: bool,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let mut attendu = vec![("ESPECES".to_owned(), f.especes.attendu)];
    let mut compte = Vec::new();
    let mut ecart = Vec::new();
    if let Some(c) = f.especes.compte {
        compte.push(("ESPECES".to_owned(), c));
    }
    if let Some(e) = f.especes.ecart {
        ecart.push(("ESPECES".to_owned(), e));
    }
    for l in &f.autres_moyens {
        attendu.push((l.moyen.clone(), l.attendu));
        if let Some(c) = l.compte {
            compte.push((l.moyen.clone(), c));
        }
        if let Some(e) = l.ecart {
            ecart.push((l.moyen.clone(), e));
        }
    }
    let depasse = f
        .especes
        .ecart
        .is_some_and(|e| e.unsigned_abs() > f.seuil_ecart.unsigned_abs());
    let mut ev = lot
        .evenement(
            CodeJet::SessionFermee,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            Some(f.session.clone()),
        )
        .avec_ref(enr.reference(), RoleRef::MiroirDe)
        .avec_detail("numero_session", entier(f.session.seq.get()))
        .avec_detail("attendu", par_moyen(&attendu))
        .avec_detail("compte", par_moyen(&compte))
        .avec_detail("ecart", par_moyen(&ecart))
        .avec_detail(
            "comptage_effectue",
            ValeurCanonique::Booleen(f.comptage_effectue()),
        )
        .avec_detail("forcee_par_z", ValeurCanonique::Booleen(forcee_par_z));
    if forcee_par_z || depasse {
        ev.gravite = Gravite::Alerte;
    }
    lot.ecrire_jet(&ev, &x.meta())
}

/// Miroir unique `CLOTURE_EFFECTUEE` des clôtures scellées dans le lot (INA § 6.3, CL § 6.3
/// étape 9).
fn miroir_clotures<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    clotures: &[ClotureScellee],
    declenchement: &str,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let liste = clotures
        .iter()
        .map(|cl| {
            texte(&format!(
                "{}-{}",
                code_niveau(cl.cloture.niveau),
                cl.cloture.numero_niveau
            ))
        })
        .collect();
    let mut ev = lot
        .evenement(
            CodeJet::ClotureEffectuee,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            None,
        )
        .avec_detail("clotures", ValeurCanonique::Tableau(liste))
        .avec_detail("declenchement", texte(declenchement));
    for cl in clotures {
        ev = ev.avec_ref(cl.reference.clone(), RoleRef::MiroirDe);
    }
    lot.ecrire_jet(&ev, &x.meta())
}

/// **Clôtures différées** (CL § 4.4, § 6.3) : émet, dans un seul lot, toutes les clôtures dues
/// avant une écriture datée de `date` (M des mois écoulés, même sans Z le dernier jour, M
/// « vides » ; A d'un exercice écoulé, puis ouverture de l'exercice suivant configuré), suivies
/// de leur miroir `CLOTURE_EFFECTUEE` (déclenchement `CASCADE`). Rien si rien n'est dû, ou si
/// des opérations restent hors Z (le Z de leur journée d'abord, LEG-CLOT-01).
pub(crate) fn rattraper<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    date: DateMetier,
) -> Result<Vec<ClotureScellee>, ErreurNoyau> {
    if c.moteur.cloture_due(date)?.is_none() {
        return Ok(Vec::new());
    }
    let ctx = x.cloture(Declenchement::Cascade);
    c.lot(|lot| {
        let mut clotures = Vec::new();
        for _ in 0..RATTRAPAGE_MAX {
            let Some(niveau) = lot.moteur()?.cloture_due(date)? else {
                break;
            };
            let enr = lot.ajouter(&x.meta(), |m, e, p, s| {
                let cl = match niveau {
                    Niveau::M => m.preparer_m(e, &ctx)?,
                    Niveau::A => m.preparer_a(e, &ctx)?,
                    Niveau::J => return Err(donnee("un Z n'est jamais émis en rattrapage")),
                };
                Ok(m.sceller(e, &cl, p, s)?)
            })?;
            clotures.push(ClotureScellee::depuis_enregistrement(&enr).map_err(donnee)?);
        }
        miroir_clotures(lot, x, &clotures, "CASCADE")?;
        Ok(clotures)
    })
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
// F-FIS-14 : Version logicielle tracée.
pub(crate) fn justifier_version<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    ancienne: &VersionLogicielle,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let nouvelle = &x.cfg.version;
    // Hash de build : SHA-512 du binaire, porté par la version du poste (`<semver>+<SHA-512>`).
    let build = nouvelle
        .as_str()
        .split_once('+')
        .map_or("INCONNU", |(_, b)| b)
        .to_owned();
    // TECH-VERS-01 : empreinte du périmètre comparée à la dernière VERSION_LOGICIEL de la chaîne.
    let (details, est_majeure) = tilo_version::details_version_logiciel(
        ancienne,
        nouvelle,
        c.derniere_version_logiciel.as_ref(),
        &build,
        x.cfg.justification_version.as_deref(),
    );
    let mut ev = c.evenement(CodeJet::VersionLogiciel, &x.inst, nouvelle, None);
    for (cle, valeur) in details {
        ev = ev.avec_detail(cle, valeur);
    }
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
// F-SES-01 : Ouverture de session avec fond.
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
    // Première action d'une nouvelle période : clôtures M / A différées d'abord (CL § 4.4).
    rattraper(c, x, x.inst.date_metier)?;
    let o = SessionOuvertureCanonV1 {
        contexte: x.session(c),
        fond,
        ntp_synchronise: false,
        referentiel_hash: None,
    };
    let especes = o.fond.especes().map_err(donnee)?;
    let autres = o
        .fond
        .autres
        .values()
        .try_fold(0i64, |acc, v| acc.checked_add(*v))
        .ok_or_else(|| donnee("fond hors plage"))?;
    let fond_total = especes
        .checked_add(autres)
        .ok_or_else(|| donnee("fond hors plage"))?;
    let ecart = c
        .dernier_compte_especes
        .map(|precedent| especes.checked_sub(precedent))
        .map(|e| e.ok_or_else(|| donnee("écart de fond hors plage")))
        .transpose()?;
    let denominations = ValeurCanonique::objet([
        (
            "coupures",
            ValeurCanonique::Tableau(
                o.fond
                    .coupures
                    .iter()
                    .map(|(valeur, nombre)| {
                        ValeurCanonique::objet([
                            ("valeur", entier(u64::from(*valeur))),
                            ("nombre", entier(u64::from(*nombre))),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "autres",
            par_moyen(
                &o.fond
                    .autres
                    .iter()
                    .map(|(k, v)| (k.clone(), *v))
                    .collect::<Vec<_>>(),
            ),
        ),
    ]);
    let referentiel = o
        .referentiel_hash
        .map_or_else(|| "AUCUN".to_owned(), |h| h.en_hex());
    c.lot(|lot| {
        let enr = lot.ajouter(
            &x.meta(),
            |m, e, p, s| Ok(m.sceller_ouverture(e, &o, p, s)?),
        )?;
        // Miroir JET SESSION_OUVERTE dans la même transaction (D-INA-02, INA § 6.4.3).
        let session = RefSession {
            source_id: enr.en_tete.source_id.clone(),
            seq: enr.en_tete.seq,
        };
        let mut ev = lot
            .evenement(
                CodeJet::SessionOuverte,
                &x.inst,
                &x.cfg.version,
                x.operateur.map(Operateur::reference),
                Some(session),
            )
            .avec_ref(enr.reference(), RoleRef::MiroirDe)
            .avec_detail("numero_session", entier(enr.en_tete.seq.get()))
            .avec_detail("fond_total", ValeurCanonique::Entier(fond_total))
            .avec_detail("fond_par_denomination", denominations)
            .avec_detail(
                "ecart_avec_fermeture_precedente",
                ecart.map_or_else(|| texte("SANS_COMPTAGE_PRECEDENT"), ValeurCanonique::Entier),
            )
            .avec_detail("referentiel_hash", texte(&referentiel));
        if ecart.is_some_and(|e| e != 0) {
            ev.gravite = Gravite::Alerte;
        }
        lot.ecrire_jet(&ev, &x.meta())
    })?;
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
        session: session.clone(),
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
    c.lot(|lot| {
        let enr = lot.ajouter(&x.meta(), |m, e, p, s| {
            Ok(m.sceller_mouvement(e, &canon, p, s)?)
        })?;
        // Miroir JET MOUVEMENT_ESPECES dans la même transaction (D-INA-02, INA § 6.4.3).
        let mut motif = vec![("code", texte(&canon.motif_code))];
        if let Some(t) = &canon.motif {
            motif.push(("texte", texte(t)));
        }
        let ev = lot
            .evenement(
                CodeJet::MouvementEspeces,
                &x.inst,
                &x.cfg.version,
                x.operateur.map(Operateur::reference),
                Some(session),
            )
            .avec_ref(enr.reference(), RoleRef::MiroirDe)
            .avec_detail("nature", texte(canon.nature.code()))
            .avec_detail("montant", ValeurCanonique::Entier(canon.montant))
            .avec_detail("motif", ValeurCanonique::objet(motif))
            .avec_detail(
                "justificatif_ref",
                texte(canon.justificatif.as_deref().unwrap_or("AUCUN")),
            );
        lot.ecrire_jet(&ev, &x.meta())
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
    let enr = c.lot(|lot| {
        let enr = lot.ajouter(
            &x.meta(),
            |m, e, p, s| Ok(m.sceller_fermeture(e, &f, p, s)?),
        )?;
        miroir_fermeture(lot, x, &f, &enr, false)?;
        Ok(enr)
    })?;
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
// F-ENC-11 : Validation atomique du ticket.
pub(crate) fn vendre<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    ticket: &TicketValide,
    correction: Option<Correction>,
    liens: &[String],
) -> Result<VueTicket, ErreurNoyau> {
    x.operateur()?;
    let session = session_ouverte(c)?;
    let ctx = x.ticket(c, correction);
    let enr = c.lot(|lot| {
        let enr = ecrire_ticket(lot, x, ticket, &ctx, session)?;
        for l in liens {
            lot.noter_encaissement(l, enr.en_tete.seq)?;
        }
        Ok(enr)
    })?;
    let numero = RefDocument::depuis_enregistrement(&enr).numero;
    let entree = c
        .tickets
        .get(&numero)
        .ok_or_else(|| donnee(format!("ticket {numero} non indexé")))?;
    Ok(vue_ticket(&entree.enr, &entree.canon, &[]))
}

/// Ticket et ses miroirs JET dans le lot.
fn ecrire_ticket<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    ticket: &TicketValide,
    ctx: &ContexteTicket,
    session: RefSession,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let enr = lot.ajouter(&x.meta(), |m, e, p, s| {
        Ok(m.sceller_vente(e, ticket, ctx, p, s)?.1)
    })?;
    if let Some(corr) = &ctx.correction {
        miroir_contre_passation(lot, x, &enr, corr, Some(session))?;
    } else {
        prix_modifies(lot, x, &enr, ticket, Some(session))?;
    }
    Ok(enr)
}

/// Lien d'encaissement d'un panier (idempotence, F-ENC-16).
pub(crate) fn lien_panier(commande: &str) -> String {
    format!("PANIER:{commande}")
}

/// Lien d'encaissement d'une commande de borne (TECH-RES-02).
pub(crate) fn lien_commande_table(commande_id: &str) -> String {
    format!("COMMANDE_TABLE:{commande_id}")
}

/// Lien d'encaissement d'une commande du site payée au retrait (F-WEB-03, TECH-RES-02).
pub(crate) fn lien_commande_web(commande_id: &str) -> String {
    format!("COMMANDE_WEB:{commande_id}")
}

/// Lien d'un crédit au TPE avec la correction qui l'utilise (F-PAI-04).
pub(crate) fn lien_remboursement(tentative: &str) -> String {
    format!("REMBOURSEMENT:{tentative}")
}

/// Ticket correctif prêt à sceller.
pub(crate) struct CorrectionPrete {
    pub(crate) ticket: TicketValide,
    pub(crate) correction: Correction,
}

/// Éprouve une correction **à blanc** : scellée dans un lot toujours abandonné, donc soumise à
/// tous les contrôles de la chaîne sans rien écrire ni consommer de numéro.
pub(crate) fn eprouver<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    prete: &CorrectionPrete,
) -> Result<(), ErreurNoyau> {
    x.operateur()?;
    let session = session_ouverte(c)?;
    let ctx = x.ticket(c, Some(prete.correction.clone()));
    let mut admise = false;
    let r = c.lot(|lot| {
        ecrire_ticket(lot, x, &prete.ticket, &ctx, session)?;
        admise = true;
        // Une erreur abandonne la transaction : c'est l'issue voulue d'un essai.
        Err::<(), _>(ErreurNoyau::Interdit("essai à blanc".to_owned()))
    });
    if admise { Ok(()) } else { r }
}

/// Seuil de baisse de prix (en points de base du prix du référentiel) au-delà duquel le JET
/// `PRIX_MODIFIE` est en gravité ALERTE (même défaut que `REMISE_SEUIL`, D-INA-06 : 20 %).
const SEUIL_BAISSE_PRIX_BP: i64 = 2_000;

/// JET `PRIX_MODIFIE` de chaque ligne vendue à un prix différent du référentiel, dans la
/// transaction du ticket (F-ENC-07, TECH-JET-01) : une seule entrée par ligne (prix final, tel
/// que recopié dans le canon avec `prix_reference`).
fn prix_modifies<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    enr: &EnregistrementScelle,
    ticket: &TicketValide,
    session: Option<RefSession>,
) -> Result<(), ErreurNoyau> {
    let mut par_ligne = std::collections::BTreeMap::new();
    for ev in ticket.evenements() {
        if let EvenementVente::PrixModifie {
            num,
            prix_reference,
            prix,
            motif,
        } = ev
        {
            par_ligne.insert(*num, (*prix_reference, *prix, motif.clone()));
        }
    }
    let document = objet_document(&RefDocument::depuis_enregistrement(enr));
    for (num, (reference, prix, motif)) in par_ligne {
        let Some(ligne) = ticket.lignes().iter().find(|l| l.num == num) else {
            continue;
        };
        let (reference, prix) = (reference.centimes(), prix.centimes());
        if reference == prix {
            continue;
        }
        let mut ev = lot
            .evenement(
                CodeJet::PrixModifie,
                &x.inst,
                &x.cfg.version,
                x.operateur.map(Operateur::reference),
                session.clone(),
            )
            .avec_ref(enr.reference(), RoleRef::Document)
            .avec_detail("ticket_ref", document.clone())
            .avec_detail("ligne", entier(u64::from(num)))
            .avec_detail("article", texte(ligne.description.code_article.as_str()))
            .avec_detail("prix_reference", ValeurCanonique::Entier(reference))
            .avec_detail("prix_applique", ValeurCanonique::Entier(prix))
            .avec_detail("motif", texte(motif.as_str()));
        let baisse = reference.saturating_sub(prix).saturating_mul(10_000);
        if reference > 0 && baisse > reference.saturating_mul(SEUIL_BAISSE_PRIX_BP) {
            ev.gravite = Gravite::Alerte;
        }
        lot.ecrire_jet(&ev, &x.meta())?;
    }
    Ok(())
}

/// Miroir JET `CONTRE_PASSATION` d'une annulation ou d'un retour, dans la transaction du ticket
/// correctif (D-INA-02, INA § 6.4.4, LEG-INALT-05). Gravité ALERTE pour un original de période
/// close.
fn miroir_contre_passation<M: ModeCloture>(
    lot: &mut Lot<'_, M>,
    x: &Ctx<'_>,
    enr: &EnregistrementScelle,
    corr: &Correction,
    session: Option<RefSession>,
) -> Result<EnregistrementScelle, ErreurNoyau> {
    let t = TicketCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
    let origine = RefEnregistrement {
        source_id: corr.origine.source_id.clone(),
        seq: corr.origine.seq,
        hash: corr.origine.hash,
    };
    let mut ev = lot
        .evenement(
            CodeJet::ContrePassation,
            &x.inst,
            &x.cfg.version,
            x.operateur.map(Operateur::reference),
            session,
        )
        .avec_ref(enr.reference(), RoleRef::MiroirDe)
        .avec_ref(origine, RoleRef::Origine)
        .avec_detail(
            "correction_ref",
            objet_document(&RefDocument::depuis_enregistrement(enr)),
        )
        .avec_detail("origine_ref", objet_document(&corr.origine))
        .avec_detail("nature", texte(t.nature.code()))
        .avec_detail("type_correction", texte(corr.type_correction.code()))
        .avec_detail("montant_ttc", ValeurCanonique::Entier(t.totaux.ttc))
        .avec_detail("motif_code", texte(&corr.motif_code))
        .avec_detail("motif", texte(corr.motif.as_deref().unwrap_or("AUCUN")))
        .avec_detail(
            "origine_periode_close",
            ValeurCanonique::Booleen(corr.origine_periode_close),
        );
    if corr.origine_periode_close {
        ev.gravite = Gravite::Alerte;
    }
    lot.ecrire_jet(&ev, &x.meta())
}

// F-COR-01 : Annulation totale.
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
// F-COR-02 : Retour partiel ligne à ligne.
pub(crate) fn preparer_annulation<M: ModeCloture>(
    c: &Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    motif_code: String,
    motif: Option<String>,
) -> Result<CorrectionPrete, ErreurNoyau> {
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
    Ok(CorrectionPrete {
        ticket: annulation,
        correction: corr,
    })
}

/// Retour partiel au prorata, cumul des retours antérieurs rejoué et vérifié (INV-INALT-06).
pub(crate) fn preparer_retour<M: ModeCloture>(
    c: &Chaine<M>,
    x: &Ctx<'_>,
    numero: &str,
    demandes: &[DemandeRetour],
    remboursements: &[ReglementSaisi],
    motif_code: String,
    motif: Option<String>,
) -> Result<CorrectionPrete, ErreurNoyau> {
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
    Ok(CorrectionPrete {
        ticket: retour,
        correction: corr,
    })
}

/// Demande de retour depuis l'IPC.
pub(crate) fn demande_retour(num: u32, quantite_milli: i64) -> Result<DemandeRetour, ErreurNoyau> {
    Ok(DemandeRetour {
        num,
        quantite: Quantite::depuis_milliemes(quantite_milli).map_err(metier)?,
    })
}

/// Clôture Z, en **un seul lot** (CL § 6.3) : fermeture d'office de la session ouverte (motif
/// `Z`, sans comptage, CL § 4.2) et son miroir `SESSION_FERMEE {forcee_par_z}`, Z, puis M et A en
/// cascade, puis miroir unique `CLOTURE_EFFECTUEE` (LEG-CLOT-01 à 05). Tout ou rien.
///
/// - Journée en retard (CL § 6.1) : le Z porte la journée de la plus ancienne opération non
///   clôturée ; les clôtures M / A devenues dues sont émises ensuite (lot de rattrapage).
/// - M en cascade le dernier jour du mois ; sinon la M est **différée** et émise par le
///   rattrapage à la première action du mois suivant, même si le dernier jour n'a pas de Z.
///   `cascade_mensuelle` (compatibilité IPC) force (`true`) ou interdit (`false`) la M immédiate.
// F-SES-06 : Z de source journalier.
pub(crate) fn cloture_z<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    cascade_mensuelle: Option<bool>,
) -> Result<Vec<ClotureScellee>, ErreurNoyau> {
    x.operateur()?;
    cloturer_journee(c, x, cascade_mensuelle, Declenchement::Manuel)
}

/// Corps commun du Z manuel ([`cloture_z`]) et du Z automatique ou de secours (CL § 5.2) :
/// même lot atomique, seul le `declenchement` change (recopié dans le Z et dans le miroir
/// `CLOTURE_EFFECTUEE`). L'opérateur peut être absent (« système »).
pub(crate) fn cloturer_journee<M: ModeCloture>(
    c: &mut Chaine<M>,
    x: &Ctx<'_>,
    cascade_mensuelle: Option<bool>,
    declenchement: Declenchement,
) -> Result<Vec<ClotureScellee>, ErreurNoyau> {
    let aujourd_hui = x.inst.date_metier;
    let jour = c
        .moteur
        .journee_a_clore()?
        .filter(|j| *j < aujourd_hui)
        .unwrap_or(aujourd_hui);
    let xj = x.pour_journee(jour);
    let mut clotures = rattraper(c, &xj, jour)?;
    let ctx_session = xj.session(c);
    let ctx_z = xj.cloture(declenchement);
    let ctx_cascade = xj.cloture(Declenchement::Cascade);
    let seuil = x.cfg.seuil_ecart;
    let du_lot = c.lot(|lot| {
        let fermeture = match lot.moteur()?.session_ouverte() {
            Some(_) => Some(lot.moteur()?.preparer_fermeture(
                ctx_session.clone(),
                MotifFermeture::Z,
                None,
                seuil,
                None,
            )?),
            None => None,
        };
        if let Some(f) = fermeture {
            let enr = lot.ajouter(&xj.meta(), |m, e, p, s| {
                Ok(m.sceller_fermeture(e, &f, p, s)?)
            })?;
            miroir_fermeture(lot, &xj, &f, &enr, true)?;
        }
        let mut faites = Vec::new();
        let z = lot.ajouter(&xj.meta(), |m, e, p, s| {
            let cl = m.preparer_z(e, jour, &ctx_z)?;
            Ok(m.sceller(e, &cl, p, s)?)
        })?;
        faites.push(ClotureScellee::depuis_enregistrement(&z).map_err(donnee)?);
        if cascade_mensuelle.unwrap_or(jour == jour.dernier_du_mois()) {
            let fin_exercice = lot.moteur()?.exercice().fin;
            let em = lot.ajouter(&xj.meta(), |m, e, p, s| {
                let cl = m.preparer_m(e, &ctx_cascade)?;
                Ok(m.sceller(e, &cl, p, s)?)
            })?;
            let mensuelle = ClotureScellee::depuis_enregistrement(&em).map_err(donnee)?;
            let fin_atteinte = mensuelle.cloture.date_fin == fin_exercice;
            faites.push(mensuelle);
            if fin_atteinte {
                // L'exercice suivant (s'il est configuré) est ouvert à l'observation de la A.
                let ea = lot.ajouter(&xj.meta(), |m, e, p, s| {
                    let cl = m.preparer_a(e, &ctx_cascade)?;
                    Ok(m.sceller(e, &cl, p, s)?)
                })?;
                faites.push(ClotureScellee::depuis_enregistrement(&ea).map_err(donnee)?);
            }
        }
        miroir_clotures(lot, &xj, &faites, declenchement.code())?;
        Ok(faites)
    })?;
    clotures.extend(du_lot);
    if jour < aujourd_hui {
        clotures.extend(rattraper(c, x, aujourd_hui)?);
    }
    Ok(clotures)
}

/// Code de motif optionnel.
pub(crate) fn code_motif(motif: Option<&str>) -> Result<Option<Code>, ErreurNoyau> {
    motif.map(Code::nouveau).transpose().map_err(metier)
}
