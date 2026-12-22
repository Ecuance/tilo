// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Miroirs JET obligatoires (D-INA-02, INA § 6.3 et § 6.4) écrits **dans la transaction** de
//! l'opération : `CLE_ENROLEMENT`, `SESSION_OUVERTE`, `MOUVEMENT_ESPECES`, `CONTRE_PASSATION`
//! (annulation et retour), `SESSION_FERMEE` (comptée et forcée par le Z), `CLOTURE_EFFECTUEE` ;
//! contenu de chaque miroir ; atomicité : un échec de signature du miroir n'écrit ni le miroir ni
//! l'opération, et ne consomme aucun numéro (CLAUDE.md règle 8).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use commun::*;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::jet::{EvenementJet, Gravite, RoleRef, verifier_journal};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::signature::{
    AlgId, ErreurSignature, KeyId, Signataire, SignataireEcdsaP384, SignataireMlDsa87,
};
use tilo_poste_noyau::ipc::{ComptageDto, CoupureDto, LigneRetourDto, NatureMouvementDto};
use tilo_poste_noyau::{JeuSignataires, PosteNoyau};

fn txt(s: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(s)
}

/// Événement JET qui suit immédiatement l'enregistrement de type `type_enr` numéro `rang`.
fn miroir_de(
    enrs: &[EnregistrementScelle],
    type_enr: &TypeEnr,
    rang: usize,
) -> (EnregistrementScelle, EvenementJet) {
    let (i, e) = enrs
        .iter()
        .enumerate()
        .filter(|(_, e)| e.en_tete.type_enr == *type_enr)
        .nth(rang)
        .unwrap();
    let suivant = &enrs[i + 1];
    assert_eq!(suivant.en_tete.type_enr, TypeEnr::JET);
    (
        e.clone(),
        EvenementJet::depuis_canon(&suivant.canon).unwrap(),
    )
}

fn detail<'a>(ev: &'a EvenementJet, cle: &str) -> &'a ValeurCanonique {
    ev.details
        .get(cle)
        .unwrap_or_else(|| panic!("détail {cle} absent de {}", ev.code.nom()))
}

#[test]
fn chaque_operation_porte_son_miroir_dans_la_meme_transaction() {
    let b = Banc::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    b.regler(d(2027, 1, 4), 8, 30);
    p.ouvrir_session(fond()).unwrap();
    b.regler(d(2027, 1, 4), 9, 0);
    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v1 = p.valider(&[esp(500)]).unwrap();
    p.ajouter_ligne("BIERE", 2000).unwrap();
    let v2 = p.valider(&[cb(1000)]).unwrap();
    p.annuler(&v2.numero, "ERREUR_SAISIE", None).unwrap();
    p.retourner(
        &v1.numero,
        &[LigneRetourDto {
            num: 1,
            quantite_milli: 1000,
        }],
        &[esp(-250)],
        "RETOUR_CLIENT",
        Some("café froid".to_owned()),
    )
    .unwrap();
    p.mouvement_especes(
        NatureMouvementDto::Prelevement,
        5000,
        "COFFRE",
        None,
        Some("PIECE-7".to_owned()),
    )
    .unwrap();
    // Fermeture comptée : 52,50 € comptés pour 52,50 € attendus (100 + 2,50 − 50).
    let compte = ComptageDto {
        coupures: vec![
            CoupureDto {
                valeur: 2000,
                nombre: 2,
            },
            CoupureDto {
                valeur: 1000,
                nombre: 1,
            },
            CoupureDto {
                valeur: 200,
                nombre: 1,
            },
            CoupureDto {
                valeur: 50,
                nombre: 1,
            },
        ],
        autres: BTreeMap::from([("CB".to_owned(), 0)]),
    };
    let f = p.fermer_session(compte, None).unwrap();
    assert_eq!((f.attendu, f.ecart), (5250, Some(0)));
    // Nouvelle session : fond de 100 € pour 52,50 € comptés à la fermeture précédente.
    p.ouvrir_session(fond()).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[esp(250)]).unwrap();
    // Z : la session ouverte est fermée d'office (SESSION_FERMEE forcee_par_z).
    b.regler(d(2027, 1, 4), 20, 0);
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);

    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
    assert_eq!(verifier_journal(&enrs, 120_000), vec![]);

    // CLE_ENROLEMENT : premier enregistrement, deux clés (ML-DSA-87 et ECDSA P-384).
    let premier = EvenementJet::depuis_canon(&enrs[0].canon).unwrap();
    assert_eq!(premier.code.nom(), "CLE_ENROLEMENT");
    assert_eq!(detail(&premier, "source"), &txt(POSTE));
    let ValeurCanonique::Tableau(cles) = detail(&premier, "key_ids") else {
        panic!("key_ids");
    };
    assert_eq!(cles.len(), 2);

    // SESSION_OUVERTE : fond, dénominations, écart avec la fermeture précédente.
    let (o1, ev) = miroir_de(&enrs, &TypeEnr::SESSION_OUVERTURE, 0);
    assert_eq!(ev.code.nom(), "SESSION_OUVERTE");
    assert_eq!(ev.session.as_ref().unwrap().seq, o1.en_tete.seq);
    assert_eq!(
        detail(&ev, "numero_session"),
        &ValeurCanonique::Entier(i64::try_from(o1.en_tete.seq.get()).unwrap())
    );
    assert_eq!(detail(&ev, "fond_total"), &ValeurCanonique::Entier(10_000));
    assert_eq!(
        detail(&ev, "ecart_avec_fermeture_precedente"),
        &txt("SANS_COMPTAGE_PRECEDENT")
    );
    assert_eq!(ev.gravite, Gravite::Info);
    let (_, ev) = miroir_de(&enrs, &TypeEnr::SESSION_OUVERTURE, 1);
    assert_eq!(
        detail(&ev, "ecart_avec_fermeture_precedente"),
        &ValeurCanonique::Entier(10_000 - 5250)
    );
    assert_eq!(ev.gravite, Gravite::Alerte, "écart de fond signalé");

    // CONTRE_PASSATION : annulation puis retour, références à l'original et à la correction.
    let corrections: Vec<_> = enrs
        .iter()
        .enumerate()
        .filter(|(_, e)| e.en_tete.type_enr == TypeEnr::JET)
        .map(|(i, e)| (i, EvenementJet::depuis_canon(&e.canon).unwrap()))
        .filter(|(_, ev)| ev.code.nom() == "CONTRE_PASSATION")
        .collect();
    assert_eq!(corrections.len(), 2);
    let (i, annul) = &corrections[0];
    assert_eq!(detail(annul, "nature"), &txt("ANNULATION"));
    assert_eq!(detail(annul, "type_correction"), &txt("ANNULATION_TOTALE"));
    assert_eq!(
        detail(annul, "montant_ttc"),
        &ValeurCanonique::Entier(-1000)
    );
    assert_eq!(detail(annul, "motif_code"), &txt("ERREUR_SAISIE"));
    assert_eq!(
        detail(annul, "origine_periode_close"),
        &ValeurCanonique::Booleen(false)
    );
    let ValeurCanonique::Objet(origine) = detail(annul, "origine_ref") else {
        panic!("origine_ref");
    };
    assert_eq!(origine.get("numero"), Some(&txt(&v2.numero)));
    assert!(
        annul
            .refs
            .iter()
            .any(|r| r.role == RoleRef::Origine && r.reference.seq.get() == v2.seq)
    );
    assert!(
        annul
            .refs
            .iter()
            .any(|r| r.role == RoleRef::MiroirDe && r.reference.hash == enrs[i - 1].hash)
    );
    let (_, retour) = &corrections[1];
    assert_eq!(detail(retour, "nature"), &txt("RETOUR"));
    assert_eq!(detail(retour, "type_correction"), &txt("RETOUR_PARTIEL"));
    assert_eq!(
        detail(retour, "montant_ttc"),
        &ValeurCanonique::Entier(-250)
    );
    assert_eq!(detail(retour, "motif"), &txt("café froid"));

    // MOUVEMENT_ESPECES.
    let (m, ev) = miroir_de(&enrs, &TypeEnr::MOUVEMENT_ESPECES, 0);
    assert_eq!(ev.code.nom(), "MOUVEMENT_ESPECES");
    assert_eq!(detail(&ev, "nature"), &txt("PRELEVEMENT"));
    assert_eq!(detail(&ev, "montant"), &ValeurCanonique::Entier(5000));
    assert_eq!(detail(&ev, "justificatif_ref"), &txt("PIECE-7"));
    assert!(
        ev.refs
            .iter()
            .any(|r| r.role == RoleRef::MiroirDe && r.reference.seq == m.en_tete.seq)
    );

    // SESSION_FERMEE : comptée (sans écart), puis forcée par le Z (alerte, sans comptage).
    let (_, ev) = miroir_de(&enrs, &TypeEnr::SESSION_FERMETURE, 0);
    assert_eq!(ev.code.nom(), "SESSION_FERMEE");
    assert_eq!(
        detail(&ev, "comptage_effectue"),
        &ValeurCanonique::Booleen(true)
    );
    assert_eq!(
        detail(&ev, "forcee_par_z"),
        &ValeurCanonique::Booleen(false)
    );
    assert_eq!(ev.gravite, Gravite::Info);
    let ValeurCanonique::Tableau(attendus) = detail(&ev, "attendu") else {
        panic!("attendu");
    };
    assert!(attendus.contains(&ValeurCanonique::objet([
        ("moyen", txt("ESPECES")),
        ("montant", ValeurCanonique::Entier(5250)),
    ])));
    let (_, ev) = miroir_de(&enrs, &TypeEnr::SESSION_FERMETURE, 1);
    assert_eq!(
        detail(&ev, "comptage_effectue"),
        &ValeurCanonique::Booleen(false)
    );
    assert_eq!(detail(&ev, "forcee_par_z"), &ValeurCanonique::Booleen(true));
    assert_eq!(ev.gravite, Gravite::Alerte);
    // La fermeture forcée, son miroir, le Z et CLOTURE_EFFECTUEE se suivent (CL § 6.3).
    let types: Vec<String> = enrs
        .iter()
        .rev()
        .take(5)
        .map(|e| e.en_tete.type_enr.as_str().to_owned())
        .collect();
    assert_eq!(
        types,
        ["JET", "JET", "CLOTURE", "JET", "SESSION_FERMETURE"],
        "ARRET, CLOTURE_EFFECTUEE, Z, SESSION_FERMEE, fermeture"
    );
}

/// Signataire de test dont le budget de signatures peut être épuisé (signataire indisponible).
struct Compte<S> {
    s: S,
    budget: Arc<AtomicI64>,
}

impl<S: Signataire> Signataire for Compte<S> {
    fn alg_id(&self) -> AlgId {
        self.s.alg_id()
    }
    fn key_id(&self) -> KeyId {
        self.s.key_id()
    }
    fn spki_der(&self) -> &[u8] {
        self.s.spki_der()
    }
    fn signer(&self, tbs: &[u8]) -> Result<Vec<u8>, ErreurSignature> {
        let reste = self.budget.load(Ordering::SeqCst);
        if reste == 0 {
            return Err(ErreurSignature::Echec {
                alg: self.s.alg_id(),
                detail: "signataire indisponible (test)".to_owned(),
            });
        }
        if reste > 0 {
            self.budget.store(reste - 1, Ordering::SeqCst);
        }
        self.s.signer(tbs)
    }
}

struct JeuDefaillant {
    pq: Compte<SignataireMlDsa87>,
    cl: Compte<SignataireEcdsaP384>,
}

impl JeuSignataires for JeuDefaillant {
    fn pq(&self) -> &dyn Signataire {
        &self.pq
    }
    fn cl(&self) -> &dyn Signataire {
        &self.cl
    }
}

fn seq_tete(p: &PosteNoyau) -> u64 {
    p.etat().unwrap().reel.tete.seq
}

// TECH-JET-02 : sans JET scellé, l'opération sensible n'est pas écrite.
#[test]
fn un_miroir_non_signe_annule_l_operation() {
    let b = Banc::nouveau();
    let budget = Arc::new(AtomicI64::new(-1)); // illimité
    let jeu = Arc::new(JeuDefaillant {
        pq: Compte {
            s: SignataireMlDsa87::generer().unwrap(),
            budget: budget.clone(),
        },
        cl: Compte {
            s: SignataireEcdsaP384::generer().unwrap(),
            budget: budget.clone(),
        },
    });
    let mut services = b.services();
    services.signataires = jeu;
    let p = PosteNoyau::demarrer(b.config(), services).unwrap();
    p.connecter("OP-1", "1234").unwrap();

    // Deux signatures (opération) puis panne : le miroir ne peut pas être scellé.
    let avant = seq_tete(&p);
    budget.store(2, Ordering::SeqCst);
    assert!(p.ouvrir_session(fond()).is_err());
    assert_eq!(seq_tete(&p), avant, "ni ouverture ni miroir");
    assert!(p.etat().unwrap().reel.session.is_none());
    budget.store(-1, Ordering::SeqCst);
    p.ouvrir_session(fond()).unwrap();
    assert_eq!(
        seq_tete(&p),
        avant + 2,
        "ouverture + miroir, numéros contigus"
    );

    p.ajouter_ligne("CAFE", 1000).unwrap();
    let v = p.valider(&[esp(250)]).unwrap();
    for operation in ["annulation", "mouvement", "fermeture"] {
        let avant = seq_tete(&p);
        budget.store(2, Ordering::SeqCst);
        let r = match operation {
            "annulation" => p.annuler(&v.numero, "ERREUR_SAISIE", None).map(|_| ()),
            "mouvement" => p
                .mouvement_especes(NatureMouvementDto::Apport, 1000, "MONNAIE", None, None)
                .map(|_| ()),
            _ => p
                .fermer_session(fond(), Some("TEST".to_owned()))
                .map(|_| ()),
        };
        assert!(r.is_err(), "{operation} sans miroir refusée");
        assert_eq!(seq_tete(&p), avant, "{operation} : rien d'écrit");
        budget.store(-1, Ordering::SeqCst);
    }
    // Clôture : fermeture forcée + miroir + Z + CLOTURE_EFFECTUEE ; panne au dernier miroir.
    let avant = seq_tete(&p);
    budget.store(6, Ordering::SeqCst);
    assert!(p.cloture_z(None).is_err());
    assert_eq!(seq_tete(&p), avant, "ni fermeture, ni Z, ni miroirs");
    assert!(
        p.etat().unwrap().reel.session.is_some(),
        "session toujours ouverte"
    );
    budget.store(-1, Ordering::SeqCst);
    assert!(p.annuler(&v.numero, "ERREUR_SAISIE", None).is_ok());
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
    drop(p);
    let enrs = b.relire(POSTE);
    verifier_miroirs(&enrs);
    verifier_clotures(&enrs);
}
