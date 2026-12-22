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
//!   le début de la réduction, dans chaque établissement visé ;
//! - unicité des codes-barres parmi les articles actifs.
//!
//! Limites assumées (MVP) : la méthode `CHAINE` (réductions successives reprenant le prix de
//! référence de la première) et l'exception `PERISSABLE` ne sont pas calculées ; seules les
//! listes TTC sont lues.

use std::collections::BTreeSet;

use tilo_domain::catalogue::{
    Canal, DemandeLigne, RegimeConsommation, SaisiePrix, TerritoireTva, prix_pratique,
};
use tilo_domain::erreurs::ErreurResolution;
use tilo_domain::identifiants::ArticleId;
use tilo_domain::valeurs::{BasePrix, Quantite};
use tilo_fiscal::temps::{DateMetier, Horodatage};

use crate::erreurs::{ErreurCatalogue, format};
use crate::instantane::{ParametresVente, contexte, instant_ligne};
use crate::jeu::{JeuCatalogue, VersionScellee};
use crate::modele::{Contenu, Domaine, PeriodePrix, PeriodeTaux, date, instant_ms, uuid};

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

/// Prix de référence d'un article pour une réduction qui commence à `debut_ms` : plus bas prix
/// TTC unitaire pratiqué (après promotions déjà en vigueur) sur `[debut − 30 j, debut)`, tous
/// établissements de `etablissements` confondus (le plus bas l'emporte). L'évaluation a lieu à
/// chaque bascule de la fenêtre (versions, périodes de prix, bornes de promotions) et à chaque
/// minuit UTC. Erreur si aucun prix n'a été pratiqué dans la fenêtre.
pub fn prix_reference_30j(
    jeu: &JeuCatalogue,
    article_id: &str,
    etablissements: &[String],
    debut_ms: i64,
) -> Result<i64, ErreurCatalogue> {
    let cible = ArticleId::depuis_u128(uuid(article_id)?);
    let fenetre_debut = debut_ms
        .checked_sub(FENETRE_REFERENCE_MS)
        .ok_or_else(|| format("instant hors plage"))?;
    let mut points: BTreeSet<i64> = BTreeSet::new();
    points.insert(fenetre_debut);
    let mut jour = fenetre_debut
        .div_euclid(MS_JOUR)
        .saturating_add(1)
        .saturating_mul(MS_JOUR);
    while jour < debut_ms {
        points.insert(jour);
        jour = jour.saturating_add(MS_JOUR);
    }
    let mut ajouter = |texte: &str| -> Result<(), ErreurCatalogue> {
        let t = instant_ms(texte)?;
        if (fenetre_debut..debut_ms).contains(&t) {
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
    let unite = Quantite::depuis_milliemes(1000).map_err(|e| format(e.to_string()))?;
    let mut minimum: Option<i64> = None;
    for etab in etablissements {
        // Territoire et régime sans effet : `prix_pratique` ne résout pas le taux de TVA.
        let parametres = ParametresVente {
            etablissement: etab.clone(),
            territoire: TerritoireTva::Metropole,
            regime_defaut: RegimeConsommation::SurPlace,
            canal: Canal::Caisse,
        };
        for &t in &points {
            let d = date_de(t)?;
            let selection = jeu.selection(t, d);
            if selection.versions().is_empty() {
                continue;
            }
            // Jeu incohérent à cet instant : jamais publié (`verifier_coherence`), rien de
            // pratiqué. Toute autre erreur remonte : un prix omis fausserait le minimum.
            let calcule = match jeu.instantane(&selection, etab) {
                Err(ErreurCatalogue::Incoherent(_)) => continue,
                r => r?,
            };
            let demande = DemandeLigne {
                article: cible,
                quantite: unite,
                instant: instant_ligne(t, 0, d)?,
                regime_ligne: None,
                saisie: SaisiePrix::Catalogue,
            };
            let (prix, remises) =
                match prix_pratique(&calcule.instantane, &contexte(&parametres), &demande) {
                    // Article absent, retiré, réservé ailleurs ou sans prix : rien de pratiqué.
                    Err(
                        ErreurResolution::ArticleInconnu(_)
                        | ErreurResolution::ArticleRetire(_)
                        | ErreurResolution::NonDiffuse(_)
                        | ErreurResolution::ArticleSansPrix(_),
                    ) => continue,
                    r => r?,
                };
            if prix.base != BasePrix::Ttc {
                return Err(format(
                    "prix de référence : liste HT non prise en charge (MVP)",
                ));
            }
            let remises = remises
                .iter()
                .try_fold(0i64, |s, r| s.checked_add(r.montant.centimes()))
                .ok_or_else(|| format("remises hors plage"))?;
            let net = prix
                .pu
                .centimes()
                .checked_sub(remises)
                .ok_or_else(|| format("prix hors plage"))?;
            minimum = Some(minimum.map_or(net, |m| m.min(net)));
        }
    }
    minimum.ok_or_else(|| {
        format(format!(
            "aucun prix pratiqué pour l'article {article_id} dans les 30 jours précédant la \
             réduction : prix de référence impossible (LEG-CAT-11)"
        ))
    })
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
