// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Algorithme normatif de résolution du prix et du taux d'une ligne (catalogue § 7.3 à § 7.6).
//!
//! Fonction pure et déterministe (I-CAT-26) : mêmes instantané, contexte et demande ⇒ même
//! [`LigneResolue`]. Aucune valeur par défaut : sans entrée de matrice, la vente est refusée.

use std::collections::BTreeMap;

use serde::Serialize;

use super::donnees::*;
use super::instantane::InstantaneCatalogue;
use super::serie::en_vigueur;
use crate::calcul::{self, pourcentage};
use crate::erreurs::{ErreurCalcul, ErreurResolution};
use crate::identifiants::{
    ArticleId, EtablissementId, GroupeClientId, ListePrixId, PresetId, SalleId,
};
use crate::temps::InstantLigne;
use crate::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};

/// Contexte de vente (établissement, poste, panier, client non nominatif), catalogue § 7.2.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ContexteVente {
    /// Établissement.
    pub etablissement: EtablissementId,
    /// Territoire de TVA de l'établissement.
    pub territoire: TerritoireTva,
    /// Canal.
    pub canal: Canal,
    /// Préréglage choisi.
    pub preset: Option<PresetId>,
    /// Régime de consommation imposé par le préréglage.
    pub regime_preset: Option<RegimeConsommation>,
    /// Salle (zone tarifaire).
    pub salle: Option<SalleId>,
    /// Régime choisi pour le panier.
    pub regime_panier: Option<RegimeConsommation>,
    /// Régime par défaut (poste, sinon établissement).
    pub regime_defaut: Option<RegimeConsommation>,
    /// Liste désignée par le poste (niveau 2).
    pub liste_poste: Option<ListePrixId>,
    /// Liste désignée par l'établissement (niveau 2).
    pub liste_etablissement: Option<ListePrixId>,
    /// Groupes de clients (non nominatifs).
    pub groupes_client: Vec<GroupeClientId>,
    /// Listes nominatives affectées (identifiants seulement, jamais l'identité).
    pub listes_nominatives: Vec<ListePrixId>,
    /// Règle de TVA spéciale (franchise, B2B…), par code.
    pub regle_tva_speciale: Option<Code>,
    /// Base du ticket (TTC sauf contexte professionnel).
    pub base_ticket: BasePrix,
}

/// Origine du prix saisi.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SaisiePrix {
    /// Prix issu des listes du catalogue (bouton, code-barres, pesée).
    Catalogue,
    /// Prix libre saisi (article `prix_libre`), base TTC.
    PrixLibre(Montant),
    /// Prix imprimé sur une étiquette de balance (D-MET-08 a : quantité 1 000), base TTC.
    Etiquette(Montant),
}

/// Demande de ligne (catalogue § 7.2).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DemandeLigne {
    /// Article demandé.
    pub article: ArticleId,
    /// Quantité en millièmes (entière pour `PIECE`, grammes nets pour `KG`).
    pub quantite: Quantite,
    /// Instant de l'ajout de la ligne.
    pub instant: InstantLigne,
    /// Régime propre à la ligne.
    pub regime_ligne: Option<RegimeConsommation>,
    /// Saisie du prix.
    pub saisie: SaisiePrix,
}

/// Référence d'article citée pour la traçabilité.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct ArticleRef {
    /// Identifiant.
    pub id: ArticleId,
    /// Version.
    pub version: u32,
}

/// Origine du prix unitaire (recopiée : code de la liste, D-CAT-22).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OriginePrix {
    /// Liste de prix.
    Liste {
        /// Code de la liste.
        liste: Code,
        /// Version de la série de prix.
        version_prix: u32,
        /// Palier retenu.
        palier: Quantite,
    },
    /// Étiquette de balance à prix intégré.
    Etiquette,
    /// Prix libre.
    PrixLibre,
    /// Part ventilée du prix d'un menu.
    VentilationMenu {
        /// Code de l'article menu.
        menu: Code,
        /// Méthode de ventilation (D-MET-06, recopiée).
        methode: MethodeVentilation,
    },
}

/// Prix unitaire résolu.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PrixResolu {
    /// Prix unitaire dans la base.
    pub pu: Montant,
    /// Base du prix.
    pub base: BasePrix,
    /// Origine.
    pub origine: OriginePrix,
}

/// Taux résolu et son explication (valeurs recopiées, D-CAT-22).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TauxResolu {
    /// Taux en points de base.
    pub taux: TauxTva,
    /// Code de taux.
    pub code_taux: CodeTaux,
    /// Catégorie UNTDID.
    pub categorie: CategorieTvaUntdid,
    /// VATEX.
    pub vatex: Option<Code>,
    /// Mention.
    pub mention: Option<Libelle>,
    /// Code de la classe fiscale.
    pub classe: Code,
    /// Régime de consommation retenu.
    pub regime: RegimeConsommation,
    /// Version de la règle de TVA lue.
    pub version_regle: u32,
    /// Version de la série de taux lue.
    pub version_taux: u32,
}

/// Origine d'une remise de ligne.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrigineRemise {
    /// Règle de prix (promotion).
    Promotion {
        /// Code de la règle.
        code: Code,
        /// Version de la règle.
        version: u32,
    },
    /// Remise manuelle.
    Manuelle {
        /// Motif.
        motif: Option<Code>,
    },
}

/// Remise appliquée à une ligne (recopiée, D-CAT-22), montant ≥ 0 dans la base du ticket.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RemiseAppliquee {
    /// Origine.
    pub origine: OrigineRemise,
    /// Libellé imprimé.
    pub libelle: Libelle,
    /// Montant total de la remise sur la ligne.
    pub montant: Montant,
}

/// Ligne résolue : valeurs figées à l'ajout (catalogue § 7.7).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LigneResolue {
    /// Article cité.
    pub article: ArticleRef,
    /// Code de l'article.
    pub code_article: Code,
    /// Libellé recopié.
    pub libelle: Libelle,
    /// Code de la catégorie.
    pub categorie: Code,
    /// Unité.
    pub unite: Unite,
    /// Nature d'opération.
    pub nature_operation: NatureOperation,
    /// Quantité.
    pub quantite: Quantite,
    /// Prix unitaire.
    pub prix: PrixResolu,
    /// Prix de référence annoncé (prix barré).
    pub prix_barre: Option<Montant>,
    /// Remises automatiques (promotions).
    pub remises: Vec<RemiseAppliquee>,
    /// Taux (`None` seulement pour une ligne `COMPOSITION`, hors ventilation de TVA).
    pub taux: Option<TauxResolu>,
    /// Rôle.
    pub role: RoleLigne,
    /// Prix affiché du menu (ligne `COMPOSITION`, D-MET-03).
    pub pu_affiche: Option<Montant>,
}

/// Menu résolu : ligne parent à montants nuls et composants ventilés.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CompositionResolue {
    /// Ligne `COMPOSITION`.
    pub menu: LigneResolue,
    /// Lignes `COMPOSANT`.
    pub composants: Vec<LigneResolue>,
}

/// Choix saisi pour un menu.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ChoixSaisi {
    /// Code du groupe.
    pub groupe: Code,
    /// Article choisi.
    pub article: ArticleId,
}

fn portee_correspond(p: &Portee, ctx: &ContexteVente) -> bool {
    p.etablissement.is_none_or(|e| e == ctx.etablissement)
        && p.canal.is_none_or(|c| c == ctx.canal)
        && p.salle.is_none_or(|s| ctx.salle == Some(s))
        && p.preset.is_none_or(|s| ctx.preset == Some(s))
        && p.groupe_client
            .is_none_or(|g| ctx.groupes_client.contains(&g))
}

/// Vrai si la liste est candidate dans ce contexte (catalogue § 7.3 étape 2).
fn liste_candidate(l: &ListePrix, ctx: &ContexteVente) -> bool {
    if !l.actif || l.base_prix != ctx.base_ticket {
        return false;
    }
    match l.type_liste {
        TypeListe::Base => true,
        TypeListe::Nominative => ctx.listes_nominatives.contains(&l.id),
        TypeListe::GroupeClient => l.portees.iter().any(|p| {
            p.groupe_client
                .is_some_and(|g| ctx.groupes_client.contains(&g))
        }),
        TypeListe::Preset => l
            .portees
            .iter()
            .any(|p| p.preset.is_some() && p.preset == ctx.preset),
        TypeListe::Zone => l
            .portees
            .iter()
            .any(|p| p.salle.is_some() && p.salle == ctx.salle),
        TypeListe::Canal => l.portees.iter().any(|p| {
            p.canal == Some(ctx.canal) && p.etablissement.is_none_or(|e| e == ctx.etablissement)
        }),
        TypeListe::Etablissement => {
            ctx.liste_poste == Some(l.id)
                || ctx.liste_etablissement == Some(l.id)
                || l.portees
                    .iter()
                    .any(|p| p.etablissement == Some(ctx.etablissement))
        }
    }
}

/// Listes candidates triées : niveau décroissant, priorité décroissante, code croissant
/// (départage total, P-03). Hypothèse : au niveau 2, la désignation par le poste ou
/// l'établissement et la portée sont équivalentes (départage par priorité puis code).
pub fn listes_candidates<'a>(
    cat: &'a InstantaneCatalogue,
    ctx: &ContexteVente,
) -> Vec<&'a ListePrix> {
    let mut v: Vec<&ListePrix> = cat.listes().filter(|l| liste_candidate(l, ctx)).collect();
    v.sort_by(|a, b| {
        b.type_liste
            .niveau()
            .cmp(&a.type_liste.niveau())
            .then(b.priorite.cmp(&a.priorite))
            .then(a.code.cmp(&b.code))
    });
    v
}

/// Prix unitaire issu des listes (catalogue § 7.3 étapes 2 et 3).
pub fn prix_catalogue(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    article: &Article,
    quantite: Quantite,
    instant: &InstantLigne,
) -> Result<PrixResolu, ErreurResolution> {
    for l in listes_candidates(cat, ctx) {
        let Some(serie) = cat.serie_prix(l.id, article.id) else {
            continue;
        };
        let Some(v) = en_vigueur(&serie.versions, instant.horodatage, instant.date_metier) else {
            continue;
        };
        if !v.contenu.actif {
            continue;
        }
        let palier = v
            .contenu
            .periodes
            .iter()
            .filter(|p| p.intervalle.contient(instant.horodatage) && p.palier <= quantite)
            .max_by_key(|p| p.palier);
        if let Some(p) = palier {
            return Ok(PrixResolu {
                pu: p.montant,
                base: l.base_prix,
                origine: OriginePrix::Liste {
                    liste: l.code.clone(),
                    version_prix: v.version,
                    palier: p.palier,
                },
            });
        }
    }
    Err(ErreurResolution::ArticleSansPrix(article.id))
}

/// Régime retenu : ligne, puis panier, puis préréglage, puis défaut, sinon `SANS_OBJET` (§ 7.5).
pub fn regime_retenu(
    ctx: &ContexteVente,
    regime_ligne: Option<RegimeConsommation>,
) -> RegimeConsommation {
    regime_ligne
        .or(ctx.regime_panier)
        .or(ctx.regime_preset)
        .or(ctx.regime_defaut)
        .unwrap_or(RegimeConsommation::SansObjet)
}

/// Résolution du taux (catalogue § 7.5), « fail closed » : jamais de taux par défaut.
pub fn resoudre_taux(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    article: &Article,
    regime: RegimeConsommation,
    instant: &InstantLigne,
) -> Result<TauxResolu, ErreurResolution> {
    let indetermine = || ErreurResolution::TauxIndetermine {
        classe: article.classe_fiscale,
        regime,
        territoire: ctx.territoire,
        date: instant.date_civile,
    };
    let classe = cat
        .classe(article.classe_fiscale)
        .filter(|c| c.actif)
        .ok_or(ErreurResolution::ClasseInconnue(article.classe_fiscale))?;
    let portee = match &ctx.regle_tva_speciale {
        Some(code) => PorteeRegleTva::Speciale(code.clone()),
        None => PorteeRegleTva::Territoire,
    };
    let regle = cat
        .regle_tva(&portee, ctx.territoire)
        .ok_or_else(indetermine)?;
    let vr = en_vigueur(&regle.versions, instant.horodatage, instant.date_metier)
        .filter(|v| v.contenu.actif)
        .ok_or_else(indetermine)?;
    let entree = vr
        .contenu
        .entrees
        .iter()
        .find(|e| {
            e.classe == article.classe_fiscale
                && e.regime == regime
                && e.intervalle.contient(instant.date_civile)
        })
        .ok_or_else(indetermine)?;
    let serie = cat
        .serie_taux(entree.code_taux, ctx.territoire)
        .ok_or_else(indetermine)?;
    let vt = en_vigueur(&serie.versions, instant.horodatage, instant.date_metier)
        .ok_or_else(indetermine)?;
    let periode = vt
        .contenu
        .iter()
        .find(|p| p.intervalle.contient(instant.date_civile))
        .ok_or_else(indetermine)?;
    Ok(TauxResolu {
        taux: periode.taux,
        code_taux: entree.code_taux,
        categorie: periode.categorie,
        vatex: entree.vatex.clone().or_else(|| periode.vatex.clone()),
        mention: entree.mention.clone().or_else(|| periode.mention.clone()),
        classe: classe.code.clone(),
        regime,
        version_regle: vr.version,
        version_taux: vt.version,
    })
}

fn regle_applicable(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    r: &ReglePrix,
    a: &Article,
    dem: &DemandeLigne,
) -> bool {
    let i = &dem.instant;
    r.actif
        && r.intervalle.contient(i.horodatage)
        && (r.creneaux.is_empty()
            || r.creneaux.iter().any(|c| {
                c.jours.contains(&i.date_civile.jour_semaine())
                    && c.debut <= i.heure
                    && i.heure < c.fin
            }))
        && (r.portees.is_empty() || r.portees.iter().any(|p| portee_correspond(p, ctx)))
        && cat.regle_cible(r, a)
        && dem.quantite >= r.quantite_min
}

/// Valeur d'une règle sur un net restant (catalogue § 7.4) ; jamais une ligne négative.
fn valeur_regle(r: &ReglePrix, net: Montant, q: Quantite) -> Result<Montant, ErreurCalcul> {
    let m = match r.valeur {
        ValeurRegle::PrixFixe(p) => {
            let cible = calcul::brut(p, q)?;
            let ecart = net.checked_sub(cible)?;
            if ecart.est_negatif() {
                Montant::ZERO
            } else {
                ecart
            }
        }
        ValeurRegle::RemisePourcent(bp) => pourcentage(net, bp)?,
        ValeurRegle::RemiseMontant(u) => calcul::brut(u, q)?.min(net),
    };
    Ok(m.min(net))
}

/// Promotions d'une ligne (catalogue § 7.4) : la non cumulable la plus favorable (égalité :
/// priorité décroissante, code croissant), puis les cumulables par priorité décroissante puis
/// code, chacune sur le net restant. Retourne les remises et le prix barré éventuel : le prix de
/// référence de la première réduction annoncée, seulement s'il dépasse strictement le prix unitaire
/// net (LEG-CAT-11 : une référence égale ou inférieure n'annonce aucune réduction).
fn appliquer_promotions(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    a: &Article,
    dem: &DemandeLigne,
    brut: Montant,
) -> Result<(Vec<RemiseAppliquee>, Option<Montant>), ErreurResolution> {
    let candidates: Vec<&ReglePrix> = cat
        .regles_prix()
        .filter(|r| regle_applicable(cat, ctx, r, a, dem))
        .collect();
    let mut retenues: Vec<&ReglePrix> = Vec::new();
    let mut meilleure: Option<(&ReglePrix, Montant)> = None;
    for r in candidates.iter().filter(|r| !r.cumulable) {
        let v = valeur_regle(r, brut, dem.quantite)?;
        let mieux = match meilleure {
            None => true,
            Some((m, mv)) => {
                v > mv
                    || (v == mv
                        && (r.priorite > m.priorite
                            || (r.priorite == m.priorite && r.code < m.code)))
            }
        };
        if mieux {
            meilleure = Some((r, v));
        }
    }
    if let Some((r, _)) = meilleure {
        retenues.push(r);
    }
    let mut cumulables: Vec<&ReglePrix> =
        candidates.iter().copied().filter(|r| r.cumulable).collect();
    cumulables.sort_by(|x, y| y.priorite.cmp(&x.priorite).then(x.code.cmp(&y.code)));
    retenues.extend(cumulables);

    let mut net = brut;
    let mut remises = Vec::new();
    let mut annonce = None;
    for r in retenues {
        let m = valeur_regle(r, net, dem.quantite)?;
        if m.est_nul() {
            continue;
        }
        net = net.checked_sub(m)?;
        if r.annonce_reduction && annonce.is_none() {
            let reference = r
                .prix_reference
                .iter()
                .find(|p| p.article == a.id)
                .ok_or(ErreurResolution::PrixReferenceAbsent(r.id))?;
            annonce = Some(reference.montant);
        }
        remises.push(RemiseAppliquee {
            origine: OrigineRemise::Promotion {
                code: r.code.clone(),
                version: r.version,
            },
            libelle: r.libelle.clone(),
            montant: m,
        });
    }
    let prix_barre = annonce.filter(|r| reference_superieure(*r, net, dem.quantite));
    Ok((remises, prix_barre))
}

/// Vrai si le prix unitaire `reference` dépasse strictement le prix unitaire d'une ligne de
/// `quantite` vendue `net` : comparaison exacte, sans division (LEG-CAT-11, I-CAT-23).
#[must_use]
pub fn reference_superieure(reference: Montant, net: Montant, quantite: Quantite) -> bool {
    i128::from(reference.centimes()) * i128::from(quantite.milliemes())
        > i128::from(net.centimes()) * 1000
}

fn article_vendable<'a>(
    cat: &'a InstantaneCatalogue,
    ctx: &ContexteVente,
    id: ArticleId,
) -> Result<&'a Article, ErreurResolution> {
    let a = cat
        .article(id)
        .ok_or(ErreurResolution::ArticleInconnu(id))?;
    if !a.actif {
        return Err(ErreurResolution::ArticleRetire(id));
    }
    if let Diffusion::Restreinte(cibles) = &a.diffusion {
        let ok = cibles.iter().any(|c| {
            c.etablissement.is_none_or(|e| e == ctx.etablissement)
                && c.canal.is_none_or(|k| k == ctx.canal)
        });
        if !ok {
            return Err(ErreurResolution::NonDiffuse(id));
        }
    }
    Ok(a)
}

fn verifier_quantite(a: &Article, q: Quantite) -> Result<(), ErreurResolution> {
    if !q.est_positive() || (a.mode_quantite == ModeQuantite::Entiere && !q.est_entiere()) {
        return Err(ErreurResolution::QuantiteInvalide);
    }
    Ok(())
}

fn libelle_et_categorie(
    cat: &InstantaneCatalogue,
    a: &Article,
) -> Result<(Libelle, Code), ErreurResolution> {
    let c = cat
        .categorie(a.categorie)
        .ok_or(ErreurResolution::CategorieInconnue(a.categorie))?;
    Ok((
        a.libelle_ticket
            .clone()
            .unwrap_or_else(|| a.libelle.clone()),
        c.code.clone(),
    ))
}

/// Prix unitaire de liste et promotions d'une ligne simple, **sans** résoudre le taux : c'est le
/// prix pratiqué au sens du prix de référence d'une réduction (LEG-CAT-11). Un prix TTC ne dépend
/// ni du territoire de TVA ni du régime de consommation (LEG-CAT-08). Mêmes règles que
/// [`resoudre_ligne`] ; la saisie d'un prix est ignorée.
pub fn prix_pratique(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    dem: &DemandeLigne,
) -> Result<(PrixResolu, Vec<RemiseAppliquee>), ErreurResolution> {
    let a = article_vendable(cat, ctx, dem.article)?;
    if !matches!(
        a.nature,
        NatureArticle::Standard | NatureArticle::BonUnique | NatureArticle::Option
    ) {
        return Err(ErreurResolution::NatureNonVendable(a.id));
    }
    verifier_quantite(a, dem.quantite)?;
    let prix = prix_catalogue(cat, ctx, a, dem.quantite, &dem.instant)?;
    let brut = calcul::brut(prix.pu, dem.quantite)?;
    let (remises, _) = appliquer_promotions(cat, ctx, a, dem, brut)?;
    Ok((prix, remises))
}

/// Résout une ligne simple (article `STANDARD`, `OPTION` ou `BON_UNIQUE`) : prix, promotions,
/// taux. Rôle `ARTICLE` (ou `OPTION` pour un article option). Les menus passent par
/// [`resoudre_composition`].
pub fn resoudre_ligne(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    dem: &DemandeLigne,
) -> Result<LigneResolue, ErreurResolution> {
    let a = article_vendable(cat, ctx, dem.article)?;
    let role = match a.nature {
        NatureArticle::Standard | NatureArticle::BonUnique => RoleLigne::Article,
        NatureArticle::Option => RoleLigne::Option,
        _ => return Err(ErreurResolution::NatureNonVendable(a.id)),
    };
    verifier_quantite(a, dem.quantite)?;
    let prix = match &dem.saisie {
        SaisiePrix::Catalogue => prix_catalogue(cat, ctx, a, dem.quantite, &dem.instant)?,
        SaisiePrix::PrixLibre(p) => {
            if !a.prix_libre || ctx.base_ticket != BasePrix::Ttc || p.est_negatif() {
                return Err(ErreurResolution::SaisieIncompatible);
            }
            PrixResolu {
                pu: *p,
                base: BasePrix::Ttc,
                origine: OriginePrix::PrixLibre,
            }
        }
        SaisiePrix::Etiquette(p) => {
            // Hypothèse D-MET-08 a : une unité « préemballé », le prix étiqueté fait foi.
            if ctx.base_ticket != BasePrix::Ttc || p.est_negatif() || dem.quantite != Quantite::UNE
            {
                return Err(ErreurResolution::SaisieIncompatible);
            }
            PrixResolu {
                pu: *p,
                base: BasePrix::Ttc,
                origine: OriginePrix::Etiquette,
            }
        }
    };
    let regime = regime_retenu(ctx, dem.regime_ligne);
    let taux = resoudre_taux(cat, ctx, a, regime, &dem.instant)?;
    let brut = calcul::brut(prix.pu, dem.quantite)?;
    let (remises, prix_barre) = if matches!(prix.origine, OriginePrix::Liste { .. }) {
        appliquer_promotions(cat, ctx, a, dem, brut)?
    } else {
        (Vec::new(), None)
    };
    let (libelle, categorie) = libelle_et_categorie(cat, a)?;
    Ok(LigneResolue {
        article: ArticleRef {
            id: a.id,
            version: a.version,
        },
        code_article: a.code.clone(),
        libelle,
        categorie,
        unite: a.unite,
        nature_operation: a.nature_operation,
        quantite: dem.quantite,
        prix,
        prix_barre,
        remises,
        taux: Some(taux),
        role,
        pu_affiche: None,
    })
}

/// Résout un menu (catalogue § 7.6, MET § 4.5) : prix du menu `P` résolu comme un article,
/// choix contrôlés (min / max par groupe), poids de ventilation (prix à la carte résolus dans le
/// même contexte et au même instant, D-CAT-25 a, ou poids fixes), ventilation au plus fort reste
/// (hypothèse D-MET-06), taux propre à chaque composant. Ligne `COMPOSITION` à montants nuls.
/// Promotions sur les menus : reste à faire.
pub fn resoudre_composition(
    cat: &InstantaneCatalogue,
    ctx: &ContexteVente,
    dem: &DemandeLigne,
    choix: &[ChoixSaisi],
) -> Result<CompositionResolue, ErreurResolution> {
    let menu = article_vendable(cat, ctx, dem.article)?;
    if menu.nature != NatureArticle::Composition || dem.saisie != SaisiePrix::Catalogue {
        return Err(ErreurResolution::NatureNonVendable(menu.id));
    }
    if !dem.quantite.est_positive() || !dem.quantite.est_entiere() {
        return Err(ErreurResolution::QuantiteInvalide);
    }
    let compo = cat.composition(menu.id).ok_or_else(|| {
        ErreurResolution::CompositionInvalide(format!("{} sans composition", menu.code))
    })?;
    let prix_menu = prix_catalogue(cat, ctx, menu, dem.quantite, &dem.instant)?;

    // Contrôle des choix, dans l'ordre des groupes puis de la saisie (déterministe).
    let mut retenus: Vec<&ChoixComposition> = Vec::new();
    let mut compte: BTreeMap<&Code, usize> = BTreeMap::new();
    for c in choix {
        let g = compo
            .groupes
            .iter()
            .find(|g| g.code == c.groupe)
            .ok_or_else(|| {
                ErreurResolution::CompositionInvalide(format!("groupe inconnu {}", c.groupe))
            })?;
        if !g.choix.iter().any(|x| x.article == c.article) {
            return Err(ErreurResolution::CompositionInvalide(format!(
                "choix hors groupe {}",
                c.groupe
            )));
        }
        let n = compte.entry(&g.code).or_insert(0);
        *n = n.saturating_add(1);
    }
    for g in &compo.groupes {
        let n = compte.get(&g.code).copied().unwrap_or(0);
        if n < usize::from(g.min) || n > usize::from(g.max) {
            return Err(ErreurResolution::CompositionInvalide(format!(
                "groupe {} : {n} choix",
                g.code
            )));
        }
        for c in choix.iter().filter(|c| c.groupe == g.code) {
            if let Some(def) = g.choix.iter().find(|x| x.article == c.article) {
                retenus.push(def);
            }
        }
    }
    if retenus.is_empty() {
        return Err(ErreurResolution::CompositionInvalide(
            "aucun composant".to_owned(),
        ));
    }

    let regime = regime_retenu(ctx, dem.regime_ligne);
    let mut poids = Vec::with_capacity(retenus.len());
    let mut articles = Vec::with_capacity(retenus.len());
    for def in &retenus {
        let a = article_vendable(cat, ctx, def.article)?;
        let p = match compo.methode {
            MethodeVentilation::ProrataPrixCarte => {
                prix_catalogue(cat, ctx, a, dem.quantite, &dem.instant)?
                    .pu
                    .centimes()
            }
            MethodeVentilation::PoidsFixes => def.poids.unwrap_or(0),
        };
        poids.push(p);
        articles.push(a);
    }
    let parts = calcul::ventiler_menu(prix_menu.pu, &poids)?;

    let mut composants = Vec::with_capacity(retenus.len());
    for ((def, a), part) in retenus.iter().zip(articles).zip(parts) {
        let taux = resoudre_taux(cat, ctx, a, regime, &dem.instant)?;
        let (libelle, categorie) = libelle_et_categorie(cat, a)?;
        composants.push(LigneResolue {
            article: ArticleRef {
                id: a.id,
                version: a.version,
            },
            code_article: a.code.clone(),
            libelle,
            categorie,
            unite: a.unite,
            nature_operation: a.nature_operation,
            quantite: dem.quantite,
            prix: PrixResolu {
                pu: part.checked_add(def.supplement)?,
                base: prix_menu.base,
                origine: OriginePrix::VentilationMenu {
                    menu: menu.code.clone(),
                    methode: compo.methode,
                },
            },
            prix_barre: None,
            remises: Vec::new(),
            taux: Some(taux),
            role: RoleLigne::Composant,
            pu_affiche: None,
        });
    }
    let (libelle, categorie) = libelle_et_categorie(cat, menu)?;
    let ligne_menu = LigneResolue {
        article: ArticleRef {
            id: menu.id,
            version: menu.version,
        },
        code_article: menu.code.clone(),
        libelle,
        categorie,
        unite: menu.unite,
        nature_operation: menu.nature_operation,
        quantite: dem.quantite,
        prix: PrixResolu {
            pu: Montant::ZERO,
            base: prix_menu.base,
            origine: prix_menu.origine,
        },
        prix_barre: None,
        remises: Vec::new(),
        taux: None,
        role: RoleLigne::Composition,
        pu_affiche: Some(prix_menu.pu),
    };
    Ok(CompositionResolue {
        menu: ligne_menu,
        composants,
    })
}
