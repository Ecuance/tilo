// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! PST-04, poste **synchronisé** (ADR 0002, D-INA-10, TECH-NUM-01, MS § 5.5 et § 7.5) : ventes,
//! sauvegarde ancienne restaurée, source figée ; ce que le serveur n'avait pas reçu est transmis,
//! l'administration enrôle le successeur, la vente et la synchronisation reprennent sur lui, et
//! l'export des deux chaînes est accepté par `tilo-verify`. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tilo_fiscal::cloture::Exercice;
use tilo_fiscal::jet::verifier_journal;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::{
    ConfigPoste, DemandeRestauration, DemandeSuccesseur, ErreurNoyau, JeuSignataires, PosteNoyau,
    PredecesseurEnrole, Services, SignatairesLogiciels, SuccesseurEnrole, derniere_sauvegarde,
    designer_successeur, restaurer_poste, source_figee, transmettre_source_figee,
};
use tilo_store_pg::organisation::{
    FicheEtablissement, FichePoste, PerteConstatee, ProfilPoste, Remplacement,
    ValidationOrganisation,
};
use tilo_store_pg::{ChaineServeur, Enrolement};
use tilo_sync::{ClientSync, ConfigSync};

use crate::commun::*;
use crate::noyau_borne_table_pg::{Autorite, SERVEUR, auteur_test, base_neuve};
use crate::noyau_site_journee_pg::verifier;

const SUCCESSEUR: &str = "P-E01-P01B";

fn id(s: &str) -> SourceId {
    SourceId::nouveau(s).unwrap()
}

/// Journée d'essai passée : les accusés du serveur, datés de l'heure réelle, la suivent.
fn config(b: &Banc, source: &str) -> ConfigPoste {
    ConfigPoste {
        exercice: Exercice {
            id: "2026".to_owned(),
            debut: d(2026, 1, 1),
            fin: d(2026, 12, 31),
        },
        mise_en_service: d(2026, 12, 7),
        ..b.config_de(&id(source))
    }
}

fn demande(source: &str, cles: &dyn JeuSignataires) -> Enrolement {
    Enrolement {
        siren: Siren::nouveau("123456789").unwrap(),
        source_id: id(source),
        libelle: "Caisse 1".to_owned(),
        spki_pq: cles.pq().spki_der().to_vec(),
        spki_cl: cles.cl().spki_der().to_vec(),
        source_precedente: None,
    }
}

/// Heure réelle, comme les accusés qui précèdent dans la chaîne du serveur.
fn maintenant() -> Horodatage {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    Horodatage::depuis_ms_unix(i64::try_from(ms).unwrap()).unwrap()
}

fn ouvrir(p: &PosteNoyau) {
    p.connecter("OP-1", "1234").unwrap();
    p.ouvrir_session(fond()).unwrap();
}

fn vendre(p: &PosteNoyau) -> String {
    p.ajouter_ligne("CAFE", 1000).unwrap();
    p.valider(&[cb(250)]).unwrap().numero
}

/// Synchronise jusqu'à ce que tout soit acquitté, puis arrête la tâche.
async fn synchroniser(p: &PosteNoyau, client: ClientSync) {
    let tache = p.demarrer_synchronisation(client, Duration::from_millis(50));
    let debut = Instant::now();
    loop {
        let e = p.etat().unwrap();
        if e.en_ligne && e.en_attente_sync == 0 {
            break;
        }
        assert!(debut.elapsed() < Duration::from_secs(60), "{e:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tache.arreter().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn poste_synchronise_restaure_puis_remplace_par_son_successeur() {
    let Some(depot) = base_neuve("_9").await else {
        return;
    };
    let depot = Arc::new(depot);
    let b = Banc::nouveau();
    let (pq, cl) = (
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
    );
    let trousseau = || {
        let mut t = Trousseau::new();
        for cle in [
            CleVerification::depuis_signataire(&pq, Some(id(SERVEUR))),
            CleVerification::depuis_signataire(&cl, Some(id(SERVEUR))),
        ] {
            t.ajouter(cle).unwrap();
        }
        t
    };
    let (trousseau_ancien, trousseau_neuf) = (trousseau(), trousseau());
    let srv = Arc::new(
        ChaineServeur::nouvelle(
            id(SERVEUR),
            "Serveur de test",
            Siren::nouveau("123456789").unwrap(),
            pq,
            cl,
            version("0.1.0"),
        )
        .unwrap(),
    );
    depot.enroler_serveur(&srv).await.unwrap();
    let validateurs = ["RESP-1".to_owned(), "RESP-2".to_owned()];
    let validation = ValidationOrganisation::Validateurs(&validateurs);
    let instant = |t: &str| Horodatage::depuis_rfc3339(t).unwrap();
    depot
        .creer_etablissement(
            &srv,
            &FicheEtablissement {
                code: "E01".to_owned(),
                enseigne: "Essai".to_owned(),
                adresse: "1 rue du Test".to_owned(),
                siret: None,
                territoire_tva: "METROPOLE".to_owned(),
                regime_conso_defaut: "SUR_PLACE".to_owned(),
                fuseau: "Europe/Paris".to_owned(),
            },
            &auteur_test(),
            validation,
            instant("2026-12-07T06:00:00.000Z"),
        )
        .await
        .unwrap();
    let fiche = |code: &str| FichePoste {
        etablissement: "E01".to_owned(),
        code: code.to_owned(),
        libelle: "Caisse 1".to_owned(),
        profil: ProfilPoste::Salle,
    };
    depot
        .enroler_poste(
            &srv,
            &fiche("P01"),
            &demande(POSTE, b.signataires.as_ref()),
            &auteur_test(),
            validation,
            instant("2026-12-07T06:01:00.000Z"),
        )
        .await
        .unwrap();

    // Serveur réel en mTLS ; un certificat par source.
    let (ca_serveur, ca_postes) = (
        Autorite::nouvelle("CA serveur"),
        Autorite::nouvelle("CA postes"),
    );
    let (chaine, cle) = ca_serveur.emettre(SERVEUR, vec!["127.0.0.1".to_owned()]);
    let tls = Arc::new(tilo_tls::config_serveur(chaine, cle, ca_postes.racines()).unwrap());
    let ecouteur = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", ecouteur.local_addr().unwrap());
    let routeur = tilo_serveur::routeur(tilo_serveur::EtatServeur {
        depot: depot.clone(),
        serveur: srv.clone(),
        exiger_mtls: true,
    });
    let _srv = tokio::spawn(async move {
        tilo_serveur::tls::servir(ecouteur, tls, routeur, std::future::pending())
            .await
            .unwrap();
    });
    let client = |source: &str, t: Trousseau| {
        let (chaine, cle) = ca_postes.emettre(source, Vec::new());
        let tls = tilo_tls::config_client(ca_serveur.racines(), chaine, cle).unwrap();
        let mut c = ConfigSync::nouvelle(&url, id(SERVEUR), t);
        c.tentatives_max = 1;
        c.taille_lot = 3;
        ClientSync::nouveau(c, tls).unwrap()
    };
    let tete = async |s: &str| depot.tete(&id(s)).await.unwrap().unwrap();

    // Une vente synchronisée ; puis, hors ligne, une vente sauvegardée et une vente perdue.
    b.regler(d(2026, 12, 7), 9, 0);
    let p = PosteNoyau::demarrer(config(&b, POSTE), b.services()).unwrap();
    ouvrir(&p);
    vendre(&p);
    synchroniser(&p, client(POSTE, trousseau_ancien.clone())).await;
    let recu = tete(POSTE).await;
    let sauvegardee = vendre(&p);
    p.sauvegarder(None).unwrap();
    let perdue = vendre(&p);
    drop(p);
    std::fs::write(b.chemin(POSTE), b"perdue").unwrap();
    let rep = b.dir.path();
    let services = b.services();
    restaurer_poste(
        &DemandeRestauration {
            repertoire: rep,
            source: &id(POSTE),
            sauvegarde: &derniere_sauvegarde(rep, &id(POSTE)).unwrap(),
            plancher: &[],
            accepte_plancher_inconnu: false,
            maintenant_ms: 42,
        },
        services.authentificateur.as_ref(),
        "RESP-1",
        "9999",
    )
    .unwrap();
    assert!(matches!(
        PosteNoyau::demarrer(config(&b, POSTE), b.services()),
        Err(ErreurNoyau::SourceFigee { .. })
    ));

    // La source figée transmet ce que le serveur n'avait pas reçu, sans rien ajouter à sa chaîne.
    let avant = b.relire(POSTE);
    let figee = || source_figee(rep, &id(POSTE)).unwrap().unwrap();
    assert!(figee().non_transmis(rep) > 0);
    let c = client(POSTE, trousseau_ancien);
    transmettre_source_figee(rep, &id(POSTE), &c).await.unwrap();
    let bilan = transmettre_source_figee(rep, &id(POSTE), &c).await.unwrap();
    assert_eq!(bilan.lots, 0, "rejouable, sans rien renvoyer");
    assert_eq!(figee().non_transmis(rep), 0);
    assert_eq!(b.relire(POSTE), avant);
    let ancienne = tete(POSTE).await;
    assert!(ancienne.dernier_seq > recu.dernier_seq);
    assert_eq!(ancienne.dernier_hash, avant.last().unwrap().hash);

    // L'administration enrôle le successeur et constate la perte.
    let cles = Arc::new(SignatairesLogiciels::generer().unwrap());
    let mut d_neuf = demande(SUCCESSEUR, cles.as_ref());
    d_neuf.source_precedente = Some((id(POSTE), ancienne.dernier_hash));
    depot
        .remplacer_poste(
            &srv,
            &fiche("P01B"),
            &d_neuf,
            &Remplacement {
                motif: "Sauvegarde ancienne restaurée".to_owned(),
                responsable: "Bob".to_owned(),
                perte: Some(PerteConstatee {
                    jusqu_a_seq: None,
                    estimations: "un ticket de 2,50 € (relevé TPE)".to_owned(),
                }),
            },
            &auteur_test(),
            validation,
            maintenant(),
        )
        .await
        .unwrap();
    designer_successeur(
        &DemandeSuccesseur {
            repertoire: rep,
            source: &id(POSTE),
            maintenant_ms: 43,
            enrole: Some(SuccesseurEnrole {
                source: &id(SUCCESSEUR),
                predecesseur: &PredecesseurEnrole {
                    source_id: POSTE.to_owned(),
                    seq: ancienne.dernier_seq,
                    hash: ancienne.dernier_hash.en_hex(),
                    motif: "Sauvegarde ancienne restaurée".to_owned(),
                    responsable: "Bob".to_owned(),
                    dernier_z: None,
                },
            }),
        },
        services.authentificateur.as_ref(),
        "RESP-1",
        "9999",
    )
    .unwrap();

    // Vente, Z et synchronisation sur le successeur : même genèse au poste et au serveur.
    b.regler(d(2026, 12, 7), 12, 0);
    let services = Services {
        signataires: cles,
        ..b.services()
    };
    let p = PosteNoyau::demarrer(config(&b, SUCCESSEUR), services).unwrap();
    ouvrir(&p);
    let neuve = vendre(&p);
    assert!(neuve != sauvegardee && neuve != perdue, "{neuve}");
    p.cloture_z(None).unwrap();
    synchroniser(&p, client(SUCCESSEUR, trousseau_neuf)).await;
    let locale = p.etat().unwrap().reel.tete.seq;
    p.arreter().unwrap();
    drop(p);
    assert_eq!(tete(SUCCESSEUR).await.dernier_seq, locale);
    assert_eq!(tete(POSTE).await.dernier_seq, ancienne.dernier_seq);
    assert_eq!(verifier_journal(&b.relire(SUCCESSEUR), 120_000), vec![]);

    // Contrôle : les deux chaînes et celle du serveur, acceptées par tilo-verify.
    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let resume = depot.exporter_controle(&dir).await.unwrap();
    assert_eq!(resume.sources, 3);
    let rapport = verifier(racine.path(), &dir, &dir);
    assert_eq!(rapport.code_sortie(), 0, "{}", rapport.en_texte());
}
