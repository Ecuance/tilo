// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Factures sur demande et avoirs (F-DOC-01, F-DOC-02, F-DOC-03) : consultation **en lecture
//! seule** (aucune route de modification ni de suppression, LEG-INALT-01), téléchargement du XML
//! CII EN 16931 et du PDF, générés depuis le canon scellé relu (empreinte recalculée). Droit
//! `LECTURE_FISCALE` exigé. L'émission passe par le serveur MCP (`facture_creer`,
//! `facture_avoir`) ; les montants arrivent formatés depuis Rust (aucun calcul en React).

use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use tilo_facturation::FactureCanonV1;
use tilo_facturation::cii::{controler_en16931, generer_cii};
use tilo_facturation::pdf::generer_pdf;

use crate::http::handlers::{PAR_PAGE, Pagination, exiger_droit};
use crate::models::{Compte, Droit};
use crate::services::format::{montant, quantite, taux};
use crate::services::registre::Registre;

/// Ligne de la liste.
#[derive(Clone, Debug, Serialize)]
pub struct VueLigneFacture {
    /// Numéro.
    pub numero: String,
    /// Nature.
    pub nature: String,
    /// Date d'émission.
    pub date_emission: String,
    /// Client.
    pub client: String,
    /// SIREN du client.
    pub client_siren: String,
    /// Total TTC formaté.
    pub ttc: String,
    /// Avoir (facture annulée) ou facture d'origine (avoir).
    pub lien: Option<String>,
}

/// Ligne de facture affichée.
#[derive(Clone, Debug, Serialize)]
pub struct VueLigne {
    /// Numéro.
    pub num: u32,
    /// Désignation.
    pub libelle: String,
    /// Quantité.
    pub quantite: String,
    /// Taux.
    pub taux: String,
    /// HT.
    pub ht: String,
    /// TTC.
    pub ttc: String,
}

/// Détail d'une facture.
#[derive(Clone, Debug, Serialize)]
pub struct VueFacture {
    /// Numéro.
    pub numero: String,
    /// Nature.
    pub nature: String,
    /// Date d'émission.
    pub date_emission: String,
    /// Cadre de facturation (BT-23).
    pub cadre: String,
    /// Catégorie de l'opération.
    pub categorie: String,
    /// Vendeur (une ligne).
    pub vendeur: String,
    /// Client (une ligne).
    pub client: String,
    /// Tickets facturés.
    pub tickets: Vec<String>,
    /// Facture d'origine (avoir).
    pub origine: Option<String>,
    /// Motif (avoir).
    pub motif: Option<String>,
    /// Avoir qui annule la facture.
    pub annulee_par: Option<String>,
    /// Lignes.
    pub lignes: Vec<VueLigne>,
    /// Ventilation (taux, HT, TVA, TTC).
    pub tva: Vec<[String; 4]>,
    /// Total HT.
    pub total_ht: String,
    /// Total TVA.
    pub total_tva: String,
    /// Total TTC.
    pub total_ttc: String,
    /// Auteur.
    pub auteur: String,
    /// Empreinte SHA-512.
    pub empreinte: String,
    /// Écarts EN 16931 signalés (D-FAC-09).
    pub avertissements: Vec<String>,
}

fn partie(p: &tilo_facturation::Partie) -> String {
    format!("{} — SIREN {} — {}", p.nom, p.siren, p.adresse.en_ligne())
}

fn vue(f: &FactureCanonV1, empreinte: String, annulee_par: Option<String>) -> VueFacture {
    VueFacture {
        numero: f.numero.clone(),
        nature: f.nature.code().to_owned(),
        date_emission: f.date_emission.en_texte(),
        cadre: f.cadre.code().to_owned(),
        categorie: f.categorie.libelle().to_owned(),
        vendeur: partie(&f.vendeur),
        client: partie(&f.client),
        tickets: f
            .tickets
            .iter()
            .map(|t| {
                format!(
                    "{} du {} ({})",
                    t.numero,
                    t.date_metier.en_texte(),
                    montant(t.ttc)
                )
            })
            .collect(),
        origine: f.origine.as_ref().map(|o| o.numero.clone()),
        motif: f.motif.clone(),
        annulee_par,
        lignes: f
            .lignes
            .iter()
            .map(|l| VueLigne {
                num: l.num,
                libelle: l.libelle.clone(),
                quantite: quantite(l.quantite_milli),
                taux: taux(l.taux_tva_bp),
                ht: montant(l.montants.ht),
                ttc: montant(l.montants.ttc),
            })
            .collect(),
        tva: f
            .tva
            .iter()
            .map(|t| {
                [
                    taux(t.taux_tva_bp),
                    montant(t.montants.ht),
                    montant(t.montants.tva),
                    montant(t.montants.ttc),
                ]
            })
            .collect(),
        total_ht: montant(f.totaux.ht),
        total_tva: montant(f.totaux.tva),
        total_ttc: montant(f.totaux.ttc),
        auteur: f.auteur.libelle(),
        empreinte,
        avertissements: controler_en16931(f)
            .into_iter()
            .map(|a| format!("{} : {}", a.regle, a.detail))
            .collect(),
    }
}

/// Liste paginée des factures et avoirs.
pub async fn index(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Query(pagination): Query<Pagination>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let depot = registre.depot();
    let lignes = depot
        .factures(None, PAR_PAGE, pagination.decalage())
        .await?;
    let total = depot.compter_factures(None).await?;
    let elements: Vec<VueLigneFacture> = lignes
        .into_iter()
        .map(|f| VueLigneFacture {
            numero: f.numero,
            nature: f.nature,
            date_emission: f.date_emission,
            client: f.client_nom,
            client_siren: f.client_siren,
            ttc: montant(f.total_ttc),
            lien: f.lien,
        })
        .collect();
    Ok(inertia::render(
        "Factures/Index",
        props! {
            elements,
            total,
            page => pagination.page,
            par_page => PAR_PAGE,
        },
    ))
}

/// Détail d'une facture.
pub async fn show(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params(numero): Params<String>,
) -> laravel::Result<Page> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let Some(lue) = registre.depot().facture(&numero).await? else {
        return Err(laravel::abort(404));
    };
    let detail = vue(&lue.facture, lue.enregistrement.hash.en_hex(), lue.avoir);
    Ok(inertia::render("Factures/Show", props! { detail }))
}

/// Télécharge le XML CII (`xml`) ou le PDF (`pdf`) d'une facture.
pub async fn telecharger(
    registre: Inject<Registre>,
    Authenticated(compte): Authenticated<Compte>,
    Params((numero, format)): Params<(String, String)>,
) -> laravel::Result<Download> {
    exiger_droit(&compte, Droit::LectureFiscale)?;
    let Some(lue) = registre.depot().facture(&numero).await? else {
        return Err(laravel::abort(404));
    };
    let xml = generer_cii(&lue.facture);
    tracing::info!(demandeur = %compte.identifiant, facture = %numero, format = %format, "téléchargement d'une facture");
    match format.as_str() {
        "xml" => Ok(Download::new(format!("{numero}.xml"), xml).content_type("application/xml")),
        "pdf" => Ok(Download::new(
            format!("{numero}.pdf"),
            generer_pdf(&lue.facture, &xml),
        )),
        _ => Err(laravel::abort(404)),
    }
}
