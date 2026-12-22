// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Édition du catalogue (back-office) : calculs **sans I/O** des nouvelles versions saisies dans
//! les formulaires. Chaque saisie produit une **nouvelle version** (ajout seul, LEG-INALT-01) ;
//! aucune version existante n'est jamais modifiée.
//!
//! - numérotation des versions (`prochaine_version`) ;
//! - chronologie d'une série de prix après un changement programmé (`chronologie_prix`) :
//!   non-rétroactive par construction (I-CAT-06 : aucune période avant `valide_depuis`) ;
//! - prix de référence 30 jours d'une promotion annoncée (`prix_reference_30j`, LEG-CAT-11,
//!   TECH-CAT-11, I-CAT-23) : plus bas prix **effectivement pratiqué** (liste de prix et
//!   promotions déjà en vigueur, résolus par `tilo-domain`) pendant les 30 jours qui précèdent
//!   le début de la réduction, dans chaque établissement visé, au poste et sur le site ;
//! - contrôle d'une réduction annoncée à la saisie (`verifier_reduction_annoncee`) et recalcul,
//!   avant publication, des références des réductions pas encore commencées
//!   (`references_en_baisse`) ;
//! - unicité des codes-barres parmi les articles actifs.
//!
//! Limites assumées (MVP) : la méthode `CHAINE` (réductions successives reprenant le prix de
//! référence de la première) et l'exception `PERISSABLE` ne sont pas calculées ; seules les
//! listes TTC sont lues ; la référence est unique pour tous les établissements et canaux (le
//! minimum), et non par établissement et par canal.

use std::collections::{BTreeMap, BTreeSet};

use tilo_domain::catalogue::{
    Canal, DemandeLigne, RegimeConsommation, SaisiePrix, TerritoireTva, prix_pratique,
    reference_superieure,
};
use tilo_domain::erreurs::ErreurResolution;
use tilo_domain::identifiants::ArticleId;
use tilo_domain::valeurs::{BasePrix, Montant, Quantite};
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::erreurs::{ErreurCatalogue, format};
use crate::instantane::{InstantaneCalcule, ParametresVente, Selection, contexte, instant_ligne};
use crate::jeu::{JeuCatalogue, VersionScellee};
use crate::modele::{
    Contenu, ContenuPromotion, Domaine, PeriodePrix, PeriodeTaux, date, instant_ms, uuid,
};

/// Durée de la fenêtre d'observation du prix de référence (C. conso. L. 112-1-1).
pub const FENETRE_REFERENCE_MS: i64 = 30 * MS_JOUR;

const MS_JOUR: i64 = 86_400_000;

/// Dernière version connue d'un objet.
#[must_use]
pub fn derniere_version<'a>(
    versions: &'a [VersionScellee],
    domaine: Domaine,
    id: &str,
) -> Option<&'a VersionScellee> {
    versions
        .iter()
        .filter(|v| v.version.domaine() == domaine && v.version.id == id)
        .max_by_key(|v| v.version.version)
}

/// Numéro de la prochaine version d'un objet (1 pour un objet nouveau).
pub fn prochaine_version(
    versions: &[VersionScellee],
    domaine: Domaine,
    id: &str,
) -> Result<u32, ErreurCatalogue> {
    match derniere_version(versions, domaine, id) {
        Some(v) => v
            .version
            .version
            .checked_add(1)
            .ok_or_else(|| format("numéro de version épuisé")),
        None => Ok(1),
    }
}

/// Dernière version de la série de prix d'un article dans une liste.
#[must_use]
pub fn serie_prix<'a>(
    versions: &'a [VersionScellee],
    liste: &str,
    article: &str,
) -> Option<&'a VersionScellee> {
    versions
        .iter()
        .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.liste == liste && p.article == article))
        .max_by(|a, b| {
            (a.version.id.as_str(), a.version.version)
                .cmp(&(b.version.id.as_str(), b.version.version))
        })
}

/// Instant en millisecondes et en texte RFC 3339 normalisé (UTC, millisecondes).
pub fn instant_texte(ms: i64) -> Result<String, ErreurCatalogue> {
    Horodatage::depuis_ms_unix(ms)
        .map(Horodatage::en_rfc3339)
        .map_err(|e| format(e.to_string()))
}

/// Date civile UTC d'un instant.
pub fn date_de(ms: i64) -> Result<DateMetier, ErreurCatalogue> {
    let texte = instant_texte(ms)?;
    DateMetier::depuis_texte(texte.get(..10).unwrap_or_default()).map_err(|e| format(e.to_string()))
}

/// Chronologie d'une nouvelle version de série de prix publiée à `maintenant_ms` : les périodes
/// existantes sont rognées à `[maintenant, ∞)` (I-CAT-06), puis `nouvelle` remplace, pour son
/// palier, l'intervalle `[debut, fin)` ; l'ancien prix reprend après `fin`. Les autres paliers
/// sont conservés. `nouvelle.debut` doit être postérieur ou égal à `maintenant`.
pub fn chronologie_prix(
    existantes: &[PeriodePrix],
    nouvelle: &PeriodePrix,
    maintenant_ms: i64,
) -> Result<Vec<PeriodePrix>, ErreurCatalogue> {
    let debut = instant_ms(&nouvelle.debut)?;
    let fin = nouvelle.fin.as_deref().map(instant_ms).transpose()?;
    if debut < maintenant_ms {
        return Err(format(
            "changement de prix antérieur à maintenant : rétroactivité interdite (I-CAT-06)",
        ));
    }
    if fin.is_some_and(|f| f <= debut) {
        return Err(format("fin de période antérieure ou égale au début"));
    }
    if nouvelle.montant < 0 || nouvelle.palier_milli < 0 {
        return Err(format("montant ou palier négatif"));
    }
    let mut resultat: Vec<(i64, i64, PeriodePrix)> = Vec::new();
    let mut garder = |p: &PeriodePrix, de: i64, a: Option<i64>| -> Result<(), ErreurCatalogue> {
        if a.is_some_and(|a| a <= de) {
            return Ok(());
        }
        resultat.push((
            p.palier_milli,
            de,
            PeriodePrix {
                palier_milli: p.palier_milli,
                debut: instant_texte(de)?,
                fin: a.map(instant_texte).transpose()?,
                montant: p.montant,
            },
        ));
        Ok(())
    };
    for p in existantes {
        let p_debut = instant_ms(&p.debut)?.max(maintenant_ms);
        let p_fin = p.fin.as_deref().map(instant_ms).transpose()?;
        if p_fin.is_some_and(|f| f <= maintenant_ms) {
            continue; // historique : reste dans la version précédente
        }
        if p.palier_milli != nouvelle.palier_milli {
            garder(p, p_debut, p_fin)?;
            continue;
        }
        // Avant le changement.
        let avant_fin = p_fin.map_or(debut, |f| f.min(debut));
        garder(p, p_debut, Some(avant_fin))?;
        // Après la fin du changement, l'ancien prix reprend.
        if let Some(f) = fin {
            garder(p, p_debut.max(f), p_fin)?;
        }
    }
    garder(nouvelle, debut, fin)?;
    resultat.sort_by_key(|a| (a.0, a.1));
    Ok(resultat.into_iter().map(|(_, _, p)| p).collect())
}

/// Chronologie d'une nouvelle version de série de taux dont l'effet est `effet` (date civile) :
/// périodes existantes rognées à `[effet, ∞)` (non-rétroactivité, I-CAT-06), puis `nouvelle`
/// remplace `[debut, fin)` ; l'ancien taux reprend après `fin`. `nouvelle.debut ≥ effet`.
pub fn chronologie_taux(
    existantes: &[PeriodeTaux],
    nouvelle: &PeriodeTaux,
    effet: DateMetier,
) -> Result<Vec<PeriodeTaux>, ErreurCatalogue> {
    let effet = effet.en_texte();
    let debut = date(&nouvelle.debut)?.en_texte();
    let fin = nouvelle
        .fin
        .as_deref()
        .map(date)
        .transpose()?
        .map(DateMetier::en_texte);
    if debut < effet {
        return Err(format(
            "changement de taux antérieur à l'effet : rétroactivité interdite (I-CAT-06)",
        ));
    }
    if fin.as_ref().is_some_and(|f| *f <= debut) {
        return Err(format("fin de période antérieure ou égale au début"));
    }
    let mut resultat: Vec<PeriodeTaux> = Vec::new();
    let mut garder = |p: &PeriodeTaux, de: &str, a: Option<&str>| {
        if a.is_some_and(|a| a <= de) {
            return;
        }
        resultat.push(PeriodeTaux {
            debut: de.to_owned(),
            fin: a.map(str::to_owned),
            ..p.clone()
        });
    };
    for p in existantes {
        let p_debut = date(&p.debut)?.en_texte().max(effet.clone());
        let p_fin = p
            .fin
            .as_deref()
            .map(date)
            .transpose()?
            .map(DateMetier::en_texte);
        if p_fin.as_ref().is_some_and(|f| *f <= effet) {
            continue;
        }
        let avant = match &p_fin {
            Some(f) if *f < debut => f.clone(),
            _ => debut.clone(),
        };
        garder(p, &p_debut, Some(&avant));
        if let Some(f) = &fin {
            let reprise = if p_debut > *f {
                p_debut.clone()
            } else {
                f.clone()
            };
            garder(p, &reprise, p_fin.as_deref());
        }
    }
    garder(nouvelle, &debut, fin.as_deref());
    resultat.sort_by(|a, b| a.debut.cmp(&b.debut));
    Ok(resultat)
}

/// Canaux où un prix est pratiqué : le poste et le site (la borne vend au canal du poste).
const CANAUX: [Canal; 2] = [Canal::Caisse, Canal::Web];

/// Établissements cités par le catalogue (portées des listes, des promotions **et des
/// articles**) et `defaut` : ceux d'une promotion sans établissement désigné.
#[must_use]
pub fn etablissements_connus(versions: &[VersionScellee], defaut: Option<&str>) -> Vec<String> {
    let mut e: BTreeSet<String> = defaut.map(str::to_owned).into_iter().collect();
    for v in versions {
        match &v.version.contenu {
            Contenu::Article(a) => e.extend(a.etablissements.iter().cloned()),
            Contenu::ListePrix(l) => e.extend(l.etablissements.iter().cloned()),
            Contenu::ReglePrix(r) => e.extend(r.etablissements.iter().cloned()),
            _ => {}
        }
    }
    e.into_iter().collect()
}

/// Total TTC net demandé à un instant pour `quantite` d'un article (prix de liste moins
/// promotions) ; `None` s'il n'y est pas vendu.
fn net_pratique(
    calcule: &InstantaneCalcule,
    article: ArticleId,
    (etablissement, canal): (&str, Canal),
    quantite: Quantite,
    (t, d): (i64, DateMetier),
) -> Result<Option<Montant>, ErreurCatalogue> {
    // Territoire et régime sans effet : `prix_pratique` ne résout pas le taux de TVA.
    let contexte = contexte(&ParametresVente {
        etablissement: etablissement.to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal,
    });
    let demande = DemandeLigne {
        article,
        quantite,
        instant: instant_ligne(t, 0, d)?,
        regime_ligne: None,
        saisie: SaisiePrix::Catalogue,
    };
    let (prix, remises) = match prix_pratique(&calcule.instantane, &contexte, &demande) {
        // Article absent, retiré, réservé ailleurs ou sans prix : rien de pratiqué.
        Err(
            ErreurResolution::ArticleInconnu(_)
            | ErreurResolution::ArticleRetire(_)
            | ErreurResolution::NonDiffuse(_)
            | ErreurResolution::ArticleSansPrix(_),
        ) => return Ok(None),
        r => r?,
    };
    if prix.base != BasePrix::Ttc {
        return Err(format(
            "prix de référence : liste HT non prise en charge (MVP)",
        ));
    }
    let plage = |e: tilo_domain::erreurs::ErreurCalcul| format(e.to_string());
    let brut = tilo_domain::calcul::brut(prix.pu, quantite).map_err(plage)?;
    remises
        .iter()
        .try_fold(brut, |net, r| net.checked_sub(r.montant))
        .map(Some)
        .map_err(plage)
}

/// Instants où un prix peut changer dans `[debut, fin)` : début de la fenêtre, minuits UTC,
/// versions, périodes de prix et bornes de promotions.
fn bascules_de_prix(
    jeu: &JeuCatalogue,
    debut: i64,
    fin: i64,
) -> Result<BTreeSet<i64>, ErreurCatalogue> {
    let mut points: BTreeSet<i64> = BTreeSet::from([debut]);
    let mut jour = debut
        .div_euclid(MS_JOUR)
        .saturating_add(1)
        .saturating_mul(MS_JOUR);
    while jour < fin {
        points.insert(jour);
        jour = jour.saturating_add(MS_JOUR);
    }
    let mut ajouter = |texte: &str| -> Result<(), ErreurCatalogue> {
        let t = instant_ms(texte)?;
        if (debut..fin).contains(&t) {
            points.insert(t);
        }
        Ok(())
    };
    for v in jeu.versions() {
        ajouter(&v.version.valide_depuis)?;
        match &v.version.contenu {
            Contenu::Prix(p) => {
                for periode in &p.periodes {
                    ajouter(&periode.debut)?;
                    if let Some(f) = &periode.fin {
                        ajouter(f)?;
                    }
                }
            }
            Contenu::ReglePrix(r) => {
                ajouter(&r.debut)?;
                if let Some(f) = &r.fin {
                    ajouter(f)?;
                }
            }
            _ => {}
        }
    }
    Ok(points)
}

/// Plus bas prix TTC unitaire pratiqué de chaque article sur `[debut − 30 j, debut)`, tous
/// établissements et canaux confondus ; un article sans prix pratiqué est absent du résultat.
fn plus_bas_30j(
    jeu: &JeuCatalogue,
    articles: &BTreeSet<ArticleId>,
    etablissements: &[String],
    debut_ms: i64,
) -> Result<BTreeMap<ArticleId, Montant>, ErreurCatalogue> {
    let fenetre_debut = debut_ms
        .checked_sub(FENETRE_REFERENCE_MS)
        .ok_or_else(|| format("instant hors plage"))?;
    let points = bascules_de_prix(jeu, fenetre_debut, debut_ms)?;
    let mut minimums: BTreeMap<ArticleId, Montant> = BTreeMap::new();
    for etab in etablissements {
        // Instantané du dernier point : il ne change qu'avec la sélection (`None` : incohérent).
        let mut dernier: Option<(Selection, Option<InstantaneCalcule>)> = None;
        for &t in &points {
            let d = date_de(t)?;
            let selection = jeu.selection(t, d);
            if selection.versions().is_empty() {
                continue;
            }
            if dernier.as_ref().is_none_or(|(s, _)| *s != selection) {
                // Jeu incohérent à cet instant : jamais publié (`verifier_coherence`), rien de
                // pratiqué. Toute autre erreur remonte : un prix omis fausserait le minimum.
                let calcule = match jeu.instantane(&selection, etab) {
                    Err(ErreurCatalogue::Incoherent(_)) => None,
                    r => Some(r?),
                };
                dernier = Some((selection, calcule));
            }
            let Some((_, Some(calcule))) = &dernier else {
                continue;
            };
            for &article in articles {
                for canal in CANAUX {
                    let lieu = (etab.as_str(), canal);
                    if let Some(net) = net_pratique(calcule, article, lieu, Quantite::UNE, (t, d))?
                    {
                        let m = minimums.entry(article).or_insert(net);
                        *m = net.min(*m);
                    }
                }
            }
        }
    }
    Ok(minimums)
}

/// Prix de référence d'un article pour une réduction qui commence à `debut_ms` : plus bas prix
/// TTC unitaire pratiqué (après promotions déjà en vigueur) sur `[debut − 30 j, debut)`, tous
/// établissements de `etablissements` confondus, au poste comme sur le site (le plus bas
/// l'emporte). L'évaluation a lieu à chaque bascule de la fenêtre (versions, périodes de prix,
/// bornes de promotions) et à chaque minuit UTC. Erreur si aucun prix n'a été pratiqué dans la
/// fenêtre.
pub fn prix_reference_30j(
    jeu: &JeuCatalogue,
    article_id: &str,
    etablissements: &[String],
    debut_ms: i64,
) -> Result<i64, ErreurCatalogue> {
    let article = ArticleId::depuis_u128(uuid(article_id)?);
    plus_bas_30j(jeu, &BTreeSet::from([article]), etablissements, debut_ms)?
        .get(&article)
        .map(|m| m.centimes())
        .ok_or_else(|| {
            format(format!(
                "aucun prix pratiqué pour l'article {article_id} dans les 30 jours précédant la \
                 réduction : prix de référence impossible (LEG-CAT-11)"
            ))
        })
}

fn euros(centimes: i64) -> String {
    let c = centimes.unsigned_abs();
    let signe = if centimes < 0 { "-" } else { "" };
    format!("{signe}{},{:02} €", c / 100, c % 100)
}

/// Établissements d'une promotion : les siens, sinon tous ceux de `connus`.
fn lieux<'a>(r: &'a ContenuPromotion, connus: &'a [String]) -> &'a [String] {
    if r.etablissements.is_empty() {
        connus
    } else {
        &r.etablissements
    }
}

/// Contrôle d'une **réduction annoncée** à la saisie (LEG-CAT-11, I-CAT-23) : à son début, dans
/// chaque établissement et sur chaque canal où l'article est vendu, le prix demandé doit être
/// strictement inférieur au prix de référence. `jeu` contient toutes les versions connues **et**
/// la promotion saisie ; `etablissements` ([`etablissements_connus`]) sert à une promotion sans
/// établissement désigné. Sans effet sur une promotion inactive ou sans annonce de réduction.
pub fn verifier_reduction_annoncee(
    jeu: &JeuCatalogue,
    promotion_id: &str,
    etablissements: &[String],
) -> Result<(), ErreurCatalogue> {
    let promotion = derniere_version(jeu.versions(), Domaine::ReglePrix, promotion_id);
    let Some(Contenu::ReglePrix(r)) = promotion.map(|v| &v.version.contenu) else {
        return Err(format(format!("promotion {promotion_id} inconnue")));
    };
    if !r.actif || !r.annonce_reduction {
        return Ok(());
    }
    let t = instant_ms(&r.debut)?;
    let d = date_de(t)?;
    // Plus petite quantité entière qui donne droit à la promotion.
    let unites = r
        .quantite_min_milli
        .saturating_add(999)
        .div_euclid(1000)
        .max(1);
    let quantite = unites
        .checked_mul(1000)
        .and_then(|q| Quantite::depuis_milliemes(q).ok())
        .ok_or_else(|| format("quantité minimale hors plage"))?;
    let selection = jeu.selection(t, d);
    for etab in lieux(r, etablissements) {
        let calcule = jeu.instantane(&selection, etab)?;
        for reference in &r.prix_reference {
            let article = ArticleId::depuis_u128(uuid(&reference.article)?);
            let montant =
                Montant::depuis_centimes(reference.montant).map_err(|e| format(e.to_string()))?;
            for canal in CANAUX {
                let lieu = (etab.as_str(), canal);
                let Some(net) = net_pratique(&calcule, article, lieu, quantite, (t, d))? else {
                    continue;
                };
                if !reference_superieure(montant, net, quantite) {
                    let code = calcule
                        .instantane
                        .article(article)
                        .map_or(reference.article.as_str(), |a| a.code.as_str());
                    let pour = if unites == 1 {
                        String::new()
                    } else {
                        format!(" pour {unites} unités")
                    };
                    return Err(format(format!(
                        "promotion {}, article {code}, établissement {etab} : le prix obtenu \
                         ({}{pour}) n'est pas inférieur au prix de référence des 30 derniers \
                         jours ({} l'unité) ; réduction impossible à annoncer (LEG-CAT-11)",
                        r.code,
                        euros(net.centimes()),
                        euros(reference.montant),
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Prix de référence figé à la saisie et devenu trop haut avant le début de la réduction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReferenceEnBaisse {
    /// Promotion (UUID).
    pub promotion_id: String,
    /// Code de la promotion.
    pub promotion: String,
    /// Version de la promotion.
    pub version: u32,
    /// Article (UUID).
    pub article: String,
    /// Référence figée (centimes TTC).
    pub figee: i64,
    /// Référence recalculée, plus basse (centimes TTC).
    pub recalculee: i64,
}

impl core::fmt::Display for ReferenceEnBaisse {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "promotion {} : le prix de référence de l'article {} est passé de {} à {} avant le \
             début de la réduction ; enregistrer une nouvelle version de la promotion (LEG-CAT-11)",
            self.promotion,
            self.article,
            euros(self.figee),
            euros(self.recalculee)
        )
    }
}

/// Références à refaire avant de publier `jeu` à `maintenant_ms` (LEG-CAT-11, TECH-CAT-11) : pour
/// chaque réduction annoncée active **pas encore commencée**, le plus bas prix des 30 jours qui
/// précèdent son début est recalculé avec les prix connus, changements programmés compris ; toute
/// baisse est signalée. Une hausse ne l'est pas : la référence figée reste prudente. Une promotion
/// remplacée avant son début par une version plus récente n'est pas examinée.
///
/// `jeu` doit contenir **tout l'historique** des versions et non un jeu filtré par
/// [`JeuCatalogue::pour_etablissement`], qui ne garde pas les prix passés.
pub fn references_en_baisse(
    jeu: &JeuCatalogue,
    etablissements: &[String],
    maintenant_ms: i64,
) -> Result<Vec<ReferenceEnBaisse>, ErreurCatalogue> {
    let mut baisses = Vec::new();
    for v in jeu.versions() {
        let Contenu::ReglePrix(r) = &v.version.contenu else {
            continue;
        };
        let debut = instant_ms(&r.debut)?;
        if !r.actif || !r.annonce_reduction || debut <= maintenant_ms {
            continue;
        }
        let jour = date_de(debut)?;
        let remplacee = jeu.versions().iter().any(|w| {
            w.version.domaine() == Domaine::ReglePrix
                && w.version.id == v.version.id
                && w.version.version > v.version.version
                && w.applicable(debut, jour)
        });
        if remplacee {
            continue;
        }
        let mut references = Vec::with_capacity(r.prix_reference.len());
        for p in &r.prix_reference {
            references.push((ArticleId::depuis_u128(uuid(&p.article)?), p));
        }
        let articles = references.iter().map(|(a, _)| *a).collect();
        let minimums = plus_bas_30j(jeu, &articles, lieux(r, etablissements), debut)?;
        for (id, p) in references {
            // Plus aucun prix pratiqué dans la fenêtre (article retiré) : rien à comparer.
            let Some(m) = minimums.get(&id).filter(|m| m.centimes() < p.montant) else {
                continue;
            };
            baisses.push(ReferenceEnBaisse {
                promotion_id: v.version.id.clone(),
                promotion: r.code.clone(),
                version: v.version.version,
                article: p.article.clone(),
                figee: p.montant,
                recalculee: m.centimes(),
            });
        }
    }
    Ok(baisses)
}

/// Refuse un code-barres déjà porté par un **autre** article actif (dernière version).
pub fn verifier_codes_barres_uniques(
    versions: &[VersionScellee],
    article_id: &str,
    codes: &[String],
) -> Result<(), ErreurCatalogue> {
    let mut derniers: std::collections::BTreeMap<&str, &VersionScellee> =
        std::collections::BTreeMap::new();
    for v in versions {
        if v.version.domaine() == Domaine::Article && v.version.id != article_id {
            let e = derniers.entry(v.version.id.as_str()).or_insert(v);
            if e.version.version < v.version.version {
                *e = v;
            }
        }
    }
    for v in derniers.values() {
        if let Contenu::Article(a) = &v.version.contenu
            && a.actif
            && let Some(c) = codes.iter().find(|c| a.codes_barres.contains(c))
        {
            return Err(format(format!(
                "code-barres {c} déjà porté par l'article actif {}",
                a.code
            )));
        }
    }
    Ok(())
}
