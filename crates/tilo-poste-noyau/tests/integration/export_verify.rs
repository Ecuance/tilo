// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Bout en bout de l'export de contrôle du poste (archivage.md § 5, § 14 ; MS § 10.6) : scénario
//! réel (référentiel appliqué, ventes, annulation, retour, mouvement d'espèces, impression,
//! duplicatas, fermeture de session, Z), export par `tilo-store-local`, vérification complète par
//! `tilo-verify` (code 0) ; puis falsifications ciblées détectées par les contrôles par type :
//! montant d'un ticket modifié, Z incohérent re-scellé, duplicata supprimé et chaîne re-scellée
//! (initié disposant des clés : seuls les contrôles métier le détectent).
//! Exigences : INV-04, INV-INALT-04, INV-INALT-06, INV-CLO-01 à 14, LEG-TICKET-04, D-CAT-20,
//! CLAUDE.md règle 7.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::commun;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use commun::*;
use tilo_api_types::EnregistrementDto;
use tilo_fiscal::chaine::{
    EnregistrementScelle, EtatChaine, ParametresGenese, TeteAttendue, genese,
};
use tilo_fiscal::cloture::ClotureCanonV1;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::export::{self, JeuExporte, document_ancre_sources};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::impression::{ImpressionCanonV1, NatureImpression};
use tilo_fiscal::jet::{CodeJet, EvenementJet, sceller_evenement};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::referentiel::PublicationJeu;
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::ipc::{ComptageDto, CoupureDto, LigneRetourDto, NatureMouvementDto};
use tilo_poste_noyau::{CatalogueReferentiel, JeuSignataires};
use tilo_referentiel::exemple::catalogue_test;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_store_local::{CacheReferentiel, ComplementsExport, OptionsOuverture, StoreLocal};
use tilo_sync::referentiel::JeuTelecharge;
use tilo_verify::lecture::Fichiers;
use tilo_verify::rapport::Rapport;
use tilo_verify::verification::{Options, verifier_export};

const SERVEUR: &str = "SRV-E01";

/// Serveur de test : chaîne `SRV-E01` en mémoire, publication du catalogue de test.
struct Serveur {
    source: SourceId,
    pq: SignataireMlDsa87,
    cl: SignataireEcdsaP384,
}

impl Serveur {
    fn nouveau() -> Self {
        Serveur {
            source: SourceId::nouveau(SERVEUR).unwrap(),
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
        }
    }

    fn cles(&self) -> Vec<CleVerification> {
        vec![
            CleVerification::depuis_signataire(&self.pq, Some(self.source.clone())),
            CleVerification::depuis_signataire(&self.cl, Some(self.source.clone())),
        ]
    }

    fn trousseau(&self) -> Trousseau {
        let mut t = Trousseau::new();
        for c in self.cles() {
            t.ajouter(c).unwrap();
        }
        t
    }

    /// Publie le jeu de l'établissement E01 (JET `REFERENTIEL_PUBLIE`, premier de la chaîne).
    fn publier(&self) -> JeuTelecharge {
        let date = d(2027, 1, 4);
        let t = Horodatage::depuis_rfc3339("2027-01-04T07:00:00.000Z").unwrap();
        let versions = catalogue_test().unwrap().versions_scellees().unwrap();
        let jeu = JeuCatalogue::construire(versions)
            .unwrap()
            .pour_etablissement("E01", t.ms_unix(), date)
            .unwrap();
        let (bascules, nb_bascules) = jeu.bascules_futures(t.ms_unix(), date);
        let nb = u64::try_from(jeu.versions().len()).unwrap();
        let details = PublicationJeu {
            perimetre: "POSTE".to_owned(),
            etablissement: "E01".to_owned(),
            jeu_hash: jeu.jeu_hash(),
            jeu_precedent: None,
            nb_versions: nb,
            nb_nouvelles: nb,
            bascules_futures: bascules,
            bascules_futures_nb: nb_bascules,
            auteur: None,
            version_logicielle_min: None,
        };
        let mut ev = EvenementJet::nouveau(
            CodeJet::ReferentielPublie,
            t,
            date,
            self.source.clone(),
            "Serveur de test",
            version("0.1.0"),
        );
        for (k, v) in details.details().unwrap() {
            ev = ev.avec_detail(k, v);
        }
        let g = genese(&ParametresGenese {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: self.source.clone(),
            key_id_pq: self.pq.key_id(),
            key_id_cl: self.cl.key_id(),
            tete_source_precedente: None,
        })
        .unwrap();
        let etat = EtatChaine::depuis_genese(self.source.clone(), g);
        let signataires: [&dyn Signataire; 2] = [&self.pq, &self.cl];
        let publication = sceller_evenement(
            &etat,
            &ev,
            &PolitiqueVerification::pol_fr_2027_1(),
            &signataires,
        )
        .unwrap();
        JeuTelecharge {
            publication,
            details,
            manifeste: jeu.manifeste().unwrap(),
            canons: jeu.canons(),
        }
    }
}

fn parametres_vente() -> ParametresVente {
    use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
    ParametresVente {
        etablissement: "E01".to_owned(),
        territoire: TerritoireTva::Metropole,
        regime_defaut: RegimeConsommation::SurPlace,
        canal: Canal::Caisse,
    }
}

/// Journée complète du poste réel P-E01-P01.
fn scenario(b: &Banc, srv: &Serveur) {
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    let catalogue = CatalogueReferentiel::nouveau(parametres_vente());
    p.appliquer_referentiel(&catalogue, &srv.trousseau(), &srv.publier())
        .unwrap();
    p.ouvrir_session(fond()).unwrap();

    p.ajouter_ligne("CAFE", 2000).unwrap();
    let v1 = p.valider(&[esp(500)]).unwrap();
    p.ajouter_ligne("BIERE", 1000).unwrap();
    let v2 = p.valider(&[cb(500)]).unwrap();
    p.ajouter_ligne("CAFE", 1000).unwrap();
    let v3 = p.valider(&[esp(250)]).unwrap();

    p.annuler(&v2.numero, "ERREUR_SAISIE", None).unwrap();
    let lignes = [LigneRetourDto {
        num: 1,
        quantite_milli: 1000,
    }];
    p.retourner(&v1.numero, &lignes, &[esp(-250)], "RETOUR", None)
        .unwrap();
    p.mouvement_especes(NatureMouvementDto::Prelevement, 2000, "COFFRE", None, None)
        .unwrap();

    // Original puis deux duplicatas (rang 1, 2) de la vente 3.
    p.imprimer(&v3.numero).unwrap();
    p.duplicata(&v3.numero, "CLIENT").unwrap();
    // Dès le 2e duplicata, un responsable est exigé (D-INA-06).
    p.deconnecter().unwrap();
    p.connecter("RESP-1", "9999").unwrap();
    p.duplicata(&v3.numero, "perte du ticket").unwrap();

    // Espèces attendues : 100 € + 5 € + 2,50 € − 2,50 € − 20 € = 85 €.
    b.regler(d(2027, 1, 4), 19, 0);
    p.fermer_session(
        ComptageDto {
            coupures: vec![
                CoupureDto {
                    valeur: 2000,
                    nombre: 4,
                },
                CoupureDto {
                    valeur: 500,
                    nombre: 1,
                },
            ],
            autres: BTreeMap::from([("CB".to_owned(), 0)]),
        },
        None,
    )
    .unwrap();
    b.regler(d(2027, 1, 4), 20, 0);
    p.cloture_z(None).unwrap();
    p.arreter().unwrap();
}

/// Export de la base réelle du poste (le noyau est arrêté) avec ses compléments : clés du
/// serveur, publication citée et jeu appliqué (relus du cache du référentiel).
fn exporter(b: &Banc, srv: &Serveur, vers: &Path) {
    let source = SourceId::nouveau(POSTE).unwrap();
    let store =
        StoreLocal::ouvrir(&b.chemin(POSTE), Mode::Reel, OptionsOuverture::default()).unwrap();
    let cache =
        CacheReferentiel::ouvrir(&b.dir.path().join(CacheReferentiel::nom_fichier(&source)))
            .unwrap();
    let mut complements = ComplementsExport {
        cles: srv.cles(),
        ..ComplementsExport::default()
    };
    for a in cache.applications().unwrap() {
        let j = cache.charger(&a.jeu_hash).unwrap().unwrap();
        let dto: EnregistrementDto = serde_json::from_slice(&j.publication).unwrap();
        complements
            .pieces
            .push(EnregistrementScelle::try_from(&dto).unwrap());
        complements.jeux.push(JeuExporte {
            jeu_hash: Empreinte512::depuis_tranche(&j.jeu_hash).unwrap(),
            manifeste: j.manifeste,
            versions: j.canons,
        });
    }
    let resume = store.exporter_controle(vers, &complements).unwrap();
    assert_eq!((resume.sources, resume.pieces, resume.jeux), (1, 1, 1));
    // Un export existant n'est jamais écrasé.
    assert!(store.exporter_controle(vers, &complements).is_err());
}

/// Ancre de confiance remise hors export : empreintes des clés du poste et du serveur.
fn ecrire_ancre(b: &Banc, srv: &Serveur, chemin: &Path) {
    let poste = SourceId::nouveau(POSTE).unwrap();
    let mut cles = vec![
        CleVerification::depuis_signataire(b.signataires.pq(), Some(poste.clone())),
        CleVerification::depuis_signataire(b.signataires.cl(), Some(poste)),
    ];
    cles.extend(srv.cles());
    std::fs::write(chemin, document_ancre_sources(&cles)).unwrap();
}

fn verifier(dir: &Path, ancre: &Path, tete: &EnregistrementScelle) -> Rapport {
    let mut f = Fichiers::depuis_repertoire(dir).unwrap();
    f.ancre = Some(ancre.to_path_buf());
    let export = f.lire().unwrap();
    let tetes = BTreeMap::from([(
        tete.en_tete.source_id.clone(),
        TeteAttendue {
            seq: tete.en_tete.seq,
            hash: tete.hash,
        },
    )]);
    verifier_export(
        &export,
        &Options {
            tetes,
            exiger_tete: true,
        },
    )
    .unwrap()
}

fn codes(r: &Rapport) -> BTreeSet<&'static str> {
    r.sources
        .iter()
        .flat_map(|s| s.anomalies.iter())
        .chain(r.pieces.anomalies.iter())
        .chain(r.anomalies_generales.iter())
        .map(|a| a.code)
        .collect()
}

/// Copie d'un export dont la chaîne du poste est remplacée.
fn copie_avec(origine: &Path, vers: &Path, chaine: &[EnregistrementScelle]) {
    for relatif in [
        "sources.json",
        "trousseau.json",
        export::chemins::PIECES,
        export::chemins::PIECES_SIGNATURES,
        export::chemins::JEUX,
    ] {
        let cible = vers.join(relatif);
        std::fs::create_dir_all(cible.parent().unwrap()).unwrap();
        std::fs::copy(origine.join(relatif), cible).unwrap();
    }
    let (e, s) = export::jsonl(chaine).unwrap();
    std::fs::write(vers.join(export::chemins::ENREGISTREMENTS), e).unwrap();
    std::fs::write(vers.join(export::chemins::SIGNATURES), s).unwrap();
}

/// Re-scelle la chaîne à partir de l'indice `depuis` avec les canons donnés, avec les clés du
/// poste (initié disposant des clés : la chaîne reste cryptographiquement valide).
fn resceller(
    b: &Banc,
    chaine: &[EnregistrementScelle],
    depuis: usize,
    suite: Vec<(TypeEnr, Vec<u8>)>,
) -> Vec<EnregistrementScelle> {
    let politique = PolitiqueVerification::pol_fr_2027_1();
    let source = chaine[0].en_tete.source_id.clone();
    let mut etat = EtatChaine::depuis_genese(source, chaine[0].en_tete.prev_hash);
    let mut sortie = Vec::new();
    for e in &chaine[..depuis] {
        etat.avancer(e, &politique).unwrap();
        sortie.push(e.clone());
    }
    let signataires: [&dyn Signataire; 2] = [b.signataires.pq(), b.signataires.cl()];
    for (t, canon) in suite {
        let e = etat.sceller(t, canon, &politique, &signataires).unwrap();
        etat.avancer(&e, &politique).unwrap();
        sortie.push(e);
    }
    sortie
}

fn suite_originale(chaine: &[EnregistrementScelle]) -> Vec<(TypeEnr, Vec<u8>)> {
    chaine
        .iter()
        .map(|e| (e.en_tete.type_enr.clone(), e.canon.clone()))
        .collect()
}

// LEG-DATA-04, TECH-ACCES-01 : export intégral contrôlé par le vérificateur autonome.
#[test]
fn export_du_poste_verifie_puis_falsifications_detectees() {
    let b = Banc::nouveau();
    let srv = Serveur::nouveau();
    scenario(&b, &srv);
    let chaine = b.relire(POSTE);
    let tete = chaine.last().unwrap().clone();

    let racine = tempfile::tempdir().unwrap();
    let dir: PathBuf = racine.path().join("export");
    exporter(&b, &srv, &dir);
    let ancre = racine.path().join("ancre-externe.json");
    ecrire_ancre(&b, &srv, &ancre);

    // 1. Export authentique : conforme (code 0), tous les types contrôlés.
    let r = verifier(&dir, &ancre, &tete);
    assert_eq!(r.code_sortie(), 0, "{}", r.en_texte());
    assert_eq!(r.nb_anomalies, 0);
    for t in [
        "TICKET",
        "CLOTURE",
        "SESSION_OUVERTURE",
        "SESSION_FERMETURE",
        "MOUVEMENT_ESPECES",
        "IMPRESSION",
        "JET",
        "REFERENTIEL_JEU",
    ] {
        assert!(
            r.controles_par_type.get(t).is_some_and(|c| c.examines > 0),
            "type {t} non contrôlé : {:?}",
            r.controles_par_type
        );
    }
    assert_eq!(r.pieces.nb_pieces, 1);
    assert!(r.en_texte().contains("CHAÎNES INTÈGRES"));

    // 2. Montant d'un ticket modifié dans l'export (sans re-scellement) : altération détectée par
    //    le hash, et incohérence interne du ticket (INV-04) par le contrôle par type.
    let fals = racine.path().join("montant");
    let mut lignes: Vec<String> =
        std::fs::read_to_string(dir.join(export::chemins::ENREGISTREMENTS))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
    let i = lignes
        .iter()
        .position(|l| l.contains("\"type_enr\":\"TICKET\"") && l.contains("BIERE"))
        .unwrap();
    assert!(lignes[i].contains("\"ttc\":500,"));
    lignes[i] = lignes[i].replacen("\"ttc\":500,", "\"ttc\":510,", 1);
    copie_avec(&dir, &fals, &chaine);
    std::fs::write(
        fals.join(export::chemins::ENREGISTREMENTS),
        lignes.join("\n") + "\n",
    )
    .unwrap();
    let r = verifier(&fals, &ancre, &tete);
    assert_eq!(r.code_sortie(), 1);
    let c = codes(&r);
    assert!(c.contains("HASH_INCORRECT"), "{c:?}");
    assert!(c.contains("TICKET_INCOHERENT"), "{c:?}");

    // 3. Z incohérent (grand total perpétuel gonflé), chaîne re-scellée avec les clés du poste :
    //    aucune anomalie cryptographique, le recalcul normatif du Z le détecte (INV-CLO-04).
    let iz = chaine
        .iter()
        .position(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        .unwrap();
    let mut z = ClotureCanonV1::depuis_canon(&chaine[iz].canon).unwrap();
    z.perpetuel.ttc += 100;
    let mut suite = suite_originale(&chaine[iz..]);
    suite[0].1 = z.canoniser().unwrap();
    let forgee = resceller(&b, &chaine, iz, suite);
    let fals = racine.path().join("z");
    copie_avec(&dir, &fals, &forgee);
    let r = verifier(&fals, &ancre, forgee.last().unwrap());
    assert_eq!(r.code_sortie(), 1, "{}", r.en_texte());
    let c = codes(&r);
    assert!(c.contains("CLOTURE_INCOHERENTE"), "{c:?}");
    for crypto in ["HASH_INCORRECT", "SIGNATURE_INVALIDE", "CHAINAGE_ROMPU"] {
        assert!(!c.contains(crypto), "{crypto} inattendu : {c:?}");
    }

    // 4. Duplicata n° 1 supprimé avec son miroir, chaîne re-scellée : le duplicata n° 2 n'a plus
    //    de prédécesseur (LEG-TICKET-04) ; le Z ne correspond plus à sa couverture.
    let id = chaine
        .iter()
        .position(|e| {
            e.en_tete.type_enr == TypeEnr::IMPRESSION
                && ImpressionCanonV1::depuis_enregistrement(e).unwrap().nature
                    == NatureImpression::Duplicata
        })
        .unwrap();
    assert_eq!(chaine[id + 1].en_tete.type_enr, TypeEnr::JET);
    let forgee = resceller(&b, &chaine, id, suite_originale(&chaine[id + 2..]));
    let fals = racine.path().join("duplicata");
    copie_avec(&dir, &fals, &forgee);
    let r = verifier(&fals, &ancre, forgee.last().unwrap());
    assert_eq!(r.code_sortie(), 1, "{}", r.en_texte());
    let c = codes(&r);
    assert!(c.contains("DUPLICATA_NON_CONTIGU"), "{c:?}");
    assert!(c.contains("CLOTURE_INCOHERENTE"), "{c:?}");

    // 5. Jeu de référentiel retiré de l'export : incomplet (code 2), sans anomalie d'intégrité.
    let fals = racine.path().join("sans-jeu");
    copie_avec(&dir, &fals, &chaine);
    std::fs::remove_file(fals.join(export::chemins::JEUX)).unwrap();
    let r = verifier(&fals, &ancre, &tete);
    assert_eq!(r.code_sortie(), 2, "{}", r.en_texte());
    assert_eq!(codes(&r), BTreeSet::from(["REFERENTIEL_JEU_ABSENT"]));
}

/// Z, M (cascade de fin de mois) et A (fin d'exercice) : recalcul de M = Σ Z, A = Σ M et du grand
/// total perpétuel par `tilo-verify` sur l'export (INV-CLO-04, INV-CLO-07, INV-CLO-08).
#[test]
fn export_avec_clotures_mensuelles_et_exercice_conforme() {
    let b = Banc::nouveau();
    let srv = Serveur::nouveau();
    let p = b.demarrer();
    p.connecter("OP-1", "1234").unwrap();
    for (jour, prix) in [
        (d(2027, 1, 4), 250),
        (d(2027, 1, 31), 500),
        (d(2027, 2, 28), 250),
    ] {
        b.regler(jour, 9, 0);
        p.ouvrir_session(fond()).unwrap();
        p.ajouter_ligne(if prix == 250 { "CAFE" } else { "BIERE" }, 1000)
            .unwrap();
        p.valider(&[cb(prix)]).unwrap();
        b.regler(jour, 20, 0);
        p.cloture_z(None).unwrap();
    }
    p.arreter().unwrap();
    drop(p);
    let chaine = b.relire(POSTE);
    let niveaux: Vec<String> = chaine
        .iter()
        .filter(|e| e.en_tete.type_enr == TypeEnr::CLOTURE)
        .map(|e| {
            ClotureCanonV1::depuis_canon(&e.canon)
                .unwrap()
                .niveau
                .code()
                .to_owned()
        })
        .collect();
    assert_eq!(niveaux, ["J", "J", "M", "J", "M", "A"]);

    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    let store =
        StoreLocal::ouvrir(&b.chemin(POSTE), Mode::Reel, OptionsOuverture::default()).unwrap();
    store
        .exporter_controle(&dir, &ComplementsExport::default())
        .unwrap();
    drop(store);
    let ancre = racine.path().join("ancre.json");
    ecrire_ancre(&b, &srv, &ancre);
    let r = verifier(&dir, &ancre, chaine.last().unwrap());
    assert_eq!(r.code_sortie(), 0, "{}", r.en_texte());
    assert_eq!(r.controles_par_type["CLOTURE"].examines, 6);
}
