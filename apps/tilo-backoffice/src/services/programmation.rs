// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Changements programmés d'un objet du catalogue (versions à effet futur).
//!
//! À une date donnée s'applique la version de **plus grand numéro** parmi celles en vigueur
//! (CAT § 6). Une nouvelle version à effet immédiat l'emporte donc aussi, plus tard, sur un
//! changement déjà programmé. Pour ne pas le perdre, une modification part de la version en
//! vigueur **à sa propre date d'effet** ([`en_vigueur`]), puis chaque changement programmé
//! ensuite est **réémis** à sa date, avec la modification sauf dans les champs qu'il programme
//! ([`reporter`]). Ajout seul : aucune version existante n'est touchée (LEG-INALT-01, I-CAT-06).

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use tilo_referentiel::VersionScellee;
use tilo_referentiel::edition::date_de;
use tilo_referentiel::modele::{Contenu, Domaine};

use crate::services::edition::ErreurSaisie;

/// Une étape de la vie d'un objet : à partir de `depuis`, `version` s'applique.
#[derive(Clone, Debug)]
pub struct Etape<'a> {
    /// Premier jour d'application (`AAAA-MM-JJ`).
    pub depuis: String,
    /// Version appliquée.
    pub version: &'a VersionScellee,
}

/// Jour d'entrée en vigueur d'une version : son effet, jamais avant sa publication.
fn entree(v: &VersionScellee) -> String {
    let publiee = date_de(v.publication_ms()).map(|d| d.en_texte());
    publiee.unwrap_or_default().max(v.effet().en_texte())
}

/// Étapes successives d'un objet, de la plus ancienne à la plus lointaine. Une version remplacée
/// avant ou à son effet par une version de numéro supérieur n'y figure pas.
#[must_use]
pub fn etapes<'a>(versions: &'a [VersionScellee], domaine: Domaine, id: &str) -> Vec<Etape<'a>> {
    let mut objet: Vec<&VersionScellee> = versions
        .iter()
        .filter(|v| v.version.domaine() == domaine && v.version.id == id)
        .collect();
    objet.sort_by_key(|v| core::cmp::Reverse(v.version.version));
    let mut retenues: Vec<Etape<'a>> = Vec::new();
    for version in objet {
        let depuis = entree(version);
        if retenues.last().is_none_or(|e| depuis < e.depuis) {
            retenues.push(Etape { depuis, version });
        }
    }
    retenues.reverse();
    retenues
}

/// Version en vigueur le jour `jour` et changements programmés ensuite. Pour un objet qui
/// n'existe pas encore ce jour-là, sa première version sert de départ.
#[must_use]
pub fn en_vigueur<'a>(
    versions: &'a [VersionScellee],
    domaine: Domaine,
    id: &str,
    jour: &str,
) -> Option<(&'a VersionScellee, Vec<Etape<'a>>)> {
    let mut etapes = etapes(versions, domaine, id);
    let rang = etapes
        .iter()
        .rposition(|e| e.depuis.as_str() <= jour)
        .unwrap_or(0);
    let futures = etapes.split_off((rang.saturating_add(1)).min(etapes.len()));
    etapes.pop().map(|e| (e.version, futures))
}

/// Champs d'un contenu (sans la clé de domaine).
fn champs(contenu: &Contenu) -> Result<(String, Map<String, Value>), ErreurSaisie> {
    let illisible = || ErreurSaisie("version de catalogue illisible".to_owned());
    let valeur = serde_json::to_value(contenu).map_err(|_| illisible())?;
    let Value::Object(objet) = valeur else {
        return Err(illisible());
    };
    match objet.into_iter().next() {
        Some((domaine, Value::Object(champs))) => Ok((domaine, champs)),
        _ => Err(illisible()),
    }
}

fn recomposer(domaine: String, champs: Map<String, Value>) -> Result<Contenu, ErreurSaisie> {
    let objet = Map::from_iter([(domaine, Value::Object(champs))]);
    serde_json::from_value(Value::Object(objet)).map_err(|e| ErreurSaisie(e.to_string()))
}

fn differents(a: &Map<String, Value>, b: &Map<String, Value>) -> BTreeSet<String> {
    a.keys()
        .chain(b.keys())
        .filter(|c| a.get(*c) != b.get(*c))
        .cloned()
        .collect()
}

fn poser(cible: &mut Map<String, Value>, source: &Map<String, Value>, champ: &str) {
    match source.get(champ) {
        Some(v) => cible.insert(champ.to_owned(), v.clone()),
        None => cible.remove(champ),
    };
}

/// Applique à `cible` les seuls champs qui diffèrent entre `affiche` et `saisi` : ce que la
/// personne a changé à l'écran, et rien d'autre.
pub fn appliquer(
    affiche: &Contenu,
    saisi: &Contenu,
    cible: &Contenu,
) -> Result<Contenu, ErreurSaisie> {
    let (_, affiche) = champs(affiche)?;
    let (domaine, saisi) = champs(saisi)?;
    let (_, mut cible) = champs(cible)?;
    for champ in differents(&affiche, &saisi) {
        poser(&mut cible, &saisi, &champ);
    }
    recomposer(domaine, cible)
}

/// Contenus des changements programmés après la modification `avant` → `apres` : chacun garde
/// les champs qu'il programme (ou qu'un changement précédent a programmés) et prend les autres
/// dans `apres`.
pub fn reporter(
    avant: &Contenu,
    apres: &Contenu,
    futures: &[Etape<'_>],
) -> Result<Vec<Contenu>, ErreurSaisie> {
    let (domaine, apres) = champs(apres)?;
    let (_, mut precedent) = champs(avant)?;
    let mut programmes = BTreeSet::new();
    let mut sortie = Vec::with_capacity(futures.len());
    for f in futures {
        let (_, futur) = champs(&f.version.version.contenu)?;
        programmes.extend(differents(&precedent, &futur));
        let mut contenu = apres.clone();
        for champ in &programmes {
            poser(&mut contenu, &futur, champ);
        }
        sortie.push(recomposer(domaine.clone(), contenu)?);
        precedent = futur;
    }
    Ok(sortie)
}
