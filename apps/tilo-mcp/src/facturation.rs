// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de facturation (F-DOC-01, F-DOC-02, F-CLI-02, F-INT-03) : facture sur demande depuis
//! des tickets (aucune ressaisie : la fiche client est reprise par SIREN), avoir total, liste et
//! détail (XML CII EN 16931 et PDF), préparation de l'e-reporting B2C d'une période.
//!
//! Tout calcul reste dans `tilo-facturation` (montants recopiés des tickets, TVA jamais
//! recalculée) ; l'agent n'a aucune ligne à valider. Chaque facture et chaque avoir est un
//! enregistrement scellé de la chaîne serveur avec l'auteur `MCP:<compte>` (LEG-INALT-02).
//! Droits : `FACTURE_EMETTRE`, `FACTURE_AVOIR`, `LECTURE_FISCALE` (REF § 9.2).

use app::models::Droit;
use app::services::registre::maintenant;
use base64::Engine as _;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};
use tilo_facturation::cii::{Avertissement, generer_cii};
use tilo_facturation::montants::euros_fr;
use tilo_facturation::pdf::generer_pdf;
use tilo_facturation::{Adresse, FactureCanonV1, Partie};
use tilo_fiscal::temps::DateMetier;
use tilo_store_pg::ErreurDepot;
use tilo_store_pg::facturation::{DemandeFacturePg, RefTicket};

use crate::ServeurMcp;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;

/// Identité d'un client professionnel (première facture ou changement).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ClientPro {
    /// Raison sociale.
    pub nom: String,
    /// Adresse sur une ligne (« 10 rue des Lilas, 75011 Paris »).
    pub adresse: String,
    /// SIRET de l'établissement facturé (14 chiffres), facultatif.
    pub siret: Option<String>,
    /// N° de TVA intracommunautaire ; défaut : dérivé du SIREN pour un client français.
    pub tva_intra: Option<String>,
    /// Pays ISO 3166-1 alpha-2 (défaut `FR`).
    pub pays: Option<String>,
}

/// Demande de facture.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationFacture {
    /// SIREN du client (9 chiffres).
    pub client_siren: String,
    /// Identité du client : seulement pour un nouveau client ou si elle change ; sinon la
    /// dernière fiche connue est reprise.
    pub client: Option<ClientPro>,
    /// Numéros des tickets à facturer (`E01-P01-00000042`…), d'un même établissement.
    pub tickets: Vec<String>,
    /// Option pour le paiement de la TVA d'après les débits (mention ; défaut : non).
    pub option_debits: Option<bool>,
}

/// Demande d'avoir.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CreationAvoir {
    /// Numéro de la facture à annuler (`SRV-E01-00000001`).
    pub numero: String,
    /// Motif (inscrit dans l'avoir et au JET).
    pub motif: String,
    /// Doit valoir `true` : l'avoir est définitif (ajout seul).
    pub confirmer: Option<bool>,
}

/// Filtre de la liste des factures.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FiltreFactures {
    /// SIREN du client ; vide : tous.
    pub client_siren: Option<String>,
    /// Nombre maximal (défaut 50, 500 au plus).
    pub limite: Option<u32>,
}

/// Désignation d'une facture.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NumeroFacture {
    /// Numéro (`SRV-E01-00000001`).
    pub numero: String,
    /// Joindre le PDF (base64) en plus du XML CII (défaut : non).
    pub pdf: Option<bool>,
}

/// Période d'e-reporting.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PeriodeEreporting {
    /// Premier jour (`AAAA-MM-JJ`).
    pub du: String,
    /// Dernier jour (`AAAA-MM-JJ`).
    pub au: String,
}

fn erreur_depot(e: ErreurDepot) -> ErreurOutil {
    match e {
        ErreurDepot::Facturation(m) => ErreurOutil::Saisie(m),
        autre => ErreurOutil::from(autre),
    }
}

fn avertissements(a: &[Avertissement]) -> Vec<Value> {
    a.iter()
        .map(|x| json!({ "regle": x.regle, "detail": x.detail }))
        .collect()
}

/// Vue d'une facture (montants en centimes et en euros).
pub fn vue(f: &FactureCanonV1) -> Value {
    json!({
        "numero": f.numero,
        "nature": f.nature.code(),
        "date_emission": f.date_emission.en_texte(),
        "cadre": f.cadre.code(),
        "categorie": f.categorie.code(),
        "client": { "nom": f.client.nom, "siren": f.client.siren, "tva_intra": f.client.tva_intra },
        "vendeur": { "nom": f.vendeur.nom, "siren": f.vendeur.siren, "siret": f.vendeur.siret },
        "tickets": f.tickets.iter().map(|t| json!({
            "numero": t.numero, "date": t.date_metier.en_texte(), "ttc": t.ttc,
        })).collect::<Vec<_>>(),
        "origine": f.origine.as_ref().map(|o| o.numero.clone()),
        "motif": f.motif,
        "lignes": f.lignes.len(),
        "tva": f.tva.iter().map(|t| json!({
            "taux_bp": t.taux_tva_bp, "categorie": t.categorie_tva,
            "ht": t.montants.ht, "tva": t.montants.tva, "ttc": t.montants.ttc,
        })).collect::<Vec<_>>(),
        "total_ht": f.totaux.ht,
        "total_tva": f.totaux.tva,
        "total_ttc": f.totaux.ttc,
        "total_ttc_euros": euros_fr(f.totaux.ttc),
        "deja_paye": f.deja_paye,
        "auteur": f.auteur.libelle(),
    })
}

/// Émet une facture depuis des tickets (F-DOC-01).
pub async fn creer(ctx: Contexte, p: CreationFacture) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::FactureEmettre)?;
    let auteur = ctx.auteur_action()?;
    let siren = p.client_siren.trim().to_owned();
    let client = p.client.map(|c| {
        let mut adresse = Adresse::depuis_ligne_fr(c.adresse.trim());
        if let Some(pays) = c.pays.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            adresse.pays = pays.to_uppercase();
        }
        Partie {
            nom: c.nom.trim().to_owned(),
            siren: siren.clone(),
            siret: c
                .siret
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            tva_intra: c
                .tva_intra
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty())
                .or_else(|| tilo_facturation::client::tva_intra_fr(&siren)),
            adresse,
        }
    });
    let demande = DemandeFacturePg {
        client_siren: siren,
        client,
        tickets: p
            .tickets
            .iter()
            .map(|t| RefTicket::Numero(t.trim().to_owned()))
            .collect(),
        option_debits: p.option_debits.unwrap_or(false),
        auteur,
    };
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let emise = registre
        .depot()
        .emettre_facture(serveur, &demande, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "facture": vue(&emise.facture),
        "seq": emise.enregistrement.en_tete.seq.get(),
        "hash": emise.enregistrement.hash.en_hex(),
        "avertissements_en16931": avertissements(&emise.avertissements),
        "suite": "XML CII et PDF : facture_detail ; correction : facture_avoir (jamais de modification)",
    }))
}

/// Émet l'avoir total d'une facture (F-DOC-02) ; `confirmer = true`.
pub async fn avoir(ctx: Contexte, p: CreationAvoir) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::FactureAvoir)?;
    exiger_confirmation(p.confirmer, "avoir de facture")?;
    let auteur = ctx.auteur_action()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let emise = registre
        .depot()
        .emettre_avoir(serveur, p.numero.trim(), &p.motif, &auteur, maintenant()?)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "avoir": vue(&emise.facture),
        "seq": emise.enregistrement.en_tete.seq.get(),
        "hash": emise.enregistrement.hash.en_hex(),
        "effet": "tickets de nouveau facturables ; miroir JET CONTRE_PASSATION inscrit",
    }))
}

/// Liste les factures et avoirs.
pub async fn lister(ctx: Contexte, p: FiltreFactures) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let filtre = p
        .client_siren
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let factures = registre
        .depot()
        .factures(filtre, p.limite.unwrap_or(50), 0)
        .await
        .map_err(erreur_depot)?;
    let total = registre
        .depot()
        .compter_factures(filtre)
        .await
        .map_err(erreur_depot)?;
    Ok(json!({
        "total": total,
        "factures": factures.iter().map(|f| json!({
            "numero": f.numero, "nature": f.nature, "date_emission": f.date_emission,
            "client_siren": f.client_siren, "client_nom": f.client_nom,
            "total_ht": f.total_ht, "total_tva": f.total_tva, "total_ttc": f.total_ttc,
            "lien": f.lien,
        })).collect::<Vec<_>>(),
    }))
}

/// Détail d'une facture : canon relu (empreinte recalculée), XML CII, PDF facultatif.
pub async fn detail(ctx: Contexte, p: NumeroFacture) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let lue = registre
        .depot()
        .facture(p.numero.trim())
        .await
        .map_err(erreur_depot)?
        .ok_or_else(|| ErreurOutil::Introuvable(format!("facture {} inconnue", p.numero)))?;
    let xml = generer_cii(&lue.facture);
    let pdf = (p.pdf == Some(true))
        .then(|| base64::engine::general_purpose::STANDARD.encode(generer_pdf(&lue.facture, &xml)));
    Ok(json!({
        "facture": vue(&lue.facture),
        "annulee_par": lue.avoir,
        "hash": lue.enregistrement.hash.en_hex(),
        "xml_cii": xml,
        "pdf_base64": pdf,
        "limite": "PDF lisible avec XML joint, non PDF/A-3 (D-FAC-03)",
    }))
}

/// Prépare le lot d'e-reporting B2C d'une période (lecture seule, aucune transmission).
pub async fn ereporting(ctx: Contexte, p: PeriodeEreporting) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let siren = ctx.config.siren.clone().ok_or_else(|| {
        ErreurOutil::Indisponible("SIREN de l'assujetti non configuré (tilo.siren)".into())
    })?;
    let date = |t: &str| {
        DateMetier::depuis_texte(t.trim()).map_err(|e| ErreurOutil::Saisie(format!("{t} : {e}")))
    };
    let (du, au) = (date(&p.du)?, date(&p.au)?);
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let lot = registre
        .depot()
        .preparer_ereporting(&siren, du, au, maintenant()?, serveur.version())
        .await
        .map_err(erreur_depot)?;
    let pivot = lot
        .en_json()
        .map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    let empreinte = lot
        .empreinte()
        .map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    let (ht, tva) = lot.totaux();
    let pivot: Value =
        serde_json::from_slice(&pivot).map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    Ok(json!({
        "lot": pivot,
        "sha512": empreinte.en_hex(),
        "total_ht": ht,
        "total_tva": tva,
        "journees_couvertes": lot.couverts.len(),
        "journees_sans_cloture": lot.sans_cloture.len(),
        "transmission": "aucune : à transmettre par la plateforme agréée choisie (D-FAC-05)",
    }))
}

#[tool_router(router = outils_facturation, vis = "pub(crate)")]
impl ServeurMcp {
    /// Émet une facture depuis un ou plusieurs tickets (fiche client reprise par SIREN ; montants recopiés, rien à valider).
    #[tool(
        name = "facture_creer",
        annotations(
            title = "Créer une facture depuis des tickets",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn facture_creer(
        &self,
        Parameters(p): Parameters<CreationFacture>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("facture_creer", move |c| creer(c, p)).await
    }

    /// Émet l'avoir total d'une facture (motif obligatoire, confirmer=true) ; les tickets redeviennent facturables.
    #[tool(
        name = "facture_avoir",
        annotations(
            title = "Avoir sur une facture",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn facture_avoir(
        &self,
        Parameters(p): Parameters<CreationAvoir>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("facture_avoir", move |c| avoir(c, p)).await
    }

    /// Liste les factures et avoirs (du plus récent au plus ancien).
    #[tool(
        name = "factures_lister",
        annotations(title = "Factures", read_only_hint = true, open_world_hint = false)
    )]
    async fn factures_lister(
        &self,
        Parameters(p): Parameters<FiltreFactures>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("factures_lister", move |c| lister(c, p))
            .await
    }

    /// Détail d'une facture : résumé, XML CII EN 16931 et, sur demande, PDF (base64).
    #[tool(
        name = "facture_detail",
        annotations(
            title = "Détail d'une facture",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn facture_detail(
        &self,
        Parameters(p): Parameters<NumeroFacture>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("facture_detail", move |c| detail(c, p)).await
    }

    /// Prépare l'e-reporting B2C d'une période depuis les clôtures Z (agrégats par jour, catégorie et taux ; paiements des services). Lecture seule.
    #[tool(
        name = "ereporting_preparer",
        annotations(
            title = "Préparer l'e-reporting B2C",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ereporting_preparer(
        &self,
        Parameters(p): Parameters<PeriodeEreporting>,
    ) -> Result<CallToolResult, ErrorData> {
        self.executer("ereporting_preparer", move |c| ereporting(c, p))
            .await
    }
}
