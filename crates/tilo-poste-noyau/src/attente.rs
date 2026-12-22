// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! **Paniers en attente** (F-ENC-09) : mise de côté d'un panier non validé, liste et reprise.
//!
//! Un panier en attente n'est **pas** un enregistrement fiscal (INA § 4.1, LEG-INALT-03) : il
//! n'a ni numéro ni empreinte, et seul son abandon laisse une trace scellée (JET
//! `VENTE_ABANDONNEE`, avec le nombre de lignes et le montant). Il est conservé dans un fichier
//! JSON **non fiscal** par source (`attente-<source>.json`, base réelle et base de formation
//! séparées, CLAUDE.md règle 4), réécrit atomiquement (fichier temporaire puis renommage), afin
//! d'être retrouvé intact après un redémarrage du poste.
//!
//! Les lignes gardent leurs valeurs **figées à l'ajout** (prix, taux, promotions : jamais relues
//! du catalogue, D-CAT-03 a). À la reprise, le panier est **rejoué** par `tilo-domain` (mêmes
//! numéros de ligne, prix modifiés, remises de ligne et de ticket) et n'est accepté que si le
//! panier rejoué redonne exactement les lignes et les remises conservées : aucune valeur n'est
//! devinée.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tilo_domain::catalogue::{
    ArticleRef, CategorieTvaUntdid, CodeTaux, LigneResolue, NatureOperation, OriginePrix,
    OrigineRemise, PrixResolu, RegimeConsommation, RemiseAppliquee, RoleLigne, TauxResolu, Unite,
};
use tilo_domain::restauration::{PartScission, verifier_scission};
use tilo_domain::valeurs::{BasePrix, Quantite, TauxTva};
use tilo_domain::vente::{
    LignePanier, Panier, RemiseManuelle, RemiseTicket, TypeRemiseLigne, TypeRemiseTicket,
};

use crate::erreurs::ErreurNoyau;
use tilo_scellement::reconstruction::{
    article_id, categorie_tva, code, code_taux, libelle, montant, nature_operation, regime_conso,
    unite,
};

/// Version du format du fichier des paniers en attente.
const FORMAT: u32 = 1;

/// Nombre maximal de paniers en attente par mode (garde-fou d'exploitation).
pub(crate) const MAX_PANIERS_ATTENTE: usize = 50;

fn refus(detail: impl Into<String>) -> ErreurNoyau {
    ErreurNoyau::Metier(detail.into())
}

/// Origine du prix d'une ligne conservée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
enum OrigineAttente {
    Liste {
        liste: String,
        version_prix: u32,
        palier_milli: i64,
    },
    Etiquette,
    PrixLibre,
}

/// Promotion automatique figée sur une ligne.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PromotionAttente {
    code: String,
    version: u32,
    libelle: String,
    montant: i64,
}

/// Taux résolu figé.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TauxAttente {
    taux_bp: u16,
    code_taux: String,
    categorie: String,
    vatex: Option<String>,
    mention: Option<String>,
    classe: String,
    regime: String,
    version_regle: u32,
    version_taux: u32,
}

/// Remise manuelle (ligne ou ticket) conservée.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
enum TypeRemiseAttente {
    Pourcent { points_de_base: u16 },
    Montant { centimes: i64 },
    Offert,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RemiseAttente {
    type_remise: TypeRemiseAttente,
    libelle: String,
    motif: Option<String>,
}

/// Ligne de panier conservée (valeurs figées à l'ajout).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LigneAttente {
    num: u32,
    parent: Option<u32>,
    article_id: String,
    article_version: u32,
    code_article: String,
    libelle: String,
    categorie: String,
    unite: String,
    nature_operation: String,
    quantite_milli: i64,
    /// Prix unitaire appliqué (après une éventuelle modification), centimes.
    pu: i64,
    base_ht: bool,
    origine: OrigineAttente,
    prix_barre: Option<i64>,
    promotions: Vec<PromotionAttente>,
    taux: Option<TauxAttente>,
    option: bool,
    pu_affiche: Option<i64>,
    remise_manuelle: Option<RemiseAttente>,
    /// Prix du référentiel quand le prix a été modifié (F-ENC-07), et son motif.
    prix_reference: Option<i64>,
    motif_prix: Option<String>,
    eligible_remise_ticket: bool,
}

/// Panier en attente conservé.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PanierAttente {
    /// Identifiant du panier (`commande`, repris tel quel : la validation reste idempotente).
    pub(crate) id: String,
    /// Nom donné par l'opérateur (« Table 4 », « M. Martin »…).
    pub(crate) nom: Option<String>,
    /// Instant de la mise en attente (RFC 3339).
    pub(crate) mis_en_attente: String,
    /// Opérateur qui l'a mis en attente.
    pub(crate) operateur: String,
    /// Régime de consommation du ticket.
    pub(crate) regime: Option<String>,
    /// Total TTC au moment de la mise en attente (affichage), centimes.
    pub(crate) ttc: i64,
    base_ht: bool,
    lignes: Vec<LigneAttente>,
    remises_ticket: Vec<RemiseAttente>,
}

impl PanierAttente {
    /// Nombre de lignes.
    pub(crate) fn nb_lignes(&self) -> usize {
        self.lignes.len()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FichierAttente {
    format: u32,
    paniers: Vec<PanierAttente>,
}

fn texte_unite(u: Unite) -> &'static str {
    match u {
        Unite::Piece => "PIECE",
        Unite::Kg => "KG",
        Unite::Litre => "LITRE",
        Unite::Metre => "METRE",
        Unite::MetreCarre => "METRE_CARRE",
        Unite::Heure => "HEURE",
    }
}

fn texte_nature(n: NatureOperation) -> &'static str {
    match n {
        NatureOperation::Bien => "BIEN",
        NatureOperation::Service => "SERVICE",
    }
}

fn texte_code_taux(c: CodeTaux) -> &'static str {
    match c {
        CodeTaux::Normal => "NORMAL",
        CodeTaux::Intermediaire => "INTERMEDIAIRE",
        CodeTaux::Reduit => "REDUIT",
        CodeTaux::Particulier => "PARTICULIER",
        CodeTaux::Specifique => "SPECIFIQUE",
        CodeTaux::Zero => "ZERO",
        CodeTaux::Exonere => "EXONERE",
        CodeTaux::HorsChamp => "HORS_CHAMP",
        CodeTaux::Franchise => "FRANCHISE",
        CodeTaux::Autoliquidation => "AUTOLIQUIDATION",
    }
}

fn texte_categorie(c: CategorieTvaUntdid) -> &'static str {
    match c {
        CategorieTvaUntdid::S => "S",
        CategorieTvaUntdid::Z => "Z",
        CategorieTvaUntdid::E => "E",
        CategorieTvaUntdid::AE => "AE",
        CategorieTvaUntdid::K => "K",
        CategorieTvaUntdid::G => "G",
        CategorieTvaUntdid::O => "O",
    }
}

fn texte_regime(r: RegimeConsommation) -> &'static str {
    match r {
        RegimeConsommation::SurPlace => "SUR_PLACE",
        RegimeConsommation::AEmporter => "A_EMPORTER",
        RegimeConsommation::Livraison => "LIVRAISON",
        RegimeConsommation::SansObjet => "SANS_OBJET",
    }
}

fn type_remise_ligne(t: &TypeRemiseLigne) -> TypeRemiseAttente {
    match t {
        TypeRemiseLigne::Pourcent(bp) => TypeRemiseAttente::Pourcent {
            points_de_base: *bp,
        },
        TypeRemiseLigne::Montant(m) => TypeRemiseAttente::Montant {
            centimes: m.centimes(),
        },
        TypeRemiseLigne::Offert => TypeRemiseAttente::Offert,
    }
}

fn type_remise_ticket(t: &TypeRemiseTicket) -> TypeRemiseAttente {
    match t {
        TypeRemiseTicket::Pourcent(bp) => TypeRemiseAttente::Pourcent {
            points_de_base: *bp,
        },
        TypeRemiseTicket::Montant(m) => TypeRemiseAttente::Montant {
            centimes: m.centimes(),
        },
    }
}

fn ligne_attente(l: &LignePanier) -> Result<LigneAttente, ErreurNoyau> {
    let r = &l.ligne;
    let option = match r.role {
        RoleLigne::Article => false,
        RoleLigne::Option => true,
        RoleLigne::Composition | RoleLigne::Composant => {
            return Err(refus("un menu ne peut pas être mis en attente"));
        }
    };
    let origine = match &r.prix.origine {
        OriginePrix::Liste {
            liste,
            version_prix,
            palier,
        } => OrigineAttente::Liste {
            liste: liste.as_str().to_owned(),
            version_prix: *version_prix,
            palier_milli: palier.milliemes(),
        },
        OriginePrix::Etiquette => OrigineAttente::Etiquette,
        OriginePrix::PrixLibre => OrigineAttente::PrixLibre,
        OriginePrix::VentilationMenu { .. } => {
            return Err(refus("un menu ne peut pas être mis en attente"));
        }
    };
    let mut promotions = Vec::with_capacity(r.remises.len());
    for p in &r.remises {
        match &p.origine {
            OrigineRemise::Promotion { code, version } => promotions.push(PromotionAttente {
                code: code.as_str().to_owned(),
                version: *version,
                libelle: p.libelle.as_str().to_owned(),
                montant: p.montant.centimes(),
            }),
            OrigineRemise::Manuelle { .. } => {
                return Err(refus("remise manuelle inattendue parmi les promotions"));
            }
        }
    }
    Ok(LigneAttente {
        num: l.num,
        parent: l.parent,
        article_id: r.article.id.to_string(),
        article_version: r.article.version,
        code_article: r.code_article.as_str().to_owned(),
        libelle: r.libelle.as_str().to_owned(),
        categorie: r.categorie.as_str().to_owned(),
        unite: texte_unite(r.unite).to_owned(),
        nature_operation: texte_nature(r.nature_operation).to_owned(),
        quantite_milli: r.quantite.milliemes(),
        pu: r.prix.pu.centimes(),
        base_ht: r.prix.base == BasePrix::Ht,
        origine,
        prix_barre: r.prix_barre.map(|m| m.centimes()),
        promotions,
        taux: r.taux.as_ref().map(|t| TauxAttente {
            taux_bp: t.taux.points_de_base(),
            code_taux: texte_code_taux(t.code_taux).to_owned(),
            categorie: texte_categorie(t.categorie).to_owned(),
            vatex: t.vatex.as_ref().map(|c| c.as_str().to_owned()),
            mention: t.mention.as_ref().map(|m| m.as_str().to_owned()),
            classe: t.classe.as_str().to_owned(),
            regime: texte_regime(t.regime).to_owned(),
            version_regle: t.version_regle,
            version_taux: t.version_taux,
        }),
        option,
        pu_affiche: r.pu_affiche.map(|m| m.centimes()),
        remise_manuelle: l.remise_manuelle.as_ref().map(|m| RemiseAttente {
            type_remise: type_remise_ligne(&m.type_remise),
            libelle: m.libelle.as_str().to_owned(),
            motif: m.motif.as_ref().map(|c| c.as_str().to_owned()),
        }),
        prix_reference: l.prix_reference.map(|m| m.centimes()),
        motif_prix: l.motif_prix.as_ref().map(|c| c.as_str().to_owned()),
        eligible_remise_ticket: l.eligible_remise_ticket,
    })
}

fn lignes_attente(p: &Panier) -> Result<Vec<LigneAttente>, ErreurNoyau> {
    p.lignes().iter().map(ligne_attente).collect()
}

fn remises_attente(p: &Panier) -> Vec<RemiseAttente> {
    p.remises_ticket()
        .iter()
        .map(|r| RemiseAttente {
            type_remise: type_remise_ticket(&r.type_remise),
            libelle: r.libelle.as_str().to_owned(),
            motif: r.motif.as_ref().map(|c| c.as_str().to_owned()),
        })
        .collect()
}

/// Données d'une mise en attente (hors panier).
pub(crate) struct EnteteAttente {
    pub(crate) id: String,
    pub(crate) nom: Option<String>,
    pub(crate) mis_en_attente: String,
    pub(crate) operateur: String,
    pub(crate) regime: Option<String>,
}

/// Fige un panier non vide pour la mise en attente.
pub(crate) fn figer(p: &Panier, e: EnteteAttente) -> Result<PanierAttente, ErreurNoyau> {
    if p.lignes().is_empty() {
        return Err(ErreurNoyau::PanierVide);
    }
    let ttc = p.totaux().map_err(|x| refus(x.to_string()))?.ttc.centimes();
    Ok(PanierAttente {
        id: e.id,
        nom: e.nom,
        mis_en_attente: e.mis_en_attente,
        operateur: e.operateur,
        regime: e.regime,
        ttc,
        base_ht: p.base() == BasePrix::Ht,
        lignes: lignes_attente(p)?,
        remises_ticket: remises_attente(p),
    })
}

fn base(ht: bool) -> BasePrix {
    if ht { BasePrix::Ht } else { BasePrix::Ttc }
}

/// Ligne résolue d'origine (prix du référentiel avant une éventuelle modification).
fn ligne_resolue(l: &LigneAttente) -> Result<LigneResolue, ErreurNoyau> {
    let modifie = l.prix_reference.is_some();
    let taux = match &l.taux {
        None => None,
        Some(t) => Some(TauxResolu {
            taux: TauxTva::depuis_points_de_base(t.taux_bp).map_err(|x| refus(x.to_string()))?,
            code_taux: code_taux(&t.code_taux)?,
            categorie: categorie_tva(&t.categorie)?,
            vatex: t.vatex.as_deref().map(code).transpose()?,
            mention: t.mention.as_deref().map(libelle).transpose()?,
            classe: code(&t.classe)?,
            regime: regime_conso(&t.regime)?,
            version_regle: t.version_regle,
            version_taux: t.version_taux,
        }),
    };
    let origine = match &l.origine {
        OrigineAttente::Liste {
            liste,
            version_prix,
            palier_milli,
        } => OriginePrix::Liste {
            liste: code(liste)?,
            version_prix: *version_prix,
            palier: Quantite::depuis_milliemes(*palier_milli).map_err(|x| refus(x.to_string()))?,
        },
        OrigineAttente::Etiquette => OriginePrix::Etiquette,
        OrigineAttente::PrixLibre => OriginePrix::PrixLibre,
    };
    let mut remises = Vec::with_capacity(l.promotions.len());
    for p in &l.promotions {
        remises.push(RemiseAppliquee {
            origine: OrigineRemise::Promotion {
                code: code(&p.code)?,
                version: p.version,
            },
            libelle: libelle(&p.libelle)?,
            montant: montant(p.montant)?,
        });
    }
    Ok(LigneResolue {
        article: ArticleRef {
            id: article_id(&l.article_id)?,
            version: l.article_version,
        },
        code_article: code(&l.code_article)?,
        libelle: libelle(&l.libelle)?,
        categorie: code(&l.categorie)?,
        unite: unite(&l.unite)?,
        nature_operation: nature_operation(&l.nature_operation)?,
        quantite: Quantite::depuis_milliemes(l.quantite_milli).map_err(|x| refus(x.to_string()))?,
        prix: PrixResolu {
            pu: montant(l.prix_reference.unwrap_or(l.pu))?,
            base: base(l.base_ht),
            origine,
        },
        // Une modification de prix retire promotions et prix barré (MET § 2.6.5) : rejouée.
        prix_barre: if modifie {
            None
        } else {
            l.prix_barre.map(montant).transpose()?
        },
        remises,
        taux,
        role: if l.option {
            RoleLigne::Option
        } else {
            RoleLigne::Article
        },
        pu_affiche: l.pu_affiche.map(montant).transpose()?,
    })
}

fn remise_manuelle(r: &RemiseAttente) -> Result<RemiseManuelle, ErreurNoyau> {
    Ok(RemiseManuelle {
        type_remise: match r.type_remise {
            TypeRemiseAttente::Pourcent { points_de_base } => {
                TypeRemiseLigne::Pourcent(points_de_base)
            }
            TypeRemiseAttente::Montant { centimes } => TypeRemiseLigne::Montant(montant(centimes)?),
            TypeRemiseAttente::Offert => TypeRemiseLigne::Offert,
        },
        libelle: libelle(&r.libelle)?,
        motif: r.motif.as_deref().map(code).transpose()?,
    })
}

fn remise_ticket(r: &RemiseAttente) -> Result<RemiseTicket, ErreurNoyau> {
    Ok(RemiseTicket {
        type_remise: match r.type_remise {
            TypeRemiseAttente::Pourcent { points_de_base } => {
                TypeRemiseTicket::Pourcent(points_de_base)
            }
            TypeRemiseAttente::Montant { centimes } => {
                TypeRemiseTicket::Montant(montant(centimes)?)
            }
            TypeRemiseAttente::Offert => {
                return Err(refus("« offert » n'existe que sur une ligne"));
            }
        },
        libelle: libelle(&r.libelle)?,
        motif: r.motif.as_deref().map(code).transpose()?,
    })
}

fn domaine<T, E: core::fmt::Display>(r: Result<T, E>) -> Result<T, ErreurNoyau> {
    r.map_err(|e| refus(format!("panier en attente non rejouable : {e}")))
}

/// Rejoue un panier en attente par `tilo-domain` et vérifie l'identité avec les valeurs
/// conservées (lignes, numéros, remises).
pub(crate) fn rejouer(a: &PanierAttente) -> Result<Panier, ErreurNoyau> {
    let mut panier = Panier::nouveau(base(a.base_ht));
    let mut prochain: u32 = 1;
    for l in &a.lignes {
        let resolue = ligne_resolue(l)?;
        // Mêmes numéros qu'avant la mise en attente (trous des lignes retirées recréés).
        while prochain < l.num {
            let mut bouche = resolue.clone();
            bouche.role = RoleLigne::Article;
            let n = domaine(panier.ajouter(bouche))?;
            domaine(panier.supprimer(n, None))?;
            prochain = n.saturating_add(1);
        }
        let num = match l.parent {
            None => domaine(panier.ajouter(resolue))?,
            Some(p) => domaine(panier.ajouter_option(p, resolue))?,
        };
        if num != l.num {
            return Err(refus(format!(
                "panier en attente non rejouable : ligne {num} au lieu de {}",
                l.num
            )));
        }
        prochain = num.saturating_add(1);
        if let (Some(_), Some(motif)) = (l.prix_reference, l.motif_prix.as_deref()) {
            domaine(panier.modifier_prix(num, montant(l.pu)?, code(motif)?))?;
        }
        if let Some(r) = &l.remise_manuelle {
            domaine(panier.remise_ligne(num, remise_manuelle(r)?))?;
        }
        if !l.eligible_remise_ticket {
            domaine(panier.eligibilite_remise_ticket(num, false))?;
        }
    }
    for r in &a.remises_ticket {
        domaine(panier.ajouter_remise_ticket(remise_ticket(r)?))?;
    }
    if lignes_attente(&panier)? != a.lignes || remises_attente(&panier) != a.remises_ticket {
        return Err(refus(
            "panier en attente non rejouable à l'identique (aucune valeur n'est devinée)",
        ));
    }
    Ok(panier)
}

/// Descendants (options) d'une ligne figée, en profondeur.
fn descendants(lignes: &[LigneAttente], num: u32) -> Vec<u32> {
    let mut sortie = Vec::new();
    let mut a_voir = vec![num];
    while let Some(n) = a_voir.pop() {
        for l in lignes.iter().filter(|l| l.parent == Some(n)) {
            sortie.push(l.num);
            a_voir.push(l.num);
        }
    }
    sortie
}

/// Panier figé recalculé par `tilo-domain` (total d'affichage), et vérifié rejouable.
fn recalculer(mut a: PanierAttente) -> Result<PanierAttente, ErreurNoyau> {
    let p = rejouer(&a)?;
    a.ttc = p.totaux().map_err(|x| refus(x.to_string()))?.ttc.centimes();
    Ok(a)
}

/// Renumérote des lignes figées `1..k` (parents suivis) : aucun trou à recréer au rejeu.
fn renumeroter(lignes: Vec<LigneAttente>, depart: u32) -> (Vec<LigneAttente>, BTreeMap<u32, u32>) {
    let mut table = BTreeMap::new();
    let mut prochain = depart;
    for l in &lignes {
        prochain = prochain.saturating_add(1);
        table.insert(l.num, prochain);
    }
    let lignes = lignes
        .into_iter()
        .map(|mut l| {
            l.num = table.get(&l.num).copied().unwrap_or(l.num);
            l.parent = l.parent.map(|p| table.get(&p).copied().unwrap_or(p));
            l
        })
        .collect();
    (lignes, table)
}

/// Lignes d'un panier figé vues par l'envoi en préparation (F-RES-02).
pub(crate) fn lignes_a_envoyer(a: &PanierAttente) -> Vec<tilo_domain::restauration::LigneAEnvoyer> {
    a.lignes
        .iter()
        .map(|l| tilo_domain::restauration::LigneAEnvoyer {
            num: l.num,
            code_article: l.code_article.clone(),
            libelle: l.libelle.clone(),
            categorie: l.categorie.clone(),
            quantite_milli: l.quantite_milli,
            poste: None,
        })
        .collect()
}

/// Quantités (millièmes) de toutes les lignes d'un panier figé, par numéro.
pub(crate) fn quantites(a: &PanierAttente) -> BTreeMap<u32, i64> {
    a.lignes.iter().map(|l| (l.num, l.quantite_milli)).collect()
}

/// Lignes principales d'un panier figé : `(num, quantité en millièmes)`.
pub(crate) fn lignes_principales(a: &PanierAttente) -> Vec<(u32, i64)> {
    a.lignes
        .iter()
        .filter(|l| l.parent.is_none())
        .map(|l| (l.num, l.quantite_milli))
        .collect()
}

/// **Scission** d'une commande pour le partage par article (F-RES-04, D-RES-01, MET § 2.12.5) :
/// les lignes choisies (avec leurs options) forment un nouveau panier, renuméroté, qui sera
/// validé seul (un ticket) ; le reste garde ses numéros et reste ouvert. Une quantité partielle
/// n'est admise que sur une ligne sans option, sans promotion ni remise en montant (le rejeu à
/// l'identique ne devine aucune valeur) ; une remise de ticket doit être retirée avant (elle
/// s'applique ensuite à chaque part). Rend `(part, reste, correspondance anciens → nouveaux numéros
/// de la part)`.
pub(crate) fn scinder(
    a: &PanierAttente,
    parts: &[PartScission],
    id_part: String,
) -> Result<(PanierAttente, PanierAttente, BTreeMap<u32, u32>), ErreurNoyau> {
    if !a.remises_ticket.is_empty() {
        return Err(refus(
            "remise de ticket en cours : la retirer avant le partage, puis l'appliquer à chaque part",
        ));
    }
    verifier_scission(&lignes_principales(a), parts).map_err(|e| refus(e.to_string()))?;
    let mut prises: BTreeMap<u32, i64> = BTreeMap::new();
    for p in parts {
        let l = a
            .lignes
            .iter()
            .find(|l| l.num == p.num)
            .ok_or_else(|| refus(format!("ligne {} inconnue", p.num)))?;
        let filles = descendants(&a.lignes, l.num);
        if p.quantite_milli < l.quantite_milli {
            let montant = matches!(
                l.remise_manuelle.as_ref().map(|r| &r.type_remise),
                Some(TypeRemiseAttente::Montant { .. })
            );
            if !filles.is_empty() || !l.promotions.is_empty() || montant {
                return Err(refus(format!(
                    "ligne {} : quantité partielle impossible (options, promotion ou remise en \
                     montant) ; la prendre entière",
                    l.num
                )));
            }
            prises.insert(l.num, p.quantite_milli);
        } else {
            prises.insert(l.num, l.quantite_milli);
            for f in filles {
                let q = a
                    .lignes
                    .iter()
                    .find(|x| x.num == f)
                    .map_or(0, |x| x.quantite_milli);
                prises.insert(f, q);
            }
        }
    }
    let mut part = Vec::new();
    let mut reste = Vec::new();
    for l in &a.lignes {
        match prises.get(&l.num) {
            None => reste.push(l.clone()),
            Some(&q) => {
                let mut prise = l.clone();
                prise.quantite_milli = q;
                part.push(prise);
                if q < l.quantite_milli {
                    let mut r = l.clone();
                    r.quantite_milli = l.quantite_milli.saturating_sub(q);
                    reste.push(r);
                }
            }
        }
    }
    let (part, table) = renumeroter(part, 0);
    let panier_part = recalculer(PanierAttente {
        id: id_part,
        lignes: part,
        ttc: 0,
        ..a.clone()
    })?;
    let panier_reste = recalculer(PanierAttente {
        lignes: reste,
        ttc: 0,
        ..a.clone()
    })?;
    Ok((panier_part, panier_reste, table))
}

/// **Fusion** de deux commandes de tables (F-RES-05) : les lignes de `source` sont ajoutées à
/// `cible`, renumérotées après sa dernière ligne. Refusée si une remise de ticket est en cours
/// ou si les bases ou régimes diffèrent. Rend le panier fusionné et la correspondance des
/// numéros de `source`.
pub(crate) fn fusionner(
    cible: &PanierAttente,
    source: &PanierAttente,
) -> Result<(PanierAttente, BTreeMap<u32, u32>), ErreurNoyau> {
    if !cible.remises_ticket.is_empty() || !source.remises_ticket.is_empty() {
        return Err(refus(
            "remise de ticket en cours : la retirer avant de fusionner les tables",
        ));
    }
    if cible.base_ht != source.base_ht || cible.regime != source.regime {
        return Err(refus(
            "tables de bases ou de régimes de consommation différents : fusion impossible",
        ));
    }
    let depart = cible.lignes.iter().map(|l| l.num).max().unwrap_or(0);
    let (ajout, table) = renumeroter(source.lignes.clone(), depart);
    let mut lignes = cible.lignes.clone();
    lignes.extend(ajout);
    let fusion = recalculer(PanierAttente {
        lignes,
        ttc: 0,
        ..cible.clone()
    })?;
    Ok((fusion, table))
}

/// Registre persistant des paniers en attente d'une source.
#[derive(Debug)]
pub(crate) struct RegistreAttente {
    chemin: PathBuf,
    pub(crate) paniers: Vec<PanierAttente>,
    /// Panier repris en caisse : conservé dans le fichier (coupure), masqué de la liste.
    pub(crate) repris: Option<String>,
}

impl RegistreAttente {
    /// Ouvre (ou crée vide) le registre de la source dans le répertoire du poste. Un fichier
    /// illisible est mis de côté (`.illisible`) et signalé, sans bloquer la vente.
    pub(crate) fn ouvrir(repertoire: &Path, source: &str) -> Self {
        let chemin = repertoire.join(format!("attente-{source}.json"));
        let paniers = match std::fs::read(&chemin) {
            Err(_) => Vec::new(),
            Ok(octets) => match serde_json::from_slice::<FichierAttente>(&octets) {
                Ok(f) if f.format == FORMAT => f.paniers,
                Ok(_) | Err(_) => {
                    let cote = chemin.with_extension("json.illisible");
                    if let Err(e) = std::fs::rename(&chemin, &cote) {
                        tracing::warn!(erreur = %e, "paniers en attente illisibles non déplacés");
                    }
                    tracing::warn!(
                        fichier = %cote.display(),
                        "paniers en attente illisibles mis de côté"
                    );
                    Vec::new()
                }
            },
        };
        Self {
            chemin,
            paniers,
            repris: None,
        }
    }

    /// Paniers proposés à la reprise.
    pub(crate) fn visibles(&self) -> impl Iterator<Item = &PanierAttente> {
        self.paniers
            .iter()
            .filter(|p| self.repris.as_deref() != Some(p.id.as_str()))
    }

    /// Position d'un panier proposé à la reprise.
    pub(crate) fn position_visible(&self, id: &str) -> Option<usize> {
        self.paniers
            .iter()
            .position(|p| p.id == id && self.repris.as_deref() != Some(id))
    }

    /// Met un panier en attente (remplace sa version précédente s'il avait été repris).
    pub(crate) fn deposer(&mut self, p: PanierAttente) -> Result<(), ErreurNoyau> {
        let avant = self.paniers.clone();
        let id = p.id.clone();
        self.paniers.retain(|x| x.id != id);
        self.paniers.push(p);
        if let Err(e) = self.enregistrer() {
            self.paniers = avant;
            return Err(e);
        }
        if self.repris.as_deref() == Some(id.as_str()) {
            self.repris = None;
        }
        Ok(())
    }

    /// Retire un panier soldé ou abandonné (sans effet s'il n'est pas en attente).
    pub(crate) fn retirer(&mut self, id: &str) -> Result<(), ErreurNoyau> {
        if self.repris.as_deref() == Some(id) {
            self.repris = None;
        }
        let n = self.paniers.len();
        self.paniers.retain(|p| p.id != id);
        if self.paniers.len() == n {
            return Ok(());
        }
        self.enregistrer()
    }

    /// Réécrit le fichier de façon atomique et durable (fichier et répertoire synchronisés).
    pub(crate) fn enregistrer(&self) -> Result<(), ErreurNoyau> {
        let f = FichierAttente {
            format: FORMAT,
            paniers: self.paniers.clone(),
        };
        let octets = serde_json::to_vec_pretty(&f)
            .map_err(|e| ErreurNoyau::Donnee(format!("paniers en attente : {e}")))?;
        tilo_store_local::ecrire_durable(&self.chemin, &octets)
            .map_err(|e| ErreurNoyau::Donnee(format!("paniers en attente non enregistrés : {e}")))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use tilo_domain::identifiants::ArticleId;
    use tilo_domain::valeurs::{Code, Libelle, Montant};

    fn ligne(code_article: &str, pu: i64, bp: u16) -> LigneResolue {
        LigneResolue {
            article: ArticleRef {
                id: ArticleId::depuis_u128(0xabc),
                version: 2,
            },
            code_article: Code::nouveau(code_article).unwrap(),
            libelle: Libelle::nouveau("Café crème").unwrap(),
            categorie: Code::nouveau("BOISSONS").unwrap(),
            unite: Unite::Piece,
            nature_operation: NatureOperation::Bien,
            quantite: Quantite::depuis_milliemes(2000).unwrap(),
            prix: PrixResolu {
                pu: Montant::depuis_centimes(pu).unwrap(),
                base: BasePrix::Ttc,
                origine: OriginePrix::Liste {
                    liste: Code::nouveau("BASE").unwrap(),
                    version_prix: 3,
                    palier: Quantite::ZERO,
                },
            },
            prix_barre: None,
            remises: vec![],
            taux: Some(TauxResolu {
                taux: TauxTva::depuis_points_de_base(bp).unwrap(),
                code_taux: CodeTaux::Intermediaire,
                categorie: CategorieTvaUntdid::S,
                vatex: None,
                mention: None,
                classe: Code::nouveau("STANDARD").unwrap(),
                regime: RegimeConsommation::SurPlace,
                version_regle: 1,
                version_taux: 1,
            }),
            role: RoleLigne::Article,
            pu_affiche: None,
        }
    }

    fn entete() -> EnteteAttente {
        EnteteAttente {
            id: "P-E01-P01-PANIER-1".to_owned(),
            nom: Some("Table 4".to_owned()),
            mis_en_attente: "2027-01-04T09:00:00.000Z".to_owned(),
            operateur: "OP-1".to_owned(),
            regime: None,
        }
    }

    #[test]
    fn rejeu_a_l_identique_avec_trous_prix_modifie_et_remises() {
        let mut p = Panier::nouveau(BasePrix::Ttc);
        let a = p.ajouter(ligne("CAFE", 250, 1000)).unwrap();
        let b = p.ajouter(ligne("THE", 300, 1000)).unwrap();
        let c = p.ajouter(ligne("JUS", 420, 550)).unwrap();
        p.supprimer(b, None).unwrap();
        p.modifier_prix(
            a,
            Montant::depuis_centimes(200).unwrap(),
            Code::nouveau("GESTE").unwrap(),
        )
        .unwrap();
        p.remise_ligne(
            c,
            RemiseManuelle {
                type_remise: TypeRemiseLigne::Pourcent(1000),
                libelle: Libelle::nouveau("-10 %").unwrap(),
                motif: None,
            },
        )
        .unwrap();
        p.ajouter_remise_ticket(RemiseTicket {
            type_remise: TypeRemiseTicket::Montant(Montant::depuis_centimes(50).unwrap()),
            libelle: Libelle::nouveau("Fidélité").unwrap(),
            motif: None,
        })
        .unwrap();
        let fige = figer(&p, entete()).unwrap();
        let json = serde_json::to_string(&fige).unwrap();
        let relu: PanierAttente = serde_json::from_str(&json).unwrap();
        assert_eq!(relu, fige);
        let rejoue = rejouer(&relu).unwrap();
        assert_eq!(rejoue.lignes(), p.lignes());
        assert_eq!(rejoue.remises_ticket(), p.remises_ticket());
        assert_eq!(rejoue.totaux().unwrap(), p.totaux().unwrap());
    }

    #[test]
    fn valeur_alteree_refusee() {
        let mut p = Panier::nouveau(BasePrix::Ttc);
        p.ajouter(ligne("CAFE", 250, 1000)).unwrap();
        let mut fige = figer(&p, entete()).unwrap();
        fige.lignes[0].num = 0;
        assert!(rejouer(&fige).is_err());
        assert!(matches!(
            figer(&Panier::nouveau(BasePrix::Ttc), entete()),
            Err(ErreurNoyau::PanierVide)
        ));
    }

    /// Opération aléatoire sur un panier.
    #[derive(Clone, Debug)]
    enum Op {
        Ajouter(u8, i64, i64),
        Retirer(u32),
        Prix(u32, i64),
        RemiseLigne(u32, u16),
        RemiseTicket(i64),
        Exclure(u32),
    }

    fn op() -> impl proptest::strategy::Strategy<Value = Op> {
        use proptest::prelude::*;
        prop_oneof![
            4 => (0u8..3, 1i64..5_000, 0i64..10_000).prop_map(|(a, q, p)| Op::Ajouter(a, q, p)),
            1 => (1u32..8).prop_map(Op::Retirer),
            1 => (1u32..8, 0i64..10_000).prop_map(|(n, p)| Op::Prix(n, p)),
            1 => (1u32..8, 0u16..=10_000).prop_map(|(n, b)| Op::RemiseLigne(n, b)),
            1 => (0i64..500).prop_map(Op::RemiseTicket),
            1 => (1u32..8).prop_map(Op::Exclure),
        ]
    }

    /// Applique une opération ; un refus laisse le panier inchangé (le résultat est ignoré,
    /// comme à l'écran où l'opération refusée est simplement signalée).
    fn appliquer(p: &mut Panier, o: Op) {
        let _ = match o {
            Op::Ajouter(a, q, pu) => {
                let (code, bp) = [("CAFE", 1000), ("JUS", 550), ("MUG", 2000)][usize::from(a)];
                let mut l = ligne(code, pu, bp);
                l.quantite = Quantite::depuis_milliemes(q).unwrap();
                p.ajouter(l).map(|_| ())
            }
            Op::Retirer(n) => p.supprimer(n, None),
            Op::Prix(n, pu) => p.modifier_prix(
                n,
                Montant::depuis_centimes(pu).unwrap(),
                Code::nouveau("GESTE").unwrap(),
            ),
            Op::RemiseLigne(n, bp) => p.remise_ligne(
                n,
                RemiseManuelle {
                    type_remise: TypeRemiseLigne::Pourcent(bp),
                    libelle: Libelle::nouveau("Remise").unwrap(),
                    motif: None,
                },
            ),
            Op::RemiseTicket(c) => p.ajouter_remise_ticket(RemiseTicket {
                type_remise: TypeRemiseTicket::Montant(Montant::depuis_centimes(c).unwrap()),
                libelle: Libelle::nouveau("Fidélité").unwrap(),
                motif: None,
            }),
            Op::Exclure(n) => p.eligibilite_remise_ticket(n, false),
        };
    }

    fn jouer(ops: Vec<Op>) -> Panier {
        let mut p = Panier::nouveau(BasePrix::Ttc);
        for o in ops {
            appliquer(&mut p, o);
        }
        p
    }

    /// Fige, relit (aller-retour JSON) et rejoue : lignes, remises et totaux identiques.
    fn verifier_rejeu(p: &Panier) {
        if p.lignes().is_empty() {
            return;
        }
        let fige = figer(p, entete()).unwrap();
        let relu: PanierAttente =
            serde_json::from_str(&serde_json::to_string(&fige).unwrap()).unwrap();
        let rejoue = rejouer(&relu).unwrap();
        assert_eq!(rejoue.lignes(), p.lignes());
        assert_eq!(rejoue.remises_ticket(), p.remises_ticket());
        assert_eq!(rejoue.totaux().unwrap(), p.totaux().unwrap());
    }

    /// Régression (F-ENC-09, TECH-STO-05) : une remise de ligne puis un prix ramené à 0 rendaient
    /// la remise de ticket incalculable ; le panier accepté à la saisie n'était plus ni figé ni
    /// rejoué (« remise de ticket impossible »). Le prix à 0 est désormais refusé et annulé.
    #[test]
    fn prix_a_zero_sous_remise_de_ticket_refuse_et_rejeu_fidele() {
        let p = jouer(vec![
            Op::Ajouter(0, 93, 4264),
            Op::RemiseTicket(18),
            Op::RemiseLigne(1, 8285),
            Op::Prix(1, 0),
        ]);
        assert_eq!(p.lignes()[0].prix_reference, None, "prix à 0 refusé");
        assert!(p.lignes()[0].remise_manuelle.is_some());
        verifier_rejeu(&p);
    }

    /// Régression : panier vidé en gardant ses remises de ticket, puis ligne à 0 ajoutée.
    #[test]
    fn ajout_sous_remise_de_ticket_incalculable_refuse() {
        let p = jouer(vec![
            Op::Ajouter(0, 98, 7955),
            Op::RemiseTicket(284),
            Op::RemiseTicket(307),
            Op::Retirer(1),
            Op::Ajouter(0, 1, 0),
        ]);
        assert!(p.lignes().is_empty(), "ajout refusé");
        assert_eq!(p.remises_ticket().len(), 2);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]
        /// F-ENC-09 : tout panier mis en attente est rejoué à l'identique (lignes, numéros,
        /// remises, totaux calculés par `tilo-domain`), après aller-retour JSON.
        #[test]
        fn tout_panier_en_attente_se_rejoue_a_l_identique(ops in proptest::collection::vec(op(), 1..20)) {
            verifier_rejeu(&jouer(ops));
        }
    }

    #[test]
    fn registre_persistant_et_fichier_illisible_mis_de_cote() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Panier::nouveau(BasePrix::Ttc);
        p.ajouter(ligne("CAFE", 250, 1000)).unwrap();
        let mut r = RegistreAttente::ouvrir(dir.path(), "P-E01-P01");
        assert!(r.paniers.is_empty());
        r.paniers.push(figer(&p, entete()).unwrap());
        r.enregistrer().unwrap();
        let relu = RegistreAttente::ouvrir(dir.path(), "P-E01-P01");
        assert_eq!(relu.paniers, r.paniers);
        assert!(
            RegistreAttente::ouvrir(dir.path(), "F-E01-P01")
                .paniers
                .is_empty()
        );
        std::fs::write(dir.path().join("attente-P-E01-P01.json"), b"{pas du json").unwrap();
        assert!(
            RegistreAttente::ouvrir(dir.path(), "P-E01-P01")
                .paniers
                .is_empty()
        );
        assert!(dir.path().join("attente-P-E01-P01.json.illisible").exists());
    }
}
