// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Reconstruction **vérifiée** d'un ticket métier (`TicketValide`) à partir de son canon signé.
//!
//! Une annulation ou un retour se calcule par `tilo-domain` à partir du ticket d'origine
//! (`TicketValide::annulation`, `TicketValide::retour`). Après un redémarrage, seul le canon
//! scellé subsiste : le ticket est donc recalculé en rejouant le panier (mêmes lignes, mêmes
//! numéros, remises, règlements) puis **reconverti** en canon ; la reconstruction n'est admise
//! que si le canon obtenu est **identique** au canon stocké (tous champs). Aucune valeur
//! fiscale n'est jamais « devinée » : en cas d'écart, la correction est refusée
//! ([`Erreur::Reconstruction`]).
//!
//! Les retours antérieurs sont rejoués dans l'ordre de la chaîne pour reconstituer le cumul
//! (`CumulRetours`), chacun étant lui aussi vérifié contre son canon (INV-INALT-06).
//!
//! Partagé par le poste et le poste virtuel de vente en ligne.
//!
//! Limites : menus (`COMPOSITION` / `COMPOSANT`) non reconstruits.

use tilo_domain::catalogue::{
    ArticleRef, CategorieTvaUntdid, CodeTaux, LigneResolue, NatureOperation,
    OriginePrix as OrigineMetier, OrigineRemise, PrixResolu, RegimeConsommation, RemiseAppliquee,
    RoleLigne, TauxResolu, Unite,
};
use tilo_domain::identifiants::ArticleId;
use tilo_domain::reglement::{MoyensPaiement, ReglementSaisi};
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Montant, Quantite, TauxTva};
use tilo_domain::vente::{
    CumulRetours, DemandeRetour, Panier, ReferenceDocument, RemiseManuelle, RemiseTicket,
    TicketValide, TypeRemiseLigne, TypeRemiseTicket,
};
use tilo_fiscal::ticket::{
    BaseCalcul, LigneTicket, NatureTicket, RoleLigne as RoleCanon, TicketCanonV1,
};

use crate::Erreur;
use crate::conversion::{ContexteTicket, ticket_canon};

fn impossible(detail: impl Into<String>) -> Erreur {
    Erreur::Reconstruction(detail.into())
}

fn valeur<T, E: core::fmt::Display>(r: Result<T, E>) -> Result<T, Erreur> {
    r.map_err(|e| impossible(e.to_string()))
}

/// Contexte d'émission recopié depuis le canon.
pub fn contexte_du_canon(c: &TicketCanonV1) -> ContexteTicket {
    ContexteTicket {
        etablissement: c.etablissement.clone(),
        poste: c.poste.clone(),
        libelle_poste: c.libelle_poste.clone(),
        operateur: c.operateur.clone(),
        session: c.session.clone(),
        horodatage: c.horodatage,
        tz_min: c.tz_min,
        date_metier: c.date_metier,
        forme: c.forme,
        correction: c.correction.clone(),
        lien: c.lien.clone(),
        client_ref: c.client_ref.clone(),
        version_logicielle: c.version_logicielle.clone(),
        hors_ligne: c.hors_ligne,
    }
}

/// Contrôle d'identité : le ticket recalculé redonne exactement le canon stocké.
fn verifier(t: &TicketValide, canon: &TicketCanonV1) -> Result<(), Erreur> {
    let recalcule = ticket_canon(t, &contexte_du_canon(canon))?;
    if recalcule == *canon {
        Ok(())
    } else {
        Err(impossible(
            "le ticket recalculé diffère du canon stocké (aucune correction n'est déduite)",
        ))
    }
}

/// Identifiant d'article (UUID).
pub fn article_id(texte: &str) -> Result<ArticleId, Erreur> {
    let hex: String = texte.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return Err(impossible(format!("identifiant d'article {texte}")));
    }
    Ok(ArticleId::depuis_u128(valeur(u128::from_str_radix(
        &hex, 16,
    ))?))
}

/// Unité de vente.
pub fn unite(s: &str) -> Result<Unite, Erreur> {
    Ok(match s {
        "PIECE" => Unite::Piece,
        "KG" => Unite::Kg,
        "LITRE" => Unite::Litre,
        "METRE" => Unite::Metre,
        "METRE_CARRE" => Unite::MetreCarre,
        "HEURE" => Unite::Heure,
        autre => return Err(impossible(format!("unité {autre}"))),
    })
}

/// Nature d'opération (bien ou service).
pub fn nature_operation(s: &str) -> Result<NatureOperation, Erreur> {
    Ok(match s {
        "BIEN" => NatureOperation::Bien,
        "SERVICE" => NatureOperation::Service,
        autre => return Err(impossible(format!("nature d'opération {autre}"))),
    })
}

/// Code de taux.
pub fn code_taux(s: &str) -> Result<CodeTaux, Erreur> {
    Ok(match s {
        "NORMAL" => CodeTaux::Normal,
        "INTERMEDIAIRE" => CodeTaux::Intermediaire,
        "REDUIT" => CodeTaux::Reduit,
        "PARTICULIER" => CodeTaux::Particulier,
        "SPECIFIQUE" => CodeTaux::Specifique,
        "ZERO" => CodeTaux::Zero,
        "EXONERE" => CodeTaux::Exonere,
        "HORS_CHAMP" => CodeTaux::HorsChamp,
        "FRANCHISE" => CodeTaux::Franchise,
        "AUTOLIQUIDATION" => CodeTaux::Autoliquidation,
        autre => return Err(impossible(format!("code de taux {autre}"))),
    })
}

/// Catégorie UNTDID 5305.
pub fn categorie_tva(s: &str) -> Result<CategorieTvaUntdid, Erreur> {
    Ok(match s {
        "S" => CategorieTvaUntdid::S,
        "Z" => CategorieTvaUntdid::Z,
        "E" => CategorieTvaUntdid::E,
        "AE" => CategorieTvaUntdid::AE,
        "K" => CategorieTvaUntdid::K,
        "G" => CategorieTvaUntdid::G,
        "O" => CategorieTvaUntdid::O,
        autre => return Err(impossible(format!("catégorie de TVA {autre}"))),
    })
}

/// Régime de consommation.
pub fn regime_conso(s: &str) -> Result<RegimeConsommation, Erreur> {
    Ok(match s {
        "SUR_PLACE" => RegimeConsommation::SurPlace,
        "A_EMPORTER" => RegimeConsommation::AEmporter,
        "LIVRAISON" => RegimeConsommation::Livraison,
        "SANS_OBJET" => RegimeConsommation::SansObjet,
        autre => return Err(impossible(format!("régime {autre}"))),
    })
}

/// Code métier.
pub fn code(s: &str) -> Result<Code, Erreur> {
    valeur(Code::nouveau(s))
}

/// Libellé métier.
pub fn libelle(s: &str) -> Result<Libelle, Erreur> {
    valeur(Libelle::nouveau(s))
}

/// Montant en centimes.
pub fn montant(c: i64) -> Result<Montant, Erreur> {
    valeur(Montant::depuis_centimes(c))
}

fn origine_prix(l: &LigneTicket) -> Result<OrigineMetier, Erreur> {
    let o = &l.origine_prix;
    Ok(match o.type_origine.as_str() {
        "LISTE" => OrigineMetier::Liste {
            liste: code(o.liste.as_deref().unwrap_or_default())?,
            version_prix: o.version_prix.unwrap_or_default(),
            palier: valeur(Quantite::depuis_milliemes(
                o.palier_milli.unwrap_or_default(),
            ))?,
        },
        "ETIQUETTE" => OrigineMetier::Etiquette,
        "PRIX_LIBRE" => OrigineMetier::PrixLibre,
        autre => return Err(impossible(format!("origine de prix {autre} (menus)"))),
    })
}

/// Ligne résolue équivalente à une ligne de canon (valeurs recopiées).
fn ligne_resolue(l: &LigneTicket, base: BasePrix) -> Result<LigneResolue, Erreur> {
    let role = match l.role {
        RoleCanon::Article => RoleLigne::Article,
        RoleCanon::Option => RoleLigne::Option,
        RoleCanon::Composition | RoleCanon::Composant => {
            return Err(impossible("menu (composition) non reconstruit"));
        }
    };
    let taux = match (&l.taux, l.taux_tva_bp) {
        (Some(t), Some(bp)) => Some(TauxResolu {
            taux: valeur(TauxTva::depuis_points_de_base(valeur(u16::try_from(bp))?))?,
            code_taux: code_taux(&t.code_taux)?,
            categorie: categorie_tva(&t.categorie_tva)?,
            vatex: t.vatex.as_deref().map(code).transpose()?,
            mention: t.mention.as_deref().map(libelle).transpose()?,
            classe: code(&t.classe_fiscale)?,
            regime: regime_conso(&t.regime_conso)?,
            version_regle: t.version_regle,
            version_taux: t.version_taux,
        }),
        (None, None) => None,
        _ => return Err(impossible("taux incomplet")),
    };
    let mut remises = Vec::new();
    for r in l.remises.iter().filter(|r| r.origine == "PROMOTION") {
        remises.push(RemiseAppliquee {
            origine: OrigineRemise::Promotion {
                code: code(r.code.as_deref().unwrap_or_default())?,
                version: r.version.unwrap_or_default(),
            },
            libelle: libelle(&r.libelle)?,
            montant: montant(r.montant)?,
        });
    }
    Ok(LigneResolue {
        article: ArticleRef {
            id: article_id(&l.article_ref.id)?,
            version: l.article_ref.version,
        },
        code_article: code(&l.code_article)?,
        libelle: libelle(&l.libelle)?,
        categorie: code(&l.categorie)?,
        unite: unite(&l.unite)?,
        nature_operation: nature_operation(&l.nature_operation)?,
        quantite: valeur(Quantite::depuis_milliemes(l.quantite_milli))?,
        prix: PrixResolu {
            pu: montant(l.prix_reference.unwrap_or(l.pu))?,
            base,
            origine: origine_prix(l)?,
        },
        prix_barre: l.prix_barre.map(montant).transpose()?,
        remises,
        taux,
        role,
        pu_affiche: l.pu_affiche.map(montant).transpose()?,
    })
}

fn reglements_saisis(c: &TicketCanonV1) -> Result<Vec<ReglementSaisi>, Erreur> {
    c.reglements
        .iter()
        .map(|r| {
            Ok(ReglementSaisi {
                moyen: code(&r.moyen)?,
                montant: montant(r.montant)?,
                ref_externe: r.ref_externe.clone(),
            })
        })
        .collect()
}

/// Recalcule une **vente** à partir de son canon et vérifie l'identité du canon recalculé.
pub fn reconstruire_vente(
    canon: &TicketCanonV1,
    moyens: &MoyensPaiement,
) -> Result<TicketValide, Erreur> {
    if canon.nature != NatureTicket::Vente {
        return Err(impossible("seule une vente se reconstruit"));
    }
    let base = match canon.base_calcul {
        BaseCalcul::Ttc => BasePrix::Ttc,
        BaseCalcul::Ht => BasePrix::Ht,
    };
    let mut panier = Panier::nouveau(base);
    let mut prochain: u32 = 1;
    let avec_remises_ticket = !canon.remises_globales.is_empty();
    for l in &canon.lignes {
        let resolue = ligne_resolue(l, base)?;
        // Mêmes numéros que l'original : les lignes supprimées avant validation laissent des
        // trous, recréés par des lignes ajoutées puis retirées.
        while prochain < l.num {
            let n = panier
                .ajouter(resolue.clone())
                .map_err(|e| impossible(e.to_string()))?;
            panier
                .supprimer(n, None)
                .map_err(|e| impossible(e.to_string()))?;
            prochain = n.saturating_add(1);
        }
        let num = match l.parent_num {
            None => panier.ajouter(resolue),
            Some(p) => panier.ajouter_option(p, resolue),
        }
        .map_err(|e| impossible(e.to_string()))?;
        if num != l.num {
            return Err(impossible(format!(
                "numéro de ligne {num} au lieu de {}",
                l.num
            )));
        }
        prochain = num.saturating_add(1);
        if let (Some(_), Some(motif)) = (l.prix_reference, l.motif_prix.as_deref()) {
            panier
                .modifier_prix(num, montant(l.pu)?, code(motif)?)
                .map_err(|e| impossible(e.to_string()))?;
        }
        let manuelles: Vec<_> = l
            .remises
            .iter()
            .filter(|r| r.origine == "MANUELLE")
            .collect();
        match manuelles.as_slice() {
            [] => {}
            [r] => panier
                .remise_ligne(
                    num,
                    RemiseManuelle {
                        type_remise: TypeRemiseLigne::Montant(montant(r.montant)?),
                        libelle: libelle(&r.libelle)?,
                        motif: r.motif.as_deref().map(code).transpose()?,
                    },
                )
                .map_err(|e| impossible(e.to_string()))?,
            _ => return Err(impossible("plusieurs remises manuelles sur une ligne")),
        }
        if avec_remises_ticket && l.parts_remise_ticket.iter().all(|p| *p == 0) {
            panier
                .eligibilite_remise_ticket(num, false)
                .map_err(|e| impossible(e.to_string()))?;
        }
    }
    for r in &canon.remises_globales {
        panier
            .ajouter_remise_ticket(RemiseTicket {
                type_remise: TypeRemiseTicket::Montant(montant(r.montant)?),
                libelle: libelle(&r.libelle)?,
                motif: r.motif.as_deref().map(code).transpose()?,
            })
            .map_err(|e| impossible(e.to_string()))?;
    }
    let t = panier
        .valider(&reglements_saisis(canon)?, moyens)
        .map_err(|e| impossible(e.to_string()))?;
    verifier(&t, canon)?;
    Ok(t)
}

/// Demandes de retour équivalentes à un canon de retour (lignes de premier niveau).
fn demandes(c: &TicketCanonV1) -> Result<Vec<DemandeRetour>, Erreur> {
    c.lignes
        .iter()
        .filter(|l| l.parent_num.is_none())
        .map(|l| {
            Ok(DemandeRetour {
                num: l
                    .ref_num
                    .ok_or_else(|| impossible("ligne de retour sans ligne d'origine"))?,
                quantite: valeur(Quantite::depuis_milliemes(
                    l.quantite_milli.saturating_abs(),
                ))?,
            })
        })
        .collect()
}

/// Rejoue les retours déjà scellés d'un original (dans l'ordre de la chaîne) et rend le cumul.
pub fn cumul_retours(
    original: &TicketValide,
    numero_original: &str,
    retours: &[&TicketCanonV1],
    moyens: &MoyensPaiement,
) -> Result<CumulRetours, Erreur> {
    let mut cumul = CumulRetours::nouveau();
    for r in retours {
        if r.nature != NatureTicket::Retour {
            return Err(impossible("correction antérieure autre qu'un retour"));
        }
        let t = original
            .retour(
                ReferenceDocument(numero_original.to_owned()),
                &demandes(r)?,
                &cumul,
                &reglements_saisis(r)?,
                moyens,
            )
            .map_err(|e| impossible(e.to_string()))?;
        verifier(&t, r)?;
        cumul
            .enregistrer(&t)
            .map_err(|e| impossible(e.to_string()))?;
    }
    Ok(cumul)
}
