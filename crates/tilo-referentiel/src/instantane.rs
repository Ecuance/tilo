// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Instantané `tilo-domain` d'un jeu à un instant donné et résolution d'une ligne.
//!
//! Le jeu contient les versions en vigueur **et futures** : le poste choisit seul, à chaque
//! instant, la version applicable de chaque objet (règle de lecture CAT § 2.3 :
//! `valide_depuis ≤ t` et `effet ≤ D`), si bien que les bascules programmées (prix, taux,
//! promotions, articles) s'appliquent **hors ligne** à leur date (CAT § 6.6, REF I-REF-07). Les
//! séries datées (prix, taux, matrice) sont transmises entières à `tilo-domain`, qui les lit
//! dans le temps ; les objets simples (catégories, classes, articles, listes, promotions) sont
//! sélectionnés ici.

use std::collections::BTreeMap;

use tilo_domain::catalogue::{
    self as dom, Canal, CibleRegle, ContexteVente, DemandeLigne, DonneesCatalogue,
    InstantaneCatalogue, LigneResolue, RegimeConsommation, SaisiePrix, TerritoireTva,
};
use tilo_domain::identifiants::{
    ArticleId, CategorieId, ClasseFiscaleId, EtablissementId, ListePrixId, ReglePrixId,
};
use tilo_domain::temps::{DateCivile, HeureLocale, Horodatage as HorodatageDom, InstantLigne};
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::temps::DateMetier;

use crate::erreurs::{ErreurCatalogue, format};
use crate::jeu::{JeuCatalogue, VersionScellee};
use crate::modele::{
    CiblePromotion, Contenu, ContenuListe, Domaine, TypeListe, ValeurPromotion, date, instant_ms,
    uuid,
};

/// Paramètres de vente du poste (contexte de résolution, CAT § 7.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParametresVente {
    /// Code de l'établissement (segment `<etab>` des sources).
    pub etablissement: String,
    /// Territoire de TVA de l'établissement.
    pub territoire: TerritoireTva,
    /// Régime de consommation par défaut du poste (matrice de TVA).
    pub regime_defaut: RegimeConsommation,
    /// Canal.
    pub canal: Canal,
}

/// Identifiant d'établissement dérivé de son code (128 premiers bits de SHA-512 du code) :
/// stable et identique sur le serveur et le poste.
#[must_use]
pub fn etablissement_id(code: &str) -> EtablissementId {
    let h = sha512(code.as_bytes());
    let mut octets = [0u8; 16];
    for (o, b) in octets.iter_mut().zip(h.octets().iter()) {
        *o = *b;
    }
    EtablissementId::depuis_u128(u128::from_be_bytes(octets))
}

fn date_dom(d: DateMetier) -> Result<tilo_domain::temps::DateMetier, ErreurCatalogue> {
    tilo_domain::temps::DateMetier::depuis_amj(i32::from(d.annee()), d.mois(), d.jour())
        .map_err(|e| format(e.to_string()))
}

fn date_civile(texte: &str) -> Result<DateCivile, ErreurCatalogue> {
    let d = date(texte)?;
    DateCivile::depuis_amj(i32::from(d.annee()), d.mois(), d.jour())
        .map_err(|e| format(e.to_string()))
}

fn horodatage(ms: i64) -> Result<HorodatageDom, ErreurCatalogue> {
    ms.checked_mul(1000)
        .map(HorodatageDom::depuis_micros)
        .ok_or_else(|| format("instant hors plage"))
}

fn instant(texte: &str) -> Result<HorodatageDom, ErreurCatalogue> {
    horodatage(instant_ms(texte)?)
}

fn code(t: &str) -> Result<Code, ErreurCatalogue> {
    Code::nouveau(t).map_err(|e| format(format!("code {t} : {e}")))
}

fn libelle(t: &str) -> Result<Libelle, ErreurCatalogue> {
    Libelle::nouveau(t).map_err(|e| format(format!("libellé {t} : {e}")))
}

fn montant(c: i64) -> Result<Montant, ErreurCatalogue> {
    Montant::depuis_centimes(c).map_err(|e| format(e.to_string()))
}

fn quantite(m: i64) -> Result<Quantite, ErreurCatalogue> {
    Quantite::depuis_milliemes(m).map_err(|e| format(e.to_string()))
}

/// Instant d'ajout d'une ligne sous ses quatre formes (CAT § 7.1) à partir de l'heure du poste :
/// instant UTC (ms), décalage local (minutes) et journée commerciale (coupure déjà appliquée).
pub fn instant_ligne(
    ms_unix: i64,
    tz_min: i16,
    date_metier: DateMetier,
) -> Result<InstantLigne, ErreurCatalogue> {
    const MS_JOUR: i64 = 86_400_000;
    let local = ms_unix
        .checked_add(i64::from(tz_min) * 60_000)
        .ok_or_else(|| format("instant hors plage"))?;
    let jours = i32::try_from(local.div_euclid(MS_JOUR)).map_err(|_| format("date hors plage"))?;
    // 2 440 588 = jour julien du 1970-01-01.
    let jour = time::Date::from_julian_day(jours.saturating_add(2_440_588))
        .map_err(|e| format(e.to_string()))?;
    let minutes = local.rem_euclid(MS_JOUR) / 60_000;
    Ok(InstantLigne {
        horodatage: horodatage(ms_unix)?,
        date_metier: date_dom(date_metier)?,
        date_civile: DateCivile::depuis_amj(jour.year(), u8::from(jour.month()), jour.day())
            .map_err(|e| format(e.to_string()))?,
        heure: HeureLocale::depuis_hm(
            u8::try_from(minutes / 60).map_err(|_| format("heure"))?,
            u8::try_from(minutes % 60).map_err(|_| format("minute"))?,
        )
        .map_err(|e| format(e.to_string()))?,
    })
}

/// Versions retenues pour les objets simples à un instant (clé de cache de l'instantané).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Selection(Vec<(Domaine, String, u32)>);

impl Selection {
    /// Versions retenues.
    #[must_use]
    pub fn versions(&self) -> &[(Domaine, String, u32)] {
        &self.0
    }
}

/// Instantané validé et index des articles par code.
#[derive(Clone, Debug)]
pub struct InstantaneCalcule {
    /// Sélection dont il est issu.
    pub selection: Selection,
    /// Instantané `tilo-domain` validé (I-CAT-*).
    pub instantane: InstantaneCatalogue,
    /// Articles par code.
    pub par_code: BTreeMap<String, ArticleId>,
    /// Portée d'établissements non vide des articles retenus, par code (D-CAT-31).
    portees: BTreeMap<String, Vec<String>>,
}

impl InstantaneCalcule {
    /// Vrai si l'article `code_article` de cet instantané est dans la portée de
    /// `etablissement` (règle [`crate::modele::portee_vise`], D-CAT-31). Un code absent de
    /// l'instantané est hors portée.
    #[must_use]
    pub fn dans_portee(&self, code_article: &str, etablissement: &str) -> bool {
        self.par_code.contains_key(code_article)
            && self
                .portees
                .get(code_article)
                .is_none_or(|p| crate::modele::portee_vise(p, etablissement))
    }

    /// Refus typé d'un article hors de la portée de `etablissement` (D-CAT-31) : grille et
    /// saisie du poste, carte et panier de la borne.
    pub fn verifier_portee(
        &self,
        code_article: &str,
        etablissement: &str,
    ) -> Result<(), ErreurCatalogue> {
        if !self.par_code.contains_key(code_article) {
            return Err(ErreurCatalogue::ArticleInconnu(code_article.to_owned()));
        }
        if self.dans_portee(code_article, etablissement) {
            Ok(())
        } else {
            Err(ErreurCatalogue::HorsPortee {
                article: code_article.to_owned(),
                etablissement: etablissement.to_owned(),
            })
        }
    }
}

const fn est_serie(d: Domaine) -> bool {
    matches!(d, Domaine::TauxTva | Domaine::RegleTva | Domaine::Prix)
}

fn version_dom<C>(v: &VersionScellee, contenu: C) -> Result<dom::Version<C>, ErreurCatalogue> {
    Ok(dom::Version {
        version: v.version.version,
        valide_depuis: horodatage(v.publication_ms())?,
        effet: date_dom(v.effet())?,
        contenu,
    })
}

fn cible(c: &CiblePromotion) -> Result<CibleRegle, ErreurCatalogue> {
    Ok(match c {
        CiblePromotion::Article(a) => CibleRegle::Article(ArticleId::depuis_u128(uuid(a)?)),
        CiblePromotion::Categorie(k) => CibleRegle::Categorie(CategorieId::depuis_u128(uuid(k)?)),
    })
}

impl JeuCatalogue {
    /// Versions applicables des objets simples à `(t, d)`.
    #[must_use]
    pub fn selection(&self, t_ms: i64, d: DateMetier) -> Selection {
        let mut retenues: BTreeMap<(Domaine, &str), u32> = BTreeMap::new();
        for v in self.versions() {
            let dom = v.version.domaine();
            if est_serie(dom) || !v.applicable(t_ms, d) {
                continue;
            }
            let e = retenues.entry((dom, v.version.id.as_str())).or_insert(0);
            *e = (*e).max(v.version.version);
        }
        Selection(
            retenues
                .into_iter()
                .map(|((d, id), n)| (d, id.to_owned(), n))
                .collect(),
        )
    }

    /// Instantané `tilo-domain` d'une sélection : objets simples retenus, séries entières (les
    /// séries qui citent un objet encore absent, par exemple un article futur, sont écartées
    /// jusqu'à son effet), puis validation complète par `InstantaneCatalogue::construire`.
    pub fn instantane(
        &self,
        selection: &Selection,
        etablissement: &str,
    ) -> Result<InstantaneCalcule, ErreurCatalogue> {
        let retenue = |v: &VersionScellee| {
            selection
                .0
                .binary_search(&(v.version.domaine(), v.version.id.clone(), v.version.version))
                .is_ok()
        };
        let _ = etablissement;
        let mut d = DonneesCatalogue::default();
        let mut taux: BTreeMap<&str, dom::SerieTaux> = BTreeMap::new();
        let mut regles: BTreeMap<&str, dom::RegleTva> = BTreeMap::new();
        let mut prix: BTreeMap<&str, dom::SeriePrix> = BTreeMap::new();
        let mut regles_prix = Vec::new();
        let mut portees: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for v in self.versions() {
            let id = uuid(&v.version.id)?;
            match &v.version.contenu {
                Contenu::Categorie(c) if retenue(v) => d.categories.push(dom::Categorie {
                    id: CategorieId::depuis_u128(id),
                    code: code(&c.code)?,
                    parent: c
                        .parent
                        .as_deref()
                        .map(uuid)
                        .transpose()?
                        .map(CategorieId::depuis_u128),
                }),
                Contenu::ClasseFiscale(c) if retenue(v) => d.classes.push(dom::ClasseFiscale {
                    id: ClasseFiscaleId::depuis_u128(id),
                    code: code(&c.code)?,
                    actif: c.actif,
                }),
                Contenu::Article(a) if retenue(v) => {
                    if !a.etablissements.is_empty() {
                        portees.insert(a.code.clone(), a.etablissements.clone());
                    }
                    d.articles.push(dom::Article {
                        id: ArticleId::depuis_u128(id),
                        version: v.version.version,
                        code: code(&a.code)?,
                        libelle: libelle(&a.libelle)?,
                        libelle_ticket: a.libelle_ticket.as_deref().map(libelle).transpose()?,
                        categorie: CategorieId::depuis_u128(uuid(&a.categorie)?),
                        classe_fiscale: ClasseFiscaleId::depuis_u128(uuid(&a.classe_fiscale)?),
                        nature: a.nature.into(),
                        nature_operation: a.nature_operation.into(),
                        unite: a.unite.into(),
                        mode_quantite: a.mode_quantite.into(),
                        prix_libre: a.prix_libre,
                        actif: a.actif,
                        // D-CAT-31 : traduction exacte de la portée (vide = tous) ; tilo-domain
                        // refuse alors la ligne hors portée (NonDiffuse, CAT § 7.3 étape 0).
                        diffusion: if a.etablissements.is_empty() {
                            dom::Diffusion::Tous
                        } else {
                            dom::Diffusion::Restreinte(
                                a.etablissements
                                    .iter()
                                    .map(|e| dom::CibleDiffusion {
                                        etablissement: Some(etablissement_id(e)),
                                        canal: None,
                                    })
                                    .collect(),
                            )
                        },
                    });
                }
                Contenu::ListePrix(l) if retenue(v) => d.listes.push(dom::ListePrix {
                    id: ListePrixId::depuis_u128(id),
                    code: code(&l.code)?,
                    type_liste: l.type_liste.into(),
                    base_prix: l.base_prix.into(),
                    priorite: l.priorite,
                    actif: l.actif,
                    portees: portees_liste(l),
                }),
                Contenu::ReglePrix(r) if retenue(v) => {
                    regles_prix.push(dom::ReglePrix {
                        id: ReglePrixId::depuis_u128(id),
                        version: v.version.version,
                        code: code(&r.code)?,
                        libelle: libelle(&r.libelle)?,
                        valeur: match r.valeur {
                            ValeurPromotion::PrixFixe(m) => dom::ValeurRegle::PrixFixe(montant(m)?),
                            ValeurPromotion::RemisePourcent(bp) => {
                                dom::ValeurRegle::RemisePourcent(bp)
                            }
                            ValeurPromotion::RemiseMontant(m) => {
                                dom::ValeurRegle::RemiseMontant(montant(m)?)
                            }
                        },
                        intervalle: dom::Intervalle::nouveau(
                            instant(&r.debut)?,
                            r.fin.as_deref().map(instant).transpose()?,
                        ),
                        creneaux: Vec::new(),
                        portees: r
                            .etablissements
                            .iter()
                            .map(|e| dom::Portee {
                                etablissement: Some(etablissement_id(e)),
                                ..dom::Portee::default()
                            })
                            .collect(),
                        cibles: r.cibles.iter().map(cible).collect::<Result<_, _>>()?,
                        exclusions: r.exclusions.iter().map(cible).collect::<Result<_, _>>()?,
                        quantite_min: quantite(r.quantite_min_milli)?,
                        cumulable: r.cumulable,
                        priorite: r.priorite,
                        annonce_reduction: r.annonce_reduction,
                        prix_reference: r
                            .prix_reference
                            .iter()
                            .map(|p| {
                                Ok(dom::PrixReference {
                                    article: ArticleId::depuis_u128(uuid(&p.article)?),
                                    montant: montant(p.montant)?,
                                })
                            })
                            .collect::<Result<_, ErreurCatalogue>>()?,
                        actif: r.actif,
                    });
                }
                Contenu::TauxTva(t) => {
                    let periodes = t
                        .periodes
                        .iter()
                        .map(|p| {
                            Ok(dom::PeriodeTaux {
                                intervalle: dom::Intervalle::nouveau(
                                    date_civile(&p.debut)?,
                                    p.fin.as_deref().map(date_civile).transpose()?,
                                ),
                                taux: TauxTva::depuis_points_de_base(p.taux_bp)
                                    .map_err(|e| format(e.to_string()))?,
                                categorie: p.categorie.into(),
                                vatex: p.vatex.as_deref().map(code).transpose()?,
                                mention: p.mention.as_deref().map(libelle).transpose()?,
                            })
                        })
                        .collect::<Result<Vec<_>, ErreurCatalogue>>()?;
                    let serie = taux.entry(&v.version.id).or_insert_with(|| dom::SerieTaux {
                        code: t.code_taux.into(),
                        territoire: t.territoire.into(),
                        versions: Vec::new(),
                    });
                    if serie.code != t.code_taux.into() || serie.territoire != t.territoire.into() {
                        return Err(format(format!(
                            "série de taux {} : clé figée modifiée",
                            v.version.id
                        )));
                    }
                    serie.versions.push(version_dom(v, periodes)?);
                }
                Contenu::RegleTva(r) => {
                    let portee = if r.portee == "TERRITOIRE" {
                        dom::PorteeRegleTva::Territoire
                    } else {
                        dom::PorteeRegleTva::Speciale(code(&r.portee)?)
                    };
                    let entrees = r
                        .entrees
                        .iter()
                        .map(|e| {
                            Ok(dom::EntreeRegleTva {
                                classe: ClasseFiscaleId::depuis_u128(uuid(&e.classe)?),
                                regime: e.regime.into(),
                                intervalle: dom::Intervalle::nouveau(
                                    date_civile(&e.debut)?,
                                    e.fin.as_deref().map(date_civile).transpose()?,
                                ),
                                code_taux: e.code_taux.into(),
                                vatex: e.vatex.as_deref().map(code).transpose()?,
                                mention: e.mention.as_deref().map(libelle).transpose()?,
                            })
                        })
                        .collect::<Result<Vec<_>, ErreurCatalogue>>()?;
                    let regle = regles
                        .entry(&v.version.id)
                        .or_insert_with(|| dom::RegleTva {
                            portee: portee.clone(),
                            territoire: r.territoire.into(),
                            versions: Vec::new(),
                        });
                    if regle.portee != portee || regle.territoire != r.territoire.into() {
                        return Err(format(format!(
                            "règle de TVA {} : clé figée modifiée",
                            v.version.id
                        )));
                    }
                    regle.versions.push(version_dom(
                        v,
                        dom::VersionRegleTva {
                            actif: r.actif,
                            entrees,
                        },
                    )?);
                }
                Contenu::Prix(p) => {
                    let periodes = p
                        .periodes
                        .iter()
                        .map(|x| {
                            Ok(dom::PeriodePrix {
                                palier: quantite(x.palier_milli)?,
                                intervalle: dom::Intervalle::nouveau(
                                    instant(&x.debut)?,
                                    x.fin.as_deref().map(instant).transpose()?,
                                ),
                                montant: montant(x.montant)?,
                            })
                        })
                        .collect::<Result<Vec<_>, ErreurCatalogue>>()?;
                    let liste = ListePrixId::depuis_u128(uuid(&p.liste)?);
                    let article = ArticleId::depuis_u128(uuid(&p.article)?);
                    let serie = prix.entry(&v.version.id).or_insert_with(|| dom::SeriePrix {
                        liste,
                        article,
                        versions: Vec::new(),
                    });
                    if serie.liste != liste || serie.article != article {
                        return Err(format(format!(
                            "série de prix {} : clé figée modifiée",
                            v.version.id
                        )));
                    }
                    serie.versions.push(version_dom(
                        v,
                        dom::VersionPrix {
                            actif: p.actif,
                            periodes,
                        },
                    )?);
                }
                _ => {}
            }
        }
        // Séries et règles qui citent des objets absents à cet instant (objets futurs) : écartées.
        let articles: Vec<ArticleId> = d.articles.iter().map(|a| a.id).collect();
        let listes: Vec<ListePrixId> = d.listes.iter().map(|l| l.id).collect();
        let classes: Vec<ClasseFiscaleId> = d.classes.iter().map(|c| c.id).collect();
        let categories: Vec<CategorieId> = d.categories.iter().map(|c| c.id).collect();
        d.prix = prix
            .into_values()
            .filter(|s| articles.contains(&s.article) && listes.contains(&s.liste))
            .collect();
        d.taux = taux.into_values().collect();
        d.regles_tva = regles
            .into_values()
            .map(|mut r| {
                for v in &mut r.versions {
                    v.contenu.entrees.retain(|e| classes.contains(&e.classe));
                }
                r
            })
            .collect();
        let connue = |c: &CibleRegle| match c {
            CibleRegle::Article(a) => articles.contains(a),
            CibleRegle::Categorie(k) => categories.contains(k),
        };
        d.regles_prix = regles_prix
            .into_iter()
            .filter_map(|mut r| {
                r.cibles.retain(connue);
                r.exclusions.retain(connue);
                (!r.cibles.is_empty()).then_some(r)
            })
            .collect();
        let par_code = d
            .articles
            .iter()
            .map(|a| (a.code.as_str().to_owned(), a.id))
            .collect();
        Ok(InstantaneCalcule {
            selection: selection.clone(),
            instantane: InstantaneCatalogue::construire(d)?,
            par_code,
            portees,
        })
    }

    /// Contrôles de cohérence du jeu (CAT § 6.4 étape 5 e) : l'instantané doit se construire à
    /// `(t, d)` **et** à chaque bascule future d'un objet simple (exclusions de périodes,
    /// totalité de la matrice, non-rétroactivité, références existantes : I-CAT-25). Un jeu
    /// qui deviendrait invalide à une date future est refusé dès sa réception.
    pub fn verifier_coherence(
        &self,
        etablissement: &str,
        t_ms: i64,
        d: DateMetier,
    ) -> Result<(), ErreurCatalogue> {
        let mut points: Vec<(i64, DateMetier)> = vec![(t_ms, d)];
        for v in self.versions() {
            if !v.applicable(t_ms, d) {
                points.push((v.publication_ms().max(t_ms), v.effet().max(d)));
            }
        }
        points.sort();
        points.dedup();
        let mut derniere: Option<Selection> = None;
        for (t, jour) in points {
            let s = self.selection(t, jour);
            // Rien encore en vigueur (jeu entièrement futur) : aucun contrôle à cet instant.
            if !s.0.is_empty() && derniere.as_ref() != Some(&s) {
                self.instantane(&s, etablissement)?;
                derniere = Some(s);
            }
        }
        Ok(())
    }
}

/// Canal visé par une liste de type `CANAL`. Le canon d'une liste ne porte pas de champ de canal :
/// son **code** le désigne, `WEB` ou `WEB-<suite>` (F-WEB-01). Une liste de canal d'un autre code
/// ne s'applique à aucune vente, comme avant.
fn canal_de_liste(l: &ContenuListe) -> Option<Canal> {
    (l.type_liste == TypeListe::Canal && (l.code == "WEB" || l.code.starts_with("WEB-")))
        .then_some(Canal::Web)
}

/// Portées d'une liste : ses établissements, et son canal pour une liste de canal.
fn portees_liste(l: &ContenuListe) -> Vec<dom::Portee> {
    let canal = canal_de_liste(l);
    if l.etablissements.is_empty() && canal.is_some() {
        return vec![dom::Portee {
            canal,
            ..dom::Portee::default()
        }];
    }
    l.etablissements
        .iter()
        .map(|e| dom::Portee {
            etablissement: Some(etablissement_id(e)),
            canal,
            ..dom::Portee::default()
        })
        .collect()
}

/// Contexte de vente du poste (CAT § 7.1) : établissement, territoire, canal, régime par défaut,
/// base TTC, sans préréglage, salle ni client.
#[must_use]
pub fn contexte(p: &ParametresVente) -> ContexteVente {
    ContexteVente {
        etablissement: etablissement_id(&p.etablissement),
        territoire: p.territoire,
        canal: p.canal,
        preset: None,
        regime_preset: None,
        salle: None,
        regime_panier: None,
        regime_defaut: Some(p.regime_defaut),
        liste_poste: None,
        liste_etablissement: None,
        groupes_client: Vec::new(),
        listes_nominatives: Vec::new(),
        regle_tva_speciale: None,
        base_ticket: BasePrix::Ttc,
    }
}

/// Résout une ligne d'article (prix du catalogue) par `tilo-domain` (CAT § 7.3 à § 7.5).
pub fn resoudre(
    calcule: &InstantaneCalcule,
    parametres: &ParametresVente,
    code_article: &str,
    quantite: Quantite,
    instant: InstantLigne,
) -> Result<LigneResolue, ErreurCatalogue> {
    let article = *calcule
        .par_code
        .get(code_article)
        .ok_or_else(|| ErreurCatalogue::ArticleInconnu(code_article.to_owned()))?;
    calcule.verifier_portee(code_article, &parametres.etablissement)?;
    Ok(dom::resoudre_ligne(
        &calcule.instantane,
        &contexte(parametres),
        &DemandeLigne {
            article,
            quantite,
            instant,
            regime_ligne: None,
            saisie: SaisiePrix::Catalogue,
        },
    )?)
}
