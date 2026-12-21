// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vues d'affichage calculées par Rust à partir des canons signés et du panier (l'IHM ne
//! calcule rien, ADR 0004 point 1).

use tilo_domain::calcul::{MontantsLigne, brut};
use tilo_domain::catalogue::RegimeConsommation;
use tilo_domain::vente::Panier;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::session::SessionEnCours;
use tilo_fiscal::ticket::{Montants, RefDocument, TicketCanonV1};

use crate::erreurs::{ErreurNoyau, metier};
use crate::ipc::{
    MARQUAGE_FORMATION, ModePoste, MontantsDto, VueCloture, VueLignePanier, VueLigneTicket,
    VuePanier, VueReglement, VueSession, VueTicket, VueTva,
};

/// Mode affiché.
pub(crate) fn mode_poste(mode: Mode) -> ModePoste {
    match mode {
        Mode::Reel => ModePoste::Reel,
        Mode::Formation => ModePoste::Formation,
    }
}

/// Marquages permanents d'un mode (CLAUDE.md règle 4).
pub(crate) fn marquages(mode: Mode) -> Vec<String> {
    match mode {
        Mode::Reel => Vec::new(),
        Mode::Formation => vec![MARQUAGE_FORMATION.to_owned()],
    }
}

fn montants(m: &Montants) -> MontantsDto {
    MontantsDto {
        ht: m.ht,
        tva: m.tva,
        ttc: m.ttc,
    }
}

fn montants_metier(m: &MontantsLigne) -> MontantsDto {
    MontantsDto {
        ht: m.ht.centimes(),
        tva: m.tva.centimes(),
        ttc: m.ttc.centimes(),
    }
}

/// Vue d'un ticket scellé, relue depuis son canon.
pub(crate) fn vue_ticket(
    enr: &EnregistrementScelle,
    canon: &TicketCanonV1,
    supplementaires: &[String],
) -> VueTicket {
    let mut m = marquages(canon.mode);
    m.extend(supplementaires.iter().cloned());
    VueTicket {
        numero: RefDocument::depuis_enregistrement(enr).numero,
        source_id: enr.en_tete.source_id.as_str().to_owned(),
        seq: enr.en_tete.seq.get(),
        hash: enr.hash.en_hex(),
        nature: canon.nature.code().to_owned(),
        mode: mode_poste(canon.mode),
        marquages: m,
        date_metier: canon.date_metier.en_texte(),
        horodatage: canon.horodatage.en_rfc3339(),
        operateur: canon.operateur.as_ref().map(|o| o.nom_affiche.clone()),
        origine: canon.correction.as_ref().map(|c| c.origine.numero.clone()),
        lignes: canon
            .lignes
            .iter()
            .map(|l| VueLigneTicket {
                num: l.num,
                ref_num: l.ref_num,
                code_article: l.code_article.clone(),
                libelle: l.libelle.clone(),
                quantite_milli: l.quantite_milli,
                pu: l.pu,
                taux_bp: l.taux_tva_bp,
                net: montants(&l.net),
            })
            .collect(),
        tva: canon
            .tva
            .iter()
            .map(|t| VueTva {
                taux_bp: t.taux_tva_bp,
                montants: montants(&t.montants),
            })
            .collect(),
        totaux: montants(&canon.totaux),
        reglements: canon
            .reglements
            .iter()
            .map(|r| VueReglement {
                moyen: r.moyen.clone(),
                montant: r.montant,
                rendu: r.rendu,
            })
            .collect(),
        hors_ligne: canon.hors_ligne,
    }
}

/// Code d'un niveau de clôture.
pub(crate) fn code_niveau(n: Niveau) -> &'static str {
    match n {
        Niveau::J => "J",
        Niveau::M => "M",
        Niveau::A => "A",
    }
}

/// Vue d'une clôture scellée.
pub(crate) fn vue_cloture(c: &ClotureScellee) -> VueCloture {
    let cl = &c.cloture;
    VueCloture {
        niveau: code_niveau(cl.niveau).to_owned(),
        numero_niveau: cl.numero_niveau,
        date_debut: cl.date_debut.en_texte(),
        date_fin: cl.date_fin.en_texte(),
        ca: montants(&cl.agregats.ca),
        perpetuel_ttc: cl.perpetuel.ttc,
        perpetuel_abs_ttc: cl.perpetuel.abs_ttc,
        especes_attendu: cl.especes.as_ref().map(|e| e.especes.attendu),
        seq: c.reference.seq.get(),
        hash: c.reference.hash.en_hex(),
        remise: false,
    }
}

/// Code d'un régime de consommation (contrat IPC, configuration).
pub(crate) const fn code_regime(r: RegimeConsommation) -> &'static str {
    match r {
        RegimeConsommation::SurPlace => "SUR_PLACE",
        RegimeConsommation::AEmporter => "A_EMPORTER",
        RegimeConsommation::Livraison => "LIVRAISON",
        RegimeConsommation::SansObjet => "SANS_OBJET",
    }
}

/// Régime de consommation d'après son code.
pub(crate) fn regime_depuis_code(code: &str) -> Option<RegimeConsommation> {
    RegimeConsommation::TOUS
        .into_iter()
        .find(|r| code_regime(*r) == code)
}

/// Régime affiché et régimes proposés d'un panier.
#[derive(Clone, Debug, Default)]
pub(crate) struct RegimesPanier {
    pub(crate) regime: Option<String>,
    pub(crate) regimes: Vec<String>,
}

/// Vue d'une session ouverte.
pub(crate) fn vue_session(s: &SessionEnCours) -> VueSession {
    VueSession {
        source_id: s.reference.source_id.as_str().to_owned(),
        seq: s.reference.seq.get(),
        operateur_id: s.operateur_id.clone(),
        fond: s.especes.fond_ouverture,
        attendu_especes: s.especes.attendu,
        nb_tickets: s.nb_tickets,
        nets: s.nets.clone(),
    }
}

/// Vue du panier (totaux provisoires calculés par `tilo-domain`).
pub(crate) fn vue_panier(
    panier: Option<&Panier>,
    mode: Mode,
    regimes: RegimesPanier,
) -> Result<VuePanier, ErreurNoyau> {
    let Some(p) = panier else {
        return Ok(VuePanier {
            mode: mode_poste(mode),
            marquages: marquages(mode),
            lignes: Vec::new(),
            remises_ticket: Vec::new(),
            totaux: MontantsDto::default(),
            regime: regimes.regime,
            regimes: regimes.regimes,
            commande: None,
            nb_en_attente: 0,
        });
    };
    let mut lignes = Vec::with_capacity(p.lignes().len());
    for l in p.lignes() {
        let r = &l.ligne;
        let mut remises: Vec<String> = r
            .remises
            .iter()
            .map(|x| x.libelle.as_str().to_owned())
            .collect();
        if let Some(m) = &l.remise_manuelle {
            remises.push(m.libelle.as_str().to_owned());
        }
        let remise_manuelle = l
            .remise_manuelle
            .as_ref()
            .map(|m| m.libelle.as_str().to_owned());
        lignes.push(VueLignePanier {
            num: l.num,
            code_article: r.code_article.as_str().to_owned(),
            libelle: r.libelle.as_str().to_owned(),
            quantite_milli: r.quantite.milliemes(),
            pu: r.prix.pu.centimes(),
            brut: brut(r.prix.pu, r.quantite).map_err(metier)?.centimes(),
            taux_bp: r.taux.as_ref().map(|t| t.taux.points_de_base()),
            remises,
            remise_manuelle,
            prix_reference: l.prix_reference.map(|m| m.centimes()),
        });
    }
    let totaux = if p.lignes().is_empty() {
        MontantsDto::default()
    } else {
        montants_metier(&p.totaux().map_err(metier)?)
    };
    Ok(VuePanier {
        mode: mode_poste(mode),
        marquages: marquages(mode),
        lignes,
        remises_ticket: p
            .remises_ticket()
            .iter()
            .map(|r| r.libelle.as_str().to_owned())
            .collect(),
        totaux,
        regime: regimes.regime,
        regimes: regimes.regimes,
        commande: None,
        nb_en_attente: 0,
    })
}
