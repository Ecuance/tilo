//! Outils de gestion : toute écriture fiscale passe par les services communs du back-office
//! (`importer_catalogue`, `publier_catalogue`, `exporter_et_attester`, `tilo-archivage`), en
//! ajout seul et avec le JET. L'auteur inscrit (`PARAM_MODIFIE`, `REFERENTIEL_PUBLIE`,
//! enregistrement `EXPORT` et son miroir) est structuré : compte de service, rôle, origine
//! `MCP:<identifiant>`, second facteur non vérifié (LEG-INALT-01, LEG-INALT-02, TECH-JET-01).
//!
//! Garde-fous (D-MCP-01) : aucun outil de suppression, de modification d'une vente validée, de
//! contournement du chaînage ni de SQL libre ; les paramètres fiscaux (classes, taux) ne sont que
//! **proposés** (validation humaine au back-office, REF § 1.5) ; publication et archivage exigent
//! `confirmer = true` et, pour la publication, l'autorisation explicite de l'exploitant ; la
//! gestion des comptes (hors désactivation) est désactivée par défaut.

use app::models::{Compte, Droit, Role};
use app::services::catalogue;
use app::services::edition::{self, DonneesArticle, DonneesPrix, DonneesPromotion, DonneesTaux};
use app::services::exports::{self, Exports};
use app::services::mots_de_passe;
use app::services::registre::maintenant;
use laravel::hash::PasswordHash;
use laravel::model::{create, update};
use serde_json::{Value, json};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::jet::CodeJet;
use tilo_referentiel::VersionScellee;
use tilo_referentiel::modele::ValeurPromotion;
use tilo_store_pg::catalogue::BilanImport;

use crate::archivage::DemandeArchive;
use crate::contexte::{Contexte, exiger_confirmation, registre};
use crate::erreurs::ErreurOutil;
use crate::parametres::{
    Article, ChangementPrix, ChangementRole, Confirmation, CreationArticle, CreationCompte,
    EtatCompte, ModificationArticle, ProductionArchive, Promotion, PropositionClasse,
    PropositionTaux,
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
        effet: a.effet.clone(),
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
    let bilan = catalogue::ecrire(&registre, versions, &ctx.auteur_action()?, &[])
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

/// Crée un article (version 1) et son prix initial facultatif.
pub async fn article_creer(ctx: Contexte, p: CreationArticle) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let article =
        edition::version_article(&versions, None, &donnees_article(&p.article), maintenant_ms)?;
    let id = article.version.id.clone();
    let mut nouvelles = vec![article];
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
        nouvelles.push(edition::version_prix(&avec, &id, &donnees, maintenant_ms)?);
    }
    let b = ecrire(&ctx, &nouvelles).await?;
    Ok(bilan(&b, "article", &id))
}

/// Nouvelle version d'un article.
pub async fn article_modifier(ctx: Contexte, p: ModificationArticle) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let v = edition::version_article(
        &versions,
        Some(&p.id),
        &donnees_article(&p.article),
        maintenant()?.ms_unix(),
    )?;
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "article", &p.id))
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
    let b = ecrire(&ctx, &[v]).await?;
    Ok(bilan(&b, "prix", &p.article))
}

/// Crée une promotion (prix de référence 30 jours calculé et figé en Rust, LEG-CAT-11).
pub async fn promotion_creer(ctx: Contexte, p: Promotion) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger(Droit::PrixGerer)?;
    let registre = registre().await?;
    registre.serveur()?;
    let versions = registre.depot().versions_catalogue_completes().await?;
    let maintenant_ms = maintenant()?.ms_unix();
    let valeur = match p.type_valeur.as_str() {
        "PRIX_FIXE" => ValeurPromotion::PrixFixe(edition::centimes(&p.valeur)?),
        "REMISE_POURCENT" => ValeurPromotion::RemisePourcent(edition::points_de_base(&p.valeur)?),
        "REMISE_MONTANT" => ValeurPromotion::RemiseMontant(edition::centimes(&p.valeur)?),
        autre => {
            return Err(ErreurOutil::Saisie(format!(
                "type de valeur {autre} inconnu"
            )));
        }
    };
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

async fn proposer(
    ctx: &Contexte,
    nature: &str,
    v: VersionScellee,
    tout: &[VersionScellee],
) -> Result<Value, ErreurOutil> {
    let id = catalogue::proposer(
        ctx.identite.compte.id,
        &ctx.auteur(),
        nature,
        std::slice::from_ref(&v),
        tout,
    )
    .await?
    .map_err(ErreurOutil::Saisie)?;
    tracing::info!(auteur = %ctx.auteur(), proposition = id, nature, "MCP : proposition fiscale");
    Ok(json!({
        "proposition": id,
        "nature": nature,
        "resume": edition::libelle(tout, &v.version),
        "statut": "EN_ATTENTE",
        "validation": "par un autre gestionnaire, au back-office, après second facteur (double validation REF § 1.5) ; rien n'est inscrit au registre avant",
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
    proposer(&ctx, "CLASSE_FISCALE", v, &versions).await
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
    proposer(&ctx, "TAUX_TVA", v, &versions).await
}

/// Publie le jeu courant (JET `REFERENTIEL_PUBLIE` doublement signé) : autorisation de
/// l'exploitant et confirmation exigées.
pub async fn catalogue_publier(ctx: Contexte, p: Confirmation) -> Result<Value, ErreurOutil> {
    ctx.exiger_gestionnaire()?;
    ctx.exiger_autorisation(ctx.config.publication, "TILO_MCP_PUBLICATION")?;
    exiger_confirmation(p.confirmer, "publication du catalogue")?;
    let registre = registre().await?;
    registre.serveur()?;
    let publication = catalogue::publier(&registre, &ctx.auteur_action()?)
        .await?
        .map_err(ErreurOutil::Saisie)?;
    tracing::info!(
        auteur = %ctx.auteur(),
        jeu = %publication.jeu_hash.en_hex(),
        nouvelle = publication.nouvelle,
        "MCP : publication du catalogue"
    );
    Ok(json!({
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
    let action = if actif {
        "DEVERROUILLAGE"
    } else {
        "VERROUILLAGE"
    };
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
