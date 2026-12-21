// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai : clés en mémoire, chaîne, moteur de clôture, tickets métier sans catalogue.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use tilo_domain::catalogue::{
    ArticleRef, CategorieTvaUntdid, CodeTaux, LigneResolue, NatureOperation, OriginePrix,
    PrixResolu, RegimeConsommation, RoleLigne, TauxResolu, Unite,
};
use tilo_domain::identifiants::ArticleId;
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement, ReglementSaisi};
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};
use tilo_domain::vente::{Panier, ReferenceDocument, TicketValide};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{
    ContexteVerification, EnregistrementScelle, EtatChaine, ParametresGenese, RapportVerification,
    genese, verifier_chaine,
};
use tilo_fiscal::cloture::{
    ClotureScellee, Declenchement, Exercice, Niveau, ParametresCloture,
    verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet, RefOperateur, VersionLogicielle, sceller_evenement};
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::politique::{PolitiqueVerification, RegistrePolitiques};
use tilo_fiscal::signature::{
    Signataire, SignataireEcdsaP384, SignataireMlDsa87, Verificateur, VerificateurEcdsaP384AwsLc,
    VerificateurMlDsa87AwsLc,
};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{
    Correction, Etablissement, FormeTicket, RefDocument, TicketCanonV1, TypeCorrection,
};
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_scellement::conversion::ContexteTicket;
use tilo_scellement::moteur::{ContexteCloture, ModeCloture, MoteurCloture, ParametresMoteur};

pub fn d(a: u16, m: u8, j: u8) -> DateMetier {
    DateMetier::nouvelle(a, m, j).unwrap()
}

pub fn h(date: DateMetier, hh: u8) -> Horodatage {
    Horodatage::depuis_rfc3339(&format!("{}T{hh:02}:00:00.000Z", date.en_texte())).unwrap()
}

pub fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "cd".repeat(64))).unwrap()
}

pub fn etablissement() -> Etablissement {
    Etablissement {
        siren: Siren::nouveau("123456789").unwrap(),
        siret: "12345678900017".to_owned(),
        nom: "Épicerie du Port".to_owned(),
        adresse: "2 quai du Port, 13002 Marseille".to_owned(),
    }
}

pub fn exercice() -> Exercice {
    Exercice {
        id: "2027".to_owned(),
        debut: d(2027, 1, 1),
        fin: d(2027, 2, 28),
    }
}

pub fn m(c: i64) -> Montant {
    Montant::depuis_centimes(c).unwrap()
}

pub fn code(s: &str) -> Code {
    Code::nouveau(s).unwrap()
}

/// Ligne résolue sans catalogue (valeurs recopiées).
pub fn article(code_article: &str, pu: i64, milli: i64, taux_bp: u16) -> LigneResolue {
    let code_taux = match taux_bp {
        2000 => CodeTaux::Normal,
        1000 => CodeTaux::Intermediaire,
        0 => CodeTaux::Zero,
        _ => CodeTaux::Reduit,
    };
    LigneResolue {
        article: ArticleRef {
            id: ArticleId::depuis_u128(u128::from(taux_bp) + 1000),
            version: 1,
        },
        code_article: code(code_article),
        libelle: Libelle::nouveau(code_article).unwrap(),
        categorie: code("DIVERS"),
        unite: if milli % 1000 == 0 {
            Unite::Piece
        } else {
            Unite::Kg
        },
        nature_operation: NatureOperation::Bien,
        quantite: Quantite::depuis_milliemes(milli).unwrap(),
        prix: PrixResolu {
            pu: m(pu),
            base: BasePrix::Ttc,
            origine: OriginePrix::Liste {
                liste: code("BASE"),
                version_prix: 1,
                palier: Quantite::ZERO,
            },
        },
        prix_barre: None,
        remises: vec![],
        taux: Some(TauxResolu {
            taux: TauxTva::depuis_points_de_base(taux_bp).unwrap(),
            code_taux,
            categorie: if taux_bp == 0 {
                CategorieTvaUntdid::Z
            } else {
                CategorieTvaUntdid::S
            },
            vatex: None,
            mention: None,
            classe: code("STANDARD"),
            regime: RegimeConsommation::AEmporter,
            version_regle: 1,
            version_taux: 1,
        }),
        role: RoleLigne::Article,
        pu_affiche: None,
    }
}

pub fn moyens() -> MoyensPaiement {
    let mp = |c: &str, f: FamilleMoyen, rendu: bool| MoyenPaiement {
        code: code(c),
        libelle: Libelle::nouveau(c).unwrap(),
        famille: f,
        rendu_autorise: rendu,
        remboursement_autorise: true,
        actif: true,
    };
    MoyensPaiement::nouveau(vec![
        mp("ESPECES", FamilleMoyen::Especes, true),
        mp("CB", FamilleMoyen::Electronique, false),
    ])
    .unwrap()
}

pub fn reglement(moyen: &str, c: i64) -> ReglementSaisi {
    ReglementSaisi {
        moyen: code(moyen),
        montant: m(c),
        ref_externe: None,
    }
}

pub fn vente(lignes: Vec<LigneResolue>, reglements: &[ReglementSaisi]) -> TicketValide {
    let mut p = Panier::nouveau(BasePrix::Ttc);
    for l in lignes {
        p.ajouter(l).unwrap();
    }
    p.valider(reglements, &moyens()).unwrap()
}

/// Panier de démonstration : 2 cafés (10 %), 1 bière (20 %), 1,5 kg de pommes (5,5 %).
pub fn vente_demo(reglements: &[ReglementSaisi]) -> TicketValide {
    vente(
        vec![
            article("CAFE", 250, 2000, 1000),
            article("BIERE", 500, 1000, 2000),
            article("POMMES", 349, 1500, 550),
        ],
        reglements,
    )
}

pub fn reference_domaine(r: &RefDocument) -> ReferenceDocument {
    ReferenceDocument(r.numero.clone())
}

pub fn correction(
    type_correction: TypeCorrection,
    origine: RefDocument,
    close: bool,
) -> Correction {
    Correction {
        type_correction,
        origine,
        motif_code: "ERREUR_SAISIE".to_owned(),
        motif: None,
        responsable: Some(RefOperateur {
            id: "RESP-1".to_owned(),
            nom_affiche: "Bob".to_owned(),
        }),
        origine_periode_close: close,
    }
}

pub fn contexte(
    source: &SourceId,
    date: DateMetier,
    correction: Option<Correction>,
) -> ContexteTicket {
    ContexteTicket {
        etablissement: etablissement(),
        poste: source.clone(),
        libelle_poste: "Caisse 1".to_owned(),
        operateur: Some(RefOperateur {
            id: "OP-1".to_owned(),
            nom_affiche: "Alice".to_owned(),
        }),
        session: None,
        horodatage: h(date, 10),
        tz_min: 60,
        date_metier: date,
        forme: FormeTicket::Ticket,
        correction,
        lien: None,
        client_ref: None,
        version_logicielle: version(),
        hors_ligne: false,
    }
}

pub struct Banc<M: ModeCloture> {
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
    pub source: SourceId,
    pub genese: Empreinte512,
    pub politique: PolitiqueVerification,
    pub trousseau: Trousseau,
    pub etat: EtatChaine,
    pub moteur: MoteurCloture<M>,
    pub enregistrements: Vec<EnregistrementScelle>,
}

impl<M: ModeCloture> Banc<M> {
    pub fn nouveau(source: &str, mise_en_service: DateMetier) -> Self {
        Self::avec_exercice(source, mise_en_service, exercice())
    }

    pub fn avec_exercice(source: &str, mise_en_service: DateMetier, exercice: Exercice) -> Self {
        let source = SourceId::nouveau(source).unwrap();
        let pq = SignataireMlDsa87::generer().unwrap();
        let cl = SignataireEcdsaP384::generer().unwrap();
        let mut trousseau = Trousseau::new();
        trousseau
            .ajouter(CleVerification::depuis_signataire(
                &pq,
                Some(source.clone()),
            ))
            .unwrap();
        trousseau
            .ajouter(CleVerification::depuis_signataire(
                &cl,
                Some(source.clone()),
            ))
            .unwrap();
        let genese = genese(&ParametresGenese {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: source.clone(),
            key_id_pq: pq.key_id(),
            key_id_cl: cl.key_id(),
            tete_source_precedente: None,
        })
        .unwrap();
        let politique = if source.mode() == Mode::Formation {
            PolitiqueVerification::pol_fr_ecole_2027_1()
        } else {
            PolitiqueVerification::pol_fr_2027_1()
        };
        let moteur = MoteurCloture::<M>::nouveau(
            source.clone(),
            ParametresMoteur {
                etablissement: etablissement(),
                exercice,
                mise_en_service,
                parametres: ParametresCloture {
                    fuseau: "Europe/Paris".to_owned(),
                    heure_coupure: "04:00".to_owned(),
                    version_param: 1,
                },
            },
        )
        .unwrap();
        Banc {
            etat: EtatChaine::depuis_genese(source.clone(), genese),
            pq,
            cl,
            source,
            genese,
            politique,
            trousseau,
            moteur,
            enregistrements: Vec::new(),
        }
    }

    pub fn signataires(&self) -> [&dyn Signataire; 2] {
        [&self.pq, &self.cl]
    }

    pub fn contexte(&self, date: DateMetier, correction: Option<Correction>) -> ContexteTicket {
        contexte(&self.source, date, correction)
    }
    /// Valide durablement (simulé) : avance la chaîne et informe le moteur.
    pub fn valider(&mut self, enr: EnregistrementScelle) -> EnregistrementScelle {
        self.etat.avancer(&enr, &self.politique).unwrap();
        self.moteur.observer(&enr).unwrap();
        self.enregistrements.push(enr.clone());
        enr
    }

    pub fn vendre(
        &mut self,
        t: &TicketValide,
        ctx: &ContexteTicket,
    ) -> (TicketCanonV1, EnregistrementScelle) {
        let (canon, enr) = self
            .moteur
            .sceller_vente(&self.etat, t, ctx, &self.politique, &self.signataires())
            .unwrap();
        (canon, self.valider(enr))
    }

    pub fn ctx_cloture(&self, date: DateMetier, declenchement: Declenchement) -> ContexteCloture {
        ContexteCloture {
            declenchement,
            operateur: None,
            // Chronologie de la chaîne (TECH-HORO-01) : une clôture en cascade est émise juste avant
            // l'écriture qui la déclenche (ventes du banc à 10 h, connexions à 8 h) ; un Z manuel
            // est fait en fin de journée.
            horodatage: match declenchement {
                Declenchement::Cascade => h(date, 9),
                _ => h(date, 22),
            },
            tz_min: 60,
            version_logicielle: version(),
            referentiel_hash: None,
        }
    }

    pub fn z(&mut self, date: DateMetier) -> ClotureScellee {
        let ctx = self.ctx_cloture(date, Declenchement::Manuel);
        let c = self.moteur.preparer_z(&self.etat, date, &ctx).unwrap();
        let enr = self
            .moteur
            .sceller(&self.etat, &c, &self.politique, &self.signataires())
            .unwrap();
        ClotureScellee::depuis_enregistrement(&self.valider(enr)).unwrap()
    }

    pub fn m(&mut self, date: DateMetier) -> ClotureScellee {
        let ctx = self.ctx_cloture(date, Declenchement::Cascade);
        let c = self.moteur.preparer_m(&self.etat, &ctx).unwrap();
        let enr = self
            .moteur
            .sceller(&self.etat, &c, &self.politique, &self.signataires())
            .unwrap();
        ClotureScellee::depuis_enregistrement(&self.valider(enr)).unwrap()
    }

    pub fn a(&mut self, date: DateMetier) -> ClotureScellee {
        let ctx = self.ctx_cloture(date, Declenchement::Cascade);
        let c = self.moteur.preparer_a(&self.etat, &ctx).unwrap();
        let enr = self
            .moteur
            .sceller(&self.etat, &c, &self.politique, &self.signataires())
            .unwrap();
        ClotureScellee::depuis_enregistrement(&self.valider(enr)).unwrap()
    }

    /// Événement JET `CONNEXION` daté de `date` (hors activité : il peut précéder une M différée).
    pub fn jet(&mut self, date: DateMetier) -> EnregistrementScelle {
        let mut ev = EvenementJet::nouveau(
            CodeJet::Connexion,
            h(date, 8),
            date,
            self.source.clone(),
            "Caisse 1",
            version(),
        )
        .avec_detail("methode", ValeurCanonique::chaine("PIN"))
        .avec_detail("role_effectif", ValeurCanonique::chaine("CAISSIER"))
        .avec_detail("terminal", ValeurCanonique::chaine("Caisse 1"));
        ev.tz_min = 60;
        let enr = sceller_evenement(&self.etat, &ev, &self.politique, &self.signataires()).unwrap();
        self.valider(enr)
    }

    /// Recalcule chaque clôture de la chaîne avec le code normatif de `tilo-fiscal` (celui de
    /// `tilo-verify` et de l'ingestion) : Z depuis sa couverture, M depuis ses Z, A depuis ses M.
    pub fn verifier_clotures(&self) {
        let mut faites: Vec<ClotureScellee> = Vec::new();
        for e in &self.enregistrements {
            if e.en_tete.type_enr != tilo_fiscal::numerotation::TypeEnr::CLOTURE {
                continue;
            }
            let c = ClotureScellee::depuis_enregistrement(e).unwrap();
            let niveau = c.cloture.niveau;
            let precedente = faites.iter().rev().find(|x| x.cloture.niveau == niveau);
            let ecarts = match niveau {
                Niveau::J => verifier_z(&c, &self.couverts(&c), precedente),
                Niveau::M | Niveau::A => {
                    let inferieur = if niveau == Niveau::M {
                        Niveau::J
                    } else {
                        Niveau::M
                    };
                    let liste = &c.cloture.inclusions.as_ref().unwrap().0;
                    let inclus: Vec<ClotureScellee> = faites
                        .iter()
                        .filter(|x| x.cloture.niveau == inferieur && liste.contains(&x.inclusion()))
                        .cloned()
                        .collect();
                    verifier_cloture_superieure(&c, &inclus, precedente)
                }
            };
            assert_eq!(
                ecarts,
                vec![],
                "clôture {niveau:?} n° {}",
                c.cloture.numero_niveau
            );
            faites.push(c);
        }
    }

    /// Enregistrements couverts par un Z (intervalle de sa couverture).
    pub fn couverts(&self, z: &ClotureScellee) -> Vec<EnregistrementScelle> {
        let c = z.cloture.couverture.as_ref().unwrap();
        self.enregistrements
            .iter()
            .filter(|e| e.en_tete.seq >= c.seq_debut && e.en_tete.seq <= c.seq_fin)
            .cloned()
            .collect()
    }

    pub fn verifier_chaine(&self, enregistrements: &[EnregistrementScelle]) -> RapportVerification {
        let verificateurs: [&dyn Verificateur; 2] =
            [&VerificateurMlDsa87AwsLc, &VerificateurEcdsaP384AwsLc];
        let politiques = RegistrePolitiques::par_defaut();
        let contexte = ContexteVerification {
            politiques: &politiques,
            trousseau: &self.trousseau,
            verificateurs: &verificateurs,
        };
        verifier_chaine(
            &EtatChaine::depuis_genese(self.source.clone(), self.genese),
            enregistrements,
            &contexte,
            None,
        )
    }
}
