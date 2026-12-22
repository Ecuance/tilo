// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Durcissement du registre serveur sur PostgreSQL réel : hash déclaré d'un renvoi idempotent
//! (INV-INALT-01, INV-INALT-10), refus répétés inscrits une seule fois (TECH-JET-01), contenu
//! contrôlé et clôtures recalculées avant insertion (MS § 7.2 étape 4, CL § 9, INV-CLO-*), et
//! défense en profondeur de la base (LEG-INALT-01, INA § 3.3). Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

/// Banc de scellement du poste (tickets et clôtures réels), partagé avec `tilo-scellement`.
#[path = "../../../tilo-scellement/tests/commun/mod.rs"]
pub(crate) mod banc;

use banc::{Banc, d, reglement, vente_demo};
use commun::{Poste, base_neuve, proprietaire, ticket};
use tilo_fiscal::accuse::AccuseReception;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::{EnregistrementScelle, hash_enregistrement};
use tilo_fiscal::cloture::{ClotureScellee, Exercice};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::signature::{
    RoleSignature, Signataire, SignataireEcdsaP384, SignataireMlDsa87, SignatureEnregistrement,
    message_a_signer,
};
use tilo_fiscal::temps::Horodatage;
use tilo_scellement::moteur::Reel;
use tilo_store_pg::{ChaineServeur, DepotPg, Enrolement, IssueLot, ResultatLot};

pub(crate) async fn serveur(depot: &DepotPg) -> ChaineServeur {
    let srv = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau("123456789").unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        banc::version(),
    )
    .unwrap();
    depot.enroler_serveur(&srv).await.unwrap();
    srv
}

fn recu() -> Horodatage {
    Horodatage::depuis_rfc3339("2028-06-01T12:00:00.000Z").unwrap()
}

async fn envoyer(
    depot: &DepotPg,
    srv: &ChaineServeur,
    source: &SourceId,
    lot: &[EnregistrementScelle],
) -> IssueLot {
    let brut = format!("{:?}", lot.iter().map(|e| e.hash).collect::<Vec<_>>());
    depot
        .ingerer_lot_contresigne(source, lot, brut.as_bytes(), srv, recu())
        .await
        .unwrap()
}

/// Événements JET de la chaîne serveur, dans l'ordre.
async fn jets(depot: &DepotPg) -> Vec<EvenementJet> {
    let mut sortie = Vec::new();
    let mut seq = 1;
    while let Some(enr) = depot.lire_enregistrement("SRV-E01", seq).await.unwrap() {
        if let Ok(ev) = EvenementJet::depuis_canon(&enr.canon) {
            sortie.push(ev);
        }
        seq += 1;
    }
    sortie
}

async fn codes(depot: &DepotPg) -> Vec<CodeJet> {
    jets(depot).await.into_iter().map(|e| e.code).collect()
}

async fn nombre(depot: &DepotPg, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(depot.pool())
        .await
        .unwrap()
}

// ------------------------------------------------------------ hash déclaré (INV-INALT-01, -10)

/// Un renvoi déjà accepté dont le champ `hash` est faux n'obtient jamais d'accusé signé sur ce
/// hash : il est refusé, et l'accusé d'un renvoi honnête porte le hash stocké.
#[tokio::test]
async fn hash_declare_faux_jamais_acquitte() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 5);
    envoyer(&depot, &srv, &poste.source, &lot).await;

    let mut menteur = lot[..3].to_vec();
    menteur[2].hash = Empreinte512::depuis_octets([0xEE; 64]);
    let issue = envoyer(&depot, &srv, &poste.source, &menteur).await;
    assert!(
        matches!(
            issue.resultat,
            ResultatLot::Invalide {
                seq: Some(3),
                invariant: "INV-INALT-01",
                ..
            }
        ),
        "{:?}",
        issue.resultat
    );
    assert!(issue.accuse.is_none());

    let issue = envoyer(&depot, &srv, &poste.source, &lot[..3]).await;
    let accuse = AccuseReception::depuis_canon(&issue.accuse.unwrap().canon).unwrap();
    assert_eq!(accuse.tete_hash, lot[2].hash);
}

// ------------------------------------------------------------ refus répétés (TECH-JET-01)

/// Un lot invalide renvoyé en boucle n'est conservé et inscrit au JET qu'une fois, même si le lot
/// s'allonge ; un autre contenu fautif reste une nouvelle anomalie.
#[tokio::test]
async fn lot_invalide_renvoye_inscrit_une_seule_fois() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let mut lot = poste.tickets(&mut etat, 1, 3);
    lot[1].signatures.retain(|s| s.alg_id.est_post_quantique());
    for taille in [2, 2, 3, 2, 3] {
        let issue = envoyer(&depot, &srv, &poste.source, &lot[..taille]).await;
        assert!(
            matches!(issue.resultat, ResultatLot::Invalide { seq: Some(2), .. }),
            "{:?}",
            issue.resultat
        );
    }
    assert_eq!(codes(&depot).await, [CodeJet::AnomalieIntegrite]);
    assert_eq!(
        nombre(&depot, "SELECT count(*) FROM fiscal.quarantaine").await,
        1
    );
    // Autre altération du même seq : nouvelle pièce, nouvel événement.
    let dernier = lot[1].canon.len() - 3;
    lot[1].canon[dernier] ^= 1;
    envoyer(&depot, &srv, &poste.source, &lot).await;
    assert_eq!(codes(&depot).await.len(), 2);
    assert_eq!(
        nombre(&depot, "SELECT count(*) FROM fiscal.quarantaine").await,
        2
    );
    // Sans chaîne serveur : même règle.
    for _ in 0..2 {
        depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    }
    assert_eq!(
        nombre(&depot, "SELECT count(*) FROM fiscal.quarantaine").await,
        2
    );
}

/// Un même trou, tant qu'il reste ouvert, n'est inscrit qu'une fois au JET (`TROU_DETECTE`).
#[tokio::test]
async fn trou_persistant_inscrit_une_seule_fois() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 6);
    for debut in [2, 2, 3] {
        let issue = envoyer(&depot, &srv, &poste.source, &lot[debut..]).await;
        assert_eq!(issue.resultat, ResultatLot::Trou { attendu: 1 });
    }
    assert_eq!(codes(&depot).await, [CodeJet::TrouDetecte]);
    // Trou comblé, puis un autre plus loin : nouvel événement.
    envoyer(&depot, &srv, &poste.source, &lot[..2]).await;
    let issue = envoyer(&depot, &srv, &poste.source, &lot[4..]).await;
    assert_eq!(issue.resultat, ResultatLot::Trou { attendu: 3 });
    assert_eq!(
        codes(&depot).await,
        [CodeJet::TrouDetecte, CodeJet::TrouDetecte]
    );
}

// ------------------------------------------------------------ contenu fiscal (MS § 7.2 étape 4)

fn sceller_brut(
    poste: &Poste,
    etat: &tilo_fiscal::chaine::EtatChaine,
    type_enr: TypeEnr,
    champs: Vec<(&str, ValeurCanonique)>,
) -> EnregistrementScelle {
    let mut objet = vec![
        ("t", ValeurCanonique::chaine(type_enr.as_str())),
        ("v", ValeurCanonique::Entier(1)),
    ];
    objet.extend(champs);
    let canon = canon::encoder(&ValeurCanonique::objet(objet)).unwrap();
    // À la main : `EtatChaine::sceller` refuse un JET hors catalogue, un poste plus récent non.
    let en_tete = etat.preparer(type_enr, &poste.politique).unwrap();
    let hash = hash_enregistrement(&en_tete, &canon).unwrap();
    let signataires: [&dyn Signataire; 2] = [&poste.pq, &poste.cl];
    let signatures = signataires
        .iter()
        .map(|s| {
            let role = RoleSignature::Emetteur;
            let tbs = message_a_signer(
                en_tete.source_id.mode(),
                s.alg_id(),
                &s.key_id(),
                role,
                en_tete.hash_alg,
                &hash,
                &en_tete.politique_id,
            )
            .unwrap();
            SignatureEnregistrement {
                alg_id: s.alg_id(),
                key_id: s.key_id(),
                role,
                valeur: s.signer(&tbs).unwrap(),
            }
        })
        .collect();
    EnregistrementScelle {
        en_tete,
        canon,
        hash,
        signatures,
    }
}

/// Un ticket correctement signé mais au canon hors schéma ou incohérent est refusé (INV-04).
#[tokio::test]
async fn ticket_hors_schema_refuse() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let etat = poste.enroler(&depot).await;
    let factice = sceller_brut(
        &poste,
        &etat,
        TypeEnr::TICKET,
        vec![("numero", ValeurCanonique::Entier(1))],
    );
    // Total TTC faux dans un canon par ailleurs bien formé.
    let valeur = canon::decoder(&ticket(&poste.source, 1)).unwrap();
    let ValeurCanonique::Objet(mut m) = valeur else {
        panic!()
    };
    let ValeurCanonique::Objet(totaux) = m.get_mut("totaux").unwrap() else {
        panic!()
    };
    totaux.insert("ttc".to_owned(), ValeurCanonique::Entier(1));
    let faux = etat
        .sceller(
            TypeEnr::TICKET,
            canon::encoder(&ValeurCanonique::Objet(m)).unwrap(),
            &poste.politique,
            &[&poste.pq, &poste.cl],
        )
        .unwrap();
    for enr in [factice, faux] {
        let issue = envoyer(&depot, &srv, &poste.source, &[enr]).await;
        assert!(
            matches!(
                issue.resultat,
                ResultatLot::Invalide {
                    seq: Some(1),
                    invariant: "INV-04",
                    ..
                }
            ),
            "{:?}",
            issue.resultat
        );
    }
    let tete = depot.tete(&poste.source).await.unwrap().unwrap();
    assert_eq!((tete.dernier_seq, tete.bloquee), (0, false));
}

/// Type ou code JET inconnu de cette version, mais bien signé : refusé et conservé, sans être
/// qualifié d'altération (ni `ANOMALIE_INTEGRITE`, ni blocage) ; accepté après mise à jour.
#[tokio::test]
async fn type_ou_code_inconnu_n_est_pas_une_alteration() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let poste = Poste::nouveau("P-E01-P03");
    let etat = poste.enroler(&depot).await;
    let futur = sceller_brut(
        &poste,
        &etat,
        TypeEnr::nouveau("TYPE_FUTUR").unwrap(),
        vec![],
    );
    let jet = sceller_brut(
        &poste,
        &etat,
        TypeEnr::JET,
        vec![("code", ValeurCanonique::chaine("CODE_FUTUR"))],
    );
    for enr in [&futur, &futur, &jet] {
        let issue = envoyer(&depot, &srv, &poste.source, std::slice::from_ref(enr)).await;
        assert!(
            matches!(
                issue.resultat,
                ResultatLot::NonPrisEnCharge { seq: Some(1), .. }
            ),
            "{:?}",
            issue.resultat
        );
    }
    assert!(
        codes(&depot).await.is_empty(),
        "aucune anomalie d'intégrité"
    );
    assert_eq!(
        nombre(
            &depot,
            "SELECT count(*) FROM fiscal.quarantaine WHERE motif_code = 'NON_PRIS_EN_CHARGE'"
        )
        .await,
        2
    );
    assert!(!depot.tete(&poste.source).await.unwrap().unwrap().bloquee);

    // Le même code inconnu, mais mal signé, reste une altération.
    let mut altere = jet;
    altere.signatures.truncate(1);
    let issue = envoyer(&depot, &srv, &poste.source, &[altere]).await;
    assert!(matches!(issue.resultat, ResultatLot::Invalide { .. }));
}

// ------------------------------------------------------------ clôtures (CL § 9)

pub(crate) async fn enroler_banc(depot: &DepotPg, b: &Banc<Reel>) {
    depot
        .enroler(&Enrolement {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: b.source.clone(),
            libelle: "Caisse 1".to_owned(),
            spki_pq: b.pq.spki_der().to_vec(),
            spki_cl: b.cl.spki_der().to_vec(),
            source_precedente: None,
        })
        .await
        .unwrap();
}

pub(crate) fn journee(b: &mut Banc<Reel>, jour: tilo_fiscal::temps::DateMetier, ventes: usize) {
    for _ in 0..ventes {
        let v = vente_demo(&[reglement("CB", 1524)]);
        let ctx = b.contexte(jour, None);
        b.vendre(&v, &ctx);
    }
    b.z(jour);
}

/// Exercice complet (Z, M différées, A), découpé en lots de toutes tailles : tout est recalculé et
/// accepté, y compris quand la couverture ou les clôtures incluses sont déjà en base.
#[tokio::test]
async fn clotures_saines_acceptees_quel_que_soit_le_decoupage() {
    for taille in [1_usize, 2, 5, 100] {
        let Some((depot, _)) = base_neuve().await else {
            return;
        };
        let srv = serveur(&depot).await;
        let mut b = Banc::<Reel>::avec_exercice(
            "P-E01-P01",
            d(2027, 1, 4),
            Exercice {
                id: "2027".to_owned(),
                debut: d(2027, 1, 1),
                fin: d(2027, 2, 28),
            },
        );
        enroler_banc(&depot, &b).await;
        journee(&mut b, d(2027, 1, 4), 2);
        journee(&mut b, d(2027, 1, 5), 1);
        b.m(d(2027, 2, 1));
        journee(&mut b, d(2027, 2, 1), 1);
        b.m(d(2027, 3, 1));
        b.a(d(2027, 3, 1));
        b.verifier_clotures();
        for lot in b.enregistrements.chunks(taille) {
            let issue = envoyer(&depot, &srv, &b.source, lot).await;
            assert!(
                matches!(issue.resultat, ResultatLot::Accepte { .. }),
                "taille {taille} : {:?}",
                issue.resultat
            );
        }
    }
}

/// Z correctement signé mais aux totaux faux : refusé (422), quarantaine, JET
/// `ANOMALIE_INTEGRITE` puis `SOURCE_BLOQUEE`, source bloquée (CL § 9).
#[tokio::test]
async fn z_incoherent_refuse_et_source_bloquee() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = serveur(&depot).await;
    let mut b = Banc::<Reel>::nouveau("P-E01-P01", d(2027, 1, 4));
    enroler_banc(&depot, &b).await;
    journee(&mut b, d(2027, 1, 4), 2);
    let ventes = b.enregistrements[..2].to_vec();
    let avant_z = {
        let mut e = tilo_fiscal::chaine::EtatChaine::depuis_genese(b.source.clone(), b.genese);
        for v in &ventes {
            e.avancer(v, &b.politique).unwrap();
        }
        e
    };
    envoyer(&depot, &srv, &b.source, &ventes).await;

    // Un logiciel altéré minore le grand total perpétuel et re-signe.
    let mut faux = ClotureScellee::depuis_enregistrement(&b.enregistrements[2])
        .unwrap()
        .cloture;
    faux.perpetuel.ttc -= 100;
    faux.perpetuel.ht -= 100;
    let z = avant_z
        .sceller(
            TypeEnr::CLOTURE,
            canon::encoder(&faux.en_valeur()).unwrap(),
            &b.politique,
            &b.signataires(),
        )
        .unwrap();
    let issue = envoyer(&depot, &srv, &b.source, &[z]).await;
    match &issue.resultat {
        ResultatLot::Invalide { seq, invariant, .. } => {
            assert_eq!((*seq, *invariant), (Some(3), "INV-CLO-04"));
        }
        autre => panic!("{autre:?}"),
    }
    assert_eq!(
        codes(&depot).await,
        [CodeJet::AnomalieIntegrite, CodeJet::SourceBloquee]
    );
    let tete = depot.tete(&b.source).await.unwrap().unwrap();
    assert_eq!((tete.dernier_seq, tete.bloquee), (2, true));
    assert_eq!(
        envoyer(&depot, &srv, &b.source, &b.enregistrements[2..])
            .await
            .resultat,
        ResultatLot::SourceBloquee
    );
}

// ------------------------------------------------------------ base (LEG-INALT-01, INA § 3.3)

/// Toute table ordinaire ou partition du schéma `fiscal` refuse `TRUNCATE`, même au propriétaire
/// (une future partition sans trigger fait échouer ce test).
#[tokio::test]
async fn truncate_refuse_sur_chaque_partition() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'fiscal' AND c.relkind IN ('r', 'p') ORDER BY 1",
    )
    .fetch_all(depot.pool())
    .await
    .unwrap();
    assert!(
        tables
            .iter()
            .any(|t| t == "enregistrement_transaction_defaut")
    );
    let mut admises = Vec::new();
    for t in &tables {
        let mut tx = proprio.begin().await.unwrap();
        // Nom lu dans le catalogue de la base de test.
        let r = sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE fiscal.{t} CASCADE")))
            .execute(&mut *tx)
            .await;
        if r.is_ok() {
            admises.push(t.clone());
        }
        tx.rollback().await.unwrap();
    }
    assert!(admises.is_empty(), "TRUNCATE admis sur {admises:?}");
}

/// Un enregistrement scellé ne reçoit après coup ni seconde ligne, ni signature d'émetteur, et sa
/// ligne reprend exactement l'index de chaîne.
#[tokio::test]
async fn ajout_tardif_a_un_enregistrement_scelle_refuse() {
    let Some((depot, url)) = base_neuve().await else {
        return;
    };
    let proprio = proprietaire(&url).await;
    let poste = Poste::nouveau("P-E01-P03");
    let mut etat = poste.enroler(&depot).await;
    let lot = poste.tickets(&mut etat, 1, 2);
    depot.ingerer_lot(&poste.source, &lot, b"{}").await.unwrap();
    const COLONNES: &str = "source_id, seq, classe, mois, type_enr, num_doc, hash_alg, canon_v, \
                            politique_id, prev_hash, prev_type_hash, hash, canon";
    let seconde_ligne = format!(
        "INSERT INTO fiscal.enregistrement ({COLONNES}) SELECT source_id, seq, classe, \
         DATE '2031-01-01', type_enr, num_doc, hash_alg, canon_v, politique_id, prev_hash, \
         prev_type_hash, hash, canon FROM fiscal.enregistrement WHERE seq = 1"
    );
    let signature = "INSERT INTO fiscal.signature (source_id, seq, idx, role, alg_id, key_id, \
                     valeur) SELECT source_id, seq, 2, role, alg_id, key_id, valeur \
                     FROM fiscal.signature WHERE seq = 2 AND idx = 0"
        .to_owned();
    let sursignature = signature.replace("2, role", "2, 'TEMOIN'");
    for sql in [seconde_ligne, signature, sursignature] {
        let r = sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(&proprio)
            .await;
        assert!(r.is_err(), "doit être refusé : {sql}");
    }
}
