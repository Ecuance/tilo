// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Organisation : établissements et postes (REF § 13.2-13.3). Toute écriture passe par
//! `tilo-store-pg` (`creer_etablissement`, `enroler_poste`) en ajout seul, avec le JET de la
//! chaîne serveur (`PARAM_FISCAL_MODIFIE`, `CLE_ENROLEMENT`) d'auteur `MCP:<compte>`
//! (LEG-INALT-02, TECH-JET-01) ; aucun SQL fiscal ici.
//!
//! Validation (REF § 1.5, D-MCP-02) : un établissement ou un poste est une donnée de référence
//! fiscale ; l'agent ne l'inscrit que sous la politique `AGENT_MANDATE` (mention du mandat au
//! JET), sinon refus `POLITIQUE_HUMAIN`.
//!
//! `poste_enroler` prépare aussi le **dossier** du poste (`tilo-enrolement`), hors dépôt
//! (`TILO_MCP_POSTES_REPERTOIRE`) : clés de signature ML-DSA-87 + ECDSA P-384 (chaîne réelle et
//! formation, clés distinctes), certificat client mTLS signé par l'autorité des postes (fournie
//! dans `<répertoire>/autorite/` ; créée à la volée seulement avec la fonctionnalité `pki-dev`),
//! clés publiques du serveur et `tilo-poste.json` : le poste Tauri ou le simulateur démarrent
//! dessus sans autre manipulation. Aucune clé n'est jamais renvoyée à l'agent.

use std::path::PathBuf;

use app::services::politique_fiscale::{self, POLITIQUE_V};
use app::services::registre::maintenant;
use serde_json::{Value, json};
use tilo_enrolement::{
    AutoriteEnrolement, DernierZFichier, DossierPoste, EtablissementFichier, PreparationPoste,
    SourcePrecedenteFichier, cles_chaine_serveur,
};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{Signataire as _, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_store_pg::organisation::{
    EtablissementEnregistre, FicheEtablissement, FichePoste, PerteConstatee, PosteEnregistre,
    ProfilPoste, Remplacement, ValidationOrganisation,
};
use tilo_store_pg::{ChaineServeur, Enrolement};

use crate::config::{PolitiqueValidation, VAR_POLITIQUE};
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::{
    CreationEtablissement, EnrolementPoste, EtablissementFacultatif, RemplacementPoste,
};

fn vide(o: Option<&str>) -> Option<String> {
    o.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn pki(e: tilo_enrolement::ErreurPki) -> ErreurOutil {
    ErreurOutil::Technique(format!("dossier de poste : {e}"))
}

/// Durée de validité, en jours, des certificats de poste émis (défaut : 13 mois, MS § 5.1).
const VAR_VALIDITE: &str = "TILO_CERTIFICAT_JOURS";

/// Autorité des postes (`<racine>/autorite/`) : fournie par l'exploitant en production (jamais
/// créée) ; créée à la volée seulement avec la fonctionnalité de démonstration `pki-dev`, que
/// n'active aucun binaire livré.
fn autorite_postes(racine: &std::path::Path) -> Result<AutoriteEnrolement, ErreurOutil> {
    #[cfg(feature = "pki-dev")]
    let autorite = AutoriteEnrolement::charger_ou_creer(racine);
    #[cfg(not(feature = "pki-dev"))]
    let autorite = AutoriteEnrolement::charger(racine);
    let autorite = autorite.and_then(|a| match std::env::var(VAR_VALIDITE) {
        Err(_) => Ok(a),
        // Une valeur illisible est refusée comme une durée hors bornes.
        Ok(v) => a.avec_validite(v.parse().unwrap_or(0)),
    });
    autorite.map_err(|e| match e {
        tilo_enrolement::ErreurPki::Dossier(d) => ErreurOutil::Indisponible(d),
        autre => pki(autre),
    })
}

/// SIRET imprimé sur les tickets : celui de l'établissement, exigé en production ; SIRET fictif
/// (clé de Luhn) seulement avec la fonctionnalité de démonstration `pki-dev`.
fn siret_etablissement(siret: Option<String>, siren: &Siren) -> Result<String, ErreurOutil> {
    match siret {
        Some(s) => Ok(s),
        #[cfg(feature = "pki-dev")]
        None => Ok(tilo_enrolement::dev::siret_fictif(siren.as_str())),
        #[cfg(not(feature = "pki-dev"))]
        None => Err(ErreurOutil::Saisie(format!(
            "SIRET de l'établissement requis pour enrôler un poste (SIREN {}) : le renseigner \
             sur l'établissement",
            siren.as_str()
        ))),
    }
}

/// Politique exigée pour inscrire une donnée d'organisation (D-MCP-02).
fn exiger_mandat(ctx: &Contexte) -> Result<(), ErreurOutil> {
    if ctx.config.validation_fiscale == PolitiqueValidation::AgentMandate {
        Ok(())
    } else {
        Err(ErreurOutil::PolitiqueHumain(format!(
            "établissements et postes sont des données de référence fiscales (double validation, \
             REF § 1.5) : l'agent ne les inscrit que par mandat ({VAR_POLITIQUE}=AGENT_MANDATE, \
             D-MCP-02)"
        )))
    }
}

fn vue_etablissement(e: &EtablissementEnregistre) -> Value {
    json!({
        "code": e.fiche.code,
        "enseigne": e.fiche.enseigne,
        "adresse": e.fiche.adresse,
        "siret": e.fiche.siret,
        "territoire": e.fiche.territoire_tva,
        "regime_defaut": e.fiche.regime_conso_defaut,
        "fuseau": e.fiche.fuseau,
        "version": e.version,
        "valide_depuis": e.valide_depuis,
        "effet_au": e.effet_au,
        "jet": { "source": e.jet.0, "seq": e.jet.1 },
    })
}

fn vue_poste(p: &PosteEnregistre, racine: Option<&PathBuf>) -> Value {
    json!({
        "source": p.source,
        "etablissement": p.etablissement,
        "code": p.code,
        "libelle": p.libelle,
        "role": p.profil,
        "source_formation": p.source_formation,
        "version": p.version,
        "enrole_le": p.valide_depuis,
        "jet": { "source": p.jet.0, "seq": p.jet.1, "enrolement_seq": p.jet_enrolement_seq },
        "remplace_par": p.remplace_par,
        "dossier": racine.map(|r| DossierPoste::nouveau(r, &p.source).repertoire.display().to_string()),
    })
}

/// Clés ML-DSA-87 + ECDSA P-384 de la chaîne serveur `source`, fournies par l'exploitant dans
/// `<racine>/serveurs/<source>/` : fichiers de `tilo-backoffice cles:generer`, ou dossier
/// `cles-developpement/` d'une installation antérieure. Jamais créées ici : seule la
/// fonctionnalité de démonstration `pki-dev`, qu'aucun binaire livré n'active, le fait.
fn cles_fournies(
    racine: &std::path::Path,
    source: &str,
) -> Result<(SignataireMlDsa87, SignataireEcdsaP384), ErreurOutil> {
    let dossier = racine.join(tilo_enrolement::DOSSIER_SERVEURS).join(source);
    let (pq, cl) = (dossier.join("mldsa87.pk8"), dossier.join("ecdsa-p384.pk8"));
    if pq.exists() || cl.exists() {
        let lire = |chemin: &std::path::Path| {
            tilo_tls::fichiers::lire_secret(chemin).map_err(|e| {
                ErreurOutil::Indisponible(format!("lecture de {} : {e}", chemin.display()))
            })
        };
        return Ok((
            SignataireMlDsa87::depuis_pkcs8(&lire(&pq)?)
                .map_err(|e| ErreurOutil::Technique(e.to_string()))?,
            SignataireEcdsaP384::depuis_pkcs8(&lire(&cl)?)
                .map_err(|e| ErreurOutil::Technique(e.to_string()))?,
        ));
    }
    #[cfg(not(feature = "pki-dev"))]
    if !tilo_enrolement::cles_chaine_serveur_presentes(racine, source) {
        return Err(ErreurOutil::Indisponible(format!(
            "clés de la chaîne {source} absentes : l'exploitant les génère par « tilo-backoffice \
             cles:generer {} » avant toute écriture pour cet établissement",
            dossier.display()
        )));
    }
    cles_chaine_serveur(racine, source).map_err(pki)
}

/// Chaîne serveur propre à l'établissement `code` (`SRV-<code>`, ses postes n'acceptent que ses
/// publications, schema-catalogue-prix § 6.4), enrôlée au registre (idempotent) avec les clés
/// fournies ([`cles_fournies`]). `None` pour l'établissement de la chaîne principale
/// (`TILO_SERVEUR_SOURCE`).
pub async fn chaine_etablissement(
    ctx: &Contexte,
    registre: &app::services::registre::Registre,
    code: &str,
) -> Result<Option<ChaineServeur>, ErreurOutil> {
    let Some(chaine) = preparer_chaine(ctx, registre, code)? else {
        return Ok(None);
    };
    registre.depot().enroler_serveur(&chaine).await?;
    Ok(Some(chaine))
}

/// Comme [`chaine_etablissement`], sans rien écrire au registre.
fn preparer_chaine(
    ctx: &Contexte,
    registre: &app::services::registre::Registre,
    code: &str,
) -> Result<Option<ChaineServeur>, ErreurOutil> {
    if registre.etablissement().as_deref() == Some(code) {
        return Ok(None);
    }
    let principale = registre.serveur()?;
    let source = SourceId::nouveau(&format!("SRV-{code}"))
        .map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    let racine = ctx.config.postes_repertoire.clone().ok_or_else(|| {
        ErreurOutil::Indisponible(
            "répertoire des clés non configuré (TILO_MCP_POSTES_REPERTOIRE)".to_owned(),
        )
    })?;
    let siren =
        ctx.config.siren.clone().ok_or_else(|| {
            ErreurOutil::Indisponible("SIREN non configuré (TILO_SIREN)".to_owned())
        })?;
    let siren = Siren::nouveau(&siren).map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    let (pq, cl) = cles_fournies(&racine, source.as_str())?;
    let chaine = ChaineServeur::nouvelle(
        source,
        &format!("Serveur {code}"),
        siren,
        pq,
        cl,
        principale.version().clone(),
    )?;
    Ok(Some(chaine))
}

/// Crée un établissement (version 1, JET `PARAM_FISCAL_MODIFIE` par mandat).
pub async fn etablissement_creer(
    ctx: Contexte,
    p: CreationEtablissement,
) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    exiger_mandat(&ctx)?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    // Un établissement sans clés de chaîne ne pourrait rien publier : vérifié avant d'écrire.
    preparer_chaine(&ctx, &registre, &p.code.trim().to_ascii_uppercase())?;
    registre.depot().enroler_serveur(serveur).await?;
    let auteur = ctx.auteur_action()?;
    politique_fiscale::tracer_si_changee(
        &registre,
        PolitiqueValidation::AgentMandate,
        &auteur,
        ctx.operateur(),
    )
    .await?;
    let fiche = FicheEtablissement {
        code: p.code.trim().to_ascii_uppercase(),
        enseigne: p.enseigne,
        adresse: p.adresse,
        siret: vide(p.siret.as_deref()),
        territoire_tva: vide(p.territoire.as_deref()).unwrap_or_else(|| "METROPOLE".to_owned()),
        regime_conso_defaut: vide(p.regime_defaut.as_deref())
            .unwrap_or_else(|| "SUR_PLACE".to_owned()),
        fuseau: vide(p.fuseau.as_deref()).unwrap_or_else(|| "Europe/Paris".to_owned()),
    };
    let mandataire = ctx.auteur();
    let e = registre
        .depot()
        .creer_etablissement(
            serveur,
            &fiche,
            &auteur,
            ValidationOrganisation::Mandat {
                mandataire: &mandataire,
                politique_v: POLITIQUE_V,
            },
            maintenant()?,
        )
        .await?;
    tracing::info!(auteur = %mandataire, etablissement = %e.fiche.code, "MCP : établissement créé");
    let chaine = chaine_etablissement(&ctx, &registre, &e.fiche.code).await?;
    Ok(json!({
        "etablissement": vue_etablissement(&e),
        "chaine_serveur": chaine.as_ref().map_or_else(|| serveur.source_id().as_str().to_owned(), |c| c.source_id().as_str().to_owned()),
        "validation": tilo_store_pg::catalogue::MENTION_MANDAT,
        "suite": "poste_enroler pour chaque caisse ; liste_prix_creer (type ETABLISSEMENT) si des prix propres à l'établissement sont utiles ; catalogue_publier publie un jeu par établissement",
    }))
}

/// Établissements (tous, ou un seul) avec leurs postes.
pub async fn etablissement_consulter(
    ctx: Contexte,
    p: EtablissementFacultatif,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(app::models::Droit::BackofficeAcces)?;
    let registre = registre().await?;
    let depot = registre.depot();
    let code = vide(p.etablissement.as_deref()).map(|c| c.to_ascii_uppercase());
    let etablissements: Vec<EtablissementEnregistre> = depot
        .etablissements()
        .await?
        .into_iter()
        .filter(|e| code.as_ref().is_none_or(|c| *c == e.fiche.code))
        .collect();
    if let Some(c) = &code
        && etablissements.is_empty()
    {
        return Err(ErreurOutil::Introuvable(format!(
            "établissement {c} inconnu"
        )));
    }
    let racine = ctx.config.postes_repertoire.as_ref();
    let mut vues = Vec::new();
    for e in &etablissements {
        let postes = depot.postes(Some(&e.fiche.code)).await?;
        let publication = depot.publication_courante(&e.fiche.code, "POSTE").await?;
        let mut v = vue_etablissement(e);
        if let Some(o) = v.as_object_mut() {
            o.insert(
                "postes".to_owned(),
                Value::Array(postes.iter().map(|p| vue_poste(p, racine)).collect()),
            );
            o.insert(
                "catalogue_publie".to_owned(),
                publication.map_or(
                    Value::Null,
                    |(h, enr)| json!({ "jeu": h.en_hex(), "jet_seq": enr.en_tete.seq.get() }),
                ),
            );
        }
        vues.push(v);
    }
    Ok(json!({
        "etablissement_serveur": registre.etablissement(),
        "etablissements": vues,
    }))
}

/// Postes enrôlés (tous, ou ceux d'un établissement).
pub async fn postes_lister(
    ctx: Contexte,
    p: EtablissementFacultatif,
) -> Result<Value, ErreurOutil> {
    ctx.exiger(app::models::Droit::BackofficeAcces)?;
    let registre = registre().await?;
    let code = vide(p.etablissement.as_deref()).map(|c| c.to_ascii_uppercase());
    let postes = registre.depot().postes(code.as_deref()).await?;
    let etats = if ctx.identite.a_droit(app::models::Droit::LectureFiscale) {
        registre.depot().etats_sources().await?
    } else {
        Vec::new()
    };
    let racine = ctx.config.postes_repertoire.as_ref();
    let vues: Vec<Value> = postes
        .iter()
        .map(|p| {
            let mut v = vue_poste(p, racine);
            if let (Some(o), Some(e)) = (
                v.as_object_mut(),
                etats.iter().find(|e| e.source_id == p.source),
            ) {
                o.insert(
                    "synchronisation".to_owned(),
                    json!({ "bloquee": e.bloquee, "quarantaines": e.quarantaines }),
                );
            }
            v
        })
        .collect();
    Ok(json!({ "postes": vues, "nombre": vues.len() }))
}

/// Enrôle un poste : son dossier (clés, certificat mTLS, configuration) puis
/// source, fiche et JET en une transaction (`enroler_poste`).
pub async fn poste_enroler(ctx: Contexte, p: EnrolementPoste) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    exiger_mandat(&ctx)?;
    let profil = ProfilPoste::depuis_code(&p.role).ok_or_else(|| {
        ErreurOutil::Saisie(format!(
            "rôle {} inconnu : SALLE, COMPTOIR ou BAR",
            p.role.trim()
        ))
    })?;
    let fiche = FichePoste {
        etablissement: p.etablissement.trim().to_ascii_uppercase(),
        code: p.code,
        libelle: p.libelle,
        profil,
    }
    .valider()?;
    inscrire_poste(ctx, fiche, None).await
}

/// Source à remplacer, telle que le serveur la connaît, et déclaration du responsable.
struct Predecesseur {
    source: SourceId,
    seq: u64,
    hash: Empreinte512,
    remplacement: Remplacement,
}

/// Enrôle la source **successeur** d'une caisse dont la source est figée ou perdue (ADR 0002,
/// D-INA-10, TECH-NUM-01) : même dossier que `poste_enroler`, à déposer dans le répertoire de
/// données du poste, et JET `SOURCE_REMPLACEE` puis, si une perte est constatée,
/// `PERTE_DONNEES` (MS § 5.5, § 7.5) dans la transaction de l'enrôlement.
pub async fn poste_remplacer(ctx: Contexte, p: RemplacementPoste) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    exiger_mandat(&ctx)?;
    exiger_confirmation(p.confirmer, "remplacement d'une caisse")?;
    let source = SourceId::nouveau(p.source.trim().to_ascii_uppercase().as_str())
        .map_err(|e| ErreurOutil::Saisie(e.to_string()))?;
    let registre = registre().await?;
    let depot = registre.depot();
    let postes = depot.postes(None).await?;
    let ancien = postes
        .iter()
        .find(|x| x.source == source.as_str())
        .ok_or_else(|| ErreurOutil::Introuvable(format!("caisse {source} inconnue")))?;
    if let Some(s) = &ancien.remplace_par {
        return Err(ErreurOutil::Saisie(format!(
            "{source} est déjà remplacée par {s}"
        )));
    }
    let tete = depot
        .tete(&source)
        .await?
        .ok_or_else(|| ErreurOutil::Introuvable(format!("source {source} non enrôlée")))?;
    let seq = tete.dernier_seq;
    // Ce que la caisse détient encore est d'abord transmis, même si une perte est déclarée : elle
    // porte alors sur les enregistrements émis après cette tête, en général en nombre inconnu.
    if let Some(n) = p.dernier_seq_poste.filter(|n| *n > seq) {
        return Err(a_transmettre(&source, seq, n));
    }
    let perte = match (p.aucune_perte.unwrap_or(false), p.perte) {
        (true, None) if p.dernier_seq_poste.is_some() => None,
        (true, None) => {
            return Err(ErreurOutil::Saisie(
                "aucune_perte : indiquer dernier_seq_poste, le numéro affiché par la caisse"
                    .to_owned(),
            ));
        }
        (false, Some(d)) => Some(PerteConstatee {
            jusqu_a_seq: d.jusqu_a_seq,
            estimations: d.estimations,
        }),
        _ => {
            return Err(ErreurOutil::Saisie(
                "déclaration du responsable exigée : soit aucune_perte=true, soit perte".to_owned(),
            ));
        }
    };
    let profil = ProfilPoste::depuis_code(&ancien.profil)
        .ok_or_else(|| ErreurOutil::Technique(format!("rôle {} inconnu", ancien.profil)))?;
    let fiche = FichePoste {
        etablissement: ancien.etablissement.clone(),
        code: depot
            .code_successeur(&ancien.etablissement, &ancien.code)
            .await?,
        libelle: vide(p.libelle.as_deref()).unwrap_or_else(|| ancien.libelle.clone()),
        profil,
    }
    .valider_successeur(&source)?;
    let predecesseur = Predecesseur {
        source,
        seq,
        hash: tete.dernier_hash,
        remplacement: Remplacement {
            motif: p.motif,
            responsable: p.responsable,
            perte,
        },
    };
    inscrire_poste(ctx, fiche, Some(predecesseur)).await
}

fn a_transmettre(source: &SourceId, recu: u64, poste: u64) -> ErreurOutil {
    ErreurOutil::Saisie(format!(
        "{source} : la caisse détient l'enregistrement n° {poste}, le serveur s'arrête au n° \
         {recu} ; les faire d'abord transmettre depuis la caisse (« Transmettre au serveur »), \
         le serveur n'en acceptera plus après le remplacement. Si la caisse ne peut plus rien \
         transmettre, la tenir pour perdue : perte déclarée, sans dernier_seq_poste"
    ))
}

/// Inscrit une caisse, ou la source successeur d'une caisse : dossier, puis source, fiche et JET
/// en une transaction.
async fn inscrire_poste(
    ctx: Contexte,
    fiche: FichePoste,
    predecesseur: Option<Predecesseur>,
) -> Result<Value, ErreurOutil> {
    let profil = fiche.profil;
    let source = fiche.source()?;
    let formation = fiche.source_formation()?;
    let registre = registre().await?;
    let serveur = registre.serveur()?;
    let depot = registre.depot();
    depot.enroler_serveur(serveur).await?;
    let etablissement = depot
        .etablissement(&fiche.etablissement)
        .await?
        .ok_or_else(|| {
            ErreurOutil::Introuvable(format!(
                "établissement {} inconnu : etablissement_creer d'abord",
                fiche.etablissement
            ))
        })?;
    if depot.tete(&source).await?.is_some() {
        return Err(ErreurOutil::Saisie(format!(
            "poste {source} déjà enrôlé (identifiant jamais réattribué) : voir postes_lister"
        )));
    }
    let racine = ctx.config.postes_repertoire.clone().ok_or_else(|| {
        ErreurOutil::Indisponible(
            "répertoire des dossiers de poste non configuré (TILO_MCP_POSTES_REPERTOIRE)"
                .to_owned(),
        )
    })?;
    let siren =
        ctx.config.siren.clone().ok_or_else(|| {
            ErreurOutil::Indisponible("SIREN non configuré (TILO_SIREN)".to_owned())
        })?;
    let siren = Siren::nouveau(&siren).map_err(|e| ErreurOutil::Saisie(e.to_string()))?;

    // 1. Dossier de démonstration (hors dépôt) : jamais d'écrasement d'une clé existante.
    let dossier = DossierPoste::nouveau(&racine, source.as_str());
    let autorite = autorite_postes(&racine)?;
    let propre = chaine_etablissement(&ctx, &registre, &fiche.etablissement).await?;
    let chaine_etab = propre.as_ref().unwrap_or(serveur);
    let (spki_pq, spki_cl) = chaine_etab.spki_publics();
    let aujourd_hui = maintenant()?.en_rfc3339();
    let source_precedente = match &predecesseur {
        Some(a) => Some(SourcePrecedenteFichier {
            source_id: a.source.as_str().to_owned(),
            seq: a.seq,
            hash: a.hash.en_hex(),
            motif: a.remplacement.motif.clone(),
            responsable: a.remplacement.responsable.clone(),
            dernier_z: depot.dernier_z(&a.source).await?.map(|z| DernierZFichier {
                numero: z.cloture.numero_niveau,
                date: z.cloture.date_fin.en_texte(),
                hash: z.reference.hash.en_hex(),
                perpetuel_ttc: z.cloture.perpetuel.ttc,
                perpetuel_abs_ttc: z.cloture.perpetuel.abs_ttc,
                nb_tickets: z.cloture.perpetuel.nb_tickets,
            }),
        }),
        None => None,
    };
    let (pq, cl) = dossier
        .preparer(
            &autorite,
            &PreparationPoste {
                etab_id: fiche.etablissement.clone(),
                poste: fiche.code.clone(),
                libelle: fiche.libelle.clone(),
                etablissement: EtablissementFichier {
                    siren: siren.as_str().to_owned(),
                    siret: siret_etablissement(etablissement.fiche.siret.clone(), &siren)?,
                    nom: etablissement.fiche.enseigne.clone(),
                    adresse: etablissement.fiche.adresse.clone(),
                },
                fuseau: etablissement.fiche.fuseau.clone(),
                territoire: etablissement.fiche.territoire_tva.clone(),
                regime_defaut: profil.regime_defaut().to_owned(),
                mise_en_service: aujourd_hui.get(..10).unwrap_or_default().to_owned(),
                url_serveur: ctx.config.serveur_url.clone(),
                serveur_id: chaine_etab.source_id().as_str().to_owned(),
                spki_serveur_pq: spki_pq,
                spki_serveur_cl: spki_cl,
                source_precedente,
            },
        )
        .map_err(|e| match e {
            tilo_enrolement::ErreurPki::Dossier(d) => ErreurOutil::Saisie(d),
            autre => pki(autre),
        })?;

    // 2. Source, fiche et JET (une transaction) ; clés publiques seulement.
    let auteur = ctx.auteur_action()?;
    politique_fiscale::tracer_si_changee(
        &registre,
        PolitiqueValidation::AgentMandate,
        &auteur,
        ctx.operateur(),
    )
    .await?;
    let mandataire = ctx.auteur();
    let demande = Enrolement {
        siren,
        source_id: source.clone(),
        libelle: fiche.libelle.clone(),
        spki_pq: pq.spki_der().to_vec(),
        spki_cl: cl.spki_der().to_vec(),
        source_precedente: predecesseur.as_ref().map(|a| (a.source.clone(), a.hash)),
    };
    let validation = ValidationOrganisation::Mandat {
        mandataire: &mandataire,
        politique_v: POLITIQUE_V,
    };
    let instant = maintenant()?;
    let poste = match &predecesseur {
        None => {
            depot
                .enroler_poste(serveur, &fiche, &demande, &auteur, validation, instant)
                .await?
        }
        Some(a) => {
            let r = depot
                .remplacer_poste(
                    serveur,
                    &fiche,
                    &demande,
                    &a.remplacement,
                    &auteur,
                    validation,
                    instant,
                )
                .await;
            // Rien n'est inscrit : le dossier préparé ne sert plus (un lot reçu entre-temps change
            // la tête). Mis de côté, jamais effacé, pour que l'outil puisse être relancé.
            if r.is_err() {
                let ecart = dossier
                    .repertoire
                    .with_extension(format!("abandonne-{}", instant.ms_unix()));
                if let Err(e) = std::fs::rename(&dossier.repertoire, &ecart) {
                    tracing::error!(erreur = %e, "dossier de caisse abandonné non déplacé");
                }
            }
            r?
        }
    };
    tracing::info!(auteur = %mandataire, source = %source, "MCP : poste enrôlé");
    let suite = match &predecesseur {
        None => {
            "catalogue_publier (jeu de l'établissement), puis démarrage du poste ou du simulateur sur ce dossier".to_owned()
        }
        Some(a) => format!(
            "copier le dossier {source} tel quel dans le répertoire de données de la caisse {}, puis « Ouvrir la nouvelle numérotation » sur la caisse ; caisse neuve : l'ouvrir directement sur ce dossier",
            a.source
        ),
    };
    Ok(json!({
        "poste": vue_poste(&poste, Some(&racine)),
        "source_precedente": predecesseur.as_ref().map(|a| json!({
            "source": a.source.as_str(),
            "dernier_seq": a.seq,
            "perte_declaree": a.remplacement.perte.is_some(),
        })),
        "source_formation": formation.as_str(),
        "cles": {
            "ml_dsa_87": pq.key_id().court(),
            "ecdsa_p384": cl.key_id().court(),
            "nature": "clés logicielles de démonstration (aucune valeur probante), jamais renvoyées",
        },
        "mtls": {
            "autorite": autorite.chemin_certificat().display().to_string(),
            "certificat": dossier.certificat().display().to_string(),
            "cn": source.as_str(),
        },
        "configuration": dossier.config().display().to_string(),
        "validation": tilo_store_pg::catalogue::MENTION_MANDAT,
        "suite": suite,
    }))
}
