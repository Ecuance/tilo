// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de gestion : toute écriture fiscale passe par les services communs du back-office
//! (`importer_catalogue`, `publier_catalogue`, `exporter_et_attester`, `tilo-archivage`), en
//! ajout seul et avec le JET. L'auteur inscrit (`PARAM_MODIFIE`, `REFERENTIEL_PUBLIE`,
//! enregistrement `EXPORT` et son miroir) est structuré : compte de service, rôle, origine
//! `MCP:<identifiant>`, second facteur non vérifié (LEG-INALT-01, LEG-INALT-02, TECH-JET-01).
//!
//! Garde-fous (D-MCP-01) : aucun outil de suppression, de modification d'une vente validée, de
//! contournement du chaînage ni de SQL libre ; les paramètres fiscaux (classes, taux) ne sont que
//! **proposés** (décision humaine par lot au back-office, REF § 1.5), sauf politique
//! `AGENT_MANDATE` explicitement activée (D-MCP-02 : l'agent valide alors ses propres
//! propositions par `propositions_valider`, avec la mention du mandat au JET) ; publication et archivage exigent
//! `confirmer = true` et, pour la publication, l'autorisation explicite de l'exploitant ; la
//! gestion des comptes (hors désactivation) est désactivée par défaut.

use app::models::{Compte, DecisionProposition, Droit, Proposition, Role};
use app::services::catalogue;
use app::services::edition::{
    self, DonneesArticle, DonneesCategorie, DonneesEntreeTva, DonneesListe, DonneesPrix,
    DonneesPromotion, DonneesRegleTva, DonneesTaux,
};
use app::services::exports::{self, Exports};
use app::services::mots_de_passe;
use app::services::politique_fiscale;
use app::services::registre::{Registre, maintenant};
use laravel::hash::PasswordHash;
use laravel::model::{create, update};
use serde_json::{Value, json};
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::CodeJet;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::modele::{Contenu, Domaine};
use tilo_store_pg::catalogue::BilanImport;

use crate::archivage::DemandeArchive;
use crate::config::{PolitiqueValidation, VAR_POLITIQUE};
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::{
    ArretPromotion, Article, ChangementPrix, ChangementRole, CorrectionPromotion, CreationArticle,
    CreationCategorie, CreationCompte, CreationListe, EtatCompte, ModificationArticle,
    ModificationCategorie, ProductionArchive, Promotion, PropositionClasse, PropositionRegleTva,
    PropositionTaux, Publication, RefusPropositions, ReservationCategorie, SelectionPropositions,
    ValidationPropositions,
};

fn vide(o: Option<&str>) -> Option<String> {
    o.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn ms_saisi(o: Option<&str>) -> Result<Option<i64>, ErreurOutil> {
    match o.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(t) => Ok(Some(edition::instant(Some(t), 0)?)),
    }
}

fn reference_jet(enr: &EnregistrementScelle) -> Value {
    json!({ "source": enr.en_tete.source_id.as_str(), "seq": enr.en_tete.seq.get() })
}

fn donnees_article(a: &Article) -> DonneesArticle {
    DonneesArticle {
        code: a.code.clone(),
        libelle: a.libelle.clone(),
        libelle_ticket: a.libelle_ticket.clone(),
        categorie: a.categorie.clone(),
        classe_fiscale: a.classe_fiscale.clone(),
        nature: a.nature.clone(),
        nature_operation: a.nature_operation.clone(),
        unite: a.unite.clone(),
        mode_quantite: a.mode_quantite.clone(),
        prix_libre: a.prix_libre.unwrap_or(false),
        actif: a.actif.unwrap_or(true),
        codes_barres: a.codes_barres.clone().unwrap_or_default(),
        etablissements: a.etablissements.clone(),
        effet: a.effet.clone(),
        lue: None,
    }
}

/// Écrit des versions non fiscales par le service commun (JET `PARAM_MODIFIE`, auteur MCP).
async fn ecrire(ctx: &Contexte, versions: &[VersionScellee]) -> Result<BilanImport, ErreurOutil> {
    if versions.iter().any(|v| v.version.domaine().est_fiscal()) {
        // Défense en profondeur : une donnée fiscale ne s'écrit qu'après double validation.
        return Err(ErreurOutil::Refus(
            "donnée fiscale : proposition seulement (classe_fiscale_proposer, taux_proposer)"
                .to_owned(),
        ));
    }
    let registre = registre().await?;
    registre.serveur()?;
    let bilan = catalogue::ecrire(&registre, versions, &ctx.auteur_action()?)
        .await?
        .map_err(ErreurOutil::Saisie)?;
    tracing::info!(
        auteur = %ctx.auteur(),
        inserees = bilan.inserees,
        "MCP : versions de catalogue écrites"
    );
    Ok(bilan)
}

fn bilan(b: &BilanImport, objet: &str, id: &str) -> Value {
    json!({
        "objet": objet,
        "id": id,
        "versions_inscrites": b.inserees,
        "deja_presentes": b.deja_presentes,
        "a_publier": true,
        "jet": "PARAM_MODIFIE (auteur MCP)",
    })
}

fn id_cree(versions: &[VersionScellee]) -> Result<String, ErreurOutil> {
    versions
        .first()
        .map(|v| v.version.id.clone())
        .ok_or_else(|| ErreurOutil::Technique("aucune version créée".to_owned()))
}

/// Crée un article (version 1) et son prix initial facultatif.
pub async fn article_creer(ctx: Contexte, p: CreationArticle) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let article =
        edition::version_article(&versions, None, &donnees_article(&p.article), maintenant_ms)?;
    let id = id_cree(&article)?;
    let mut nouvelles = article;
    if let (Some(liste), Some(prix)) = (vide(p.liste.as_deref()), vide(p.prix.as_deref())) {
        ctx.exiger(Droit::PrixGerer)?;
        let mut avec = versions.clone();
        avec.extend(nouvelles.iter().cloned());
        let donnees = DonneesPrix {
            liste,
            montant: edition::centimes(&prix)?,
            palier_milli: 0,
            debut_ms: maintenant_ms,
            fin_ms: None,
        };
        nouvelles.extend(edition::version_prix(&avec, &id, &donnees, maintenant_ms)?);
    }
    let b = ecrire(&ctx, &nouvelles).await?;
    Ok(bilan(&b, "article", &id))
}

/// Nouvelle version d'un article ; ses changements programmés sont conservés (TECH-CAT-04).
pub async fn article_modifier(ctx: Contexte, p: ModificationArticle) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let v = edition::version_article(
        &versions,
        Some(&p.id),
        &DonneesArticle {
            lue: p.version,
            ..donnees_article(&p.article)
        },
        maintenant()?.ms_unix(),
    )?;
    let b = ecrire(&ctx, &v).await?;
    Ok(bilan(&b, "article", &p.id))
}

/// Réserve en lot les articles d'une sélection de catégories à des établissements (D-CAT-31) :
/// une nouvelle version par article dont la portée change (ajout seul, JET `PARAM_MODIFIE`
/// d'auteur MCP), sans validation ligne à ligne ; à publier ensuite pour chaque établissement.
pub async fn categorie_reserver(
    ctx: Contexte,
    p: ReservationCategorie,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let (nouvelles, reservation) = edition::versions_reservation(
        &versions,
        &p.categorie,
        &p.etablissements,
        p.effet.as_deref(),
        maintenant()?.ms_unix(),
    )?;
    let (inserees, deja) = if nouvelles.is_empty() {
        (0, 0)
    } else {
        let b = ecrire(&ctx, &nouvelles).await?;
        (b.inserees, b.deja_presentes)
    };
    Ok(json!({
        "objet": "reservation",
        "categories": reservation.categories,
        "articles": reservation.articles,
        "inchanges": reservation.inchanges,
        "versions_inscrites": inserees,
        "deja_presentes": deja,
        "a_publier": inserees > 0,
        "jet": "PARAM_MODIFIE (auteur MCP)",
    }))
}

/// Nouvelle version de la série de prix (liste, article), non rétroactive (I-CAT-06).
pub async fn prix_changer(ctx: Contexte, p: ChangementPrix) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let donnees = DonneesPrix {
        liste: p.liste.clone(),
        montant: edition::centimes(&p.montant)?,
        palier_milli: match vide(p.palier.as_deref()) {
            Some(q) => edition::milliemes(&q)?,
            None => 0,
        },
        debut_ms: ms_saisi(p.debut.as_deref())?.unwrap_or(maintenant_ms),
        fin_ms: ms_saisi(p.fin.as_deref())?,
    };
    let v = edition::version_prix(&versions, &p.article, &donnees, maintenant_ms)?;
    let b = ecrire(&ctx, &v).await?;
    Ok(bilan(&b, "prix", &p.article))
}

/// Crée une catégorie (version 1, JET `PARAM_MODIFIE` d'auteur MCP) ; à publier ensuite.
pub async fn categorie_creer(ctx: Contexte, p: CreationCategorie) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let donnees = DonneesCategorie {
        code: p.code.clone(),
        libelle: p.libelle.clone(),
        parent: vide(p.parent.as_deref()),
        ordre: p.ordre,
        effet: vide(p.effet.as_deref()),
    };
    let v = edition::version_categorie(&versions, None, &donnees, maintenant()?.ms_unix())?;
    let id = id_cree(&v)?;
    let b = ecrire(&ctx, &v).await?;
    Ok(bilan(&b, "categorie", &id))
}

/// Nouvelle version d'une catégorie (libellé, parent, ordre ; code figé), l'ancienne restant
/// dans l'historique (ajout seul, LEG-INALT-01).
pub async fn categorie_modifier(
    ctx: Contexte,
    p: ModificationCategorie,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let code =
        match tilo_referentiel::edition::derniere_version(&versions, Domaine::Categorie, &p.id)
            .map(|v| &v.version.contenu)
        {
            Some(Contenu::Categorie(c)) => c.code.clone(),
            _ => {
                return Err(ErreurOutil::Introuvable(format!(
                    "catégorie {} inconnue",
                    p.id
                )));
            }
        };
    let donnees = DonneesCategorie {
        code,
        libelle: p.libelle.clone(),
        parent: vide(p.parent.as_deref()),
        ordre: p.ordre,
        effet: vide(p.effet.as_deref()),
    };
    let v = edition::version_categorie(&versions, Some(&p.id), &donnees, maintenant()?.ms_unix())?;
    let b = ecrire(&ctx, &v).await?;
    Ok(bilan(&b, "categorie", &p.id))
}

/// Crée une liste de prix (version 1) : `BASE` unique en TTC, liste d'établissement, ou liste de
/// canal de la vente en ligne (`WEB`, `WEB-<site>`, F-WEB-01).
pub async fn liste_prix_creer(ctx: Contexte, p: CreationListe) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let etablissements: Vec<String> = p
        .etablissements
        .clone()
        .unwrap_or_default()
        .iter()
        .map(|e| e.trim().to_ascii_uppercase())
        .filter(|e| !e.is_empty())
        .collect();
    let connus = registre.etablissements().await?;
    if let Some(inconnu) = etablissements.iter().find(|e| !connus.contains(e)) {
        return Err(ErreurOutil::Introuvable(format!(
            "établissement {inconnu} inconnu (connus : {}) : etablissement_creer d'abord",
            connus.join(", ")
        )));
    }
    let type_liste = vide(p.type_liste.as_deref()).unwrap_or_else(|| {
        if etablissements.iter().all(|e| e.trim().is_empty()) {
            "BASE".to_owned()
        } else {
            "ETABLISSEMENT".to_owned()
        }
    });
    let donnees = DonneesListe {
        code: p.code.clone(),
        libelle: p.libelle.clone(),
        priorite: p
            .priorite
            .unwrap_or(if type_liste == "BASE" { 0 } else { 10 }),
        type_liste,
        base_prix: vide(p.base.as_deref()).unwrap_or_else(|| "TTC".to_owned()),
        etablissements,
        devise: vide(p.devise.as_deref()).unwrap_or_else(|| "EUR".to_owned()),
    };
    let v = edition::version_liste(&versions, &donnees, maintenant()?.ms_unix())?;
    let id = v.version.id.clone();
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "liste_prix", &id))
}

/// Crée une promotion (prix de référence 30 jours calculé et figé en Rust, LEG-CAT-11).
pub async fn promotion_creer(ctx: Contexte, p: Promotion) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let valeur = edition::valeur_promotion(&p.type_valeur, &p.valeur)?;
    let donnees = DonneesPromotion {
        code: p.code.clone(),
        libelle: p.libelle.clone(),
        valeur,
        debut_ms: ms_saisi(p.debut.as_deref())?.unwrap_or(maintenant_ms),
        fin_ms: ms_saisi(p.fin.as_deref())?,
        etablissements: p.etablissements.clone().unwrap_or_default(),
        articles: p.articles.clone(),
        quantite_min_milli: match vide(p.quantite_min.as_deref()) {
            Some(q) => edition::milliemes(&q)?,
            None => 0,
        },
        cumulable: p.cumulable.unwrap_or(false),
        priorite: p.priorite.unwrap_or(0),
        annonce_reduction: p.annonce_reduction.unwrap_or(false),
    };
    let v = edition::version_promotion(
        &versions,
        &donnees,
        registre.etablissement().as_deref(),
        maintenant_ms,
    )?;
    let id = v.version.id.clone();
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "promotion", &id))
}

/// Arrête une promotion par une nouvelle version (ajout seul, LEG-INALT-01) ; à publier.
pub async fn promotion_arreter(ctx: Contexte, p: ArretPromotion) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let v = edition::arret_promotion(&versions, p.id.trim(), maintenant()?.ms_unix())?;
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "promotion", p.id.trim()))
}

/// Corrige une promotion par une nouvelle version ; les champs absents ne changent pas.
pub async fn promotion_corriger(
    ctx: Contexte,
    p: CorrectionPromotion,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let id = p.id.trim();
    let actuelle = tilo_referentiel::edition::derniere_version(&versions, Domaine::ReglePrix, id)
        .map(|v| &v.version.contenu);
    let Some(Contenu::ReglePrix(r)) = actuelle else {
        return Err(ErreurOutil::Introuvable(format!("promotion {id} inconnue")));
    };
    let mut d = DonneesPromotion::depuis(r)?;
    match (&p.type_valeur, &p.valeur) {
        (None, None) => {}
        (Some(t), Some(v)) => d.valeur = edition::valeur_promotion(t, v)?,
        _ => {
            return Err(ErreurOutil::Saisie(
                "type_valeur et valeur se donnent ensemble".to_owned(),
            ));
        }
    }
    if let Some(debut) = ms_saisi(p.debut.as_deref())? {
        d.debut_ms = debut;
    }
    if p.fin.is_some() {
        d.fin_ms = ms_saisi(p.fin.as_deref())?;
    }
    if let Some(q) = vide(p.quantite_min.as_deref()) {
        d.quantite_min_milli = edition::milliemes(&q)?;
    }
    d.libelle = p.libelle.unwrap_or(d.libelle);
    d.etablissements = p.etablissements.unwrap_or(d.etablissements);
    d.articles = p.articles.unwrap_or(d.articles);
    d.cumulable = p.cumulable.unwrap_or(d.cumulable);
    d.priorite = p.priorite.unwrap_or(d.priorite);
    d.annonce_reduction = p.annonce_reduction.unwrap_or(d.annonce_reduction);
    let v = edition::correction_promotion(
        &versions,
        id,
        &d,
        registre.etablissement().as_deref(),
        maintenant()?.ms_unix(),
    )?;
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "promotion", id))
}

async fn proposer(
    ctx: &Contexte,
    nature: &str,
    lot: Option<&str>,
    versions: &[VersionScellee],
    tout: &[VersionScellee],
) -> Result<Value, ErreurOutil> {
    let id = catalogue::proposer(
        ctx.identite.compte.id,
        &ctx.auteur(),
        nature,
        lot,
        versions,
        tout,
    )
    .await?
    .map_err(ErreurOutil::Saisie)?;
    tracing::info!(auteur = %ctx.auteur(), proposition = id, nature, "MCP : proposition fiscale");
    Ok(json!({
        "proposition": id,
        "nature": nature,
        "resume": versions.first().map(|v| edition::libelle(tout, &v.version)),
        "versions": versions.iter().map(|v| json!({
            "version": v.version.version,
            "effet": v.version.effet,
        })).collect::<Vec<_>>(),
        "lot": lot,
        "statut": "EN_ATTENTE",
        "validation": match ctx.config.validation_fiscale {
            PolitiqueValidation::AgentMandate => "politique AGENT_MANDATE : valider le lot entier par propositions_valider (confirmer = true) ; rien n'est inscrit au registre avant",
            PolitiqueValidation::Humain => "politique HUMAIN : une décision humaine par lot au back-office (/catalogue/propositions), après second facteur ; rien n'est inscrit au registre avant",
        },
    }))
}

/// Propose une classe fiscale (création ou nouvelle version).
pub async fn classe_proposer(ctx: Contexte, p: PropositionClasse) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::ParamFiscalProposer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let v = edition::version_classe(
        &versions,
        p.id.as_deref(),
        &p.code,
        p.actif.unwrap_or(true),
        p.effet.as_deref(),
        maintenant()?.ms_unix(),
    )?;
    proposer(&ctx, "CLASSE_FISCALE", p.lot.as_deref(), &v, &versions).await
}

/// Propose un changement de taux de TVA (non rétroactif).
pub async fn taux_proposer(ctx: Contexte, p: PropositionTaux) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::ParamFiscalProposer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let donnees = DonneesTaux {
        code_taux: p.code_taux.clone(),
        territoire: p.territoire.clone(),
        debut: p.debut.clone(),
        fin: p.fin.clone(),
        taux_bp: edition::points_de_base(&p.taux)?,
        categorie: p.categorie.clone(),
        vatex: p.vatex.clone(),
        mention: p.mention.clone(),
    };
    let v = edition::version_taux(&versions, &donnees, maintenant()?.ms_unix())?;
    proposer(&ctx, "TAUX_TVA", p.lot.as_deref(), &v, &versions).await
}

/// Propose une nouvelle version de la matrice de TVA d'un territoire (classe × régime → code de
/// taux) : paramètre fiscal, double validation humaine au back-office (TECH-CAT-02, TECH-CAT-04).
pub async fn regle_tva_proposer(
    ctx: Contexte,
    p: PropositionRegleTva,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::ParamFiscalProposer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let donnees = DonneesRegleTva {
        territoire: vide(p.territoire.as_deref()).unwrap_or_else(|| "METROPOLE".to_owned()),
        effet: vide(p.effet.as_deref()),
        entrees: p
            .entrees
            .iter()
            .map(|e| DonneesEntreeTva {
                classe: e.classe.clone(),
                regime: e.regime.clone(),
                code_taux: e.code_taux.clone(),
                vatex: e.vatex.clone(),
                mention: e.mention.clone(),
            })
            .collect(),
    };
    let v = edition::version_regle_tva(&versions, &donnees, maintenant()?.ms_unix())?;
    proposer(&ctx, "REGLE_TVA", p.lot.as_deref(), &v, &versions).await
}

/// Propositions en attente de l'agent visées par `s` (au moins un critère) ; les propositions
/// d'autres auteurs (y compris celles que la même personne a saisies au back-office) citées par identifiant sont écartées avec leur motif.
async fn propositions_visees(
    ctx: &Contexte,
    s: &SelectionPropositions,
) -> Result<(Vec<Proposition>, Vec<Value>), ErreurOutil> {
    let ids = s.ids.clone().unwrap_or_default();
    let lot = vide(s.lot.as_deref());
    let toutes = s.toutes.unwrap_or(false);
    if ids.is_empty() && lot.is_none() && !toutes {
        return Err(ErreurOutil::Saisie(
            "préciser ids, lot ou toutes = true (voir propositions_lister)".to_owned(),
        ));
    }
    let compte_id = ctx.identite.compte.id;
    let agent = ctx.auteur();
    let candidats = if ids.is_empty() {
        let mut liste = Vec::new();
        for p in Proposition::query()
            .filter(Proposition::compte_id.eq(compte_id))
            .filter(Proposition::auteur.eq(agent.as_str()))
            .order_by(Proposition::id.asc())
            .get()
            .await?
        {
            let decidee = DecisionProposition::query()
                .filter(DecisionProposition::proposition_id.eq(p.id))
                .exists()
                .await?;
            if !decidee {
                liste.push(p);
            }
        }
        liste
    } else {
        let registre = registre().await?;
        catalogue::en_attente(&registre, &ids)
            .await?
            .map_err(ErreurOutil::Saisie)?
    };
    let mut retenues = Vec::new();
    let mut ecartees = Vec::new();
    for p in candidats {
        if lot
            .as_deref()
            .is_some_and(|l| catalogue::libelle_lot(&p) != l)
        {
            continue;
        }
        if p.compte_id == compte_id && p.auteur == agent {
            retenues.push(p);
        } else {
            ecartees.push(json!({
                "proposition": p.id,
                "motif": "proposition d'un autre auteur : décision humaine au back-office",
            }));
        }
    }
    if retenues.is_empty() {
        return Err(ErreurOutil::Introuvable(
            "aucune proposition de l'agent en attente pour cette sélection".to_owned(),
        ));
    }
    Ok((retenues, ecartees))
}

/// Valide par mandat (politique `AGENT_MANDATE`, D-MCP-02) des propositions de l'agent, lot par
/// lot, chaque lot en une seule écriture (ajout seul, JET `PARAM_FISCAL_MODIFIE` d'auteur
/// `MCP:<compte>` avec la mention du mandat et l'empreinte de la proposition). En politique
/// `HUMAIN`, refus structuré expliquant l'activation.
pub async fn propositions_valider(
    ctx: Contexte,
    p: ValidationPropositions,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    if ctx.config.validation_fiscale != PolitiqueValidation::AgentMandate {
        return Err(ErreurOutil::PolitiqueHumain(format!(
            "politique de validation fiscale HUMAIN (défaut, double validation REF § 1.5) : \
             l'agent propose, un humain décide au back-office. Pour que l'agent valide ses \
             propres propositions, l'exploitant définit {VAR_POLITIQUE}=AGENT_MANDATE puis \
             redémarre le serveur MCP (D-MCP-02)."
        )));
    }
    exiger_confirmation(p.confirmer, "validation par mandat des paramètres fiscaux")?;
    let (propositions, ecartees) = propositions_visees(&ctx, &p.selection).await?;
    let registre = registre().await?;
    let auteur = ctx.auteur_action()?;
    // La politique en vigueur est tracée avant toute validation par mandat (au démarrage
    // normalement ; ici si l'inscription avait échoué ou si un autre serveur l'a changée).
    politique_fiscale::tracer_si_changee(
        &registre,
        PolitiqueValidation::AgentMandate,
        &auteur,
        ctx.operateur(),
    )
    .await?;
    let decideur = catalogue::Decideur::Mandat {
        compte_id: ctx.identite.compte.id,
        mandataire: ctx.auteur(),
    };
    let mut lots: Vec<(String, Vec<Proposition>)> = Vec::new();
    for prop in propositions {
        let libelle = catalogue::libelle_lot(&prop);
        match lots.iter_mut().find(|(l, _)| *l == libelle) {
            Some((_, ps)) => ps.push(prop),
            None => lots.push((libelle, vec![prop])),
        }
    }
    let mut resultats = Vec::new();
    for (libelle, ps) in &lots {
        let refs: Vec<&Proposition> = ps.iter().collect();
        let resume = catalogue::resume_lot(&refs);
        match catalogue::valider_lot(&registre, ps, &decideur, &auteur).await? {
            Ok(bilan) => resultats.push(json!({
                "lot": libelle,
                "resume": resume,
                "statut": "VALIDEE",
                "bilan": bilan,
            })),
            Err(motif) => resultats.push(json!({
                "lot": libelle,
                "resume": resume,
                "statut": "REFUSEE_PAR_LE_REFERENTIEL",
                "motif": motif,
                "propositions": ps.iter().map(|p| p.id).collect::<Vec<_>>(),
            })),
        }
    }
    tracing::info!(auteur = %ctx.auteur(), lots = lots.len(), "MCP : validation par mandat");
    Ok(json!({
        "politique": PolitiqueValidation::AgentMandate.code(),
        "mention": tilo_store_pg::catalogue::MENTION_MANDAT,
        "lots": resultats,
        "ecartees": ecartees,
        "a_publier": true,
    }))
}

/// Refuse (retire) des propositions de l'agent en attente ; rien n'est écrit au registre fiscal.
pub async fn propositions_refuser(
    ctx: Contexte,
    p: RefusPropositions,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let motif = p.motif.trim();
    if motif.chars().count() < 3 {
        return Err(ErreurOutil::Saisie(
            "motif obligatoire (3 caractères au moins)".to_owned(),
        ));
    }
    let (propositions, ecartees) = propositions_visees(&ctx, &p.selection).await?;
    let registre = registre().await?;
    catalogue::refuser_lot(
        &registre,
        &propositions,
        &ctx.auteur_action()?,
        ctx.identite.compte.id,
        &ctx.auteur(),
        motif,
    )
    .await?
    .map_err(ErreurOutil::Saisie)?;
    Ok(json!({
        "refusees": propositions.iter().map(|p| p.id).collect::<Vec<_>>(),
        "ecartees": ecartees,
        "registre": "rien n'a été inscrit au registre fiscal",
    }))
}

/// Publie le jeu courant (JET `REFERENTIEL_PUBLIE` doublement signé) : autorisation de
/// l'exploitant et confirmation exigées. Les établissements sont indépendants : un refus n'arrête
/// pas les suivants, et la réponse dit ce qui est publié et ce qui ne l'est pas.
pub async fn catalogue_publier(ctx: Contexte, p: Publication) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger_autorisation(ctx.config.publication, "TILO_MCP_PUBLICATION")?;
    exiger_confirmation(p.confirmer, "publication du catalogue")?;
    let registre = registre().await?;
    registre.serveur()?;
    let auteur = ctx.auteur_action()?;
    let connus = registre.etablissements().await?;
    let demandes: Vec<String> = p
        .etablissements
        .unwrap_or_default()
        .iter()
        .map(|e| e.trim().to_ascii_uppercase())
        .filter(|e| !e.is_empty())
        .collect();
    if let Some(inconnu) = demandes.iter().find(|e| !connus.contains(e)) {
        return Err(ErreurOutil::Introuvable(format!(
            "établissement {inconnu} inconnu (connus : {})",
            connus.join(", ")
        )));
    }
    let explicite = !demandes.is_empty();
    let cibles = if explicite { demandes } else { connus };
    let mut publications = Vec::new();
    let mut ignores = Vec::new();
    let mut refus: Vec<(String, ErreurOutil)> = Vec::new();
    for etab in &cibles {
        // Sans répertoire de clés, la chaîne SRV-<etab> d'un établissement créé
        // n'existe pas : publication par défaut limitée à l'établissement principal.
        if !explicite
            && ctx.config.postes_repertoire.is_none()
            && registre.etablissement().as_deref() != Some(etab.as_str())
        {
            ignores.push(etab.clone());
            continue;
        }
        match publier_un(&ctx, &registre, &auteur, etab).await {
            Ok(vue) => publications.push(vue),
            Err(e) => refus.push((etab.clone(), e)),
        }
    }
    if publications.is_empty() && !refus.is_empty() {
        let motifs: Vec<String> = refus.iter().map(|(e, m)| format!("{e} : {m}")).collect();
        return Err(ErreurOutil::Saisie(format!(
            "rien n'est publié. {}",
            motifs.join(" ; ")
        )));
    }
    // Champs de la première publication (établissement de la chaîne serveur) repris au premier
    // niveau, puis le détail par établissement.
    let mut reponse = publications.first().cloned().unwrap_or_else(|| json!({}));
    if let Some(o) = reponse.as_object_mut() {
        o.insert("publications".to_owned(), Value::Array(publications));
        o.insert(
            "refus".to_owned(),
            refus
                .iter()
                .map(|(e, m)| json!({ "etablissement": e, "motif": m.to_string() }))
                .collect(),
        );
        if !ignores.is_empty() {
            o.insert(
                "ignores".to_owned(),
                json!({
                    "etablissements": ignores,
                    "motif": "chaîne serveur de l'établissement indisponible (TILO_MCP_POSTES_REPERTOIRE non configuré)",
                }),
            );
        }
    }
    Ok(reponse)
}

/// Publie un établissement dans sa chaîne serveur.
async fn publier_un(
    ctx: &Contexte,
    registre: &Registre,
    auteur: &AuteurAction,
    etab: &str,
) -> Result<Value, ErreurOutil> {
    let propre = crate::organisation::chaine_etablissement(ctx, registre, etab).await?;
    let serveur = match &propre {
        Some(c) => c,
        None => registre.serveur()?,
    };
    let publication = catalogue::publier_pour(registre, serveur, auteur, etab)
        .await?
        .map_err(ErreurOutil::Saisie)?;
    tracing::info!(
        auteur = %ctx.auteur(),
        etablissement = %etab,
        jeu = %publication.jeu_hash.en_hex(),
        nouvelle = publication.nouvelle,
        "MCP : publication du catalogue"
    );
    Ok(json!({
        "etablissement": etab,
        "nouvelle": publication.nouvelle,
        "jeu": publication.jeu_hash.en_hex(),
        "nb_versions": publication.nb_versions,
        "jet": reference_jet(&publication.enregistrement),
    }))
}

/// Export de contrôle complet (format `tilo-verify`, JET compris), en lecture seule du registre.
pub async fn export_controle(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::ExportControle)?;
    let registre = registre().await?;
    let service = laravel::resolve::<Exports>().await?;
    let export = exports::exporter_pour(
        &service,
        &registre,
        &ctx.identite.compte,
        &ctx.auteur_action()?,
    )
    .await?
    .map_err(ErreurOutil::Saisie)?;
    Ok(json!({
        "nom": export.nom,
        "demandeur": export.demandeur,
        // Enregistrement fiscal EXPORT + miroir JET (F-FIS-13) : visible dans les exports suivants.
        "attestation": {
            "type": "EXPORT",
            "source_id": export.export_source,
            "seq": export.export_seq,
        },
        "sources": export.sources,
        "enregistrements": export.enregistrements,
        "jeux": export.jeux,
        "cles": export.cles,
        "fichiers": service.presents(&export),
        "telechargement": format!("back-office : /exports/{}/<fichier>", export.id),
    }))
}

// ---------------------------------------------------------------------------------------------
// Comptes et rôles (REF § 9.1 : UTILISATEUR_GERER, DROITS_GERER)
// ---------------------------------------------------------------------------------------------

fn role_attribuable(ctx: &Contexte, code: &str) -> Result<Role, ErreurOutil> {
    let role = Role::depuis_code(code)
        .ok_or_else(|| ErreurOutil::Saisie(format!("rôle {code} inconnu")))?;
    if role == Role::Admin {
        return Err(ErreurOutil::Refus(
            "le rôle ADMIN ne s'attribue pas par l'agent".to_owned(),
        ));
    }
    if let Some(d) = role.droits().iter().find(|d| !ctx.identite.a_droit(**d)) {
        return Err(ErreurOutil::Refus(format!(
            "élévation refusée : le rôle {} donne {} que l'agent ne détient pas",
            role.code(),
            d.code()
        )));
    }
    Ok(role)
}

async fn compte_cible(ctx: &Contexte, identifiant: &str) -> Result<Compte, ErreurOutil> {
    let compte = Compte::query()
        .filter(Compte::identifiant.eq(identifiant))
        .first()
        .await?
        .ok_or_else(|| ErreurOutil::Introuvable(format!("compte {identifiant} inconnu")))?;
    if compte.id == ctx.identite.compte.id {
        return Err(ErreurOutil::Refus(
            "l'agent ne modifie pas son propre compte".to_owned(),
        ));
    }
    if compte.role == Role::Admin.code() {
        return Err(ErreurOutil::Refus(
            "un compte ADMIN ne se gère pas par l'agent".to_owned(),
        ));
    }
    Ok(compte)
}

/// Empreinte SHA-512 de l'état non secret d'un compte (JET `PARAM_MODIFIE`).
fn empreinte_compte(identifiant: &str, nom: &str, role: &str, actif: bool) -> String {
    let canon = json!({ "identifiant": identifiant, "nom": nom, "role": role, "actif": actif });
    sha512(canon.to_string().as_bytes()).en_hex()
}

/// JET d'administration (opérateur `MCP:<identifiant>`), inscrit **avant** la modification
/// des tables du back-office.
async fn journaliser(
    ctx: &Contexte,
    code: CodeJet,
    details: Vec<(&str, ValeurCanonique)>,
) -> Result<EnregistrementScelle, ErreurOutil> {
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    registre.depot().enroler_serveur(serveur).await?;
    Ok(registre
        .depot()
        .journaliser_administration(serveur, code, Some(ctx.operateur()), details, maintenant()?)
        .await?)
}

fn details_param<'a>(
    ctx: &Contexte,
    domaine: &str,
    identifiant: &str,
    empreinte: &str,
    operation: &str,
    champs: Vec<(&'a str, ValeurCanonique)>,
) -> Vec<(&'a str, ValeurCanonique)> {
    let mut diff = vec![("operation", ValeurCanonique::chaine(operation))];
    diff.extend(champs);
    vec![
        ("domaine", ValeurCanonique::chaine(domaine)),
        ("table", ValeurCanonique::chaine("backoffice.comptes")),
        ("id", ValeurCanonique::chaine(identifiant)),
        // Les comptes du back-office ne sont pas versionnés (écart provisoire à REF D2).
        ("version", ValeurCanonique::Entier(1)),
        ("hash_contenu", ValeurCanonique::chaine(empreinte)),
        (
            "resume_diff",
            ValeurCanonique::Tableau(vec![ValeurCanonique::objet(diff)]),
        ),
        ("auteur", ValeurCanonique::chaine(&ctx.auteur())),
    ]
}

/// Crée un compte sans mot de passe utilisable (défini ensuite par un humain :
/// `tilo-backoffice compte:mot-de-passe`).
pub async fn compte_creer(ctx: Contexte, p: CreationCompte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::UtilisateurGerer)?;
    ctx.exiger(Droit::DroitsGerer)?;
    ctx.exiger_autorisation(ctx.config.gestion_comptes, "TILO_MCP_GESTION_COMPTES")?;
    let role = role_attribuable(&ctx, &p.role)?;
    let identifiant = p.identifiant.trim();
    let nom = p.nom.trim();
    let valide = (3..=64).contains(&identifiant.len())
        && identifiant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_');
    if !valide || nom.is_empty() {
        return Err(ErreurOutil::Saisie(
            "identifiant : 3 à 64 caractères [A-Za-z0-9._-] ; nom obligatoire".to_owned(),
        ));
    }
    if Compte::query()
        .filter(Compte::identifiant.eq(identifiant))
        .exists()
        .await?
    {
        return Err(ErreurOutil::Saisie(format!(
            "compte {identifiant} déjà existant"
        )));
    }
    let jet = journaliser(
        &ctx,
        CodeJet::ParamModifie,
        details_param(
            &ctx,
            "UTILISATEUR",
            identifiant,
            &empreinte_compte(identifiant, nom, role.code(), true),
            "CREATION",
            vec![("role", ValeurCanonique::chaine(role.code()))],
        ),
    )
    .await?;
    // Secret aléatoire jeté : aucun mot de passe utilisable avant l'action d'un humain.
    let jetable = hex_aleatoire()?;
    let hache = mots_de_passe::hacher(&jetable)
        .await
        .map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    create!(Compte {
        identifiant,
        nom,
        role: role.code(),
        actif: true,
        password: PasswordHash::from(hache),
    })
    .await?;
    tracing::info!(auteur = %ctx.auteur(), compte = identifiant, "MCP : compte créé");
    Ok(json!({
        "compte": identifiant,
        "role": role.code(),
        "mot_de_passe": "non défini : à fixer par un humain (tilo-backoffice compte:mot-de-passe)",
        "jet": reference_jet(&jet),
    }))
}

fn hex_aleatoire() -> Result<String, ErreurOutil> {
    use aws_lc_rs::rand::SecureRandom as _;
    let mut octets = [0u8; 32];
    aws_lc_rs::rand::SystemRandom::new()
        .fill(&mut octets)
        .map_err(|_| ErreurOutil::Technique("aléa système indisponible".to_owned()))?;
    Ok(octets.iter().map(|o| format!("{o:02x}")).collect())
}

/// Change le rôle d'un compte (jamais ADMIN, jamais au-delà des droits de l'agent).
pub async fn compte_changer_role(ctx: Contexte, p: ChangementRole) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::DroitsGerer)?;
    ctx.exiger_autorisation(ctx.config.gestion_comptes, "TILO_MCP_GESTION_COMPTES")?;
    let role = role_attribuable(&ctx, &p.role)?;
    let mut compte = compte_cible(&ctx, p.identifiant.trim()).await?;
    let avant = compte.role.clone();
    let jet = journaliser(
        &ctx,
        CodeJet::ParamModifie,
        details_param(
            &ctx,
            "DROITS",
            &compte.identifiant,
            &empreinte_compte(&compte.identifiant, &compte.nom, role.code(), compte.actif),
            "MODIFICATION",
            vec![
                ("avant", ValeurCanonique::chaine(&avant)),
                ("apres", ValeurCanonique::chaine(role.code())),
            ],
        ),
    )
    .await?;
    update!(compte { role: role.code() }).await?;
    Ok(json!({
        "compte": compte.identifiant,
        "avant": avant,
        "apres": role.code(),
        "jet": reference_jet(&jet),
    }))
}

async fn changer_etat(ctx: Contexte, p: EtatCompte, actif: bool) -> Result<Value, ErreurOutil> {
    let motif = p.motif.trim();
    if motif.is_empty() {
        return Err(ErreurOutil::Saisie("motif obligatoire".to_owned()));
    }
    let mut compte = compte_cible(&ctx, p.identifiant.trim()).await?;
    if compte.actif == actif {
        return Err(ErreurOutil::Saisie(format!(
            "compte {} déjà {}",
            compte.identifiant,
            if actif { "actif" } else { "inactif" }
        )));
    }
    let action = if actif { "DEVERROUILLE" } else { "VERROUILLE" };
    let jet = journaliser(
        &ctx,
        CodeJet::CompteVerrouille,
        vec![
            ("utilisateur", ValeurCanonique::chaine(&compte.identifiant)),
            ("action", ValeurCanonique::chaine(action)),
            ("motif", ValeurCanonique::chaine(motif)),
            ("duree_s", ValeurCanonique::Entier(0)),
        ],
    )
    .await?;
    update!(compte { actif }).await?;
    Ok(json!({
        "compte": compte.identifiant,
        "actif": actif,
        "jet": reference_jet(&jet),
    }))
}

/// Désactive un compte (toujours permis avec `UTILISATEUR_GERER` : retire des droits).
pub async fn compte_desactiver(ctx: Contexte, p: EtatCompte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::UtilisateurGerer)?;
    changer_etat(ctx, p, false).await
}

/// Réactive un compte (gestion des comptes autorisée par l'exploitant).
pub async fn compte_reactiver(ctx: Contexte, p: EtatCompte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::UtilisateurGerer)?;
    ctx.exiger_autorisation(ctx.config.gestion_comptes, "TILO_MCP_GESTION_COMPTES")?;
    changer_etat(ctx, p, true).await
}

// ---------------------------------------------------------------------------------------------
// Archives
// ---------------------------------------------------------------------------------------------

/// Ancrage externe des têtes de chaîne (F-FIS-15) : document TILO-ANCRAGE/1 horodaté RFC 3161
/// et déposé en WORM ; contrôle hors ligne par `tilo-verify export --ancrage`.
pub async fn ancrage_produire(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::ArchiveGerer)?;
    let a = ctx
        .archivage
        .ancrer()
        .await
        .map_err(ErreurOutil::Indisponible)?;
    tracing::info!(auteur = %ctx.auteur(), empreinte = %a.empreinte, "MCP : ancrage produit");
    serde_json::to_value(&a).map_err(|e| ErreurOutil::Technique(e.to_string()))
}

/// Produit l'archive d'un exercice terminé (confirmation exigée).
pub async fn archive_produire(ctx: Contexte, p: ProductionArchive) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::ArchiveGerer)?;
    exiger_confirmation(p.confirmer, "archivage de l'exercice")?;
    let archive = ctx
        .archivage
        .produire(DemandeArchive {
            debut: p.debut.clone(),
            fin: p.fin.clone(),
            raison_sociale: p.raison_sociale.clone(),
            operateur: ctx.auteur(),
        })
        .await
        .map_err(ErreurOutil::Indisponible)?;
    tracing::info!(auteur = %ctx.auteur(), archive = %archive.nom, "MCP : archive produite");
    serde_json::to_value(&archive).map_err(|e| ErreurOutil::Technique(e.to_string()))
}
