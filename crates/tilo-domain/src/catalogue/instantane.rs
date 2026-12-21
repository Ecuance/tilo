// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Instantané validé du catalogue (vérification des invariants I-CAT à la construction).

use std::collections::{BTreeMap, BTreeSet};

use super::donnees::*;
use super::serie::{Intervalle, Version};
use crate::erreurs::ErreurInstantane;
use crate::identifiants::{ArticleId, CategorieId, ClasseFiscaleId, ListePrixId, ReglePrixId};
use crate::temps::DateCivile;
use crate::valeurs::{BasePrix, Code};

/// Profondeur maximale de l'arbre des catégories (I-CAT-10).
pub const PROFONDEUR_MAX_CATEGORIES: usize = 4;

/// Instantané **validé** et immuable d'un jeu de catalogue, en mémoire. Seule voie de
/// construction : [`InstantaneCatalogue::construire`], qui refuse tout jeu qui viole un invariant
/// vérifiable sans historique (I-CAT-05, 06, 08, 10, 15, 17, 19, 20, 23).
#[derive(Clone, Debug)]
pub struct InstantaneCatalogue {
    articles: BTreeMap<ArticleId, Article>,
    categories: BTreeMap<CategorieId, Categorie>,
    classes: BTreeMap<ClasseFiscaleId, ClasseFiscale>,
    listes: BTreeMap<ListePrixId, ListePrix>,
    prix: BTreeMap<(ListePrixId, ArticleId), SeriePrix>,
    taux: BTreeMap<(CodeTaux, TerritoireTva), SerieTaux>,
    regles_tva: BTreeMap<(PorteeRegleTva, TerritoireTva), RegleTva>,
    regles_prix: BTreeMap<ReglePrixId, ReglePrix>,
    compositions: BTreeMap<ArticleId, Composition>,
}

fn indexer<K: Ord + Copy + core::fmt::Debug, V>(
    items: Vec<V>,
    cle: impl Fn(&V) -> K,
    nom: &str,
) -> Result<BTreeMap<K, V>, ErreurInstantane> {
    let mut m = BTreeMap::new();
    for v in items {
        let k = cle(&v);
        if m.insert(k, v).is_some() {
            return Err(ErreurInstantane::Doublon(format!("{nom} {k:?}")));
        }
    }
    Ok(m)
}

fn codes_uniques<'a>(
    codes: impl Iterator<Item = &'a Code>,
    nom: &str,
) -> Result<(), ErreurInstantane> {
    let mut vus = BTreeSet::new();
    for c in codes {
        if !vus.insert(c) {
            return Err(ErreurInstantane::Doublon(format!("code {nom} {c}")));
        }
    }
    Ok(())
}

/// Versions strictement croissantes, publication non décroissante (I-CAT-05).
fn verifier_versions<C>(versions: &[Version<C>], nom: &str) -> Result<(), ErreurInstantane> {
    if versions.is_empty() {
        return Err(ErreurInstantane::VersionsIncoherentes(format!(
            "{nom} : aucune version"
        )));
    }
    for paire in versions.windows(2) {
        if let [a, b] = paire
            && (b.version <= a.version || b.valide_depuis < a.valide_depuis)
        {
            return Err(ErreurInstantane::VersionsIncoherentes(format!(
                "{nom} : v{} puis v{}",
                a.version, b.version
            )));
        }
    }
    Ok(())
}

/// Aucun chevauchement d'intervalles pour une même clé (I-CAT-08).
fn verifier_chevauchements<K: Ord + core::fmt::Debug, B: Ord + Copy>(
    items: impl Iterator<Item = (K, Intervalle<B>)>,
    nom: &str,
) -> Result<(), ErreurInstantane> {
    let mut par_cle: BTreeMap<K, Vec<Intervalle<B>>> = BTreeMap::new();
    for (k, i) in items {
        if !i.est_valide() {
            return Err(ErreurInstantane::PeriodeInvalide(format!("{nom} {k:?}")));
        }
        par_cle.entry(k).or_default().push(i);
    }
    for (k, mut v) in par_cle {
        v.sort_by_key(|i| i.debut);
        for paire in v.windows(2) {
            if let [a, b] = paire
                && a.chevauche(b)
            {
                return Err(ErreurInstantane::Chevauchement(format!("{nom} {k:?}")));
            }
        }
    }
    Ok(())
}

/// Vrai si les intervalles (sans chevauchement) couvrent `[depuis, +∞)` (I-CAT-17).
fn couvre_jusqu_a_l_infini(mut v: Vec<Intervalle<DateCivile>>, depuis: DateCivile) -> bool {
    v.sort_by_key(|i| i.debut);
    let mut curseur = depuis;
    for i in v {
        match i.fin {
            Some(f) if f <= curseur => continue,
            _ => {}
        }
        if i.debut > curseur {
            return false;
        }
        match i.fin {
            None => return true,
            Some(f) => curseur = f,
        }
    }
    false
}

impl InstantaneCatalogue {
    /// Valide les données et construit l'instantané. Toute violation est une erreur : un jeu
    /// invalide n'est jamais appliqué (I-CAT-25).
    pub fn construire(d: DonneesCatalogue) -> Result<Self, ErreurInstantane> {
        codes_uniques(d.articles.iter().map(|a| &a.code), "article")?;
        codes_uniques(d.categories.iter().map(|c| &c.code), "catégorie")?;
        codes_uniques(d.classes.iter().map(|c| &c.code), "classe")?;
        codes_uniques(d.listes.iter().map(|l| &l.code), "liste")?;
        codes_uniques(d.regles_prix.iter().map(|r| &r.code), "règle de prix")?;

        let articles = indexer(d.articles, |a| a.id, "article")?;
        let categories = indexer(d.categories, |c| c.id, "catégorie")?;
        let classes = indexer(d.classes, |c| c.id, "classe")?;
        let listes = indexer(d.listes, |l| l.id, "liste")?;
        let prix = indexer(d.prix, |s| (s.liste, s.article), "série de prix")?;
        let taux = indexer(d.taux, |s| (s.code, s.territoire), "série de taux")?;
        let mut regles_tva = BTreeMap::new();
        for r in d.regles_tva {
            let k = (r.portee.clone(), r.territoire);
            if regles_tva.insert(k, r).is_some() {
                return Err(ErreurInstantane::Doublon("règle de TVA".to_owned()));
            }
        }
        let regles_prix = indexer(d.regles_prix, |r| r.id, "règle de prix")?;
        let compositions = indexer(d.compositions, |c| c.article, "composition")?;

        let inst = Self {
            articles,
            categories,
            classes,
            listes,
            prix,
            taux,
            regles_tva,
            regles_prix,
            compositions,
        };
        inst.verifier_categories()?;
        inst.verifier_articles()?;
        inst.verifier_listes()?;
        inst.verifier_prix()?;
        inst.verifier_taux()?;
        inst.verifier_regles_tva()?;
        inst.verifier_regles_prix()?;
        inst.verifier_compositions()?;
        Ok(inst)
    }

    /// I-CAT-10 : parents connus, sans cycle, profondeur ≤ 4.
    fn verifier_categories(&self) -> Result<(), ErreurInstantane> {
        for c in self.categories.values() {
            let mut courant = c.parent;
            let mut profondeur = 1_usize;
            while let Some(p) = courant {
                profondeur = profondeur.saturating_add(1);
                if profondeur > PROFONDEUR_MAX_CATEGORIES {
                    return Err(ErreurInstantane::Categories(format!(
                        "{} : cycle ou profondeur > 4",
                        c.code
                    )));
                }
                courant = self
                    .categories
                    .get(&p)
                    .ok_or_else(|| {
                        ErreurInstantane::ReferenceInconnue(format!("catégorie parente {p}"))
                    })?
                    .parent;
            }
        }
        Ok(())
    }

    fn verifier_articles(&self) -> Result<(), ErreurInstantane> {
        for a in self.articles.values() {
            if !self.categories.contains_key(&a.categorie) {
                return Err(ErreurInstantane::ReferenceInconnue(format!(
                    "catégorie de l'article {}",
                    a.code
                )));
            }
            if !self.classes.contains_key(&a.classe_fiscale) {
                return Err(ErreurInstantane::ReferenceInconnue(format!(
                    "classe fiscale de l'article {}",
                    a.code
                )));
            }
            let coherent = match a.mode_quantite {
                ModeQuantite::Entiere => a.unite == Unite::Piece,
                ModeQuantite::Pesee => a.unite == Unite::Kg,
                ModeQuantite::Duree => a.unite == Unite::Heure,
                ModeQuantite::Decimale => true,
            };
            if !coherent {
                return Err(ErreurInstantane::Article(format!(
                    "{} : unité et mode de quantité incohérents",
                    a.code
                )));
            }
            // Hypothèse D-CLO-04 a : seules les natures du CA peuvent être actives.
            let vendable = matches!(
                a.nature,
                NatureArticle::Standard
                    | NatureArticle::Composition
                    | NatureArticle::Option
                    | NatureArticle::BonUnique
            );
            if a.actif && !vendable {
                return Err(ErreurInstantane::Article(format!(
                    "{} : nature hors CA active (D-CLO-04)",
                    a.code
                )));
            }
            if a.actif
                && a.nature == NatureArticle::Composition
                && !self.compositions.contains_key(&a.id)
            {
                return Err(ErreurInstantane::Composition(format!(
                    "{} : menu sans composition",
                    a.code
                )));
            }
        }
        Ok(())
    }

    /// I-CAT-20, CP-05 : une seule liste BASE, TTC, priorité 0, jamais retirée.
    fn verifier_listes(&self) -> Result<(), ErreurInstantane> {
        let bases: Vec<&ListePrix> = self
            .listes
            .values()
            .filter(|l| l.type_liste == TypeListe::Base)
            .collect();
        match bases.as_slice() {
            [b] if b.base_prix == BasePrix::Ttc && b.priorite == 0 && b.actif => Ok(()),
            [] => Err(ErreurInstantane::ListeBase("absente".to_owned())),
            [_] => Err(ErreurInstantane::ListeBase(
                "doit être TTC, de priorité 0 et active".to_owned(),
            )),
            _ => Err(ErreurInstantane::ListeBase(
                "plusieurs listes BASE".to_owned(),
            )),
        }
    }

    fn verifier_prix(&self) -> Result<(), ErreurInstantane> {
        for ((liste, article), s) in &self.prix {
            let nom = format!("prix {liste}/{article}");
            if !self.listes.contains_key(liste) || !self.articles.contains_key(article) {
                return Err(ErreurInstantane::ReferenceInconnue(nom));
            }
            verifier_versions(&s.versions, &nom)?;
            for v in &s.versions {
                for p in &v.contenu.periodes {
                    // I-CAT-06 : non-rétroactivité.
                    if p.intervalle.debut < v.valide_depuis {
                        return Err(ErreurInstantane::Retroactivite(format!(
                            "{nom} v{}",
                            v.version
                        )));
                    }
                    if p.montant.est_negatif() || p.palier.milliemes() < 0 {
                        return Err(ErreurInstantane::PeriodeInvalide(format!(
                            "{nom} : montant ou palier négatif"
                        )));
                    }
                }
                // I-CAT-08 : clé (palier) sans chevauchement dans la version.
                verifier_chevauchements(
                    v.contenu.periodes.iter().map(|p| (p.palier, p.intervalle)),
                    &format!("{nom} v{}", v.version),
                )?;
            }
        }
        Ok(())
    }

    fn verifier_taux(&self) -> Result<(), ErreurInstantane> {
        for ((code, territoire), s) in &self.taux {
            let nom = format!("taux {code:?}/{territoire:?}");
            verifier_versions(&s.versions, &nom)?;
            for v in &s.versions {
                for p in &v.contenu {
                    if p.intervalle.debut.date() < v.effet.date() {
                        return Err(ErreurInstantane::Retroactivite(format!(
                            "{nom} v{}",
                            v.version
                        )));
                    }
                    // I-CAT-19.
                    let bp = p.taux.points_de_base();
                    if code.impose_taux_nul() && bp != 0 {
                        return Err(ErreurInstantane::TauxIncoherent(format!(
                            "{nom} : code à taux nul"
                        )));
                    }
                    if (bp > 0) != (p.categorie == CategorieTvaUntdid::S) {
                        return Err(ErreurInstantane::TauxIncoherent(format!(
                            "{nom} : taux > 0 ⇔ catégorie S"
                        )));
                    }
                    if !matches!(p.categorie, CategorieTvaUntdid::S | CategorieTvaUntdid::Z)
                        && p.vatex.is_none()
                        && p.mention.is_none()
                    {
                        return Err(ErreurInstantane::TauxIncoherent(format!(
                            "{nom} : VATEX ou mention requis"
                        )));
                    }
                }
                verifier_chevauchements(
                    v.contenu.iter().map(|p| ((), p.intervalle)),
                    &format!("{nom} v{}", v.version),
                )?;
            }
        }
        Ok(())
    }

    fn verifier_regles_tva(&self) -> Result<(), ErreurInstantane> {
        for ((portee, territoire), r) in &self.regles_tva {
            let nom = format!("règle TVA {portee:?}/{territoire:?}");
            verifier_versions(&r.versions, &nom)?;
            for v in &r.versions {
                for e in &v.contenu.entrees {
                    if !self.classes.contains_key(&e.classe) {
                        return Err(ErreurInstantane::ReferenceInconnue(format!(
                            "{nom} : classe {}",
                            e.classe
                        )));
                    }
                    if e.intervalle.debut.date() < v.effet.date() {
                        return Err(ErreurInstantane::Retroactivite(format!(
                            "{nom} v{}",
                            v.version
                        )));
                    }
                }
                verifier_chevauchements(
                    v.contenu
                        .entrees
                        .iter()
                        .map(|e| ((e.classe, e.regime), e.intervalle)),
                    &format!("{nom} v{}", v.version),
                )?;
            }
            // I-CAT-17 : la dernière version d'une règle de territoire active est totale.
            if *portee == PorteeRegleTva::Territoire
                && let Some(derniere) = r.versions.iter().max_by_key(|v| v.version)
                && derniere.contenu.actif
            {
                let effet = DateCivile::depuis_date(derniere.effet.date());
                for classe in self.classes.values().filter(|c| c.actif) {
                    for regime in RegimeConsommation::TOUS {
                        let intervalles: Vec<Intervalle<DateCivile>> = derniere
                            .contenu
                            .entrees
                            .iter()
                            .filter(|e| e.classe == classe.id && e.regime == regime)
                            .map(|e| e.intervalle)
                            .collect();
                        if !couvre_jusqu_a_l_infini(intervalles, effet) {
                            return Err(ErreurInstantane::MatriceIncomplete(format!(
                                "{nom} : classe {} × {regime:?}",
                                classe.code
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn verifier_cible(&self, c: &CibleRegle, nom: &str) -> Result<(), ErreurInstantane> {
        let ok = match c {
            CibleRegle::Article(a) => self.articles.contains_key(a),
            CibleRegle::Categorie(k) => self.categories.contains_key(k),
        };
        if ok {
            Ok(())
        } else {
            Err(ErreurInstantane::ReferenceInconnue(format!(
                "{nom} : cible"
            )))
        }
    }

    fn verifier_regles_prix(&self) -> Result<(), ErreurInstantane> {
        for r in self.regles_prix.values() {
            let nom = format!("règle de prix {}", r.code);
            if !r.intervalle.est_valide() {
                return Err(ErreurInstantane::PeriodeInvalide(nom));
            }
            for c in r.cibles.iter().chain(r.exclusions.iter()) {
                self.verifier_cible(c, &nom)?;
            }
            if r.cibles.is_empty() {
                return Err(ErreurInstantane::Promotion(format!("{nom} : aucune cible")));
            }
            for cr in &r.creneaux {
                if cr.jours.is_empty() || cr.debut >= cr.fin {
                    return Err(ErreurInstantane::Promotion(format!(
                        "{nom} : créneau invalide"
                    )));
                }
            }
            let valeur_ok = match r.valeur {
                ValeurRegle::PrixFixe(m) | ValeurRegle::RemiseMontant(m) => !m.est_negatif(),
                ValeurRegle::RemisePourcent(bp) => bp <= 10_000,
            };
            if !valeur_ok {
                return Err(ErreurInstantane::Promotion(format!(
                    "{nom} : valeur invalide"
                )));
            }
            // I-CAT-23 : annonce de réduction ⇒ prix de référence figé pour chaque article ciblé actif.
            if r.annonce_reduction {
                for a in self.articles.values().filter(|a| a.actif) {
                    if self.regle_cible(r, a) && !r.prix_reference.iter().any(|p| p.article == a.id)
                    {
                        return Err(ErreurInstantane::Promotion(format!(
                            "{nom} : prix de référence absent pour {} (I-CAT-23)",
                            a.code
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// I-CAT-15.
    fn verifier_compositions(&self) -> Result<(), ErreurInstantane> {
        for c in self.compositions.values() {
            let menu = self.articles.get(&c.article).ok_or_else(|| {
                ErreurInstantane::ReferenceInconnue(format!("composition {}", c.article))
            })?;
            let nom = format!("composition {}", menu.code);
            if menu.nature != NatureArticle::Composition {
                return Err(ErreurInstantane::Composition(format!(
                    "{nom} : l'article n'est pas un menu"
                )));
            }
            if c.groupes.is_empty() {
                return Err(ErreurInstantane::Composition(format!(
                    "{nom} : aucun groupe"
                )));
            }
            for g in &c.groupes {
                if g.max == 0 || g.min > g.max || g.choix.is_empty() {
                    return Err(ErreurInstantane::Composition(format!(
                        "{nom} : groupe {} invalide",
                        g.code
                    )));
                }
                for ch in &g.choix {
                    let a = self.articles.get(&ch.article).ok_or_else(|| {
                        ErreurInstantane::ReferenceInconnue(format!("{nom} : composant"))
                    })?;
                    if a.nature != NatureArticle::Standard {
                        return Err(ErreurInstantane::Composition(format!(
                            "{nom} : composant {} non standard",
                            a.code
                        )));
                    }
                    if ch.supplement.est_negatif() {
                        return Err(ErreurInstantane::Composition(format!(
                            "{nom} : supplément négatif"
                        )));
                    }
                    if c.methode == MethodeVentilation::PoidsFixes
                        && ch.poids.is_none_or(|p| p <= 0)
                    {
                        return Err(ErreurInstantane::Composition(format!(
                            "{nom} : poids fixe manquant ou nul"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    // ----- Accès en lecture (utilisés par la résolution) -----

    /// Article par identifiant.
    pub fn article(&self, id: ArticleId) -> Option<&Article> {
        self.articles.get(&id)
    }

    /// Catégorie par identifiant.
    pub fn categorie(&self, id: CategorieId) -> Option<&Categorie> {
        self.categories.get(&id)
    }

    /// Classe fiscale par identifiant.
    pub fn classe(&self, id: ClasseFiscaleId) -> Option<&ClasseFiscale> {
        self.classes.get(&id)
    }

    /// Listes de prix.
    pub fn listes(&self) -> impl Iterator<Item = &ListePrix> {
        self.listes.values()
    }

    /// Série de prix (liste × article).
    pub fn serie_prix(&self, liste: ListePrixId, article: ArticleId) -> Option<&SeriePrix> {
        self.prix.get(&(liste, article))
    }

    /// Série de taux (code × territoire).
    pub fn serie_taux(&self, code: CodeTaux, territoire: TerritoireTva) -> Option<&SerieTaux> {
        self.taux.get(&(code, territoire))
    }

    /// Règle de TVA (portée × territoire).
    pub fn regle_tva(
        &self,
        portee: &PorteeRegleTva,
        territoire: TerritoireTva,
    ) -> Option<&RegleTva> {
        self.regles_tva.get(&(portee.clone(), territoire))
    }

    /// Règles de prix, triées par identifiant.
    pub fn regles_prix(&self) -> impl Iterator<Item = &ReglePrix> {
        self.regles_prix.values()
    }

    /// Composition d'un article menu.
    pub fn composition(&self, menu: ArticleId) -> Option<&Composition> {
        self.compositions.get(&menu)
    }

    /// Vrai si la catégorie `c` est `cible` ou l'une de ses descendantes.
    pub fn categorie_dans(&self, c: CategorieId, cible: CategorieId) -> bool {
        let mut courant = Some(c);
        let mut garde = 0_usize;
        while let Some(k) = courant {
            if k == cible {
                return true;
            }
            garde = garde.saturating_add(1);
            if garde > PROFONDEUR_MAX_CATEGORIES {
                return false;
            }
            courant = self.categories.get(&k).and_then(|x| x.parent);
        }
        false
    }

    fn correspond(&self, c: &CibleRegle, a: &Article) -> bool {
        match c {
            CibleRegle::Article(id) => *id == a.id,
            CibleRegle::Categorie(k) => self.categorie_dans(a.categorie, *k),
        }
    }

    /// Vrai si la règle vise l'article (cible non exclue).
    pub fn regle_cible(&self, r: &ReglePrix, a: &Article) -> bool {
        r.cibles.iter().any(|c| self.correspond(c, a))
            && !r.exclusions.iter().any(|c| self.correspond(c, a))
    }
}
