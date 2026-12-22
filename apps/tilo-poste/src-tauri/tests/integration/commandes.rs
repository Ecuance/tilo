// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Commandes Tauri réelles (`tilo`, `poste`) sur un noyau réel dans un répertoire temporaire :
//! session → vente → retour → Z, formation isolée, redémarrage, base altérée refusée
//! (LEG-INALT-01, LEG-INALT-02, CLAUDE.md règles 1, 4 et 8).
#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::Path;

use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};
use tilo_poste::service::{OptionsDemarrage, ServicePoste};
use tilo_poste_noyau::ipc::{Reponse, Requete};

fn options() -> OptionsDemarrage {
    OptionsDemarrage {
        synchronisation: false,
        ..OptionsDemarrage::default()
    }
}

struct Poste {
    _app: tauri::App<MockRuntime>,
    fenetre: WebviewWindow<MockRuntime>,
}

impl Poste {
    fn demarrer(dir: &Path) -> Self {
        Self::demarrer_avec(dir, options())
    }

    fn demarrer_avec(dir: &Path, options: OptionsDemarrage) -> Self {
        let app = mock_builder()
            .invoke_handler(tauri::generate_handler![
                tilo_poste::contrat::tilo,
                tilo_poste::contrat::poste
            ])
            .build(tauri::generate_context!())
            .unwrap();
        app.manage(ServicePoste::demarrer(dir, options));
        let fenetre = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        Poste { _app: app, fenetre }
    }

    /// Appelle une commande comme le front : `invoke(cmd, {requete})`.
    fn appeler(&self, cmd: &str, requete: Value) -> Result<Value, Value> {
        let url = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        get_ipc_response(
            &self.fenetre,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(json!({ "requete": requete })),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|b| b.deserialize::<Value>().unwrap())
    }

    fn tilo(&self, requete: Value) -> Value {
        let r = self.appeler("tilo", requete.clone());
        r.unwrap_or_else(|e| panic!("{requete} refusée : {e}"))
    }

    fn poste(&self, requete: Value) -> Value {
        let r = self.appeler("poste", requete.clone());
        r.unwrap_or_else(|e| panic!("{requete} refusée : {e}"))
    }
}

/// Aucun nombre flottant dans les réponses (CLAUDE.md règle 9).
fn sans_flottant(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_i64() || n.is_u64(),
        Value::Array(a) => a.iter().all(sans_flottant),
        Value::Object(o) => o.values().all(sans_flottant),
        _ => true,
    }
}

#[test]
fn commandes_session_vente_retour_z() {
    let dir = tempfile::tempdir().unwrap();
    let p = Poste::demarrer(dir.path());

    let d = p.poste(json!({"type": "DEMARRAGE"}));
    assert_eq!(d["type"], "DEMARRAGE");
    assert_eq!(d["donnees"]["pret"], true, "{d}");
    assert_eq!(d["donnees"]["version_contrat"], 2);
    let infos = &d["donnees"]["infos"];
    assert_eq!(infos["source"], "P-E01-P01");
    assert_eq!(infos["signataires"], "LOGICIELS_DEVELOPPEMENT");
    assert_eq!(infos["developpement"], true);
    assert_eq!(infos["synchronisation"]["active"], false);
    assert!(dir.path().join("tilo-poste.json").exists());
    assert!(dir.path().join("cles-developpement").exists());

    let ops = p.poste(json!({"type": "OPERATEURS"}));
    assert_eq!(ops["donnees"][1]["id"], "RESP-1");
    let refus = p
        .appeler(
            "tilo",
            json!({"type": "CONNEXION", "operateur_id": "RESP-1", "pin": "0000"}),
        )
        .unwrap_err();
    assert_eq!(refus["code"], "AUTHENTIFICATION_REFUSEE");
    let op = p.tilo(json!({"type": "CONNEXION", "operateur_id": "RESP-1", "pin": "9876"}));
    assert_eq!(op["type"], "OPERATEUR");

    let sans_session = p
        .appeler(
            "tilo",
            json!({"type": "AJOUTER_LIGNE", "code_article": "CAFE", "quantite_milli": 1000}),
        )
        .unwrap_err();
    assert_eq!(sans_session["code"], "SESSION_REQUISE");
    assert!(
        sans_session["message"]
            .as_str()
            .unwrap()
            .contains("session")
    );

    let s = p.tilo(json!({"type": "OUVRIR_SESSION",
        "fond": {"coupures": [{"valeur": 2000, "nombre": 5}], "autres": {}}}));
    assert_eq!(
        (s["type"].clone(), s["donnees"]["fond"].clone()),
        (json!("SESSION"), json!(10000))
    );

    p.tilo(json!({"type": "AJOUTER_LIGNE", "code_article": "CAFE", "quantite_milli": 2000}));
    let panier =
        p.tilo(json!({"type": "AJOUTER_LIGNE", "code_article": "MUG", "quantite_milli": 1000}));
    assert_eq!(panier["donnees"]["totaux"]["ttc"], 1560);

    // Évaluations calculées par Rust (le front n'additionne rien).
    let e = p.poste(json!({"type": "EVALUER_REGLEMENTS",
        "reglements": [{"moyen": "ESPECES", "montant": 2000, "ref_externe": null}]}));
    let e = &e["donnees"];
    assert_eq!(
        (
            e["validable"].clone(),
            e["rendu"].clone(),
            e["reste_du"].clone()
        ),
        (json!(true), json!(440), json!(0))
    );
    let e = p.poste(json!({"type": "EVALUER_REGLEMENTS",
        "reglements": [{"moyen": "CB", "montant": 2000, "ref_externe": null}]}));
    assert_eq!(e["donnees"]["validable"], false);
    assert!(e["donnees"]["message"].is_string());
    let e = p.poste(json!({"type": "EVALUER_REGLEMENTS",
        "reglements": [{"moyen": "CB", "montant": 1000, "ref_externe": null}]}));
    assert_eq!(e["donnees"]["reste_du"], 560);

    let t = p.tilo(json!({"type": "VALIDER",
        "reglements": [{"moyen": "ESPECES", "montant": 2000, "ref_externe": null}]}));
    assert_eq!(t["type"], "TICKET");
    assert!(sans_flottant(&t), "{t}");
    let ticket = &t["donnees"];
    let numero = ticket["numero"].as_str().unwrap().to_owned();
    assert_eq!(ticket["totaux"]["ttc"], 1560);
    assert_eq!(ticket["reglements"][0]["rendu"], 440);
    assert_eq!(ticket["hash"].as_str().unwrap().len(), 128, "SHA-512 hex");

    let liste = p.poste(json!({"type": "TICKETS"}));
    assert_eq!(liste["donnees"][0]["numero"], numero.as_str());
    let relu = p.poste(json!({"type": "TICKET", "numero": numero}));
    assert_eq!(relu["donnees"]["hash"], ticket["hash"]);

    // Retour de la ligne MUG : remboursement exact évalué par Rust, accepté par le noyau.
    let num_mug = ticket["lignes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code_article"] == "MUG")
        .unwrap()["num"]
        .clone();
    let lignes = json!([{"num": num_mug, "quantite_milli": 1000}]);
    let m = p.poste(json!({"type": "EVALUER_RETOUR", "numero": numero, "lignes": lignes}));
    assert_eq!(m, json!({"type": "MONTANT", "donnees": -1200}));
    let r = p.tilo(
        json!({"type": "RETOURNER", "numero": numero, "lignes": lignes,
        "remboursements": [{"moyen": "ESPECES", "montant": -1200, "ref_externe": null}],
        "motif_code": "RETOUR", "motif": "article défectueux"}),
    );
    assert_eq!(r["donnees"]["nature"], "RETOUR");
    assert_eq!(r["donnees"]["origine"], numero.as_str());
    let liste = p.poste(json!({"type": "TICKETS"}));
    assert_eq!(liste["donnees"].as_array().unwrap().len(), 2);
    assert_eq!(liste["donnees"][1]["corrige"], true);

    // ARRET réservé à l'application.
    assert_eq!(
        p.appeler("tilo", json!({"type": "ARRET"})).unwrap_err()["code"],
        "INTERDIT"
    );

    // Formation : base séparée, marquage, journal distinct.
    let f = p.tilo(json!({"type": "ENTRER_FORMATION", "responsable_id": "RESP-1", "pin": "9876"}));
    assert_eq!(f["donnees"]["marquages"], json!(["FORMATION"]));
    assert_eq!(p.poste(json!({"type": "TICKETS"}))["donnees"], json!([]));
    assert_eq!(
        p.appeler("poste", json!({"type": "TICKET", "numero": numero}))
            .unwrap_err()["code"],
        "DOCUMENT_INCONNU"
    );
    p.tilo(json!({"type": "SORTIR_FORMATION"}));

    let c = p.poste(json!({"type": "EVALUER_COMPTAGE",
        "comptage": {"coupures": [{"valeur": 2000, "nombre": 5}, {"valeur": 200, "nombre": 2}], "autres": {"CB": 0}}}));
    assert_eq!(c["donnees"], json!({"especes": 10400, "total": 10400}));
    let mauvais = p
        .appeler(
            "poste",
            json!({"type": "EVALUER_COMPTAGE",
            "comptage": {"coupures": [{"valeur": 300, "nombre": 1}], "autres": {}}}),
        )
        .unwrap_err();
    assert_eq!(mauvais["code"], "REFUS_METIER");

    // Z : fermeture d'office de la session puis clôture scellée.
    let z = p.tilo(json!({"type": "CLOTURE_Z", "cascade_mensuelle": null}));
    assert_eq!(z["type"], "CLOTURES");
    assert_eq!(z["donnees"][0]["niveau"], "J");
    assert!(sans_flottant(&z), "{z}");
    let etat = p.tilo(json!({"type": "ETAT"}));
    assert_eq!(etat["donnees"]["reel"]["nb_tickets"], 2);
    assert_eq!(etat["donnees"]["formation"]["nb_tickets"], 0);
    assert!(etat["donnees"]["reel"]["session"].is_null());
    p._app.state::<ServicePoste>().arreter();
}

fn requete(s: &ServicePoste, r: Value) -> Reponse {
    s.traiter(serde_json::from_value::<Requete>(r).unwrap())
        .unwrap()
}

#[test]
fn redemarrage_puis_base_alteree_refusee() {
    let dir = tempfile::tempdir().unwrap();
    {
        let s = ServicePoste::demarrer(dir.path(), options());
        requete(
            &s,
            json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}),
        );
        requete(
            &s,
            json!({"type": "OUVRIR_SESSION", "fond": {"coupures": []}}),
        );
        for article in ["CAFE", "THE"] {
            requete(
                &s,
                json!({"type": "AJOUTER_LIGNE", "code_article": article, "quantite_milli": 1000}),
            );
            let total = match requete(&s, json!({"type": "PANIER"})) {
                Reponse::Panier(p) => p.totaux.ttc,
                autre => panic!("{autre:?}"),
            };
            requete(
                &s,
                json!({"type": "VALIDER", "reglements": [{"moyen": "CB", "montant": total}]}),
            );
        }
        s.arreter();
    }
    {
        // Redémarrage : même configuration, mêmes clés, état reconstruit.
        let s = ServicePoste::demarrer(dir.path(), options());
        assert!(s.demarrage().pret, "{:?}", s.demarrage().refus);
        let Reponse::Etat(e) = requete(&s, json!({"type": "ETAT"})) else {
            panic!("état attendu")
        };
        assert_eq!(e.reel.nb_tickets, 2);
        assert!(e.reel.session.is_some(), "session ouverte reconstruite");
        s.arreter();
    }

    // Un administrateur contourne les triggers et remplace le canon d'une vente.
    let base = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("fiscal-") && n.ends_with(".db"))
        })
        .expect("base fiscale réelle");
    let conn = rusqlite::Connection::open(&base).unwrap();
    for t in ["enregistrement_no_upd", "enregistrement_no_del"] {
        conn.execute_batch(&format!("DROP TRIGGER IF EXISTS {t}"))
            .unwrap();
    }
    let n = conn
        .execute(
            "UPDATE enregistrement SET canon = (SELECT canon FROM enregistrement WHERE seq = \
             (SELECT MAX(seq) FROM enregistrement) - 1) WHERE seq = (SELECT MAX(seq) FROM enregistrement)",
            [],
        )
        .unwrap();
    assert_eq!(n, 1);
    drop(conn);

    let s = ServicePoste::demarrer(dir.path(), options());
    let d = s.demarrage();
    assert!(!d.pret);
    assert_eq!(d.refus.as_ref().unwrap().code, "BASE_ALTEREE", "{d:?}");
    assert!(d.infos.is_some(), "configuration affichée malgré le refus");
    let e = s.traiter(Requete::Etat).unwrap_err();
    assert_eq!(e.code, "BASE_ALTEREE");
    assert!(e.message.contains("altérée"), "{}", e.message);
}

/// Horloge injectée réglée sur `date` à `hh`:00 UTC (journée commerciale = `date`).
fn instant(date: &str, hh: u8) -> tilo_poste_noyau::InstantPoste {
    tilo_poste_noyau::InstantPoste {
        horodatage: tilo_fiscal::temps::Horodatage::depuis_rfc3339(&format!(
            "{date}T{hh:02}:00:00.000Z"
        ))
        .unwrap(),
        tz_min: 60,
        date_metier: tilo_fiscal::temps::DateMetier::depuis_texte(date).unwrap(),
    }
}

/// Consultation persistante (requête `TICKETS` du noyau, pagination), tiroir sans vente,
/// retour partiel évalué par Rust, puis Z de secours produit au redémarrage du lendemain.
#[test]
fn consultation_tiroir_retour_partiel_et_z_de_secours() {
    let dir = tempfile::tempdir().unwrap();
    let horloge = std::sync::Arc::new(tilo_poste_noyau::HorlogeManuelle::nouvelle(instant(
        "2027-01-04",
        9,
    )));
    let opts = || OptionsDemarrage {
        horloge: Some(horloge.clone()),
        ..options()
    };
    let mut numeros = Vec::new();
    {
        let s = ServicePoste::demarrer(dir.path(), opts());
        requete(
            &s,
            json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}),
        );
        requete(
            &s,
            json!({"type": "OUVRIR_SESSION", "fond": {"coupures": []}}),
        );
        for _ in 0..3 {
            requete(
                &s,
                json!({"type": "AJOUTER_LIGNE", "code_article": "CAFE", "quantite_milli": 2000}),
            );
            let Reponse::Panier(p) = requete(&s, json!({"type": "PANIER"})) else {
                panic!("panier attendu")
            };
            let Reponse::Ticket(t) = requete(
                &s,
                json!({"type": "VALIDER", "reglements": [{"moyen": "CB", "montant": p.totaux.ttc}]}),
            ) else {
                panic!("ticket attendu")
            };
            numeros.push(t.numero.clone());
        }
        // Retour d'un demi-café : remboursement calculé par Rust (noyau et application).
        let lignes = json!([{"num": 1, "quantite_milli": 500}]);
        let Reponse::EvaluationRetour(e) = requete(
            &s,
            json!({"type": "EVALUER_RETOUR", "numero": numeros[0], "lignes": lignes}),
        ) else {
            panic!("évaluation attendue")
        };
        assert_eq!(e.lignes[0].retournable, 2000);
        let m = s
            .traiter_poste(
                serde_json::from_value(
                    json!({"type": "EVALUER_RETOUR", "numero": numeros[0], "lignes": lignes}),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(&m).unwrap(),
            json!({"type": "MONTANT", "donnees": e.remboursement})
        );
        requete(
            &s,
            json!({"type": "RETOURNER", "numero": numeros[0], "lignes": lignes,
                "remboursements": [{"moyen": "CB", "montant": e.remboursement}],
                "motif_code": "RETOUR"}),
        );
        // Tiroir sans vente : journalisé, commandé par le pilote ESC/POS simulé (configuration de
        // développement, chantier périphériques).
        let Reponse::Tiroir(t) = requete(
            &s,
            json!({"type": "OUVRIR_TIROIR", "motif": "MONNAIE", "commentaire": "rouleau de 2 €"}),
        ) else {
            panic!("tiroir attendu")
        };
        assert_eq!((t.rang_session, t.commande.as_str()), (1, "COMMANDEE"));
        requete(
            &s,
            json!({"type": "FERMER_SESSION", "comptage": {"coupures": []}}),
        );
        s.arreter();
    }
    // Lendemain : la journée du 4 n'a pas de Z, aucune session ouverte → Z de secours.
    horloge.regler(instant("2027-01-05", 8)).unwrap();
    let s = ServicePoste::demarrer(dir.path(), opts());
    assert!(s.demarrage().pret, "{:?}", s.demarrage().refus);
    let Reponse::Etat(e) = requete(&s, json!({"type": "ETAT"})) else {
        panic!("état attendu")
    };
    assert_eq!(e.reel.date_close.as_deref(), Some("2027-01-04"));
    assert!(e.journee_non_cloturee.is_none());
    // Tickets persistants, relus depuis la base, par pages de 2.
    let Reponse::Tickets(p1) = requete(&s, json!({"type": "TICKETS", "filtre": {"limite": 2}}))
    else {
        panic!("page attendue")
    };
    assert_eq!(p1.tickets.len(), 2);
    assert_eq!(p1.tickets[0].nature, "RETOUR");
    let Reponse::Tickets(p2) = requete(
        &s,
        json!({"type": "TICKETS", "filtre": {"limite": 2, "avant_seq": p1.suivant}}),
    ) else {
        panic!("page attendue")
    };
    let mut vus: Vec<String> = p1
        .tickets
        .iter()
        .chain(&p2.tickets)
        .map(|t| t.numero.clone())
        .collect();
    vus.remove(0);
    numeros.reverse();
    assert_eq!(vus, numeros);
    assert!(p2.suivant.is_none());
    let Reponse::Ticket(t) = requete(&s, json!({"type": "LIRE_TICKET", "numero": numeros[2]}))
    else {
        panic!("ticket attendu")
    };
    assert_eq!(t.numero, numeros[2]);
    // Compatibilité : TICKETS / TICKET de l'application lisent aussi la base.
    let liste = s
        .traiter_poste(serde_json::from_value(json!({"type": "TICKETS"})).unwrap())
        .unwrap();
    let liste = serde_json::to_value(&liste).unwrap();
    assert_eq!(liste["donnees"].as_array().unwrap().len(), 4);
    assert_eq!(liste["donnees"][3]["corrige"], true);
    s.arreter();
}

/// Grille d'articles (ARTICLES, application et noyau), duplicatas avec accord d'un responsable
/// (D-INA-06), rapport X non fiscal, liste et impression des clôtures scellées.
#[test]
fn grille_duplicata_rapport_x_et_clotures() {
    let dir = tempfile::tempdir().unwrap();
    let p = Poste::demarrer(dir.path());
    assert_eq!(
        p.poste(json!({"type": "DEMARRAGE"}))["donnees"]["pret"],
        true
    );
    p.tilo(json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}));
    p.tilo(json!({"type": "OUVRIR_SESSION", "fond": {"coupures": []}}));

    // Grille résolue en Rust : même résultat par l'application et par le noyau.
    let g = p.poste(json!({"type": "ARTICLES"}));
    assert_eq!(g["type"], "ARTICLES");
    let total = g["donnees"]["total"].as_u64().unwrap();
    assert!(total >= 2);
    assert!(!g["donnees"]["categories"].as_array().unwrap().is_empty());
    assert!(sans_flottant(&g));
    let n = p.tilo(json!({"type": "ARTICLES", "categorie": null, "recherche": null}));
    assert_eq!(n, g);
    let cafe = p.tilo(json!({"type": "ARTICLES", "recherche": "café"}));
    let codes: Vec<_> = cafe["donnees"]["articles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_str().unwrap().to_owned())
        .collect();
    assert!(codes.contains(&"CAFE".to_owned()), "{cafe}");
    assert_eq!(cafe["donnees"]["total"].as_u64().unwrap(), total);

    p.tilo(json!({"type": "AJOUTER_LIGNE", "code_article": "CAFE", "quantite_milli": 1000}));
    let panier = p.tilo(json!({"type": "PANIER"}));
    let ttc = panier["donnees"]["totaux"]["ttc"].clone();
    let t = p.tilo(json!({"type": "VALIDER",
        "reglements": [{"moyen": "CB", "montant": ttc, "ref_externe": null}]}));
    let numero = t["donnees"]["numero"].as_str().unwrap().to_owned();

    // Original puis duplicatas : responsable exigé dès le 2e.
    let o = p.tilo(json!({"type": "IMPRIMER", "numero": numero}));
    assert_eq!(o["donnees"]["nature"], "ORIGINAL");
    let d1 = p.tilo(json!({"type": "DUPLICATA", "numero": numero, "motif": "CLIENT"}));
    assert_eq!(d1["donnees"]["marquages"], json!(["DUPLICATA 1"]));
    let refus = p
        .appeler(
            "tilo",
            json!({"type": "DUPLICATA", "numero": numero, "motif": "CLIENT"}),
        )
        .unwrap_err();
    assert_eq!(refus["code"], "HABILITATION");
    let d2 = p.tilo(
        json!({"type": "DUPLICATA", "numero": numero, "motif": "CLIENT",
        "responsable": {"responsable_id": "RESP-1", "pin": "9876"}}),
    );
    assert_eq!(d2["donnees"]["marquages"], json!(["DUPLICATA 2"]));

    // Rapport X : non fiscal, sans remise à zéro.
    let x = p.tilo(json!({"type": "RAPPORT_X", "imprimer": false}));
    assert_eq!(x["type"], "RAPPORT_X");
    assert_eq!(x["donnees"]["ca"]["ttc"], ttc);
    assert_eq!(x["donnees"]["sha512_contenu"].as_str().unwrap().len(), 128);
    assert!(sans_flottant(&x));
    let x = p.tilo(json!({"type": "RAPPORT_X", "imprimer": true}));
    assert_eq!(x["donnees"]["ca"]["ttc"], ttc);
    assert_eq!(x["donnees"]["imprime"], true, "{x}");

    // Clôtures : liste puis impression de l'original, rendue depuis le canon scellé.
    p.tilo(json!({"type": "CLOTURE_Z", "cascade_mensuelle": null}));
    let l = p.tilo(json!({"type": "LISTE_CLOTURES", "limite": 10}));
    assert_eq!(l["type"], "CLOTURES");
    let z = &l["donnees"][0];
    assert_eq!(z["niveau"], "J");
    assert_eq!(z["remise"], false);
    let seq = z["seq"].clone();
    let i = p.tilo(json!({"type": "IMPRIMER_CLOTURE", "seq": seq}));
    assert_eq!(i["donnees"]["nature"], "ORIGINAL");
    let l = p.tilo(json!({"type": "LISTE_CLOTURES"}));
    assert_eq!(l["donnees"][0]["remise"], true);
    let d = p.tilo(json!({"type": "IMPRIMER_CLOTURE", "seq": seq, "motif": "CONTROLE"}));
    assert_eq!(d["donnees"]["rang"], 1);
    p._app.state::<ServicePoste>().arreter();
}

/// Horloge qui retient les fils d'exécution qui la consultent.
#[derive(Debug, Default)]
struct HorlogeEspionne(std::sync::Mutex<Vec<std::thread::ThreadId>>);

impl tilo_poste_noyau::Horloge for HorlogeEspionne {
    fn maintenant(&self) -> Result<tilo_poste_noyau::InstantPoste, tilo_poste_noyau::ErreurNoyau> {
        self.0.lock().unwrap().push(std::thread::current().id());
        Ok(instant("2027-01-04", 10))
    }
}

/// Une commande longue (TPE, vérification d'intégrité) ne s'exécute jamais sur le fil de la
/// fenêtre, qui resterait figée.
#[test]
fn commandes_hors_du_fil_de_l_interface() {
    let dir = tempfile::tempdir().unwrap();
    let horloge = std::sync::Arc::new(HorlogeEspionne::default());
    let p = Poste::demarrer_avec(
        dir.path(),
        OptionsDemarrage {
            horloge: Some(horloge.clone()),
            ..options()
        },
    );
    horloge.0.lock().unwrap().clear();
    p.appeler(
        "tilo",
        json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}),
    )
    .unwrap();
    let fils = horloge.0.lock().unwrap().clone();
    assert!(!fils.is_empty());
    assert!(!fils.contains(&std::thread::current().id()));
}

/// F-ADM-04, TECH-NUM-01, ADR 0002 : sans dernier numéro acquitté connu, la restauration demande
/// un accord explicite ; la source restaurée est figée et consultable, et la vente reprend sur une
/// source successeur ouverte par un responsable.
#[test]
fn restauration_figee_puis_source_successeur() {
    let dir = tempfile::tempdir().unwrap();
    {
        let s = ServicePoste::demarrer(dir.path(), options());
        requete(
            &s,
            json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}),
        );
        requete(
            &s,
            json!({"type": "OUVRIR_SESSION", "fond": {"coupures": []}}),
        );
        vendre_cafe(&s);
        requete(&s, json!({"type": "SAUVEGARDER"}));
        s.arreter();
    }
    let base = dir.path().join("fiscal-P-E01-P01.db");
    std::fs::write(&base, b"illisible").unwrap();
    let s = ServicePoste::demarrer(dir.path(), options());
    assert!(!s.demarrage().pret);
    let restaurer = |accord: Option<bool>| {
        let mut r =
            json!({"type": "RESTAURER_SAUVEGARDE", "responsable_id": "RESP-1", "pin": "9876"});
        if let Some(a) = accord {
            r["accepte_plancher_inconnu"] = json!(a);
        }
        s.traiter_poste(serde_json::from_value(r).unwrap())
    };
    assert_eq!(restaurer(None).unwrap_err().code, "PLANCHER_INCONNU");
    assert_eq!(std::fs::read(&base).unwrap(), b"illisible");
    restaurer(Some(true)).unwrap();
    let d = s.demarrage();
    assert_eq!(d.refus.unwrap().code, "SOURCE_FIGEE");
    assert!(d.successeur_local);
    assert_eq!(d.sources_figees[0].source, "P-E01-P01");
    assert!(d.sources_figees[0].successeur.is_none());
    // Consultable poste arrêté.
    let poste = |r: serde_json::Value| {
        s.traiter_poste(serde_json::from_value(r).unwrap())
            .map(|v| serde_json::to_value(v).unwrap())
    };
    let figes = || poste(json!({"type": "TICKETS_FIGES", "source": "P-E01-P01"}));
    let page = figes().unwrap();
    let ancien = page["donnees"]["tickets"][0]["numero"].clone();
    let t = poste(json!({"type": "TICKET_FIGE", "source": "P-E01-P01", "numero": ancien})).unwrap();
    assert_eq!(t["donnees"]["numero"], ancien);

    // Un caissier n'ouvre pas la source successeur.
    let ouvrir = |id: &str, pin: &str| {
        poste(json!({"type": "OUVRIR_SOURCE_SUCCESSEUR", "responsable_id": id, "pin": pin}))
    };
    assert_eq!(ouvrir("CAISSE-1", "1234").unwrap_err().code, "HABILITATION");
    let d = ouvrir("RESP-1", "9876").unwrap();
    assert_eq!(d["donnees"]["pret"], true, "{d}");
    assert_eq!(d["donnees"]["infos"]["source"], "P-E01-P01B");
    assert_eq!(
        d["donnees"]["sources_figees"][0]["successeur"],
        "P-E01-P01B"
    );
    // Clés propres à la nouvelle source ; consultation réservée ensuite à un opérateur connecté.
    let cles = dir.path().join("cles-developpement");
    assert!(cles.join("reel-P01B-ml-dsa-87.graine").exists());
    assert_eq!(figes().unwrap_err().code, "NON_CONNECTE");
    requete(
        &s,
        json!({"type": "CONNEXION", "operateur_id": "CAISSE-1", "pin": "1234"}),
    );
    assert_eq!(figes().unwrap(), page);
    requete(
        &s,
        json!({"type": "OUVRIR_SESSION", "fond": {"coupures": []}}),
    );
    let neuf = vendre_cafe(&s);
    assert!(neuf.contains("P01B") && json!(neuf) != ancien, "{neuf}");
    // Synchronisation non démarrée : la relance est refusée, pas ignorée.
    let e = s
        .traiter_poste(serde_json::from_value(json!({"type": "RELANCER_SYNCHRONISATION"})).unwrap())
        .unwrap_err();
    assert_eq!(e.code, "INTERDIT");
    s.arreter();
    drop(s);
    // Redémarrage ordinaire sur la source successeur.
    let s = ServicePoste::demarrer(dir.path(), options());
    assert!(s.demarrage().pret, "{:?}", s.demarrage().refus);
    s.arreter();
}

fn vendre_cafe(s: &ServicePoste) -> String {
    let Reponse::Panier(p) = requete(
        s,
        json!({"type": "AJOUTER_LIGNE", "code_article": "CAFE", "quantite_milli": 1000}),
    ) else {
        panic!("panier attendu")
    };
    let Reponse::Ticket(t) = requete(
        s,
        json!({"type": "VALIDER", "reglements": [{"moyen": "CB", "montant": p.totaux.ttc}]}),
    ) else {
        panic!("ticket attendu")
    };
    t.numero.clone()
}

/// Écrit une configuration modifiée dans un répertoire neuf.
fn config_modifiee(f: impl FnOnce(&mut tilo_poste::config::ConfigFichier)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let jour = tilo_fiscal::temps::DateMetier::nouvelle(2027, 1, 4).unwrap();
    let mut c = tilo_poste::config::ConfigFichier::developpement(jour).unwrap();
    f(&mut c);
    c.ecrire(dir.path()).unwrap();
    dir
}

/// Poste relié au serveur : le successeur ne s'ouvre pas localement (enrôlement requis).
#[test]
fn successeur_d_un_poste_synchronise_renvoye_a_l_administration() {
    let dir = config_modifiee(|c| c.synchronisation.active = true);
    std::fs::write(dir.path().join("fiscal-P-E01-P01.db"), b"illisible").unwrap();
    let s = ServicePoste::demarrer(dir.path(), options());
    let d = s.demarrage();
    assert!(!d.pret && !d.successeur_local);
    let e = s
        .traiter_poste(
            serde_json::from_value(json!({"type": "OUVRIR_SOURCE_SUCCESSEUR",
                "responsable_id": "RESP-1", "pin": "9876"}))
            .unwrap(),
        )
        .unwrap_err();
    assert_eq!(e.code, "INTERDIT");
    assert!(e.message.contains("administration"), "{}", e.message);
}

/// ARC-06, LEG-SECU-01 : un poste d'exploitation ne démarre pas avec des opérateurs codés, des
/// clés logicielles ou un TPE simulé, et rien n'est écrit dans son répertoire.
#[test]
fn exploitation_refusee_avec_des_composants_de_developpement() {
    let tpe = |c: &mut tilo_poste::config::ConfigFichier| {
        c.tpe = Some(serde_json::from_value(json!({"adresse": "SIMULE"})).unwrap());
    };
    let dir = config_modifiee(|c| {
        c.developpement = false;
        tpe(c);
    });
    let s = ServicePoste::demarrer(dir.path(), options());
    let r = s.demarrage().refus.unwrap();
    assert_eq!(r.code, "COMPOSANTS_DEVELOPPEMENT");
    for attendu in ["opérateurs", "clés", "simulé"] {
        assert!(r.message.contains(attendu), "{}", r.message);
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    // Aucune levée de blocage ne contourne ce refus.
    let e = s
        .traiter_poste(
            serde_json::from_value(json!({"type": "RESTAURER_SAUVEGARDE",
                "responsable_id": "RESP-1", "pin": "9876"}))
            .unwrap(),
        )
        .unwrap_err();
    assert_eq!(e.code, "COMPOSANTS_DEVELOPPEMENT");
    // Le mode développement reste utilisable, TPE simulé compris.
    let dir = config_modifiee(tpe);
    let s = ServicePoste::demarrer(dir.path(), options());
    assert!(s.demarrage().pret, "{:?}", s.demarrage().refus);
    s.arreter();
}
