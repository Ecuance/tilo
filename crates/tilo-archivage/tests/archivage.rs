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
use sqlx::postgres::PgPool;
use tilo_archivage::production::{ParametresArchive, deposer_archive, produire_archive};
use tilo_archivage::s3::{ClientS3, ConfigS3, IdentifiantsS3};
use tilo_archivage::tsa::TsaSimulee;
use tilo_archivage::zipw::ecrire_zip;
use tilo_fiscal::export::document_ancre;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{KeyId, Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::exemple::catalogue_test;
use tilo_store_pg::{ChaineServeur, DepotPg};
use tilo_verify::archive::{OptionsArchive, verifier_fichier_archive};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};
use tilo_verify::zip::lire_zip;

static COMPTEUR: AtomicU32 = AtomicU32::new(0);

async fn base_neuve() -> Option<DepotPg> {
    let Ok(url) = std::env::var("TILO_TEST_DATABASE_URL") else {
        eprintln!("TILO_TEST_DATABASE_URL absente : test PostgreSQL ignoré");
        return None;
    };
    let admin = PgPool::connect(&url).await.unwrap();
    let nom = format!(
        "tilo_ar_{}_{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::SeqCst)
    );
    // Nom construit localement (pid + compteur) : pas d'entrée externe.
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nom}")))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let (base, _) = url.rsplit_once('/').unwrap();
    let depot = DepotPg::connecter(&format!("{base}/{nom}")).await.unwrap();
    depot.migrer().await.unwrap();
    Some(depot)
}

fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

/// Chaîne serveur et identifiants de ses deux clés (pour l'ancre externe).
fn chaine(source: &str) -> (ChaineServeur, Vec<KeyId>) {
    let pq = SignataireMlDsa87::generer().unwrap();
    let cl = SignataireEcdsaP384::generer().unwrap();
    let cles = vec![pq.key_id(), cl.key_id()];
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
        .importer_catalogue(&srv, &versions, "ADMIN-1", &validateurs, t0)
        .await
        .unwrap();
    depot
        .publier_catalogue(&srv, "POSTE", t0, None)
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
    std::fs::write(&ancre, document_ancre(&cles)).unwrap();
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
    assert_eq!(d.destinations.len(), 4);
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
            tetes: Default::default(),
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
