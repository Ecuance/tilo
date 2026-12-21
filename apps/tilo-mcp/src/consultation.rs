// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Outils de consultation, **en lecture seule** (F-BO-01, F-BO-03, F-BO-04, F-BO-07, F-FIS-04,
//! F-ADM-07) : mêmes services et mêmes droits que les pages du back-office (`LECTURE_FISCALE`
//! pour le registre, `BACKOFFICE_ACCES` pour le catalogue, gestionnaire pour l'édition).

use std::collections::BTreeSet;

use app::http::handlers::PAR_PAGE;
use app::models::{Compte, Droit, JetonService, Role};
use app::services::consultation::{self, CODES_ANOMALIES, FiltreJet};
use app::services::registre::maintenant;
use app::services::{catalogue, edition, tableau, vues};
use serde_json::{Value, json};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::consultation::{LIMITE_BALAYAGE, LIMITE_MAX, Selection};

use crate::contexte::{Contexte, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::{
    Enregistrement, FiltresClotures, FiltresJet, FiltresListe, IdArticle, Periode, Seuil,
    SourceFacultative,
};

/// Gravités du catalogue JET.
const GRAVITES: [&str; 3] = ["INFO", "ALERTE", "CRITIQUE"];

fn non_vide(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

fn selection<'a>(source: Option<&'a str>, du: Option<&str>, au: Option<&str>) -> Selection<'a> {
    Selection {
        source: non_vide(source),
        du: consultation::date(du),
        au: consultation::date(au),
    }
}

fn bornes(page: Option<u32>) -> (u32, u32) {
    let page = page.unwrap_or(1).max(1);
    (PAR_PAGE, page.saturating_sub(1).saturating_mul(PAR_PAGE))
}

fn en_json<T: serde::Serialize>(v: &T) -> Result<Value, ErreurOutil> {
    serde_json::to_value(v).map_err(|e| ErreurOutil::Technique(e.to_string()))
}

/// Identité de l'agent, droits effectifs et politique MCP.
pub async fn identite(ctx: Contexte) -> Result<Value, ErreurOutil> {
    let registre = registre().await.ok();
    let serveur = registre
        .as_ref()
        .and_then(|r| r.serveur().ok().map(|s| s.source_id().as_str().to_owned()));
    Ok(json!({
        "compte": ctx.identite.compte.identifiant,
        "nom": ctx.identite.compte.nom,
        "role_compte": ctx.identite.compte.role,
        "jeton": {
            "prefixe": ctx.identite.jeton.prefixe,
            "libelle": ctx.identite.jeton.libelle,
            "role_plafond": ctx.identite.jeton.role,
            "expire_le": ctx.identite.jeton.expire_le.map(|t| t.to_string()),
        },
        "droits_effectifs": ctx.identite.droits().iter().map(|d| d.code()).collect::<Vec<_>>(),
        "politique": {
            "origine_jet": ctx.auteur(),
            "publication_catalogue": ctx.config.publication.code(),
            "gestion_comptes": ctx.config.gestion_comptes.code(),
            "validation_parametres_fiscaux": ctx.config.validation_fiscale.code(),
            "validation_parametres_fiscaux_explication": ctx.config.validation_fiscale.explication(),
            "validation_parametres_fiscaux_variable": crate::config::VAR_POLITIQUE,
            "second_facteur": "NON_APPLICABLE_A_L_AGENT (D-REF-06, D-MCP-01)",
        },
        "registre_configure": registre.is_some(),
        "chaine_serveur": serveur,
    }))
}

/// Tickets (F-BO-01).
pub async fn tickets(ctx: Contexte, p: FiltresListe) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let liste = consultation::page(
        registre.depot(),
        "TICKET",
        &selection(p.source.as_deref(), p.du.as_deref(), p.au.as_deref()),
        false,
        bornes(p.page),
        |l| Some(consultation::ligne_ticket(l)),
    )
    .await?;
    en_json(&liste)
}

async fn detail(
    ctx: &Contexte,
    p: &Enregistrement,
    type_enr: &str,
) -> Result<tilo_fiscal::chaine::EnregistrementScelle, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    registre
        .depot()
        .lire_enregistrement(&p.source, p.seq)
        .await?
        .filter(|e| e.en_tete.type_enr.as_str() == type_enr)
        .ok_or_else(|| {
            ErreurOutil::Introuvable(format!("{type_enr} {} n° {} inconnu", p.source, p.seq))
        })
}

/// Détail d'un ticket (empreinte recalculée à la relecture).
pub async fn ticket(ctx: Contexte, p: Enregistrement) -> Result<Value, ErreurOutil> {
    let enr = detail(&ctx, &p, "TICKET").await?;
    let vue = vues::ticket(&enr).map_err(ErreurOutil::Technique)?;
    Ok(json!({ "detail": en_json(&vue)?, "enregistrement": en_json(&vues::enregistrement(&enr))? }))
}

/// Clôtures Z / M / exercice et derniers grands totaux perpétuels (F-BO-03).
pub async fn clotures(ctx: Contexte, p: FiltresClotures) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let niveau = non_vide(p.niveau.as_deref()).filter(|n| ["J", "M", "A"].contains(n));
    let liste = consultation::page(
        registre.depot(),
        "CLOTURE",
        &selection(p.source.as_deref(), p.du.as_deref(), p.au.as_deref()),
        niveau.is_some(),
        bornes(p.page),
        |l| consultation::ligne_cloture(l, niveau),
    )
    .await?;
    Ok(json!({ "clotures": en_json(&liste)? }))
}

/// Détail d'une clôture.
pub async fn cloture(ctx: Contexte, p: Enregistrement) -> Result<Value, ErreurOutil> {
    let enr = detail(&ctx, &p, "CLOTURE").await?;
    let vue = vues::cloture(&enr).map_err(ErreurOutil::Technique)?;
    Ok(json!({ "detail": en_json(&vue)?, "enregistrement": en_json(&vues::enregistrement(&enr))? }))
}

/// Derniers grands totaux perpétuels, lus dans les clôtures signées (jamais recalculés,
/// LEG-CLOT-03).
pub async fn grands_totaux(ctx: Contexte, p: SourceFacultative) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let recentes = registre
        .depot()
        .lister_canons(
            "CLOTURE",
            &selection(p.source.as_deref(), None, None),
            LIMITE_BALAYAGE,
            0,
        )
        .await?;
    en_json(&consultation::perpetuels(&recentes))
}

/// JET filtrable (F-FIS-04).
pub async fn jet(ctx: Contexte, p: FiltresJet) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let codes = match non_vide(p.code.as_deref()) {
        None => Vec::new(),
        Some(c) => vec![
            CodeJet::depuis_nom(c)
                .ok_or_else(|| ErreurOutil::Saisie(format!("code JET {c} inconnu du catalogue")))?,
        ],
    };
    let gravite = match non_vide(p.gravite.as_deref()) {
        None => None,
        Some(g) if GRAVITES.contains(&g) => Some(g.to_owned()),
        Some(g) => return Err(ErreurOutil::Saisie(format!("gravité {g} inconnue"))),
    };
    let filtre = FiltreJet { codes, gravite };
    let liste = consultation::page(
        registre.depot(),
        "JET",
        &selection(p.source.as_deref(), p.du.as_deref(), p.au.as_deref()),
        filtre.actif(),
        bornes(p.page),
        |l| consultation::ligne_jet(l, &filtre),
    )
    .await?;
    en_json(&liste)
}

/// Détail d'un événement JET.
pub async fn evenement_jet(ctx: Contexte, p: Enregistrement) -> Result<Value, ErreurOutil> {
    let enr = detail(&ctx, &p, "JET").await?;
    let vue = vues::jet(&enr).map_err(ErreurOutil::Technique)?;
    Ok(json!({ "detail": en_json(&vue)?, "enregistrement": en_json(&vues::enregistrement(&enr))? }))
}

/// Codes du catalogue JET.
pub async fn codes_jet(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    Ok(json!({ "codes": consultation::codes_jet(), "gravites": GRAVITES }))
}

/// Synchronisation des postes et rapport « trous et anomalies » (F-ADM-07, F-BO-07).
pub async fn synchronisation(ctx: Contexte, p: Seuil) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let depot = registre.depot();
    let seuil = p.seuil_heures.unwrap_or(24).clamp(1, 8760);
    let maintenant_ms = maintenant()?.ms_unix();
    let sources: Vec<_> = depot
        .etats_sources()
        .await?
        .iter()
        .map(|e| consultation::source(e, maintenant_ms, i64::from(seuil)))
        .collect();
    let filtre = FiltreJet {
        codes: CODES_ANOMALIES.to_vec(),
        gravite: None,
    };
    let anomalies: Vec<_> = depot
        .lister_canons("JET", &Selection::default(), LIMITE_BALAYAGE, 0)
        .await?
        .iter()
        .filter_map(|l| consultation::ligne_jet(l, &filtre))
        .take(100)
        .collect();
    let en_retard = sources
        .iter()
        .filter(|s| s.statut == "EN_RETARD" || s.statut == "BLOQUEE")
        .count();
    Ok(json!({
        "seuil_heures": seuil,
        "en_retard_ou_bloquees": en_retard,
        "sources": en_json(&sources)?,
        "anomalies": en_json(&anomalies)?,
    }))
}

/// Archives inscrites (`SRV-A`) et leur statut déduit du JET d'archivage (F-FIS-08).
pub async fn archives(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let depot = registre.depot();
    let archives = depot
        .lister_canons("ARCHIVE", &Selection::default(), LIMITE_MAX, 0)
        .await?;
    let filtre = FiltreJet {
        codes: consultation::codes_archivage(),
        gravite: None,
    };
    let jet: Vec<_> = depot
        .lister_canons("JET", &Selection::default(), LIMITE_BALAYAGE, 0)
        .await?
        .into_iter()
        .filter(|l| consultation::ligne_jet(l, &filtre).is_some())
        .collect();
    let evenements: Vec<_> = jet
        .iter()
        .filter_map(|l| consultation::ligne_jet(l, &filtre))
        .take(200)
        .collect();
    Ok(json!({
        "archives": en_json(&consultation::archives(&archives, &jet))?,
        "evenements": en_json(&evenements)?,
    }))
}

fn date_de(h: Horodatage) -> Result<DateMetier, ErreurOutil> {
    let texte = h.en_rfc3339();
    DateMetier::depuis_texte(texte.get(..10).unwrap_or_default())
        .map_err(|e| ErreurOutil::Technique(e.to_string()))
}

/// Tableau de bord : CA par journée et par taux (formation exclue), calculé en Rust.
pub async fn tableau_de_bord(ctx: Contexte, p: Periode) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::LectureFiscale)?;
    let registre = registre().await?;
    let maintenant = maintenant()?;
    let au = match consultation::date(p.au.as_deref()) {
        Some(d) => d,
        None => date_de(maintenant)?,
    };
    let du = match consultation::date(p.du.as_deref()) {
        Some(d) => d,
        None => date_de(
            Horodatage::depuis_ms_unix(maintenant.ms_unix().saturating_sub(30 * 24 * 3600 * 1000))
                .map_err(|e| ErreurOutil::Technique(e.to_string()))?,
        )?,
    };
    let (du, au) = if du <= au { (du, au) } else { (au, du) };
    let canons = registre.depot().canons_tickets(du, au).await?;
    let vue = tableau::calculer(&canons).map_err(|e| ErreurOutil::Technique(e.to_string()))?;
    Ok(json!({ "du": du.en_texte(), "au": au.en_texte(), "tableau": en_json(&vue)? }))
}

/// Matrice des rôles du back-office (REF § 9.2).
fn roles() -> Value {
    Role::TOUS
        .iter()
        .map(|r| {
            json!({
                "role": r.code(),
                "droits": r.droits().iter().map(|d| d.code()).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// Référentiel d'organisation tel que le serveur le connaît : assujetti et chaîne serveur,
/// établissements, postes (sources enrôlées), rôles ; moyens de paiement et paramètres ne sont
/// pas encore tenus par le serveur (référentiel D2/D4 non implémenté).
pub async fn referentiel(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::BackofficeAcces)?;
    let registre = registre().await?;
    let etats = if ctx.identite.a_droit(Droit::LectureFiscale) {
        registre.depot().etats_sources().await?
    } else {
        Vec::new()
    };
    let versions = registre.depot().versions_catalogue_completes().await?;
    let mut etablissements: BTreeSet<String> =
        edition::etablissements_connus(&versions, registre.etablissement().as_deref())
            .into_iter()
            .collect();
    for e in registre.depot().etablissements().await? {
        etablissements.insert(e.fiche.code);
    }
    for e in &etats {
        if let Some(etab) = e
            .source_id
            .split('-')
            .nth(1)
            .filter(|_| e.source_id.starts_with("P-") || e.source_id.starts_with("W-"))
        {
            etablissements.insert(etab.to_owned());
        }
    }
    let postes: Vec<Value> = etats
        .iter()
        .filter(|e| !e.nature.starts_with("SRV_"))
        .map(|e| {
            json!({
                "source": e.source_id,
                "nature": e.nature,
                "libelle": e.libelle,
                "enrole_le": e.enrole_le,
                "bloquee": e.bloquee,
            })
        })
        .collect();
    let non_tenu = |objet: &str| {
        json!({
            "disponible": false,
            "motif": format!("{objet} : référentiel serveur non implémenté (schema-referentiel D2/D4) ; paramétrés sur les postes"),
        })
    };
    Ok(json!({
        "organisation": {
            "siren": ctx.config.siren,
            "chaine_serveur": registre.serveur().ok().map(|s| s.source_id().as_str().to_owned()),
            "etablissement_serveur": registre.etablissement(),
        },
        "etablissements": etablissements,
        "postes": postes,
        "postes_visibles": ctx.identite.a_droit(Droit::LectureFiscale),
        "roles": roles(),
        "moyens_paiement": non_tenu("moyens de paiement"),
        "parametres": non_tenu("paramètres"),
        "gestion_postes": "etablissement_creer, poste_enroler (clés de démonstration, certificat mTLS, configuration), postes_lister ; aucun outil de déblocage n'est exposé",
    }))
}

/// Comptes du back-office et jetons de service (sans secret).
pub async fn comptes(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::UtilisateurGerer)?;
    let comptes = Compte::query().order_by(Compte::id.asc()).get().await?;
    let jetons = JetonService::query()
        .order_by(JetonService::id.asc())
        .get()
        .await?;
    let vue: Vec<Value> = comptes
        .iter()
        .map(|c| {
            json!({
                "identifiant": c.identifiant,
                "nom": c.nom,
                "role": c.role,
                "actif": c.actif,
                "droits": c.codes_droits(),
                "jetons": jetons.iter().filter(|j| j.compte_id == c.id).map(|j| json!({
                    "prefixe": j.prefixe,
                    "libelle": j.libelle,
                    "role_plafond": j.role,
                    "expire_le": j.expire_le.map(|t| t.to_string()),
                    "revoque": j.revoque_le.is_some(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({ "comptes": vue, "roles": roles() }))
}

/// Catalogue : articles (dernière version, prix), publication courante.
pub async fn catalogue(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::BackofficeAcces)?;
    let registre = registre().await?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let publication = match registre.etablissement() {
        Some(etab) => registre
            .depot()
            .publication_courante(&etab, "POSTE")
            .await?
            .map(|(h, enr)| {
                json!({
                    "jeu": h.en_hex().chars().take(16).collect::<String>(),
                    "jet": format!("{} n° {}", enr.en_tete.source_id, enr.en_tete.seq.get()),
                })
            }),
        None => None,
    };
    Ok(json!({
        "articles": en_json(&app::http::handlers::catalogue::articles(&versions))?,
        "publication": publication,
        "nb_versions": versions.len(),
        "ecriture_possible": registre.serveur().is_ok(),
    }))
}

/// Références du catalogue pour la saisie (catégories, classes, listes, articles, établissements).
pub async fn references(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    en_json(&edition::references(
        &versions,
        registre.etablissement().as_deref(),
    ))
}

/// Listes de prix (dernière version de chaque liste) : type, base, priorité, établissements et
/// nombre de séries de prix rattachées.
pub async fn listes_prix(ctx: Contexte) -> Result<Value, ErreurOutil> {
    use tilo_referentiel::edition::derniere_version;
    use tilo_referentiel::modele::{Contenu, Domaine};

    ctx.exiger(Droit::BackofficeAcces)?;
    let registre = registre().await?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let ids: BTreeSet<&str> = versions
        .iter()
        .filter(|v| v.version.domaine() == Domaine::ListePrix)
        .map(|v| v.version.id.as_str())
        .collect();
    let mut listes = Vec::new();
    for id in ids {
        let Some(d) = derniere_version(&versions, Domaine::ListePrix, id) else {
            continue;
        };
        let Contenu::ListePrix(l) = &d.version.contenu else {
            continue;
        };
        let series: BTreeSet<&str> = versions
            .iter()
            .filter(|v| matches!(&v.version.contenu, Contenu::Prix(p) if p.liste == id))
            .map(|v| v.version.id.as_str())
            .collect();
        listes.push(json!({
            "id": id,
            "code": l.code,
            "libelle": l.libelle,
            "type_liste": l.type_liste,
            "base_prix": l.base_prix,
            "priorite": l.priorite,
            "actif": l.actif,
            "etablissements": l.etablissements,
            "devise": "EUR",
            "version": d.version.version,
            "effet": d.version.effet,
            "series_de_prix": series.len(),
        }));
    }
    Ok(json!({ "listes": listes }))
}

/// Fiche d'un article (dernière version, prix, historique).
pub async fn article(ctx: Contexte, p: IdArticle) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    let fiche = catalogue::fiche_article(&versions, &references, &p.id)
        .ok_or_else(|| ErreurOutil::Introuvable(format!("article {} inconnu", p.id)))?;
    en_json(&fiche)
}

/// Promotions.
pub async fn promotions(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let references = edition::references(&versions, registre.etablissement().as_deref());
    en_json(&catalogue::promotions(&versions, &references))
}

/// Propositions de paramètres fiscaux et leur décision.
pub async fn propositions(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let vues = catalogue::propositions(ctx.identite.compte.id).await?;
    let (en_attente, journal) = catalogue::lots(ctx.identite.compte.id).await?;
    let politique = ctx.config.validation_fiscale;
    Ok(json!({
        "politique": politique.code(),
        "lots_en_attente": en_json(&en_attente)?,
        "journal": en_json(&journal)?,
        "propositions": en_json(&vues)?,
        "validation": match politique {
            crate::config::PolitiqueValidation::AgentMandate => "propositions_valider (lot entier, confirmer = true), par mandat",
            crate::config::PolitiqueValidation::Humain => "une décision humaine par lot au back-office (/catalogue/propositions), après second facteur",
        },
    }))
}

/// Aperçu du jeu que publierait la publication (lecture seule).
pub async fn apercu(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    let etab = registre.etablissement().ok_or_else(|| {
        ErreurOutil::Indisponible("chaîne serveur non configurée : aperçu impossible".to_owned())
    })?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let a = registre
        .depot()
        .apercu_catalogue(&etab, "POSTE", maintenant()?)
        .await?;
    Ok(catalogue::apercu(&versions, &a, &etab))
}

/// Exports de contrôle déjà écrits.
pub async fn exports(ctx: Contexte) -> Result<Value, ErreurOutil> {
    ctx.exiger(Droit::ExportControle)?;
    let liste = app::models::ExportControle::query()
        .order_by(app::models::ExportControle::id.desc())
        .limit(50)
        .get()
        .await?;
    en_json(&liste)
}
