// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Référentiel de **développement** : opérateurs, articles et moyens de paiement codés en dur,
//! en attendant le référentiel local synchronisé (catalogue `InstantaneCatalogue`, PIN dérivés
//! avec verrouillage, D-STO-09). L'IHM affiche « référentiel de développement » tant qu'il est
//! branché. Aucun calcul ici : prix et taux sont des **données** résolues ensuite par
//! `tilo-domain` via le noyau.

use tilo_domain::catalogue::{
    ArticleRef, CategorieTvaUntdid, CodeTaux, LigneResolue, NatureOperation, OriginePrix,
    PrixResolu, RegimeConsommation, RoleLigne, TauxResolu, Unite,
};
use tilo_domain::identifiants::ArticleId;
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement};
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};
use tilo_poste_noyau::{AuthentificateurMemoire, CatalogueFixe, Operateur, RoleOperateur};

use crate::contrat::{VueMoyen, VueOperateurConnu};

/// Nature du référentiel branché, affichée par l'IHM.
pub const NATURE_REFERENTIEL: &str = "DEVELOPPEMENT";

struct ArticleDev {
    code: &'static str,
    id: u128,
    libelle: &'static str,
    categorie: &'static str,
    pu: i64,
    taux_bp: u16,
    unite: Unite,
}

const ARTICLES: &[ArticleDev] = &[
    ArticleDev {
        code: "CAFE",
        id: 0x1001,
        libelle: "Café",
        categorie: "BOISSONS",
        pu: 180,
        taux_bp: 1000,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "THE",
        id: 0x1002,
        libelle: "Thé",
        categorie: "BOISSONS",
        pu: 220,
        taux_bp: 1000,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "JUS",
        id: 0x1003,
        libelle: "Jus d'orange",
        categorie: "BOISSONS",
        pu: 350,
        taux_bp: 550,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "BIERE",
        id: 0x1004,
        libelle: "Bière pression",
        categorie: "BOISSONS",
        pu: 500,
        taux_bp: 2000,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "CROISSANT",
        id: 0x2001,
        libelle: "Croissant",
        categorie: "VIENNOISERIES",
        pu: 120,
        taux_bp: 550,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "SANDWICH",
        id: 0x2002,
        libelle: "Sandwich jambon",
        categorie: "SNACKING",
        pu: 590,
        taux_bp: 550,
        unite: Unite::Piece,
    },
    ArticleDev {
        code: "MUG",
        id: 0x3001,
        libelle: "Mug Tilo",
        categorie: "BOUTIQUE",
        pu: 1200,
        taux_bp: 2000,
        unite: Unite::Piece,
    },
];

/// Opérateurs de développement : identifiant, nom, rôle, PIN (en clair : démonstration).
const OPERATEURS: &[(&str, &str, RoleOperateur, &str)] = &[
    (
        "CAISSE-1",
        "Camille (caisse)",
        RoleOperateur::Caissier,
        "1234",
    ),
    (
        "RESP-1",
        "Dominique (responsable)",
        RoleOperateur::Responsable,
        "9876",
    ),
];

/// Moyens de paiement : code, libellé, famille, rendu autorisé.
const MOYENS: &[(&str, &str, FamilleMoyen, bool)] = &[
    ("ESPECES", "Espèces", FamilleMoyen::Especes, true),
    ("CB", "Carte bancaire", FamilleMoyen::Electronique, false),
    ("CHEQUE", "Chèque", FamilleMoyen::Cheque, false),
    (
        "TITRE_RESTO",
        "Titre-restaurant",
        FamilleMoyen::Titre,
        false,
    ),
    // Bons d'avoir (F-COR-03, F-PAI-08) : émis en remboursement d'un retour, utilisés en
    // paiement (référence : numéro du ticket de retour), solde déduit des enregistrements.
    ("AVOIR_EMIS", "Bon d'avoir émis", FamilleMoyen::Bon, false),
    ("AVOIR_UTILISE", "Bon d'avoir", FamilleMoyen::Bon, false),
];

fn code(s: &str) -> Result<Code, String> {
    Code::nouveau(s).map_err(|e| format!("code {s} : {e}"))
}

fn libelle(s: &str) -> Result<Libelle, String> {
    Libelle::nouveau(s).map_err(|e| format!("libellé {s} : {e}"))
}

fn ligne(a: &ArticleDev) -> Result<LigneResolue, String> {
    let code_taux = match a.taux_bp {
        2000 => CodeTaux::Normal,
        1000 => CodeTaux::Intermediaire,
        _ => CodeTaux::Reduit,
    };
    Ok(LigneResolue {
        article: ArticleRef {
            id: ArticleId::depuis_u128(a.id),
            version: 1,
        },
        code_article: code(a.code)?,
        libelle: libelle(a.libelle)?,
        categorie: code(a.categorie)?,
        unite: a.unite,
        nature_operation: NatureOperation::Bien,
        quantite: Quantite::UNE,
        prix: PrixResolu {
            pu: Montant::depuis_centimes(a.pu).map_err(|e| e.to_string())?,
            base: BasePrix::Ttc,
            origine: OriginePrix::Liste {
                liste: code("BASE")?,
                version_prix: 1,
                palier: Quantite::ZERO,
            },
        },
        prix_barre: None,
        remises: vec![],
        taux: Some(TauxResolu {
            taux: TauxTva::depuis_points_de_base(a.taux_bp).map_err(|e| e.to_string())?,
            code_taux,
            categorie: CategorieTvaUntdid::S,
            vatex: None,
            mention: None,
            classe: code("STANDARD")?,
            regime: RegimeConsommation::AEmporter,
            version_regle: 1,
            version_taux: 1,
        }),
        role: RoleLigne::Article,
        pu_affiche: None,
    })
}

/// Catalogue de développement (lignes résolues).
pub fn catalogue() -> Result<CatalogueFixe, String> {
    ARTICLES
        .iter()
        .try_fold(CatalogueFixe::nouveau(), |c, a| Ok(c.avec(ligne(a)?)))
}

/// Les opérateurs et leurs PIN sont dans le programme (F-SEC-02 : référentiel à venir). À
/// retirer avec [`authentificateur`] : tant qu'il est vrai, aucun poste d'exploitation ne démarre.
pub const OPERATEURS_CODES: bool = true;

/// Authentificateur de développement (PIN en clair en mémoire).
#[must_use]
pub fn authentificateur() -> AuthentificateurMemoire {
    OPERATEURS.iter().fold(
        AuthentificateurMemoire::nouveau(),
        |a, (id, nom, role, pin)| {
            a.avec(
                Operateur {
                    id: (*id).to_owned(),
                    nom_affiche: (*nom).to_owned(),
                    role: *role,
                },
                pin,
            )
        },
    )
}

/// Opérateurs proposés à l'écran de connexion (jamais le PIN).
#[must_use]
pub fn operateurs() -> Vec<VueOperateurConnu> {
    OPERATEURS
        .iter()
        .map(|(id, nom, role, _)| VueOperateurConnu {
            id: (*id).to_owned(),
            nom_affiche: (*nom).to_owned(),
            role: role.code().to_owned(),
        })
        .collect()
}

/// Moyens de paiement actifs.
pub fn moyens() -> Result<MoyensPaiement, String> {
    let liste = MOYENS
        .iter()
        .map(|(c, l, famille, rendu)| {
            Ok(MoyenPaiement {
                code: code(c)?,
                libelle: libelle(l)?,
                famille: *famille,
                rendu_autorise: *rendu,
                remboursement_autorise: true,
                actif: true,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    MoyensPaiement::nouveau(liste).map_err(|e| e.to_string())
}

/// Moyens affichés (boutons de paiement et de remboursement).
#[must_use]
pub fn vues_moyens() -> Vec<VueMoyen> {
    MOYENS
        .iter()
        .map(|(c, l, _, rendu)| VueMoyen {
            code: (*c).to_owned(),
            libelle: (*l).to_owned(),
            rendu_autorise: *rendu,
        })
        .collect()
}
