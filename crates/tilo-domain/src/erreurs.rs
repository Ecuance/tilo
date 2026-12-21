// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Erreurs typées de la crate (`thiserror`). Aucune fonction publique ne panique.

use crate::catalogue::{RegimeConsommation, TerritoireTva};
use crate::identifiants::{ArticleId, CategorieId, ClasseFiscaleId, ListePrixId, ReglePrixId};
use crate::temps::DateCivile;
use crate::valeurs::Montant;

/// Erreur de construction ou d'analyse d'une valeur.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurValeur {
    /// Montant hors de la borne canonique `[-(2^53 - 1), 2^53 - 1]` centimes.
    #[error("montant hors bornes canoniques : {0} centimes")]
    MontantHorsBornes(i128),
    /// Quantité hors de la borne canonique (millièmes).
    #[error("quantité hors bornes canoniques : {0} millièmes")]
    QuantiteHorsBornes(i128),
    /// Taux de TVA supérieur à 10 000 points de base.
    #[error("taux de TVA hors bornes : {0} points de base")]
    TauxHorsBornes(u32),
    /// Chaîne décimale non reconnue.
    #[error("format décimal invalide : {0:?}")]
    FormatInvalide(String),
    /// Trop de décimales pour l'unité (2 pour un montant, 3 pour une quantité).
    #[error("précision excessive : {0:?}")]
    PrecisionExcessive(String),
    /// Code métier invalide (majuscules, chiffres, `_`, `-`, 1 à 40 caractères).
    #[error("code invalide : {0:?}")]
    CodeInvalide(String),
    /// Libellé vide, trop long ou contenant des caractères de contrôle.
    #[error("libellé invalide : {0:?}")]
    LibelleInvalide(String),
    /// Date ou heure invalide.
    #[error("date ou heure invalide")]
    DateInvalide,
}

/// Erreur d'un calcul normatif (MET § 4).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCalcul {
    /// Dépassement arithmétique ou de la borne canonique.
    #[error("dépassement arithmétique")]
    Depassement,
    /// Une remise dépasse le montant sur lequel elle porte (I-VEN-03).
    #[error("remise supérieure au montant restant")]
    RemiseSuperieureAuBrut,
    /// Répartition impossible : poids négatif, somme des poids nulle ou montant négatif.
    #[error("répartition au plus fort reste impossible")]
    RepartitionImpossible,
    /// Un poids de ventilation de menu est nul ou négatif (MET § 4.5).
    #[error("poids de ventilation nul ou négatif")]
    PoidsNul,
    /// Montant négatif là où un montant positif ou nul est exigé.
    #[error("montant négatif interdit : {0}")]
    MontantNegatif(Montant),
}

/// Erreur de validation d'un instantané de catalogue (I-CAT-*).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurInstantane {
    /// Identifiant ou clé figée en double.
    #[error("doublon : {0}")]
    Doublon(String),
    /// Référence vers un objet absent de l'instantané.
    #[error("référence inconnue : {0}")]
    ReferenceInconnue(String),
    /// Chevauchement de périodes pour une même clé dans une version (I-CAT-08).
    #[error("chevauchement de périodes (I-CAT-08) : {0}")]
    Chevauchement(String),
    /// Période vide ou inversée.
    #[error("période vide ou inversée : {0}")]
    PeriodeInvalide(String),
    /// Période antérieure à l'effet de sa version (I-CAT-06).
    #[error("période rétroactive (I-CAT-06) : {0}")]
    Retroactivite(String),
    /// Versions d'une série non strictement croissantes ou publication décroissante (I-CAT-05).
    #[error("versions incohérentes (I-CAT-05) : {0}")]
    VersionsIncoherentes(String),
    /// Liste BASE absente, multiple, non TTC ou de priorité non nulle (I-CAT-20, CP-05).
    #[error("liste BASE invalide (I-CAT-20) : {0}")]
    ListeBase(String),
    /// Taux incohérent avec son code ou sa catégorie UNTDID (I-CAT-19).
    #[error("taux incohérent (I-CAT-19) : {0}")]
    TauxIncoherent(String),
    /// Matrice de TVA d'un territoire non totale (I-CAT-17).
    #[error("matrice de TVA incomplète (I-CAT-17) : {0}")]
    MatriceIncomplete(String),
    /// Arbre des catégories cyclique ou trop profond (I-CAT-10).
    #[error("arbre des catégories invalide (I-CAT-10) : {0}")]
    Categories(String),
    /// Composition invalide (I-CAT-15).
    #[error("composition invalide (I-CAT-15) : {0}")]
    Composition(String),
    /// Promotion invalide (créneau, prix de référence manquant : I-CAT-23).
    #[error("promotion invalide : {0}")]
    Promotion(String),
    /// Article incohérent (unité / mode de quantité, nature).
    #[error("article invalide : {0}")]
    Article(String),
}

/// Erreur de résolution du prix ou du taux d'une ligne (catalogue § 7). La vente est refusée.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurResolution {
    /// Article absent de l'instantané.
    #[error("article inconnu : {0}")]
    ArticleInconnu(ArticleId),
    /// Article retiré (`actif = false`).
    #[error("article retiré : {0}")]
    ArticleRetire(ArticleId),
    /// Article non diffusé sur cet établissement ou ce canal.
    #[error("article non diffusé : {0}")]
    NonDiffuse(ArticleId),
    /// Nature d'article non vendable dans ce contexte (D-CLO-04).
    #[error("nature d'article non vendable : {0}")]
    NatureNonVendable(ArticleId),
    /// Quantité nulle, négative ou incompatible avec le mode de quantité.
    #[error("quantité invalide")]
    QuantiteInvalide,
    /// Aucune liste de prix ne fournit de prix à cet instant.
    #[error("article sans prix : {0}")]
    ArticleSansPrix(ArticleId),
    /// Prix libre saisi pour un article qui ne l'autorise pas, ou base incompatible.
    #[error("saisie de prix incompatible avec l'article ou la base du ticket")]
    SaisieIncompatible,
    /// Aucun taux déterminable : jamais de taux par défaut (« fail closed », catalogue § 7.5).
    #[error(
        "taux indéterminé : classe {classe}, régime {regime:?}, territoire {territoire:?}, date {date}"
    )]
    TauxIndetermine {
        /// Classe fiscale de l'article.
        classe: ClasseFiscaleId,
        /// Régime de consommation retenu.
        regime: RegimeConsommation,
        /// Territoire de TVA de l'établissement.
        territoire: TerritoireTva,
        /// Date civile locale de l'ajout de la ligne.
        date: DateCivile,
    },
    /// Classe fiscale absente ou inactive.
    #[error("classe fiscale inconnue ou inactive : {0}")]
    ClasseInconnue(ClasseFiscaleId),
    /// Catégorie absente.
    #[error("catégorie inconnue : {0}")]
    CategorieInconnue(CategorieId),
    /// Composition absente ou choix incomplets / invalides.
    #[error("composition incomplète ou invalide : {0}")]
    CompositionInvalide(String),
    /// Erreur de calcul sous-jacente.
    #[error(transparent)]
    Calcul(#[from] ErreurCalcul),
    /// Liste de prix inconnue (référence de contexte).
    #[error("liste de prix inconnue : {0}")]
    ListeInconnue(ListePrixId),
    /// Prix de référence absent pour une promotion annoncée (I-CAT-23).
    #[error("prix de référence absent pour la promotion {0}")]
    PrixReferenceAbsent(ReglePrixId),
}

/// Erreur sur un règlement ou le rendu de monnaie (MET § 4.6).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurReglement {
    /// Moyen de paiement inconnu ou inactif.
    #[error("moyen de paiement inconnu ou inactif : {0}")]
    MoyenInconnu(String),
    /// Moyen de paiement en double dans le référentiel.
    #[error("moyen de paiement en double : {0}")]
    MoyenEnDouble(String),
    /// Rendu autorisé sur un moyen qui n'est pas des espèces (le rendu est toujours en espèces).
    #[error("rendu autorisé hors espèces : {0}")]
    RenduHorsEspeces(String),
    /// Montant de règlement nul ou de signe incompatible avec la nature du ticket.
    #[error("montant de règlement invalide : {0}")]
    MontantInvalide(Montant),
    /// La somme des règlements ne couvre pas le total.
    #[error("reste à payer : {0}")]
    ResteAPayer(Montant),
    /// Surplus apporté par des moyens sans rendu (D-MET-10 : refus).
    #[error("surplus non rendable : {0}")]
    SurplusNonRendable(Montant),
    /// Remboursement d'une correction différent du total exact.
    #[error("remboursement inexact : écart {0}")]
    RemboursementInexact(Montant),
    /// Moyen non autorisé en remboursement.
    #[error("remboursement non autorisé sur le moyen {0}")]
    RemboursementNonAutorise(String),
    /// Erreur de calcul sous-jacente.
    #[error(transparent)]
    Calcul(#[from] ErreurCalcul),
}

/// Violation d'un invariant de ticket (I-VEN-*), vérifié avant toute remise à `tilo-fiscal`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invariant {invariant} violé : {detail}")]
pub struct ErreurInvariant {
    /// Identifiant de l'invariant (ex. `I-VEN-01`).
    pub invariant: &'static str,
    /// Détail lisible.
    pub detail: String,
}

/// Erreur de manipulation du panier ou de validation du ticket.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurVente {
    /// Ligne de panier inconnue.
    #[error("ligne de panier inconnue : {0}")]
    LigneInconnue(u32),
    /// Opération non permise sur ce rôle de ligne.
    #[error("opération non permise sur cette ligne : {0}")]
    OperationInterdite(String),
    /// Base de prix différente de celle du ticket (un ticket ne mélange pas les bases).
    #[error("base de prix incompatible avec le ticket")]
    BaseIncompatible,
    /// Imbrication d'options trop profonde (I-VEN-09 : profondeur ≤ 3).
    #[error("imbrication d'options trop profonde")]
    ProfondeurOptions,
    /// Panier vide à la validation.
    #[error("panier vide")]
    PanierVide,
    /// Remise de ticket sans ligne éligible ou supérieure à la base.
    #[error("remise de ticket impossible")]
    RemiseTicketImpossible,
    /// Correction d'un ticket qui n'est pas une vente, ou retour invalide.
    #[error("correction invalide : {0}")]
    CorrectionInvalide(String),
    /// Erreur de calcul.
    #[error(transparent)]
    Calcul(#[from] ErreurCalcul),
    /// Erreur de règlement.
    #[error(transparent)]
    Reglement(#[from] ErreurReglement),
    /// Violation d'invariant.
    #[error(transparent)]
    Invariant(#[from] ErreurInvariant),
}
