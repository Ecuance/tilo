// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Archivage d'un exercice de bout en bout sur PostgreSQL réel (CLAUDE.md règle 7 ;
//! archivage.md § 11.2, § 10, § 14) : données d'un exercice (catalogue importé et publié par
//! `SRV-E01`) → archive scellée et horodatée (TSA simulée) → `tilo-verify` = 0 ; archive altérée →
//! anomalie d'intégrité (code 1) ; dépôt sur un S3 factice en `COMPLIANCE` (suppression refusée,
//! jamais d'écrasement) ; chaîne `SRV-A` (JET `ARCHIVE_*`, enregistrement `ARCHIVE`) vérifiée par
//! l'export de contrôle. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use tilo_archivage::production::{ParametresArchive, deposer_archive, produire_archive};
use tilo_archivage::s3::{ClientS3, ConfigS3, IdentifiantsS3};
use tilo_archivage::tsa::TsaSimulee;
use tilo_archivage::zipw::ecrire_zip;
use tilo_fiscal::export::document_ancre_sources;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::CleVerification;
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::{ChaineServeur, DepotPg};
use tilo_verify::archive::{OptionsArchive, verifier_fichier_archive};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};
use tilo_verify::zip::lire_zip;

/// Banc de scellement du poste (tickets métier et clôtures Z réelles), partagé avec les tests de
/// `tilo-scellement`.
#[path = "../../tilo-scellement/tests/commun/mod.rs"]
mod banc;

static COMPTEUR: AtomicU32 = AtomicU32::new(0);
static MIGRATIONS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn base_neuve() -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let nom = format!(
        "tilo_ar_{}_{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::SeqCst)
    );
    // Verrou de cluster entre processus (tilo-essais-pg) : CREATE DATABASE, migrations, rôles.
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    // Nom construit localement (pid + compteur) : pas d'entrée externe.
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    // Migrations sérialisées : les rôles PostgreSQL (CREATE ROLE) sont communs au serveur, deux
    // migrations parallèles se heurteraient sur pg_authid.
    {
        let _verrou = MIGRATIONS.lock().await;
        depot.migrer().await.unwrap();
    }
    Some(depot)
}

fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

/// Chaîne serveur et ses deux clés publiques (pour l'ancre externe).
fn chaine(source: &str) -> (ChaineServeur, Vec<CleVerification>) {
    let pq = SignataireMlDsa87::generer().unwrap();
    let cl = SignataireEcdsaP384::generer().unwrap();
    let id = SourceId::nouveau(source).unwrap();
    let cles = vec![
        CleVerification::depuis_signataire(&pq, Some(id.clone())),
        CleVerification::depuis_signataire(&cl, Some(id)),
    ];
    let c = ChaineServeur::nouvelle(
        SourceId::nouveau(source).unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        pq,
        cl,
        version(),
    )
    .unwrap();
    (c, cles)
}

// --- S3 factice : Object Lock COMPLIANCE, If-None-Match, suppression toujours refusée. ---

#[derive(Default)]
struct Seau {
    objets: HashMap<String, (Vec<u8>, String, String)>,
}

type Etat = Arc<Mutex<Seau>>;

async fn s3_factice(
    axum::extract::State(etat): axum::extract::State<Etat>,
    methode: Method,
    uri: Uri,
    entetes: HeaderMap,
    corps: Bytes,
) -> Response {
    let cle = uri.path().to_owned();
    let entete = |n: &str| {
        entetes
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    if !entete("authorization").is_some_and(|a| a.starts_with("AWS4-HMAC-SHA256 Credential=")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut seau = etat.lock().unwrap();
    match methode {
        Method::PUT => {
            let charge = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &corps);
            let hex: String = charge.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            if entete("x-amz-content-sha256") != Some(hex) {
                return StatusCode::BAD_REQUEST.into_response();
            }
            let (Some(mode), Some(jusqu)) = (
                entete("x-amz-object-lock-mode"),
                entete("x-amz-object-lock-retain-until-date"),
            ) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            if seau.objets.contains_key(&cle) && entete("if-none-match").as_deref() == Some("*") {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            seau.objets.insert(cle, (corps.to_vec(), mode, jusqu));
            ([("x-amz-version-id", "v1")], "").into_response()
        }
        Method::HEAD | Method::GET => match seau.objets.get(&cle) {
            None => StatusCode::NOT_FOUND.into_response(),
            Some((o, mode, jusqu)) => (
                [
                    ("x-amz-object-lock-mode", mode.clone()),
                    ("x-amz-object-lock-retain-until-date", jusqu.clone()),
                ],
                o.clone(),
            )
                .into_response(),
        },
        // Objet verrouillé en COMPLIANCE : aucune suppression, même par l'administrateur.
        Method::DELETE => (StatusCode::FORBIDDEN, "AccessDenied").into_response(),
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn demarrer_s3() -> (String, Etat) {
    let etat: Etat = Arc::default();
    let app = axum::Router::new()
        .fallback(s3_factice)
        .with_state(etat.clone());
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = ecoute.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ecoute, app).await.unwrap();
    });
    (format!("http://{adresse}"), etat)
}

fn code(chemin: &std::path::Path, options: &OptionsArchive) -> (u8, String) {
    match verifier_fichier_archive(chemin, options) {
        Ok(r) => (r.code_sortie, r.en_texte()),
        Err(e) => (e.code_sortie(), e.to_string()),
    }
}

/// Client RFC 3161 par HTTP (`application/timestamp-query`) contre la TSA simulée servie en local :
/// requête SHA-512 avec nonce, jeton vérifié dès réception.
#[tokio::test]
async fn client_tsa_http() {
    use tilo_archivage::tsa::{ClientTsa, Horodateur};
    let tsa = Arc::new(TsaSimulee::nouvelle().unwrap());
    let servie = tsa.clone();
    let app = axum::Router::new().route(
        "/tsa",
        axum::routing::post(move |entetes: HeaderMap, corps: Bytes| {
            let tsa = servie.clone();
            async move {
                if entetes.get("content-type").and_then(|v| v.to_str().ok())
                    != Some("application/timestamp-query")
                {
                    return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
                }
                match tsa.repondre(&corps) {
                    Ok(r) => ([("content-type", "application/timestamp-reply")], r).into_response(),
                    Err(_) => StatusCode::BAD_REQUEST.into_response(),
                }
            }
        }),
    );
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = ecoute.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(ecoute, app).await.unwrap();
    });
    let client = ClientTsa::nouveau(&format!("http://{adresse}/tsa"), reqwest::Client::new());
    let h = tilo_fiscal::hachage::sha512(b"manifeste");
    let jeton = client.horodater(&h).await.unwrap();
    let v = tilo_verify::horodatage::verifier_jeton(&jeton, &h, None).unwrap();
    assert_eq!(v.certificat_tsa_sha512, Some(tsa.certificat_sha512()));
    // TSA injoignable : erreur, jamais d'archive sans horodatage.
    let absent = ClientTsa::nouveau("http://127.0.0.1:9/tsa", reqwest::Client::new());
    assert!(absent.horodater(&h).await.is_err());
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn archive_exercice_verifiee_alteree_et_deposee_pg() {
    let Some(depot) = base_neuve().await else {
        return;
    };
    // Données de l'exercice 2027 : catalogue importé et publié par SRV-E01.
    let (srv, mut cles) = chaine("SRV-E01");
    depot.enroler_serveur(&srv).await.unwrap();
    let versions = catalogue_test().unwrap().versions_scellees().unwrap();
    let t0 = Horodatage::depuis_rfc3339("2027-01-10T09:00:00.000Z").unwrap();
    let validateurs = vec!["RESP-1".to_owned(), "RESP-2".to_owned()];
    depot
        .importer_catalogue(&srv, &versions, &auteur_test(), &validateurs, t0)
        .await
        .unwrap();
    depot
        .publier_catalogue(&srv, "POSTE", t0, None, &auteur_test())
        .await
        .unwrap();

    let (srv_a, cles_a) = chaine("SRV-A");
    cles.extend(cles_a);
    depot.enroler_serveur(&srv_a).await.unwrap();
    let tsa = TsaSimulee::nouvelle().unwrap();
    let racine = tempfile::tempdir().unwrap();
    let sortie = racine.path().join("archives");
    let exercice = (
        DateMetier::depuis_texte("2027-01-01").unwrap(),
        DateMetier::depuis_texte("2027-12-31").unwrap(),
    );
    let p = ParametresArchive {
        exercice,
        raison_sociale: "Boulangerie d'essai".to_owned(),
        etablissements: Vec::new(),
        operateur: Some("ADMIN-1".to_owned()),
        declencheur: "MANUEL".to_owned(),
        marge_retention_annees: 1,
        justification: None,
        destinations: vec!["S3_COMPLIANCE".to_owned()],
        tsa_certificats: BTreeSet::from([tsa.certificat_sha512()]),
        sortie: sortie.clone(),
        binaires: Vec::new(),
    };
    let t1 = Horodatage::depuis_rfc3339("2028-01-05T10:00:00.000Z").unwrap();

    // Exercice non terminé : refusé avant toute écriture.
    let trop_tot = Horodatage::depuis_rfc3339("2027-12-31T23:00:00.000Z").unwrap();
    assert!(
        produire_archive(&depot, &srv_a, &tsa, &p, trop_tot)
            .await
            .is_err()
    );

    let a = produire_archive(&depot, &srv_a, &tsa, &p, t1)
        .await
        .unwrap();
    assert_eq!(a.nom, "archive-123456789-2027-A-000001.zip");
    assert_eq!(a.retain_until.en_texte(), "2038-12-31");
    for suffixe in ["", ".sha512", ".sig", ".tsr"] {
        assert!(
            sortie.join(format!("{}{suffixe}", a.nom)).is_file(),
            "{suffixe}"
        );
    }

    // tilo-verify : code 0 avec l'ancre externe et le certificat de TSA reconnu.
    let ancre = racine.path().join("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&cles)).unwrap();
    let options = OptionsArchive {
        ancre: Some(ancre.clone()),
        tsa_certificats: BTreeSet::from([tsa.certificat_sha512()]),
        sans_compagnons: false,
    };
    let (c, texte) = code(&a.chemin, &options);
    assert_eq!(c, 0, "{texte}");
    // Certificat de TSA non reconnu : anomalie d'intégrité.
    let autre = TsaSimulee::nouvelle().unwrap();
    let (c, _) = code(
        &a.chemin,
        &OptionsArchive {
            tsa_certificats: BTreeSet::from([autre.certificat_sha512()]),
            ..options.clone()
        },
    );
    assert_eq!(c, 1);

    // Archive altérée (1) : un octet du ZIP modifié → conteneur rejeté (CRC), code 1.
    let zip = std::fs::read(&a.chemin).unwrap();
    let altere = racine.path().join("altere1");
    std::fs::create_dir_all(&altere).unwrap();
    let mut octets = zip.clone();
    let p_hash = octets.windows(8).position(|w| w == b"\"hash\":\"").unwrap() + 8;
    octets[p_hash] = if octets[p_hash] == b'0' { b'1' } else { b'0' };
    std::fs::write(altere.join(&a.nom), &octets).unwrap();
    let (c, texte) = code(&altere.join(&a.nom), &options);
    assert_eq!(c, 1, "{texte}");

    // Archive altérée (2) : conteneur reconstruit, valide, mais enregistrement modifié →
    // empreinte du fichier ≠ manifeste signé, code 1.
    let mut entrees: Vec<(String, Vec<u8>)> = lire_zip(&zip)
        .unwrap()
        .into_iter()
        .map(|e| (e.chemin, e.contenu))
        .collect();
    let jsonl = &mut entrees
        .iter_mut()
        .find(|(c, _)| c == "donnees/enregistrements.jsonl")
        .unwrap()
        .1;
    let q = jsonl.windows(8).position(|w| w == b"\"hash\":\"").unwrap() + 8;
    jsonl[q] = if jsonl[q] == b'0' { b'1' } else { b'0' };
    let altere2 = racine.path().join("altere2");
    std::fs::create_dir_all(&altere2).unwrap();
    std::fs::write(altere2.join(&a.nom), ecrire_zip(&entrees).unwrap()).unwrap();
    let (c, texte) = code(&altere2.join(&a.nom), &options);
    assert_eq!(c, 1, "{texte}");
    assert!(texte.contains("EMPREINTE_FICHIER"), "{texte}");

    // Dépôt WORM sur S3 factice.
    let (point, etat) = demarrer_s3().await;
    let s3 = ClientS3::nouveau(
        ConfigS3 {
            point_acces: point.clone(),
            seau: "archives-tilo".to_owned(),
            prefixe: "123456789/".to_owned(),
            identifiants: IdentifiantsS3 {
                cle_acces: "TESTCLE".to_owned(),
                secret: "secret-de-test".to_owned(),
                region: "fr-par".to_owned(),
            },
        },
        reqwest::Client::new(),
    )
    .unwrap();
    let t2 = Horodatage::depuis_rfc3339("2028-01-05T10:05:00.000Z").unwrap();
    let d = deposer_archive(&depot, &srv_a, &s3, &a.chemin, &options, t2)
        .await
        .unwrap();
    assert_eq!(d.destinations.len(), 5);
    {
        let seau = etat.lock().unwrap();
        let (contenu, mode, jusqu) = seau
            .objets
            .get(&format!("/archives-tilo/123456789/{}", a.nom))
            .unwrap();
        assert_eq!(contenu, &zip);
        assert_eq!(mode, "COMPLIANCE");
        assert_eq!(jusqu, "2039-01-01T00:00:00Z");
    }
    // Suppression refusée par le stockage ; nouveau dépôt du même nom refusé (jamais d'écrasement).
    let suppression = reqwest::Client::new()
        .delete(format!("{point}/archives-tilo/123456789/{}", a.nom))
        .header("authorization", "AWS4-HMAC-SHA256 Credential=TESTCLE/x")
        .send()
        .await
        .unwrap();
    assert_eq!(suppression.status(), StatusCode::FORBIDDEN);
    assert!(
        deposer_archive(&depot, &srv_a, &s3, &a.chemin, &options, t2)
            .await
            .is_err()
    );

    // Rien de neuf à archiver pour cet exercice : refusé.
    let p2 = ParametresArchive {
        sortie: racine.path().join("archives2"),
        ..p.clone()
    };
    assert!(
        produire_archive(&depot, &srv_a, &tsa, &p2, t2)
            .await
            .is_err()
    );

    // Chaîne SRV-A (ARCHIVE_DEMANDEE, ARCHIVE, miroir, ARCHIVE_DEPOSEE, ARCHIVE_VERIFIEE,
    // ARCHIVE_ECHEC) : export de contrôle vérifié par tilo-verify.
    let export = racine.path().join("export");
    depot.exporter_controle(&export).await.unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(&export).unwrap();
    fichiers.ancre = Some(ancre);
    let lu = fichiers.lire().unwrap();
    let rapport = verifier_export(
        &lu,
        &Options {
            tetes: lu.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap();
    assert_eq!(rapport.code_sortie, 0, "{}", rapport.en_texte());
    let types: Vec<&str> = lu.chaines[&SourceId::nouveau("SRV-A").unwrap()]
        .enregistrements
        .iter()
        .map(|e| e.en_tete.type_enr.as_str())
        .collect();
    assert!(types.contains(&"ARCHIVE"), "{types:?}");
}

/// Copie dans `vers` les fichiers de `de` dont le nom commence par `prefixe`.
fn copier(de: &std::path::Path, vers: &std::path::Path, prefixe: &str) {
    std::fs::create_dir_all(vers).unwrap();
    for e in std::fs::read_dir(de).unwrap() {
        let e = e.unwrap();
        let nom = e.file_name().into_string().unwrap();
        if nom.starts_with(prefixe) {
            std::fs::copy(e.path(), vers.join(&nom)).unwrap();
        }
    }
}

/// Deux exercices successifs (AR-8.3, AR-10 ; CLAUDE.md règle 7) : un poste réel (tickets et Z
/// scellés par `tilo-scellement`, ingérés par `ingerer_lot`) vend en 2027 puis en 2028 ; chaque
/// archive vérifie à 0, ses totaux de contrôle reprennent les Z et le grand total perpétuel, la
/// seconde cite la première (chaînage, continuité `SRV-A`), la série vérifie à 0, le
/// ré-horodatage RFC 4998 allonge les preuves (`.ers.2`) puis est déposé en WORM ; les
/// altérations (preuve modifiée, preuve manquante, archive retirée de la série) sont détectées.
#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn deux_exercices_rehorodatage_et_alterations_pg() {
    use banc::{Banc, d, reglement, vente_demo};
    use tilo_archivage::rehorodatage::deposer_preuve;
    use tilo_archivage::rehorodatage::{ParametresRehorodatage, rehorodater};
    use tilo_fiscal::canon::ValeurCanonique;
    use tilo_fiscal::cloture::{ClotureScellee, Exercice, Niveau};
    use tilo_fiscal::jet::{CodeJet, EvenementJet, RoleRef, sceller_evenement};
    use tilo_scellement::moteur::Reel;
    use tilo_verify::serie::{verifier_dossier, verifier_dossier_jusqu_a};

    let Some(depot) = base_neuve().await else {
        return;
    };
    let (srv_a, mut cles) = chaine("SRV-A");
    depot.enroler_serveur(&srv_a).await.unwrap();

    // Poste réel, exercice comptable de 24 mois couvrant les deux années archivées.
    let mut poste = Banc::<Reel>::avec_exercice(
        "P-E01-P01",
        d(2027, 1, 4),
        Exercice {
            id: "2027-2028".to_owned(),
            debut: d(2027, 1, 1),
            fin: d(2028, 12, 31),
        },
    );
    depot
        .enroler(&tilo_store_pg::Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: poste.source.clone(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: poste.pq.spki_der().to_vec(),
            spki_cl: poste.cl.spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
    // Miroir JET `CLOTURE_EFFECTUEE` des clôtures (INV-INALT-04), comme le noyau du poste.
    let miroir = |b: &mut Banc<Reel>, clotures: &[ClotureScellee], jour: DateMetier, decl: &str| {
        let liste = clotures
            .iter()
            .map(|c| {
                let niveau = match c.cloture.niveau {
                    Niveau::J => "J",
                    Niveau::M => "M",
                    Niveau::A => "A",
                };
                ValeurCanonique::chaine(&format!("{niveau}-{}", c.cloture.numero_niveau))
            })
            .collect();
        let mut ev = EvenementJet::nouveau(
            CodeJet::ClotureEffectuee,
            // Chronologie (TECH-HORO-01) : le miroir suit ses clôtures (cascade à 9 h, Z à 22 h).
            banc::h(jour, if decl == "CASCADE" { 9 } else { 22 }),
            jour,
            b.source.clone(),
            "Caisse 1",
            banc::version(),
        )
        .avec_detail("clotures", ValeurCanonique::Tableau(liste))
        .avec_detail("declenchement", ValeurCanonique::chaine(decl));
        ev.tz_min = 60;
        for c in clotures {
            ev = ev.avec_ref(c.reference.clone(), RoleRef::MiroirDe);
        }
        let enr = sceller_evenement(&b.etat, &ev, &b.politique, &b.signataires()).unwrap();
        b.valider(enr);
    };
    // Journée : clôtures différées dues (M des mois écoulés), ventes, Z, avec leurs miroirs.
    let journee = |b: &mut Banc<Reel>, jour: DateMetier, ventes: usize| {
        let debut = b.enregistrements.len();
        let mut differees = Vec::new();
        while let Some(niveau) = b.moteur.cloture_due(jour).unwrap() {
            differees.push(match niveau {
                Niveau::M => b.m(jour),
                Niveau::A => b.a(jour),
                Niveau::J => panic!("un Z n'est jamais différé"),
            });
        }
        if !differees.is_empty() {
            miroir(b, &differees, jour, "CASCADE");
        }
        for _ in 0..ventes {
            let v = vente_demo(&[reglement("CB", 1524)]);
            b.vendre(&v, &b.contexte(jour, None));
        }
        let z = b.z(jour);
        miroir(b, &[z], jour, "MANUEL");
        b.enregistrements[debut..].to_vec()
    };
    cles.extend([
        CleVerification::depuis_signataire(&poste.pq, Some(poste.source.clone())),
        CleVerification::depuis_signataire(&poste.cl, Some(poste.source.clone())),
    ]);
    let mut lot = journee(&mut poste, d(2027, 1, 4), 2);
    lot.extend(journee(&mut poste, d(2027, 1, 5), 1));
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();

    let tsa = TsaSimulee::nouvelle().unwrap();
    let racine = tempfile::tempdir().unwrap();
    let sortie = racine.path().join("archives");
    let ancre = racine.path().join("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&cles)).unwrap();
    let options = OptionsArchive {
        ancre: Some(ancre.clone()),
        tsa_certificats: BTreeSet::from([tsa.certificat_sha512()]),
        sans_compagnons: false,
    };
    let parametres = |annee: u16| ParametresArchive {
        exercice: (d(annee, 1, 1), d(annee, 12, 31)),
        raison_sociale: "Épicerie d'essai".to_owned(),
        etablissements: Vec::new(),
        operateur: Some("ADMIN-1".to_owned()),
        declencheur: "MANUEL".to_owned(),
        marge_retention_annees: 1,
        justification: None,
        destinations: vec!["S3_COMPLIANCE".to_owned()],
        tsa_certificats: BTreeSet::from([tsa.certificat_sha512()]),
        sortie: sortie.clone(),
        binaires: vec![(
            "tilo-verify-x86_64-unknown-linux-gnu".to_owned(),
            b"binaire".to_vec(),
        )],
    };

    // Exercice 2027.
    let t1 = Horodatage::depuis_rfc3339("2028-01-05T10:00:00.000Z").unwrap();
    let a1 = produire_archive(&depot, &srv_a, &tsa, &parametres(2027), t1)
        .await
        .unwrap();
    let (c, texte) = code(&a1.chemin, &options);
    assert_eq!(c, 0, "{texte}");
    assert!(sortie.join(format!("{}.ers.1", a1.nom)).is_file());
    let contenu1: HashMap<String, Vec<u8>> = lire_zip(&std::fs::read(&a1.chemin).unwrap())
        .unwrap()
        .into_iter()
        .map(|e| (e.chemin, e.contenu))
        .collect();
    let totaux1 = String::from_utf8(contenu1["index/totaux.csv"].clone()).unwrap();
    // 3 ventes de 15,24 € : 45,72 € de CA (centimes) et grand total perpétuel depuis 0.
    assert!(totaux1.contains("P-E01-P01;4572;"), "{totaux1}");
    assert!(totaux1.contains(";0;4572;"), "{totaux1}");
    for membre in [
        "NOTICE_FR.md",
        "NOTICE_FR.html",
        "index/clotures.csv",
        "outils/sources/Cargo.toml",
        "outils/sources/tools/tilo-verify/src/main.rs",
        "outils/tilo-verify-x86_64-unknown-linux-gnu",
        "outils/SHA512SUMS",
    ] {
        assert!(contenu1.contains_key(membre), "{membre}");
    }

    // Exercice 2028 : le poste poursuit sa chaîne ; la seconde archive cite la première.
    let lot2 = journee(&mut poste, d(2028, 1, 3), 1);
    depot
        .ingerer_lot(&poste.source, &lot2, b"{}")
        .await
        .unwrap();
    let t2 = Horodatage::depuis_rfc3339("2029-01-05T10:00:00.000Z").unwrap();
    let a2 = produire_archive(&depot, &srv_a, &tsa, &parametres(2028), t2)
        .await
        .unwrap();
    assert_ne!(a2.nom, a1.nom);
    let (c, texte) = code(&a2.chemin, &options);
    assert_eq!(c, 0, "{texte}");
    assert!(
        texte.contains("archive précédente") || texte.contains(&a1.nom),
        "{texte}"
    );
    let contenu2: HashMap<String, Vec<u8>> = lire_zip(&std::fs::read(&a2.chemin).unwrap())
        .unwrap()
        .into_iter()
        .map(|e| (e.chemin, e.contenu))
        .collect();
    // Pièces de contexte : clôtures de 2027 citées par les clôtures de 2028 (recalcul complet).
    assert!(contenu2.contains_key("donnees/pieces.jsonl"));
    assert!(!contenu1.contains_key("donnees/pieces.jsonl"));
    let totaux2 = String::from_utf8(contenu2["index/totaux.csv"].clone()).unwrap();
    // Une vente en 2028 : le grand total perpétuel reprend là où la première archive s'arrête.
    assert!(totaux2.contains("P-E01-P01;1524;"), "{totaux2}");
    assert!(totaux2.contains(";4572;6096;"), "{totaux2}");

    // Série complète : code 0 (chaînage, continuité des couvertures et du perpétuel).
    let serie = verifier_dossier_jusqu_a(&sortie, &options, Some(2)).unwrap();
    assert_eq!(serie.code_sortie, 0, "{}", serie.en_texte());

    // Ré-horodatage RFC 4998 forcé : une seule requête TSA pour les deux archives.
    let t3 = Horodatage::depuis_rfc3339("2029-01-06T10:00:00.000Z").unwrap();
    let zips = vec![a1.chemin.clone(), a2.chemin.clone()];
    let bilan = rehorodater(
        &depot,
        &srv_a,
        &tsa,
        &zips,
        &ParametresRehorodatage {
            forcer: true,
            ..ParametresRehorodatage::default()
        },
        t3,
    )
    .await
    .unwrap();
    assert_eq!(bilan.renouvelees.len(), 2);
    assert!(bilan.evenement.is_some());
    for a in [&a1, &a2] {
        assert!(sortie.join(format!("{}.ers.2", a.nom)).is_file());
        let (c, texte) = code(&a.chemin, &options);
        assert_eq!(c, 0, "{texte}");
        assert!(texte.contains("2 horodatage(s)"), "{texte}");
    }
    // Sans renouvellement dû (preuves fraîches : la TSA simulée date ses jetons de l'heure
    // système) : rien n'est écrit.
    let systeme = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let maintenant = Horodatage::depuis_ms_unix(i64::try_from(systeme).unwrap()).unwrap();
    let rien = rehorodater(
        &depot,
        &srv_a,
        &tsa,
        &zips,
        &ParametresRehorodatage::default(),
        maintenant,
    )
    .await
    .unwrap();
    assert!(rien.renouvelees.is_empty());
    assert_eq!(rien.a_jour.len(), 2);
    let serie = verifier_dossier_jusqu_a(&sortie, &options, Some(2)).unwrap();
    assert_eq!(serie.code_sortie, 0, "{}", serie.en_texte());

    // Dépôt WORM de la preuve renouvelée.
    let (point, etat) = demarrer_s3().await;
    let s3 = ClientS3::nouveau(
        ConfigS3 {
            point_acces: point,
            seau: "archives-tilo".to_owned(),
            prefixe: "123456789/".to_owned(),
            identifiants: IdentifiantsS3 {
                cle_acces: "TESTCLE".to_owned(),
                secret: "secret-de-test".to_owned(),
                region: "fr-par".to_owned(),
            },
        },
        reqwest::Client::new(),
    )
    .unwrap();
    deposer_preuve(&s3, &bilan.renouvelees[0], t3)
        .await
        .unwrap();
    {
        let seau = etat.lock().unwrap();
        let nom = bilan.renouvelees[0]
            .chemin
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        let (_, mode, _) = seau
            .objets
            .get(&format!("/archives-tilo/123456789/{nom}"))
            .unwrap();
        assert_eq!(mode, "COMPLIANCE");
    }
    // Jamais d'écrasement d'une preuve déposée.
    assert!(
        deposer_preuve(&s3, &bilan.renouvelees[0], t3)
            .await
            .is_err()
    );

    // Altération (1) : un octet de la signature du dernier jeton de .ers.2 → code 1.
    let alt1 = racine.path().join("alt-ers");
    copier(&sortie, &alt1, &a2.nom);
    let p2 = alt1.join(format!("{}.ers.2", a2.nom));
    let mut octets = std::fs::read(&p2).unwrap();
    let i = octets.len() - 5;
    octets[i] ^= 0x01;
    std::fs::remove_file(&p2).unwrap();
    std::fs::write(&p2, &octets).unwrap();
    let (c, texte) = code(&alt1.join(&a2.nom), &options);
    assert_eq!(c, 1, "{texte}");
    assert!(texte.contains("PREUVE_ERS_INVALIDE"), "{texte}");

    // Altération (2) : preuve initiale retirée → numérotation non contiguë, code 2.
    let alt2 = racine.path().join("alt-trou");
    copier(&sortie, &alt2, &a2.nom);
    std::fs::remove_file(alt2.join(format!("{}.ers.1", a2.nom))).unwrap();
    let (c, texte) = code(&alt2.join(&a2.nom), &options);
    assert_eq!(c, 2, "{texte}");
    assert!(texte.contains("PREUVE_ERS_MANQUANTE"), "{texte}");

    // Altération (3) : la première archive retirée de la série → série non conforme.
    let alt3 = racine.path().join("alt-serie");
    copier(&sortie, &alt3, &a2.nom);
    let serie = verifier_dossier(&alt3, &options).unwrap();
    assert_ne!(serie.code_sortie, 0, "{}", serie.en_texte());

    // Altération (4) : la seconde archive présentée avec la première d'une autre série (archive
    // 2027 reproduite ailleurs : ZIP différent) → chaînage rompu.
    let alt4 = racine.path().join("alt-chainage");
    copier(&sortie, &alt4, &a2.nom);
    let autre = racine.path().join("autre");
    copier(&sortie, &autre, &a1.nom);
    let zip1 = std::fs::read(&a1.chemin).unwrap();
    let mut entrees: Vec<(String, Vec<u8>)> = lire_zip(&zip1)
        .unwrap()
        .into_iter()
        .map(|e| (e.chemin, e.contenu))
        .collect();
    entrees
        .iter_mut()
        .find(|(c, _)| c == "NOTICE_FR.md")
        .unwrap()
        .1
        .extend_from_slice(b"\n");
    std::fs::write(alt4.join(&a1.nom), ecrire_zip(&entrees).unwrap()).unwrap();
    for e in std::fs::read_dir(&autre).unwrap() {
        let e = e.unwrap();
        let nom = e.file_name().into_string().unwrap();
        if nom != a1.nom {
            std::fs::copy(e.path(), alt4.join(&nom)).unwrap();
        }
    }
    let serie = verifier_dossier(&alt4, &options).unwrap();
    assert_eq!(serie.code_sortie, 1, "{}", serie.en_texte());

    // Chaîne SRV-A (deux ARCHIVE, REHORODATAGE) : export de contrôle vérifié.
    let export = racine.path().join("export");
    depot.exporter_controle(&export).await.unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(&export).unwrap();
    fichiers.ancre = Some(ancre);
    let lu = fichiers.lire().unwrap();
    let rapport = verifier_export(
        &lu,
        &Options {
            tetes: lu.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap();
    assert_eq!(rapport.code_sortie, 0, "{}", rapport.en_texte());
}

/// Auteur des écritures de test (LEG-INALT-02).
fn auteur_test() -> tilo_fiscal::auteur::AuteurAction {
    tilo_fiscal::auteur::AuteurAction::nouveau(
        "ADMIN-1",
        "ADMIN",
        tilo_fiscal::auteur::OrigineAction::Cli,
        false,
    )
    .unwrap()
}
