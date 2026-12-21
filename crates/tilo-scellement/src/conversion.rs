// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Conversion `TicketValide` (`tilo-domain`) → canon `TICKET` (`tilo-fiscal`).
//!
//! Toutes les valeurs du ticket métier sont **recopiées** (catalogue § 7.7 ; D-CAT-22 retenue comme
//! hypothèse : explication du taux, remises, liste de prix) ; le contexte d'émission (établissement,
//! poste, opérateur, instant, journée commerciale, correction) est fourni par l'appelant, car il
//! n'appartient pas au calcul métier. Les énumérations métier sont traduites par des `match`
//! exhaustifs : toute nouvelle valeur métier oblige à décider de son code canonique.

use tilo_domain::calcul::MontantsLigne;
use tilo_domain::catalogue::{
    CategorieTvaUntdid, CodeTaux, MethodeVentilation, NatureOperation,
    OriginePrix as OrigineMetier, OrigineRemise, RegimeConsommation, RegimeLigne as RegimeMetier,
    RoleLigne as RoleMetier, Unite,
};
use tilo_domain::valeurs::{BasePrix, Devise};
use tilo_domain::vente::{LigneTicket as LigneMetier, NatureTicket as NatureMetier, TicketValide};
use tilo_fiscal::jet::{RefOperateur, RefSession, VersionLogicielle};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{
    ArticleRef, BaseCalcul, Correction, Etablissement, ExplicationTaux, FormeTicket, LigneTicket,
    LigneTva, Montants, NatureTicket, OriginePrix, RefDocument, RegimeLigne, Reglement,
    RemiseGlobale, RemiseLigne, RoleLigne, TicketCanonV1,
};

use crate::Erreur;

/// Contexte d'émission d'un ticket (hors calcul métier).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContexteTicket {
    /// Établissement recopié.
    pub etablissement: Etablissement,
    /// Poste émetteur (source de la chaîne).
    pub poste: SourceId,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Opérateur (D-STO-09).
    pub operateur: Option<RefOperateur>,
    /// Session de caisse en cours.
    pub session: Option<RefSession>,
    /// Instant d'émission.
    pub horodatage: Horodatage,
    /// Décalage local en minutes.
    pub tz_min: i16,
    /// Journée commerciale (coupure appliquée par l'appelant, MS § 8.1).
    pub date_metier: DateMetier,
    /// Forme du justificatif.
    pub forme: FormeTicket,
    /// Correction : obligatoire pour une annulation ou un retour, ou pour une ré-émission.
    pub correction: Option<Correction>,
    /// Lien d'échange (vente qui suit un retour).
    pub lien: Option<RefDocument>,
    /// Pseudonyme du client.
    pub client_ref: Option<String>,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
    /// Poste hors ligne.
    pub hors_ligne: bool,
}

fn montants(m: &MontantsLigne) -> Montants {
    Montants {
        ht: m.ht.centimes(),
        tva: m.tva.centimes(),
        ttc: m.ttc.centimes(),
    }
}

fn nature(n: NatureMetier) -> NatureTicket {
    match n {
        NatureMetier::Vente => NatureTicket::Vente,
        NatureMetier::Annulation => NatureTicket::Annulation,
        NatureMetier::Retour => NatureTicket::Retour,
    }
}

fn role(r: RoleMetier) -> RoleLigne {
    match r {
        RoleMetier::Article => RoleLigne::Article,
        RoleMetier::Composition => RoleLigne::Composition,
        RoleMetier::Composant => RoleLigne::Composant,
        RoleMetier::Option => RoleLigne::Option,
    }
}

fn regime(r: RegimeMetier) -> RegimeLigne {
    match r {
        RegimeMetier::Ca => RegimeLigne::Ca,
    }
}

fn unite(u: Unite) -> &'static str {
    match u {
        Unite::Piece => "PIECE",
        Unite::Kg => "KG",
        Unite::Litre => "LITRE",
        Unite::Metre => "METRE",
        Unite::MetreCarre => "METRE_CARRE",
        Unite::Heure => "HEURE",
    }
}

fn nature_operation(n: NatureOperation) -> &'static str {
    match n {
        NatureOperation::Bien => "BIEN",
        NatureOperation::Service => "SERVICE",
    }
}

fn code_taux(c: CodeTaux) -> &'static str {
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

fn categorie_tva(c: CategorieTvaUntdid) -> &'static str {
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

fn regime_conso(r: RegimeConsommation) -> &'static str {
    match r {
        RegimeConsommation::SurPlace => "SUR_PLACE",
        RegimeConsommation::AEmporter => "A_EMPORTER",
        RegimeConsommation::Livraison => "LIVRAISON",
        RegimeConsommation::SansObjet => "SANS_OBJET",
    }
}

fn methode(m: MethodeVentilation) -> &'static str {
    match m {
        MethodeVentilation::ProrataPrixCarte => "PRORATA_PRIX_CARTE",
        MethodeVentilation::PoidsFixes => "POIDS_FIXES",
    }
}

fn origine_prix(o: &OrigineMetier) -> OriginePrix {
    let vide = |t: &str| OriginePrix {
        type_origine: t.to_owned(),
        liste: None,
        version_prix: None,
        palier_milli: None,
        menu: None,
        methode: None,
    };
    match o {
        OrigineMetier::Liste {
            liste,
            version_prix,
            palier,
        } => OriginePrix {
            liste: Some(liste.as_str().to_owned()),
            version_prix: Some(*version_prix),
            palier_milli: Some(palier.milliemes()),
            ..vide("LISTE")
        },
        OrigineMetier::Etiquette => vide("ETIQUETTE"),
        OrigineMetier::PrixLibre => vide("PRIX_LIBRE"),
        OrigineMetier::VentilationMenu { menu, methode: m } => OriginePrix {
            menu: Some(menu.as_str().to_owned()),
            methode: Some(methode(*m).to_owned()),
            ..vide("VENTILATION_MENU")
        },
    }
}

fn ligne(l: &LigneMetier) -> LigneTicket {
    let d = &l.description;
    LigneTicket {
        num: l.num,
        parent_num: l.parent_num,
        ref_num: l.ref_num,
        role: role(d.role),
        article_ref: ArticleRef {
            id: d.article.id.to_string(),
            version: d.article.version,
        },
        code_article: d.code_article.as_str().to_owned(),
        libelle: d.libelle.as_str().to_owned(),
        categorie: d.categorie.as_str().to_owned(),
        unite: unite(d.unite).to_owned(),
        nature_operation: nature_operation(d.nature_operation).to_owned(),
        quantite_milli: l.quantite.milliemes(),
        pu: d.pu.centimes(),
        origine_prix: origine_prix(&d.origine_prix),
        pu_affiche: d.pu_affiche.map(|m| m.centimes()),
        prix_reference: d.prix_reference.map(|m| m.centimes()),
        motif_prix: d.motif_prix.as_ref().map(|c| c.as_str().to_owned()),
        prix_barre: d.prix_barre.map(|m| m.centimes()),
        taux_tva_bp: d.taux.as_ref().map(|t| u32::from(t.taux.points_de_base())),
        taux: d.taux.as_ref().map(|t| ExplicationTaux {
            code_taux: code_taux(t.code_taux).to_owned(),
            categorie_tva: categorie_tva(t.categorie).to_owned(),
            vatex: t.vatex.as_ref().map(|c| c.as_str().to_owned()),
            mention: t.mention.as_ref().map(|m| m.as_str().to_owned()),
            classe_fiscale: t.classe.as_str().to_owned(),
            regime_conso: regime_conso(t.regime).to_owned(),
            version_regle: t.version_regle,
            version_taux: t.version_taux,
        }),
        brut: l.brut.centimes(),
        remises: l
            .remises
            .iter()
            .map(|r| {
                let (origine, code, version, motif) = match &r.origine {
                    OrigineRemise::Promotion { code, version } => (
                        "PROMOTION",
                        Some(code.as_str().to_owned()),
                        Some(*version),
                        None,
                    ),
                    OrigineRemise::Manuelle { motif } => (
                        "MANUELLE",
                        None,
                        None,
                        motif.as_ref().map(|m| m.as_str().to_owned()),
                    ),
                };
                RemiseLigne {
                    origine: origine.to_owned(),
                    code,
                    version,
                    motif,
                    libelle: r.libelle.as_str().to_owned(),
                    montant: r.montant.centimes(),
                }
            })
            .collect(),
        remise: l.remise_totale.centimes(),
        total: montants(&l.montants),
        parts_remise_ticket: l.parts_remise_ticket.iter().map(|m| m.centimes()).collect(),
        part_remise_ticket: l.part_remise_ticket.centimes(),
        net: montants(&l.montants_nets),
        regime: regime(d.regime),
    }
}

/// Convertit un ticket métier validé en canon `TICKET` et le valide (INV-04, CL I-04,
/// INV-INALT-05/06, INV-CLO-13). Le numéro d'origine du ticket métier doit être celui de la
/// référence cryptographique fournie dans le contexte (INV-INALT-06).
pub fn ticket_canon(ticket: &TicketValide, ctx: &ContexteTicket) -> Result<TicketCanonV1, Erreur> {
    let erreur = |invariant, detail: &str| Erreur::Conversion {
        invariant,
        detail: detail.to_owned(),
    };
    match ticket.devise() {
        Devise::Eur => {}
    }
    let base_calcul = match ticket.base_calcul() {
        BasePrix::Ttc => BaseCalcul::Ttc,
        BasePrix::Ht => BaseCalcul::Ht,
    };
    let nature = nature(ticket.nature());
    match (ticket.origine(), &ctx.correction) {
        (Some(o), Some(c)) if o.0 != c.origine.numero => {
            return Err(erreur(
                "INV-INALT-06",
                "numéro d'origine du ticket ≠ référence cryptographique",
            ));
        }
        (Some(_), None) => {
            return Err(erreur(
                "INV-INALT-05",
                "correction sans référence d'origine",
            ));
        }
        _ => {}
    }
    let moteur_v = ticket.moteur_v();
    let t = TicketCanonV1 {
        mode: ctx.poste.mode(),
        nature,
        correction: ctx.correction.clone(),
        forme: ctx.forme,
        lien: ctx.lien.clone(),
        etablissement: ctx.etablissement.clone(),
        poste: ctx.poste.clone(),
        libelle_poste: ctx.libelle_poste.clone(),
        operateur: ctx.operateur.clone(),
        session: ctx.session.clone(),
        horodatage: ctx.horodatage,
        tz_min: ctx.tz_min,
        date_metier: ctx.date_metier,
        base_calcul,
        moteur_v,
        lignes: ticket.lignes().iter().map(ligne).collect(),
        remises_globales: ticket
            .remises()
            .iter()
            .map(|r| RemiseGlobale {
                libelle: r.libelle.as_str().to_owned(),
                motif: r.motif.as_ref().map(|m| m.as_str().to_owned()),
                montant: r.montant.centimes(),
                ventilation: r
                    .ventilation
                    .iter()
                    .map(|v| LigneTva {
                        taux_tva_bp: u32::from(v.taux.points_de_base()),
                        montants: montants(&v.montants),
                    })
                    .collect(),
            })
            .collect(),
        tva: ticket
            .tva()
            .iter()
            .map(|v| LigneTva {
                taux_tva_bp: u32::from(v.taux.points_de_base()),
                montants: montants(&v.montants),
            })
            .collect(),
        totaux: montants(&ticket.totaux()),
        reglements: ticket
            .reglements()
            .iter()
            .map(|r| Reglement {
                num: r.num,
                moyen: r.moyen.as_str().to_owned(),
                montant: r.montant.centimes(),
                rendu: r.rendu.centimes(),
                ref_externe: r.ref_externe.clone(),
            })
            .collect(),
        client_ref: ctx.client_ref.clone(),
        version_logicielle: ctx.version_logicielle.clone(),
        hors_ligne: ctx.hors_ligne,
    };
    t.valider()?;
    Ok(t)
}
