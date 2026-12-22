// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai du noyau : horloge manuelle, catalogue fixe, opérateurs, clés en mémoire,
//! bases dans un répertoire temporaire ; PKI et serveur réel pour la synchronisation.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use tilo_domain::catalogue::{
    ArticleRef, CategorieTvaUntdid, CodeTaux, LigneResolue, NatureOperation, OriginePrix,
    PrixResolu, RegimeConsommation, RoleLigne, TauxResolu, Unite,
};
use tilo_domain::identifiants::ArticleId;
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement};
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{
    ClotureScellee, Exercice, Niveau, ParametresCloture, verifier_cloture_superieure, verifier_z,
};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{EvenementJet, RoleRef, VersionLogicielle};
use tilo_fiscal::numerotation::{Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Etablissement, NatureTicket, TicketCanonV1};
use tilo_poste_noyau::ipc::{ComptageDto, CoupureDto, ReglementDto};
use tilo_poste_noyau::{
    AuthentificateurMemoire, CatalogueFixe, ConfigPoste, DemandeSuccesseur, HorlogeManuelle,
    InstantPoste, Operateur, PosteNoyau, RoleOperateur, Services, SignatairesLogiciels,
    designer_successeur,
};
use tilo_store_local::{OptionsOuverture, StoreLocal, nom_fichier};

pub const POSTE: &str = "P-E01-P01";
pub const FORMATION: &str = "F-E01-P01";

pub fn d(a: u16, m: u8, j: u8) -> DateMetier {
    DateMetier::nouvelle(a, m, j).unwrap()
}

/// Instant à `hh:mm` UTC de la journée `date` (journée commerciale = date).
pub fn instant(date: DateMetier, hh: u8, mm: u8) -> InstantPoste {
    InstantPoste {
        horodatage: Horodatage::depuis_rfc3339(&format!(
            "{}T{hh:02}:{mm:02}:00.000Z",
            date.en_texte()
        ))
        .unwrap(),
        tz_min: 60,
        date_metier: date,
    }
}

pub fn version(v: &str) -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("{v}+{}", "ab".repeat(64))).unwrap()
}

fn code(s: &str) -> Code {
    Code::nouveau(s).unwrap()
}

fn m(c: i64) -> Montant {
    Montant::depuis_centimes(c).unwrap()
}

/// Article de catalogue (ligne résolue sans promotion).
pub fn article(code_article: &str, id: u128, pu: i64, taux_bp: u16, unite: Unite) -> LigneResolue {
    let code_taux = match taux_bp {
        2000 => CodeTaux::Normal,
        1000 => CodeTaux::Intermediaire,
        _ => CodeTaux::Reduit,
    };
    LigneResolue {
        article: ArticleRef {
            id: ArticleId::depuis_u128(id),
            version: 1,
        },
        code_article: code(code_article),
        libelle: Libelle::nouveau(code_article).unwrap(),
        categorie: code("DIVERS"),
        unite,
        nature_operation: NatureOperation::Bien,
        quantite: Quantite::UNE,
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
            categorie: CategorieTvaUntdid::S,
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

pub fn catalogue() -> CatalogueFixe {
    CatalogueFixe::nouveau()
        .avec(article("CAFE", 0x1001, 250, 1000, Unite::Piece))
        .avec(article("BIERE", 0x1002, 500, 2000, Unite::Piece))
        .avec(article("POMMES", 0x1003, 349, 550, Unite::Kg))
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

pub fn esp(c: i64) -> ReglementDto {
    ReglementDto {
        moyen: "ESPECES".to_owned(),
        montant: c,
        ref_externe: None,
    }
}

pub fn cb(c: i64) -> ReglementDto {
    ReglementDto {
        moyen: "CB".to_owned(),
        montant: c,
        ref_externe: Some("AUTO-1".to_owned()),
    }
}

/// Fond de 100 € (5 billets de 20 €).
pub fn fond() -> ComptageDto {
    ComptageDto {
        coupures: vec![CoupureDto {
            valeur: 2000,
            nombre: 5,
        }],
        autres: BTreeMap::new(),
    }
}

pub struct Banc {
    pub dir: tempfile::TempDir,
    pub horloge: Arc<HorlogeManuelle>,
    pub signataires: Arc<SignatairesLogiciels>,
    pub signataires_formation: Arc<SignatairesLogiciels>,
    pub version: VersionLogicielle,
}

impl Banc {
    pub fn nouveau() -> Self {
        Banc {
            dir: tempfile::tempdir().unwrap(),
            horloge: Arc::new(HorlogeManuelle::nouvelle(instant(d(2027, 1, 4), 8, 0))),
            signataires: Arc::new(SignatairesLogiciels::generer().unwrap()),
            signataires_formation: Arc::new(SignatairesLogiciels::generer().unwrap()),
            version: version("0.1.0"),
        }
    }

    pub fn regler(&self, date: DateMetier, hh: u8, mm: u8) {
        self.horloge.regler(instant(date, hh, mm)).unwrap();
    }

    pub fn config(&self) -> ConfigPoste {
        ConfigPoste {
            repertoire: self.dir.path().to_path_buf(),
            source: SourceId::nouveau(POSTE).unwrap(),
            source_formation: SourceId::nouveau(FORMATION).unwrap(),
            libelle_poste: "Caisse 1".to_owned(),
            etab_id: "E01".to_owned(),
            etablissement: Etablissement {
                siren: Siren::nouveau("123456789").unwrap(),
                siret: "12345678900017".to_owned(),
                nom: "Épicerie du Port".to_owned(),
                adresse: "2 quai du Port, 13002 Marseille".to_owned(),
            },
            exercice: Exercice {
                id: "2027".to_owned(),
                debut: d(2027, 1, 1),
                fin: d(2027, 2, 28),
            },
            exercices_suivants: vec![Exercice {
                id: "2027-2028".to_owned(),
                debut: d(2027, 3, 1),
                fin: d(2028, 2, 29),
            }],
            mise_en_service: d(2027, 1, 4),
            parametres_cloture: ParametresCloture {
                fuseau: "Europe/Paris".to_owned(),
                heure_coupure: "04:00".to_owned(),
                version_param: 1,
            },
            version: self.version.clone(),
            justification_version: Some("ATTESTATION-TEST-1".to_owned()),
            moyens: moyens(),
            seuil_ecart: 1_000,
        }
    }

    pub fn services(&self) -> Services {
        let auth = AuthentificateurMemoire::nouveau()
            .avec(
                Operateur {
                    id: "OP-1".to_owned(),
                    nom_affiche: "Alice".to_owned(),
                    role: RoleOperateur::Caissier,
                },
                "1234",
            )
            .avec(
                Operateur {
                    id: "RESP-1".to_owned(),
                    nom_affiche: "Bob".to_owned(),
                    role: RoleOperateur::Responsable,
                },
                "9999",
            );
        Services {
            horloge: self.horloge.clone(),
            authentificateur: Arc::new(auth),
            catalogue: Arc::new(catalogue()),
            signataires: self.signataires.clone(),
            signataires_formation: self.signataires_formation.clone(),
        }
    }

    pub fn demarrer(&self) -> PosteNoyau {
        PosteNoyau::demarrer(self.config(), self.services()).unwrap()
    }

    /// Désigne la source successeur du poste, sur accord du responsable, puis la démarre.
    pub fn demarrer_successeur(&self) -> (SourceId, PosteNoyau) {
        let s = designer_successeur(
            &DemandeSuccesseur {
                repertoire: self.dir.path(),
                source: &SourceId::nouveau(POSTE).unwrap(),
                maintenant_ms: 50,
                enrole: None,
            },
            self.services().authentificateur.as_ref(),
            "RESP-1",
            "9999",
        )
        .unwrap();
        let p = PosteNoyau::demarrer(self.config_de(&s), self.services()).unwrap();
        (s, p)
    }

    /// Configuration du poste avec une autre source réelle.
    pub fn config_de(&self, source: &SourceId) -> ConfigPoste {
        ConfigPoste {
            source: source.clone(),
            ..self.config()
        }
    }

    pub fn chemin(&self, source: &str) -> PathBuf {
        self.dir
            .path()
            .join(nom_fichier(&SourceId::nouveau(source).unwrap()))
    }

    /// Relit une chaîne (le noyau doit être arrêté : verrou exclusif), après vérification
    /// complète par `tilo-store-local`.
    pub fn relire(&self, source: &str) -> Vec<EnregistrementScelle> {
        let id = SourceId::nouveau(source).unwrap();
        let store =
            StoreLocal::ouvrir(&self.chemin(source), id.mode(), OptionsOuverture::default())
                .unwrap();
        store
            .lire_chaine(&id, Seq::depuis_lecture(1).unwrap(), usize::MAX)
            .unwrap()
    }
}

/// Code du JET miroir attendu pour un enregistrement métier (INA § 6.3, D-INA-02).
fn miroir_attendu(e: &EnregistrementScelle) -> Option<&'static str> {
    let t = &e.en_tete.type_enr;
    if *t == TypeEnr::SESSION_OUVERTURE {
        Some("SESSION_OUVERTE")
    } else if *t == TypeEnr::SESSION_FERMETURE {
        Some("SESSION_FERMEE")
    } else if *t == TypeEnr::MOUVEMENT_ESPECES {
        Some("MOUVEMENT_ESPECES")
    } else if *t == TypeEnr::CLOTURE {
        Some("CLOTURE_EFFECTUEE")
    } else if *t == TypeEnr::TICKET {
        let n = TicketCanonV1::depuis_enregistrement(e).unwrap().nature;
        matches!(n, NatureTicket::Annulation | NatureTicket::Retour).then_some("CONTRE_PASSATION")
    } else {
        None
    }
}

fn reflete(ev: &EvenementJet, e: &EnregistrementScelle) -> bool {
    ev.refs.iter().any(|r| {
        r.role == RoleRef::MiroirDe
            && r.reference.seq == e.en_tete.seq
            && r.reference.hash == e.hash
    })
}

/// INV-INALT-04 : chaque enregistrement à miroir est suivi **immédiatement** de son miroir JET
/// (pour une clôture : après la cascade de clôtures qu'il résume), qui le cite `MIROIR_DE`.
pub fn verifier_miroirs(enrs: &[EnregistrementScelle]) {
    for (i, e) in enrs.iter().enumerate() {
        let Some(code) = miroir_attendu(e) else {
            continue;
        };
        let suivant = enrs[i + 1..]
            .iter()
            .find(|x| {
                x.en_tete.type_enr != TypeEnr::CLOTURE || e.en_tete.type_enr != TypeEnr::CLOTURE
            })
            .unwrap_or_else(|| panic!("miroir {code} absent après seq {}", e.en_tete.seq));
        if e.en_tete.type_enr != TypeEnr::CLOTURE {
            assert_eq!(suivant.en_tete.seq.get(), e.en_tete.seq.get() + 1);
        }
        assert_eq!(
            suivant.en_tete.type_enr,
            TypeEnr::JET,
            "seq {}",
            e.en_tete.seq
        );
        let ev = EvenementJet::depuis_canon(&suivant.canon).unwrap();
        assert_eq!(ev.code.nom(), code, "miroir de seq {}", e.en_tete.seq);
        assert!(reflete(&ev, e), "{code} ne cite pas seq {}", e.en_tete.seq);
    }
}

/// Recalcule chaque clôture avec le code normatif de `tilo-fiscal` (celui de `tilo-verify`) :
/// Z depuis sa couverture, M depuis ses Z, A depuis ses M.
pub fn verifier_clotures(enrs: &[EnregistrementScelle]) -> Vec<ClotureScellee> {
    let mut faites: Vec<ClotureScellee> = Vec::new();
    for e in enrs
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
    {
        let c = ClotureScellee::depuis_enregistrement(e).unwrap();
        let niveau = c.cloture.niveau;
        let precedente = faites.iter().rev().find(|x| x.cloture.niveau == niveau);
        let ecarts = match niveau {
            Niveau::J => {
                let cov = c.cloture.couverture.as_ref().unwrap();
                let couverts: Vec<EnregistrementScelle> = enrs
                    .iter()
                    .filter(|x| x.en_tete.seq >= cov.seq_debut && x.en_tete.seq <= cov.seq_fin)
                    .cloned()
                    .collect();
                if let Some(p) = precedente {
                    assert_eq!(
                        cov.seq_debut.get(),
                        p.reference.seq.get() + 1,
                        "INV-CLO-02 : couverture contiguë depuis le Z précédent"
                    );
                }
                verifier_z(&c, &couverts, precedente)
            }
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
    faites
}

/// Codes des événements JET d'une suite d'enregistrements.
pub fn codes_jet(enrs: &[EnregistrementScelle]) -> Vec<String> {
    enrs.iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::JET)
        .map(|e| {
            EvenementJet::depuis_canon(&e.canon)
                .unwrap()
                .code
                .nom()
                .to_owned()
        })
        .collect()
}

/// Événements JET d'une suite d'enregistrements.
pub fn jets(enrs: &[EnregistrementScelle]) -> Vec<EvenementJet> {
    enrs.iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::JET)
        .map(|e| EvenementJet::depuis_canon(&e.canon).unwrap())
        .collect()
}

pub fn mode_de(enrs: &[EnregistrementScelle]) -> Vec<Mode> {
    enrs.iter().map(|e| e.en_tete.source_id.mode()).collect()
}
