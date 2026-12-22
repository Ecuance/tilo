// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Construction normative d'une facture depuis des tickets scellés, et d'un avoir total depuis
//! une facture (F-DOC-01, F-DOC-02, TECH-EINV-02).
//!
//! Aucun recalcul : désignations, quantités, taux, catégories et montants nets sont **recopiés**
//! des lignes des tickets (TECH-CAT-21 ; le calcul de la TVA reste celui de la caisse). La
//! facture n'est pas un second encaissement : `deja_paye = TTC` et le cadre est « TVA déjà
//! collectée » (LEG-EINV-10).

use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{NatureTicket, RoleLigne, TicketCanonV1};

use crate::client::{Adresse, Partie};
use crate::facture::{
    Conditions, DEVISE, ErreurFacture, FactureCanonV1, LigneFacture, NatureFacture,
    RefFactureOrigine, RefTicketFacture, regle, somme_tva, ventiler,
};
use crate::montants::oppose;

/// Ticket scellé à facturer, avec sa position dans la chaîne du poste.
#[derive(Clone, Debug)]
pub struct TicketAFacturer {
    /// Canon du ticket (relu et vérifié par l'appelant).
    pub ticket: TicketCanonV1,
    /// Source (poste).
    pub source_id: SourceId,
    /// Position.
    pub seq: Seq,
    /// Numéro imprimé.
    pub numero: String,
    /// Empreinte.
    pub hash: Empreinte512,
}

/// Demande de facture : client, tickets et métadonnées d'émission.
#[derive(Clone, Debug)]
pub struct DemandeFacture {
    /// Mode de la chaîne émettrice.
    pub mode: Mode,
    /// Numéro attribué (prochain de la série `FACTURE`).
    pub numero: String,
    /// Date d'émission.
    pub date_emission: DateMetier,
    /// Instant d'émission.
    pub horodatage: Horodatage,
    /// Client professionnel.
    pub client: Partie,
    /// Tickets, dans l'ordre voulu.
    pub tickets: Vec<TicketAFacturer>,
    /// Conditions de paiement (mentions par défaut si `None`).
    pub conditions: Option<Conditions>,
    /// Option pour la TVA d'après les débits.
    pub option_debits: bool,
    /// Auteur.
    pub auteur: AuteurAction,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
}

/// Vendeur recopié de l'établissement du ticket.
fn vendeur(t: &TicketCanonV1) -> Partie {
    let e = &t.etablissement;
    Partie {
        nom: e.nom.clone(),
        siren: e.siren.as_str().to_owned(),
        siret: Some(e.siret.clone()),
        tva_intra: crate::client::tva_intra_fr(e.siren.as_str()),
        adresse: Adresse::depuis_ligne_fr(&e.adresse),
    }
}

/// Construit (et valide) une facture depuis des tickets de vente (F-DOC-01).
pub fn construire_facture(d: DemandeFacture) -> Result<FactureCanonV1, ErreurFacture> {
    let premier = d
        .tickets
        .first()
        .ok_or_else(|| regle("F-DOC-01", "aucun ticket à facturer"))?;
    let vendeur = vendeur(&premier.ticket);
    let mut tickets = Vec::with_capacity(d.tickets.len());
    let mut lignes = Vec::new();
    for (rang, t) in d.tickets.iter().enumerate() {
        let tk = &t.ticket;
        if tk.nature != NatureTicket::Vente {
            return Err(regle(
                "F-DOC-01",
                format!("le ticket {} n'est pas une vente", t.numero),
            ));
        }
        if tk.mode != d.mode {
            return Err(regle(
                "INV-CLO-13",
                format!(
                    "ticket {} : mode différent de la chaîne émettrice",
                    t.numero
                ),
            ));
        }
        if tk.etablissement.siren.as_str() != vendeur.siren
            || tk.etablissement.siret != premier.ticket.etablissement.siret
        {
            return Err(regle(
                "F-DOC-01",
                "les tickets d'une facture viennent du même établissement",
            ));
        }
        let rang = u32::try_from(rang + 1).map_err(|_| regle("F-DOC-01", "trop de tickets"))?;
        let mut ttc_lignes = 0i64;
        for l in &tk.lignes {
            if l.role == RoleLigne::Composition {
                continue;
            }
            let taux_tva_bp = l.taux_tva_bp.ok_or_else(|| {
                regle(
                    "TECH-CAT-21",
                    format!("ticket {} : ligne sans taux", t.numero),
                )
            })?;
            let (categorie_tva, vatex, mention) = match &l.taux {
                Some(x) => (x.categorie_tva.clone(), x.vatex.clone(), x.mention.clone()),
                None if taux_tva_bp > 0 => ("S".to_owned(), None, None),
                None => ("Z".to_owned(), None, None),
            };
            ttc_lignes = ttc_lignes
                .checked_add(l.net.ttc)
                .ok_or_else(|| regle("INV-04", "somme hors plage"))?;
            let num =
                u32::try_from(lignes.len() + 1).map_err(|_| regle("F-DOC-01", "trop de lignes"))?;
            lignes.push(LigneFacture {
                num,
                ticket: rang,
                libelle: l.libelle.clone(),
                quantite_milli: l.quantite_milli,
                unite: l.unite.clone(),
                nature_operation: l.nature_operation.clone(),
                taux_tva_bp,
                categorie_tva,
                vatex,
                mention,
                montants: l.net,
            });
        }
        if ttc_lignes != tk.totaux.ttc {
            return Err(regle(
                "INV-04",
                format!("ticket {} : lignes différentes du total", t.numero),
            ));
        }
        tickets.push(RefTicketFacture {
            source_id: t.source_id.clone(),
            seq: t.seq,
            numero: t.numero.clone(),
            hash: t.hash,
            date_metier: tk.date_metier,
            ttc: tk.totaux.ttc,
        });
    }
    let tva = ventiler(&lignes)?;
    let totaux = somme_tva(&tva)?;
    let categorie = crate::facture::CategorieOperation::depuis_natures(
        lignes.iter().map(|l| l.nature_operation.as_str()),
    )
    .ok_or_else(|| regle("LEG-EINV-05", "nature d'opération inconnue"))?;
    let livraison_du = tickets
        .iter()
        .map(|t| t.date_metier)
        .min()
        .ok_or_else(|| regle("F-DOC-01", "aucun ticket"))?;
    let livraison_au = tickets
        .iter()
        .map(|t| t.date_metier)
        .max()
        .ok_or_else(|| regle("F-DOC-01", "aucun ticket"))?;
    let f = FactureCanonV1 {
        mode: d.mode,
        nature: NatureFacture::Facture,
        numero: d.numero,
        date_emission: d.date_emission,
        horodatage: d.horodatage,
        cadre: categorie.cadre(),
        categorie,
        devise: DEVISE.to_owned(),
        vendeur,
        client: d.client.normaliser(),
        tickets,
        origine: None,
        motif: None,
        livraison_du,
        livraison_au,
        lignes,
        tva,
        deja_paye: totaux.ttc,
        totaux,
        conditions: d.conditions.unwrap_or_default(),
        option_debits: d.option_debits,
        auteur: d.auteur,
        version_logicielle: d.version_logicielle,
    };
    f.valider()?;
    Ok(f)
}

/// Demande d'avoir total sur une facture (F-DOC-02 ; avoir partiel : D-FAC-06).
#[derive(Clone, Debug)]
pub struct DemandeAvoir {
    /// Facture d'origine (canon relu et vérifié).
    pub origine: FactureCanonV1,
    /// Source de la facture d'origine.
    pub origine_source_id: SourceId,
    /// Position de la facture d'origine.
    pub origine_seq: Seq,
    /// Empreinte de la facture d'origine.
    pub origine_hash: Empreinte512,
    /// Numéro attribué à l'avoir (prochain de la série `FACTURE`).
    pub numero: String,
    /// Date d'émission.
    pub date_emission: DateMetier,
    /// Instant d'émission.
    pub horodatage: Horodatage,
    /// Motif (obligatoire, LEG-EINV-06).
    pub motif: String,
    /// Auteur.
    pub auteur: AuteurAction,
    /// Version logicielle.
    pub version_logicielle: VersionLogicielle,
}

/// Construit (et valide) l'avoir total d'une facture : montants opposés, mêmes tickets, mêmes
/// parties, référence à l'originale (LEG-EINV-06).
pub fn construire_avoir(d: DemandeAvoir) -> Result<FactureCanonV1, ErreurFacture> {
    let o = d.origine;
    if o.nature != NatureFacture::Facture {
        return Err(regle("LEG-EINV-06", "on ne fait pas d'avoir sur un avoir"));
    }
    let neg = |m| oppose(m).ok_or_else(|| regle("INV-04", "montant hors plage"));
    let lignes = o
        .lignes
        .iter()
        .map(|l| {
            Ok(LigneFacture {
                quantite_milli: l
                    .quantite_milli
                    .checked_neg()
                    .ok_or_else(|| regle("INV-04", "quantité hors plage"))?,
                montants: neg(&l.montants)?,
                ..l.clone()
            })
        })
        .collect::<Result<Vec<_>, ErreurFacture>>()?;
    let tva = ventiler(&lignes)?;
    let totaux = somme_tva(&tva)?;
    let f = FactureCanonV1 {
        mode: o.mode,
        nature: NatureFacture::Avoir,
        numero: d.numero,
        date_emission: d.date_emission,
        horodatage: d.horodatage,
        cadre: o.cadre,
        categorie: o.categorie,
        devise: o.devise,
        vendeur: o.vendeur,
        client: o.client,
        tickets: o.tickets,
        origine: Some(RefFactureOrigine {
            source_id: d.origine_source_id,
            seq: d.origine_seq,
            numero: o.numero,
            hash: d.origine_hash,
            date_emission: o.date_emission,
        }),
        motif: Some(d.motif),
        livraison_du: o.livraison_du,
        livraison_au: o.livraison_au,
        lignes,
        tva,
        deja_paye: totaux.ttc,
        totaux,
        conditions: o.conditions,
        option_debits: o.option_debits,
        auteur: d.auteur,
        version_logicielle: d.version_logicielle,
    };
    f.valider()?;
    Ok(f)
}
