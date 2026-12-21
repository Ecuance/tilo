// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Jeu de catalogue de démonstration pour les tests (valeurs fictives).
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use tilo_domain::catalogue::*;
use tilo_domain::identifiants::*;
use tilo_domain::reglement::*;
use tilo_domain::temps::*;
use tilo_domain::valeurs::*;

pub fn m(c: i64) -> Montant {
    Montant::depuis_centimes(c).unwrap()
}
pub fn q(milli: i64) -> Quantite {
    Quantite::depuis_milliemes(milli).unwrap()
}
pub fn code(s: &str) -> Code {
    Code::nouveau(s).unwrap()
}
pub fn lib(s: &str) -> Libelle {
    Libelle::nouveau(s).unwrap()
}
pub fn taux(bp: u16) -> TauxTva {
    TauxTva::depuis_points_de_base(bp).unwrap()
}
pub fn dc(a: i32, mo: u8, j: u8) -> DateCivile {
    DateCivile::depuis_amj(a, mo, j).unwrap()
}
pub fn dm(a: i32, mo: u8, j: u8) -> DateMetier {
    DateMetier::depuis_amj(a, mo, j).unwrap()
}
/// Horodatage (fuseau assimilé à UTC pour les tests).
pub fn h(a: i32, mo: u8, j: u8, hh: u8, mi: u8) -> Horodatage {
    let d = time::Date::from_calendar_date(a, time::Month::try_from(mo).unwrap(), j).unwrap();
    let jours = i64::from(d.to_julian_day() - 2_440_588);
    Horodatage::depuis_micros(
        ((jours * 1440 + i64::from(hh) * 60 + i64::from(mi)) * 60) * 1_000_000,
    )
}
pub fn instant(a: i32, mo: u8, j: u8, hh: u8, mi: u8) -> InstantLigne {
    InstantLigne {
        horodatage: h(a, mo, j, hh, mi),
        date_metier: dm(a, mo, j),
        date_civile: dc(a, mo, j),
        heure: HeureLocale::depuis_hm(hh, mi).unwrap(),
    }
}

pub const ALIM: ClasseFiscaleId = ClasseFiscaleId::depuis_u128(1);
pub const ALCOOL: ClasseFiscaleId = ClasseFiscaleId::depuis_u128(2);
pub const CAT_BOISSONS: CategorieId = CategorieId::depuis_u128(10);
pub const CAT_FROID: CategorieId = CategorieId::depuis_u128(11);
pub const CAT_EPICERIE: CategorieId = CategorieId::depuis_u128(12);
pub const BASE: ListePrixId = ListePrixId::depuis_u128(100);
pub const PARIS: ListePrixId = ListePrixId::depuis_u128(101);
pub const ADHERENTS: ListePrixId = ListePrixId::depuis_u128(102);
pub const CAFE: ArticleId = ArticleId::depuis_u128(1000);
pub const BIERE: ArticleId = ArticleId::depuis_u128(1001);
pub const POMMES: ArticleId = ArticleId::depuis_u128(1002);
pub const SANDWICH: ArticleId = ArticleId::depuis_u128(1003);
pub const MENU: ArticleId = ArticleId::depuis_u128(1004);
pub const SIROP: ArticleId = ArticleId::depuis_u128(1005);
pub const DIVERS: ArticleId = ArticleId::depuis_u128(1006);
pub const ETAB_PARIS: EtablissementId = EtablissementId::depuis_u128(7);
pub const ETAB_LYON: EtablissementId = EtablissementId::depuis_u128(8);
pub const GROUPE_ADH: GroupeClientId = GroupeClientId::depuis_u128(9);

pub fn article(
    id: ArticleId,
    c: &str,
    cat: CategorieId,
    classe: ClasseFiscaleId,
    nature: NatureArticle,
) -> Article {
    Article {
        id,
        version: 1,
        code: code(c),
        libelle: lib(c),
        libelle_ticket: None,
        categorie: cat,
        classe_fiscale: classe,
        nature,
        nature_operation: NatureOperation::Bien,
        unite: Unite::Piece,
        mode_quantite: ModeQuantite::Entiere,
        prix_libre: false,
        actif: true,
        diffusion: Diffusion::Tous,
    }
}

pub fn version<C>(contenu: C) -> Version<C> {
    Version {
        version: 1,
        valide_depuis: h(2026, 1, 1, 0, 0),
        effet: dm(2026, 1, 1),
        contenu,
    }
}

pub fn serie_prix(liste: ListePrixId, article: ArticleId, montant: i64) -> SeriePrix {
    SeriePrix {
        liste,
        article,
        versions: vec![version(VersionPrix {
            actif: true,
            periodes: vec![PeriodePrix {
                palier: Quantite::ZERO,
                intervalle: Intervalle::depuis(h(2026, 1, 1, 0, 0)),
                montant: m(montant),
            }],
        })],
    }
}

pub fn periode_taux(bp: u16, cat: CategorieTvaUntdid) -> PeriodeTaux {
    PeriodeTaux {
        intervalle: Intervalle::depuis(dc(2026, 1, 1)),
        taux: taux(bp),
        categorie: cat,
        vatex: None,
        mention: None,
    }
}

pub fn serie_taux(c: CodeTaux, bp: u16) -> SerieTaux {
    let cat = if bp > 0 {
        CategorieTvaUntdid::S
    } else {
        CategorieTvaUntdid::Z
    };
    SerieTaux {
        code: c,
        territoire: TerritoireTva::Metropole,
        versions: vec![version(vec![periode_taux(bp, cat)])],
    }
}

pub fn entree(classe: ClasseFiscaleId, regime: RegimeConsommation, c: CodeTaux) -> EntreeRegleTva {
    EntreeRegleTva {
        classe,
        regime,
        intervalle: Intervalle::depuis(dc(2026, 1, 1)),
        code_taux: c,
        vatex: None,
        mention: None,
    }
}

/// Matrice totale du territoire : alimentaire 10 % sur place, 5,5 % sinon ; alcool 20 %.
pub fn entrees_metropole() -> Vec<EntreeRegleTva> {
    let mut v = Vec::new();
    for r in RegimeConsommation::TOUS {
        let c = if r == RegimeConsommation::SurPlace {
            CodeTaux::Intermediaire
        } else {
            CodeTaux::Reduit
        };
        v.push(entree(ALIM, r, c));
        v.push(entree(ALCOOL, r, CodeTaux::Normal));
    }
    v
}

pub fn donnees() -> DonneesCatalogue {
    let mut pommes = article(
        POMMES,
        "POMMES",
        CAT_EPICERIE,
        ALIM,
        NatureArticle::Standard,
    );
    pommes.unite = Unite::Kg;
    pommes.mode_quantite = ModeQuantite::Pesee;
    let mut divers = article(
        DIVERS,
        "DIVERS",
        CAT_EPICERIE,
        ALIM,
        NatureArticle::Standard,
    );
    divers.prix_libre = true;
    let mut sandwich = article(
        SANDWICH,
        "SANDWICH",
        CAT_FROID,
        ALIM,
        NatureArticle::Standard,
    );
    sandwich.libelle_ticket = Some(lib("Sandwich jambon"));
    DonneesCatalogue {
        articles: vec![
            article(CAFE, "CAFE", CAT_BOISSONS, ALIM, NatureArticle::Standard),
            article(
                BIERE,
                "BIERE",
                CAT_BOISSONS,
                ALCOOL,
                NatureArticle::Standard,
            ),
            pommes,
            sandwich,
            article(
                MENU,
                "MENU_MIDI",
                CAT_FROID,
                ALIM,
                NatureArticle::Composition,
            ),
            article(SIROP, "SIROP", CAT_BOISSONS, ALIM, NatureArticle::Option),
            divers,
        ],
        categories: vec![
            Categorie {
                id: CAT_BOISSONS,
                code: code("BOISSONS"),
                parent: None,
            },
            Categorie {
                id: CAT_FROID,
                code: code("FROID"),
                parent: None,
            },
            Categorie {
                id: CAT_EPICERIE,
                code: code("EPICERIE"),
                parent: None,
            },
        ],
        classes: vec![
            ClasseFiscale {
                id: ALIM,
                code: code("ALIMENTAIRE"),
                actif: true,
            },
            ClasseFiscale {
                id: ALCOOL,
                code: code("ALCOOL"),
                actif: true,
            },
        ],
        listes: vec![
            ListePrix {
                id: BASE,
                code: code("BASE"),
                type_liste: TypeListe::Base,
                base_prix: BasePrix::Ttc,
                priorite: 0,
                actif: true,
                portees: vec![],
            },
            ListePrix {
                id: PARIS,
                code: code("PARIS"),
                type_liste: TypeListe::Etablissement,
                base_prix: BasePrix::Ttc,
                priorite: 10,
                actif: true,
                portees: vec![Portee {
                    etablissement: Some(ETAB_PARIS),
                    ..Portee::default()
                }],
            },
            ListePrix {
                id: ADHERENTS,
                code: code("ADHERENTS"),
                type_liste: TypeListe::GroupeClient,
                base_prix: BasePrix::Ttc,
                priorite: 0,
                actif: true,
                portees: vec![Portee {
                    groupe_client: Some(GROUPE_ADH),
                    ..Portee::default()
                }],
            },
        ],
        prix: vec![
            serie_prix(BASE, CAFE, 250),
            serie_prix(PARIS, CAFE, 280),
            serie_prix(ADHERENTS, CAFE, 200),
            serie_prix(BASE, BIERE, 500),
            serie_prix(BASE, POMMES, 349),
            serie_prix(BASE, SANDWICH, 650),
            serie_prix(BASE, MENU, 1200),
            serie_prix(BASE, SIROP, 50),
        ],
        taux: vec![
            serie_taux(CodeTaux::Normal, 2000),
            serie_taux(CodeTaux::Intermediaire, 1000),
            serie_taux(CodeTaux::Reduit, 550),
            SerieTaux {
                code: CodeTaux::Franchise,
                territoire: TerritoireTva::Metropole,
                versions: vec![version(vec![PeriodeTaux {
                    mention: Some(lib("TVA non applicable, art. 293 B du CGI")),
                    ..periode_taux(0, CategorieTvaUntdid::O)
                }])],
            },
        ],
        regles_tva: vec![
            RegleTva {
                portee: PorteeRegleTva::Territoire,
                territoire: TerritoireTva::Metropole,
                versions: vec![version(VersionRegleTva {
                    actif: true,
                    entrees: entrees_metropole(),
                })],
            },
            // Règle spéciale partielle : ne couvre que l'alimentaire sur place.
            RegleTva {
                portee: PorteeRegleTva::Speciale(code("FRANCHISE")),
                territoire: TerritoireTva::Metropole,
                versions: vec![version(VersionRegleTva {
                    actif: true,
                    entrees: vec![entree(
                        ALIM,
                        RegimeConsommation::SurPlace,
                        CodeTaux::Franchise,
                    )],
                })],
            },
        ],
        regles_prix: vec![
            ReglePrix {
                id: ReglePrixId::depuis_u128(500),
                version: 1,
                code: code("HAPPY_HOUR"),
                libelle: lib("Happy hour -50 %"),
                valeur: ValeurRegle::RemisePourcent(5000),
                intervalle: Intervalle::depuis(h(2026, 1, 1, 0, 0)),
                creneaux: vec![Creneau {
                    jours: vec![
                        JourSemaine::Lundi,
                        JourSemaine::Mardi,
                        JourSemaine::Mercredi,
                        JourSemaine::Jeudi,
                        JourSemaine::Vendredi,
                    ],
                    debut: HeureLocale::depuis_hm(18, 0).unwrap(),
                    fin: HeureLocale::depuis_hm(20, 0).unwrap(),
                }],
                portees: vec![],
                cibles: vec![CibleRegle::Article(BIERE)],
                exclusions: vec![],
                quantite_min: Quantite::ZERO,
                cumulable: false,
                priorite: 0,
                annonce_reduction: false,
                prix_reference: vec![],
                actif: true,
            },
            ReglePrix {
                id: ReglePrixId::depuis_u128(501),
                version: 1,
                code: code("PROMO_EPICERIE"),
                libelle: lib("Promo épicerie"),
                valeur: ValeurRegle::PrixFixe(m(299)),
                intervalle: Intervalle::nouveau(h(2027, 3, 1, 0, 0), Some(h(2027, 4, 1, 0, 0))),
                creneaux: vec![],
                portees: vec![],
                cibles: vec![CibleRegle::Categorie(CAT_EPICERIE)],
                exclusions: vec![CibleRegle::Article(DIVERS)],
                quantite_min: Quantite::ZERO,
                cumulable: false,
                priorite: 0,
                annonce_reduction: true,
                prix_reference: vec![PrixReference {
                    article: POMMES,
                    montant: m(349),
                }],
                actif: true,
            },
        ],
        compositions: vec![Composition {
            article: MENU,
            version: 1,
            methode: MethodeVentilation::ProrataPrixCarte,
            groupes: vec![
                GroupeComposition {
                    code: code("PLAT"),
                    libelle: lib("Plat"),
                    min: 1,
                    max: 1,
                    choix: vec![ChoixComposition {
                        article: SANDWICH,
                        poids: None,
                        supplement: Montant::ZERO,
                    }],
                },
                GroupeComposition {
                    code: code("BOISSON"),
                    libelle: lib("Boisson"),
                    min: 1,
                    max: 1,
                    choix: vec![
                        ChoixComposition {
                            article: CAFE,
                            poids: None,
                            supplement: Montant::ZERO,
                        },
                        ChoixComposition {
                            article: BIERE,
                            poids: None,
                            supplement: m(100),
                        },
                    ],
                },
            ],
        }],
    }
}

pub fn catalogue() -> InstantaneCatalogue {
    InstantaneCatalogue::construire(donnees()).unwrap()
}

pub fn contexte() -> ContexteVente {
    ContexteVente {
        etablissement: ETAB_LYON,
        territoire: TerritoireTva::Metropole,
        canal: Canal::Caisse,
        preset: None,
        regime_preset: None,
        salle: None,
        regime_panier: None,
        regime_defaut: Some(RegimeConsommation::AEmporter),
        liste_poste: None,
        liste_etablissement: None,
        groupes_client: vec![],
        listes_nominatives: vec![],
        regle_tva_speciale: None,
        base_ticket: BasePrix::Ttc,
    }
}

pub fn demande(article: ArticleId, milli: i64, i: InstantLigne) -> DemandeLigne {
    DemandeLigne {
        article,
        quantite: q(milli),
        instant: i,
        regime_ligne: None,
        saisie: SaisiePrix::Catalogue,
    }
}

pub fn moyens() -> MoyensPaiement {
    let mp = |c: &str, f: FamilleMoyen, rendu: bool, remb: bool| MoyenPaiement {
        code: code(c),
        libelle: lib(c),
        famille: f,
        rendu_autorise: rendu,
        remboursement_autorise: remb,
        actif: true,
    };
    MoyensPaiement::nouveau(vec![
        mp("ESPECES", FamilleMoyen::Especes, true, true),
        mp("CB", FamilleMoyen::Electronique, false, true),
        mp("TITRE_RESTAURANT", FamilleMoyen::Titre, false, false),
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
