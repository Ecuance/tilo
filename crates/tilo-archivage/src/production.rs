//! Procédure d'archivage d'un exercice (AR § 11.2) et dépôt WORM (AR § 10), chaque étape tracée
//! dans la chaîne `SRV-A` (JET `ARCHIVE_DEMANDEE`, `ARCHIVE`, `ARCHIVE_DEPOSEE`,
//! `ARCHIVE_VERIFIEE`, `ARCHIVE_ECHEC` ; TECH-JET-01).
//!
//! L'archive est vérifiée par `tilo-verify` (même code que le contrôleur) **avant** son
//! inscription : une archive non conforme n'est jamais inscrite ni déposée. Aucun fichier existant
//! n'est écrasé (création exclusive), aucun objet du seau n'est remplacé (`If-None-Match: *`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use tilo_fiscal::archive::{
    ArchiveCanonV1, CouvertureArchive, DemandeArchive, EtablissementArchive, FichierArchive,
    JustificationConformite, ManifesteArchiveV1, SignatureSceau, TotauxSource, racine_archive,
};
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::CodeJet;
use tilo_fiscal::numerotation::{NatureSource, NumDoc};
use tilo_fiscal::sceau::{Sceau, SignatureManifeste, ligne_sha512sum};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_store_pg::archivage::{
    politique_serveur, signataires_serveur, siren_serveur, source_serveur,
};
use tilo_store_pg::{ChaineServeur, DepotPg};
use tilo_verify::archive::{Compagnons, OptionsArchive, chemins, nombre_lignes, verifier_archive};
use tilo_verify::rapport::Rapport;
use tilo_verify::zip::lire_zip;

use crate::contenu::{Description, fichiers};
use crate::retention::{date_object_lock, fin_retention};
use crate::s3::ClientS3;
use crate::tsa::Horodateur;
use crate::zipw::ecrire_zip;
use crate::{ErreurArchivage, io};

/// Nature d'une archive d'exercice.
pub const NATURE_EXERCICE: &str = "A";

/// Paramètres d'une archive d'exercice.
#[derive(Debug, Clone)]
pub struct ParametresArchive {
    /// Exercice (début, fin), terminé.
    pub exercice: (DateMetier, DateMetier),
    /// Raison sociale de l'assujetti.
    pub raison_sociale: String,
    /// Établissements (triés par SIRET).
    pub etablissements: Vec<EtablissementArchive>,
    /// Opérateur à l'origine de la demande.
    pub operateur: Option<String>,
    /// Déclencheur (`MANUEL`, `PLANIFIE`).
    pub declencheur: String,
    /// Marge ajoutée aux 10 ans de conservation ([`crate::retention`]).
    pub marge_retention_annees: u16,
    /// Justificatif de conformité (certificat ou attestation).
    pub justification: Option<JustificationConformite>,
    /// Codes des destinations prévues (ex. `S3_COMPLIANCE`, `LOCAL` ; majuscules, chiffres et
    /// `_`), inscrits dans l'enregistrement `ARCHIVE`.
    pub destinations: Vec<String>,
    /// SHA-512 des certificats de TSA reconnus (contrôle du jeton avant inscription).
    pub tsa_certificats: BTreeSet<Empreinte512>,
    /// Répertoire de sortie (créé au besoin ; aucun fichier n'y est écrasé).
    pub sortie: PathBuf,
    /// Binaires de `tilo-verify` à embarquer sous `outils/` (`tilo-verify-<version>-<cible>`,
    /// contenu), avec leurs empreintes dans `outils/SHA512SUMS` (AR § 14.6) ; vide : sources
    /// seulement.
    pub binaires: Vec<(String, Vec<u8>)>,
}

/// Archive produite et inscrite.
#[derive(Debug, Clone)]
pub struct ArchiveProduite {
    /// Nom du ZIP.
    pub nom: String,
    /// Chemin du ZIP (compagnons `.sha512`, `.sig`, `.tsr` à côté).
    pub chemin: PathBuf,
    /// SHA-512 du ZIP.
    pub zip_sha512: Empreinte512,
    /// SHA-512 du manifeste.
    pub manifeste_sha512: Empreinte512,
    /// Taille du ZIP.
    pub taille: u64,
    /// Fin de rétention.
    pub retain_until: DateMetier,
    /// Enregistrement `ARCHIVE` de `SRV-A`.
    pub enregistrement: EnregistrementScelle,
    /// Rapport de `tilo-verify` avant inscription.
    pub rapport: Rapport,
}

/// Libellé d'exercice du nom : `AAAA` (année civile) ou `AAAAMM-AAAAMM`.
#[must_use]
pub fn libelle_exercice((debut, fin): (DateMetier, DateMetier)) -> String {
    if debut.annee() == fin.annee()
        && (debut.mois(), debut.jour()) == (1, 1)
        && (fin.mois(), fin.jour()) == (12, 31)
    {
        format!("{:04}", debut.annee())
    } else {
        format!(
            "{:04}{:02}-{:04}{:02}",
            debut.annee(),
            debut.mois(),
            fin.annee(),
            fin.mois()
        )
    }
}

/// Nom normatif : `[ecole-]archive-<siren>-<exercice>-A-<rang sur 6 chiffres>.zip` (AR § 6.1).
#[must_use]
pub fn nom_archive(
    mode: Mode,
    siren: &str,
    exercice: (DateMetier, DateMetier),
    rang: NumDoc,
) -> String {
    format!(
        "{}archive-{siren}-{}-{NATURE_EXERCICE}-{:06}.zip",
        if mode == Mode::Formation {
            "ecole-"
        } else {
            ""
        },
        libelle_exercice(exercice),
        rang.get()
    )
}

fn date_de(h: Horodatage) -> Result<DateMetier, ErreurArchivage> {
    let t = h.en_rfc3339();
    t.get(..10)
        .and_then(|d| DateMetier::depuis_texte(d).ok())
        .ok_or_else(|| ErreurArchivage::Configuration("horodatage illisible".to_owned()))
}

fn ch(t: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(t)
}

fn motif(e: &ErreurArchivage) -> String {
    e.to_string().chars().take(1000).collect()
}

fn hex(octets: &[u8]) -> String {
    octets.iter().map(|b| format!("{b:02x}")).collect()
}

fn ecrire_nouveau(chemin: &Path, octets: &[u8]) -> Result<(), ErreurArchivage> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)
        .map_err(|e| io(chemin, e))?;
    f.write_all(octets).map_err(|e| io(chemin, e))?;
    f.sync_all().map_err(|e| io(chemin, e))
}

fn exiger_conforme(rapport: &Rapport, quoi: &str) -> Result<(), ErreurArchivage> {
    // 0 : conforme ; 3 : conforme avec avertissements (ancre externe absente côté producteur…).
    if matches!(rapport.code_sortie, 0 | 3) {
        Ok(())
    } else {
        Err(ErreurArchivage::Verification(format!(
            "{quoi} : code {} de tilo-verify\n{}",
            rapport.code_sortie,
            rapport.en_texte()
        )))
    }
}

/// Produit, vérifie, écrit et inscrit l'archive de l'exercice `p.exercice` (AR § 11.2).
/// `serveur` est la chaîne `SRV-A` ; `maintenant` doit être postérieur à la fin de l'exercice.
/// Une erreur après `ARCHIVE_DEMANDEE` est inscrite par `ARCHIVE_ECHEC`.
pub async fn produire_archive<H: Horodateur>(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    horodateur: &H,
    p: &ParametresArchive,
    maintenant: Horodatage,
) -> Result<ArchiveProduite, ErreurArchivage> {
    let srv_a = source_serveur(serveur);
    if srv_a.nature() != NatureSource::ServeurAssujetti {
        return Err(ErreurArchivage::Configuration(
            "l'archivage s'exécute sur la chaîne SRV-A".to_owned(),
        ));
    }
    let code_valide = |c: &str| {
        (1..=32).contains(&c.len())
            && c.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    };
    if !code_valide(&p.declencheur) || !p.destinations.iter().all(|d| code_valide(d)) {
        return Err(ErreurArchivage::Configuration(
            "déclencheur et destinations : codes en majuscules attendus (ex. S3_COMPLIANCE)"
                .to_owned(),
        ));
    }
    if date_de(maintenant)? <= p.exercice.1 || p.exercice.0 > p.exercice.1 {
        return Err(ErreurArchivage::Configuration(
            "exercice invalide ou non terminé : archive refusée".to_owned(),
        ));
    }
    let mut details = vec![
        ("nature", ch(NATURE_EXERCICE)),
        ("exercice_debut", ch(&p.exercice.0.en_texte())),
        ("exercice_fin", ch(&p.exercice.1.en_texte())),
        ("declencheur", ch(&p.declencheur)),
    ];
    if let Some(o) = &p.operateur {
        details.push(("operateur", ch(o)));
    }
    let demande = depot
        .jet_archive(serveur, CodeJet::ArchiveDemandee, maintenant, details)
        .await?;
    match etapes(depot, serveur, horodateur, p, maintenant, &demande).await {
        Ok(a) => Ok(a),
        Err((etape, e)) => {
            let echec = depot
                .jet_archive(
                    serveur,
                    CodeJet::ArchiveEchec,
                    maintenant,
                    vec![("etape", ch(etape)), ("motif", ch(&motif(&e)))],
                )
                .await;
            if let Err(e2) = echec {
                tracing::error!(erreur = %e2, "ARCHIVE_ECHEC non inscrit");
            }
            Err(e)
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn etapes<H: Horodateur>(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    horodateur: &H,
    p: &ParametresArchive,
    maintenant: Horodatage,
    demande: &EnregistrementScelle,
) -> Result<ArchiveProduite, (&'static str, ErreurArchivage)> {
    let srv_a = source_serveur(serveur).clone();
    let mode = srv_a.mode();
    let plan = depot
        .planifier_archive(&srv_a, p.exercice)
        .await
        .map_err(|e| ("PLAN", e.into()))?;
    let donnees = depot
        .lire_donnees_archive(&plan.intervalles)
        .await
        .map_err(|e| ("LECTURE", e.into()))?;

    // Construction du contenu et du manifeste.
    let construction = |e: ErreurArchivage| ("CONSTRUCTION", e);
    let contenu_err = |e: &dyn std::fmt::Display| ErreurArchivage::Contenu(e.to_string());
    let couvertures = donnees
        .sources
        .iter()
        .map(|s| CouvertureArchive::depuis_enregistrements(&s.enregistrements))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| construction(contenu_err(&e)))?;
    let merkle = racine_archive(mode, &couvertures);
    let retain_until =
        fin_retention(p.exercice.1, p.marge_retention_annees).map_err(construction)?;
    let siren = siren_serveur(serveur).clone();
    let nom = nom_archive(mode, siren.as_str(), p.exercice, plan.rang);
    let precedente = plan.precedente.as_ref().map(|a| a.reference.clone());
    // Totaux de contrôle depuis les clôtures journalières et le grand total perpétuel (AR § 8.1).
    let totaux: Vec<TotauxSource> = donnees
        .sources
        .iter()
        .map(|s| TotauxSource::depuis_enregistrements(&s.enregistrements))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| construction(contenu_err(&e)))?
        .into_iter()
        .flatten()
        .collect();
    let contenus = fichiers(&Description {
        donnees: &donnees,
        couvertures: &couvertures,
        mode,
        nom: &nom,
        siren: siren.as_str(),
        raison_sociale: &p.raison_sociale,
        exercice: p.exercice,
        precedente: precedente.as_ref(),
        merkle_racine: merkle,
        retain_until,
        totaux: &totaux,
        binaires: &p.binaires,
    })
    .map_err(construction)?;
    let liste = contenus
        .iter()
        .map(|(c, o)| {
            Ok(FichierArchive {
                chemin: c.clone(),
                taille: u64::try_from(o.len()).map_err(|e| contenu_err(&e))?,
                empreinte: sha512(o),
                lignes: nombre_lignes(c, o),
            })
        })
        .collect::<Result<Vec<_>, ErreurArchivage>>()
        .map_err(construction)?;
    let politique = politique_serveur(serveur);
    let mut politiques = BTreeSet::from([politique.as_str().to_owned()]);
    let mut canon_versions = BTreeSet::new();
    let mut versions = BTreeSet::new();
    for e in donnees.sources.iter().flat_map(|s| &s.enregistrements) {
        politiques.insert(e.en_tete.politique_id.as_str().to_owned());
        canon_versions.insert(e.en_tete.canon_v);
        if let Ok(ValeurCanonique::Objet(o)) = tilo_fiscal::canon::decoder(&e.canon)
            && let Some(ValeurCanonique::Chaine(v)) = o.get("version_logicielle")
        {
            versions.insert(v.clone());
        }
    }
    let signataires = signataires_serveur(serveur);
    let [pq, cl] = signataires;
    let manifeste = ManifesteArchiveV1 {
        nature: NATURE_EXERCICE.to_owned(),
        nom: nom.clone(),
        siren,
        raison_sociale: p.raison_sociale.clone(),
        etablissements: p.etablissements.clone(),
        exercice: p.exercice,
        periode_metier: p.exercice,
        demande: DemandeArchive {
            source_id: srv_a.clone(),
            seq: demande.en_tete.seq,
            hash: demande.hash,
            operateur: p.operateur.clone(),
            declencheur: p.declencheur.clone(),
        },
        couverture: couvertures.clone(),
        merkle_racine_archive: merkle,
        totaux_par_source: totaux,
        fichiers: liste,
        archive_precedente: precedente,
        politiques: politiques.into_iter().collect(),
        canon_versions: canon_versions.into_iter().collect(),
        versions_logicielles: versions.into_iter().collect(),
        version_archiveur: format!("tilo-archivage {}", env!("CARGO_PKG_VERSION")),
        justification_conformite: p.justification.clone(),
        racines_pq: vec![sha512(pq.spki_der())],
        racines_cl: vec![sha512(cl.spki_der())],
        genere_le: maintenant,
        retain_until,
        ecole: mode == Mode::Formation,
    };
    let manifeste_octets = manifeste
        .canoniser()
        .map_err(|e| construction(contenu_err(&e)))?;
    let manifeste_sha512 = sha512(&manifeste_octets);
    let signature_manifeste =
        SignatureManifeste::signer(mode, &manifeste_octets, politique.clone(), &signataires)
            .and_then(|s| s.canoniser())
            .map_err(|e| construction(contenu_err(&e)))?;

    // Horodatage du manifeste, conteneur, sceau externe et horodatage du ZIP.
    let jeton_manifeste = horodateur
        .horodater(&manifeste_sha512)
        .await
        .map_err(|e| ("HORODATAGE", e))?;
    let mut entrees: Vec<(String, Vec<u8>)> = contenus.into_iter().collect();
    entrees.push((chemins::MANIFESTE.to_owned(), manifeste_octets.clone()));
    entrees.push((chemins::SIGNATURE_MANIFESTE.to_owned(), signature_manifeste));
    entrees.push((chemins::JETON_MANIFESTE.to_owned(), jeton_manifeste.clone()));
    let zip = ecrire_zip(&entrees).map_err(construction)?;
    let zip_sha512 = sha512(&zip);
    let taille = u64::try_from(zip.len()).map_err(|e| construction(contenu_err(&e)))?;
    let jeton_zip = horodateur
        .horodater(&zip_sha512)
        .await
        .map_err(|e| ("HORODATAGE", e))?;
    let sceau = Sceau::signer(
        mode,
        &nom,
        taille,
        zip_sha512,
        manifeste_sha512,
        vec![format!("{nom}.tsr")],
        politique,
        &signataires,
    )
    .map_err(|e| construction(contenu_err(&e)))?;
    let sceau_octets = sceau
        .canoniser()
        .map_err(|e| construction(contenu_err(&e)))?;
    let ligne = ligne_sha512sum(&nom, &zip_sha512);
    // Preuve de conservation RFC 4998 initiale : le jeton du ZIP, sans jeton supplémentaire.
    let preuve = crate::ers::preuve_initiale(&jeton_zip).map_err(construction)?;

    // Vérification complète par tilo-verify avant toute inscription.
    let rapport = verifier_archive(
        &zip,
        &nom,
        &Compagnons {
            sha512: Some(ligne.clone().into_bytes()),
            sceau: Some(sceau_octets.clone()),
            jeton: Some(jeton_zip.clone()),
            preuves: vec![(1, preuve.clone())],
        },
        &OptionsArchive {
            ancre: None,
            tsa_certificats: p.tsa_certificats.clone(),
            sans_compagnons: false,
        },
    )
    .map_err(|e| ("VERIFICATION", ErreurArchivage::Verification(e.to_string())))?;
    exiger_conforme(&rapport, &nom).map_err(|e| ("VERIFICATION", e))?;

    // Écriture exclusive (jamais d'écrasement).
    let ecriture = |e: ErreurArchivage| ("ECRITURE", e);
    std::fs::create_dir_all(&p.sortie).map_err(|e| ecriture(io(&p.sortie, e)))?;
    let chemin = p.sortie.join(&nom);
    let compagnons = [
        (format!("{nom}.sha512"), ligne.into_bytes()),
        (format!("{nom}.sig"), sceau_octets),
        (format!("{nom}.tsr"), jeton_zip.clone()),
        (format!("{nom}.ers.1"), preuve),
    ];
    for (n, _) in &compagnons {
        let c = p.sortie.join(n);
        if c.exists() {
            return Err(ecriture(ErreurArchivage::Configuration(format!(
                "{} existe déjà : jamais écrasé",
                c.display()
            ))));
        }
    }
    ecrire_nouveau(&chemin, &zip).map_err(ecriture)?;
    for (n, o) in &compagnons {
        ecrire_nouveau(&p.sortie.join(n), o).map_err(ecriture)?;
    }

    // Inscription : enregistrement ARCHIVE + miroir JET, une transaction de SRV-A.
    let canon = ArchiveCanonV1::depuis_manifeste(
        &manifeste,
        &manifeste_octets,
        (zip_sha512, taille),
        sceau
            .signatures
            .iter()
            .map(|s| SignatureSceau {
                alg_id: s.alg_id.code(),
                key_id: hex(s.key_id.octets()),
                valeur_sha512: s.valeur_sha512(),
            })
            .collect(),
        vec![sha512(&jeton_manifeste), sha512(&jeton_zip)],
        p.destinations.clone(),
        maintenant,
    )
    .map_err(|e| ("INSCRIPTION", contenu_err(&e)))?;
    let (enregistrement, _) = depot
        .inscrire_archive(serveur, &canon, plan.rang)
        .await
        .map_err(|e| ("INSCRIPTION", e.into()))?;
    tracing::info!(%nom, "archive d'exercice produite, vérifiée et inscrite");
    Ok(ArchiveProduite {
        nom,
        chemin,
        zip_sha512,
        manifeste_sha512,
        taille,
        retain_until,
        enregistrement,
        rapport,
    })
}

/// Dépôt effectué et vérifié.
#[derive(Debug, Clone)]
pub struct DepotEffectue {
    /// Nom du ZIP.
    pub nom: String,
    /// Destinations (`s3://…`) des quatre objets.
    pub destinations: Vec<String>,
    /// Fin de rétention posée.
    pub retain_until: DateMetier,
}

fn lire_fichier(chemin: &Path) -> Result<Vec<u8>, ErreurArchivage> {
    std::fs::read(chemin).map_err(|e| io(chemin, e))
}

/// Dépose l'archive `chemin_zip` et ses compagnons (`.sha512`, `.sig`, `.tsr`, `.ers.<n>`) sur le
/// stockage WORM, relit chaque
/// objet (mode `COMPLIANCE`, rétention, taille, SHA-512 du ZIP) et inscrit `ARCHIVE_DEPOSEE`
/// puis `ARCHIVE_VERIFIEE` (ou `ARCHIVE_ECHEC`). L'archive est vérifiée localement avant.
pub async fn deposer_archive(
    depot: &DepotPg,
    serveur: &ChaineServeur,
    s3: &ClientS3,
    chemin_zip: &Path,
    options: &OptionsArchive,
    maintenant: Horodatage,
) -> Result<DepotEffectue, ErreurArchivage> {
    let rapport = tilo_verify::archive::verifier_fichier_archive(chemin_zip, options)
        .map_err(|e| ErreurArchivage::Verification(e.to_string()))?;
    exiger_conforme(&rapport, &chemin_zip.display().to_string())?;
    let zip = lire_fichier(chemin_zip)?;
    let manifeste = lire_zip(&zip)
        .map_err(|e| ErreurArchivage::Verification(e.to_string()))?
        .into_iter()
        .find(|e| e.chemin == chemins::MANIFESTE)
        .ok_or_else(|| ErreurArchivage::Verification("manifeste absent".to_owned()))
        .and_then(|e| {
            ManifesteArchiveV1::depuis_canon(&e.contenu)
                .map_err(|e| ErreurArchivage::Verification(e.to_string()))
        })?;
    let nom = manifeste.nom.clone();
    let mut objets: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for suffixe in [".sha512", ".sig", ".tsr"] {
        let mut c = chemin_zip.as_os_str().to_owned();
        c.push(suffixe);
        objets.insert(format!("{nom}{suffixe}"), lire_fichier(Path::new(&c))?);
    }
    // Preuves RFC 4998 présentes (`.ers.1` au moins), chacune objet WORM distinct.
    for (n, o) in Compagnons::a_cote_de(chemin_zip)
        .map_err(|e| ErreurArchivage::Verification(e.to_string()))?
        .preuves
    {
        objets.insert(format!("{nom}.ers.{n}"), o);
    }
    let zip_sha512 = sha512(&zip);
    objets.insert(nom.clone(), zip);
    let resultat = deposer_et_relire(
        s3,
        &objets,
        &nom,
        zip_sha512,
        manifeste.retain_until,
        maintenant,
    )
    .await;
    let destinations: Vec<String> = objets.keys().map(|n| s3.destination(n)).collect();
    match resultat {
        Err((etape, e)) => {
            if let Err(e2) = depot
                .jet_archive(
                    serveur,
                    CodeJet::ArchiveEchec,
                    maintenant,
                    vec![
                        ("etape", ch(etape)),
                        ("nom", ch(&nom)),
                        ("motif", ch(&motif(&e))),
                    ],
                )
                .await
            {
                tracing::error!(erreur = %e2, "ARCHIVE_ECHEC non inscrit");
            }
            Err(e)
        }
        Ok(()) => {
            depot
                .jet_archive(
                    serveur,
                    CodeJet::ArchiveDeposee,
                    maintenant,
                    vec![
                        ("nom", ch(&nom)),
                        ("destination", ch(&s3.destination(&nom))),
                        ("zip_sha512", ch(&zip_sha512.en_hex())),
                        ("retain_until", ch(&manifeste.retain_until.en_texte())),
                        ("mode_verrou", ch("COMPLIANCE")),
                        (
                            "objets",
                            ValeurCanonique::Entier(
                                i64::try_from(objets.len()).unwrap_or(i64::MAX),
                            ),
                        ),
                    ],
                )
                .await?;
            depot
                .jet_archive(
                    serveur,
                    CodeJet::ArchiveVerifiee,
                    maintenant,
                    vec![
                        ("nom", ch(&nom)),
                        ("destination", ch(&s3.destination(&nom))),
                        ("resultat", ch("CONFORME")),
                    ],
                )
                .await?;
            Ok(DepotEffectue {
                nom,
                destinations,
                retain_until: manifeste.retain_until,
            })
        }
    }
}

async fn deposer_et_relire(
    s3: &ClientS3,
    objets: &BTreeMap<String, Vec<u8>>,
    nom_zip: &str,
    zip_sha512: Empreinte512,
    retain_until: DateMetier,
    maintenant: Horodatage,
) -> Result<(), (&'static str, ErreurArchivage)> {
    for (n, o) in objets {
        s3.deposer(n, o, retain_until, maintenant)
            .await
            .map_err(|e| ("DEPOT", e))?;
    }
    let attendu = date_object_lock(retain_until).map_err(|e| ("RELECTURE", e))?;
    let relecture = |d: String| ("RELECTURE", ErreurArchivage::Depot(d));
    for (n, o) in objets {
        let etat = s3.etat(n, maintenant).await.map_err(|e| ("RELECTURE", e))?;
        if etat.mode_verrou.as_deref() != Some("COMPLIANCE") {
            return Err(relecture(format!("{n} : verrou COMPLIANCE absent")));
        }
        let retenu = etat.retenu_jusqu_au.unwrap_or_default();
        if retenu.get(..10).unwrap_or_default() < attendu.get(..10).unwrap_or_default() {
            return Err(relecture(format!(
                "{n} : rétention {retenu} inférieure à {attendu}"
            )));
        }
        if u64::try_from(o.len()).ok() != Some(etat.taille) {
            return Err(relecture(format!("{n} : taille relue différente")));
        }
    }
    let relu = s3
        .lire(nom_zip, maintenant)
        .await
        .map_err(|e| ("RELECTURE", e))?;
    if sha512(&relu) != zip_sha512 {
        return Err(relecture(format!("{nom_zip} : SHA-512 relu différent")));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn d(t: &str) -> DateMetier {
        DateMetier::depuis_texte(t).unwrap()
    }

    #[test]
    fn nommage() {
        let rang = NumDoc::PREMIER;
        assert_eq!(
            nom_archive(
                Mode::Reel,
                "123456789",
                (d("2027-01-01"), d("2027-12-31")),
                rang
            ),
            "archive-123456789-2027-A-000001.zip"
        );
        assert_eq!(
            nom_archive(
                Mode::Formation,
                "123456789",
                (d("2027-07-01"), d("2028-06-30")),
                rang
            ),
            "ecole-archive-123456789-202707-202806-A-000001.zip"
        );
    }
}
