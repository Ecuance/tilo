// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Factures sur demande sur PostgreSQL réel (lot N) : tickets ingérés depuis un poste, facture
//! scellée dans la chaîne ¤SRV-E01¤ (série ¤FACTURE¤ continue), refus d'un ticket déjà facturé,
//! fiche client réutilisée sans ressaisie, avoir total suivi de son miroir ¤CONTRE_PASSATION¤,
//! ticket de nouveau facturable, projections en ajout seul (UPDATE / DELETE refusés), export
//! vérifié par ¤tilo-verify¤, e-reporting sans clôture. Exigences : F-DOC-01, F-DOC-02,
//! F-CLI-02, F-INT-03, LEG-EINV-05, LEG-EINV-06, TECH-EINV-02, TECH-EINV-04, LEG-INALT-01,
//! INV-INALT-04. Ignoré sans TILO_TEST_DATABASE_URL.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod commun;

use std::collections::BTreeMap;

use commun::{Poste, base_neuve};
use tilo_facturation::{Adresse, NatureFacture, Partie};
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::export::document_ancre_sources;
use tilo_fiscal::jet::{CodeJet, EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::*;
use tilo_store_pg::facturation::{DemandeFacturePg, RefTicket};
use tilo_store_pg::{ChaineServeur, ErreurDepot};
use tilo_verify::lecture::Fichiers;
use tilo_verify::verification::{Options, verifier_export};

const SIREN_VENDEUR: &str = "732829320";

fn version() -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64))).unwrap()
}

fn etablissement() -> Etablissement {
    Etablissement {
        siren: Siren::nouveau(SIREN_VENDEUR).unwrap(),
        siret: "73282932000074".to_owned(),
        nom: "Café de la Gare".to_owned(),
        adresse: "1 place de la Gare, 69000 Lyon".to_owned(),
    }
}

fn client() -> Partie {
    Partie {
        nom: "Société Cliente".to_owned(),
        siren: "552100554".to_owned(),
        siret: None,
        tva_intra: None,
        adresse: Adresse {
            ligne: "10 rue des Lilas".to_owned(),
            code_postal: Some("75011".to_owned()),
            ville: Some("Paris".to_owned()),
            pays: "FR".to_owned(),
        },
    }
}

fn auteur() -> AuteurAction {
    AuteurAction::nouveau(
        "agent-ia",
        "GESTIONNAIRE",
        OrigineAction::Mcp("agent-ia".to_owned()),
        false,
    )
    .unwrap()
}

fn montants(ttc: i64, taux: u32) -> Montants {
    let t = i128::from(taux);
    let num = i128::from(ttc.abs()) * 10_000;
    let den = 10_000 + t;
    let ht_abs = i64::try_from((2 * num + den) / (2 * den)).unwrap();
    let ht = if ttc < 0 { -ht_abs } else { ht_abs };
    Montants {
        ht,
        tva: ttc - ht,
        ttc,
    }
}

fn ligne(num: u32, libelle: &str, taux: u32, pu: i64, qte: i64, nature: &str) -> LigneTicket {
    let brut = pu * qte;
    let m = montants(brut, taux);
    LigneTicket {
        num,
        parent_num: None,
        ref_num: None,
        role: RoleLigne::Article,
        article_ref: ArticleRef {
            id: format!("00000000-0000-0000-0000-{num:012x}"),
            version: 1,
        },
        code_article: format!("ART{num}"),
        libelle: libelle.to_owned(),
        categorie: "DIVERS".to_owned(),
        unite: "PIECE".to_owned(),
        nature_operation: nature.to_owned(),
        quantite_milli: qte * 1000,
        pu,
        origine_prix: OriginePrix {
            type_origine: "LISTE".to_owned(),
            liste: Some("BASE".to_owned()),
            version_prix: Some(1),
            palier_milli: Some(0),
            menu: None,
            methode: None,
        },
        pu_affiche: None,
        prix_reference: None,
        motif_prix: None,
        prix_barre: None,
        taux_tva_bp: Some(taux),
        taux: Some(ExplicationTaux {
            code_taux: "NORMAL".to_owned(),
            categorie_tva: "S".to_owned(),
            vatex: None,
            mention: None,
            classe_fiscale: "STANDARD".to_owned(),
            regime_conso: "A_EMPORTER".to_owned(),
            version_regle: 1,
            version_taux: 1,
        }),
        brut,
        remises: vec![],
        remise: 0,
        total: m,
        parts_remise_ticket: vec![],
        part_remise_ticket: 0,
        net: m,
        regime: RegimeLigne::Ca,
    }
}

fn ticket(poste: &str, jour: u8, nature: NatureTicket, lignes: Vec<LigneTicket>) -> TicketCanonV1 {
    let mut tva: BTreeMap<u32, Montants> = BTreeMap::new();
    for l in &lignes {
        let e = tva.entry(l.taux_tva_bp.unwrap()).or_default();
        *e = e.plus(&l.net).unwrap();
    }
    let tva: Vec<LigneTva> = tva
        .into_iter()
        .map(|(taux_tva_bp, montants)| LigneTva {
            taux_tva_bp,
            montants,
        })
        .collect();
    let totaux = tva
        .iter()
        .fold(Montants::ZERO, |a, v| a.plus(&v.montants).unwrap());
    let poste = SourceId::nouveau(poste).unwrap();
    TicketCanonV1 {
        mode: poste.mode(),
        nature,
        correction: None,
        forme: FormeTicket::Ticket,
        lien: None,
        etablissement: etablissement(),
        poste,
        libelle_poste: "Caisse 1".to_owned(),
        operateur: None,
        session: None,
        horodatage: Horodatage::depuis_rfc3339("2027-03-15T10:42:07.123Z").unwrap(),
        tz_min: 60,
        date_metier: DateMetier::nouvelle(2027, 3, jour).unwrap(),
        base_calcul: BaseCalcul::Ttc,
        moteur_v: 1,
        lignes,
        remises_globales: vec![],
        tva,
        totaux,
        reglements: vec![Reglement {
            num: 1,
            moyen: "CB".to_owned(),
            montant: totaux.ttc,
            rendu: 0,
            ref_externe: None,
        }],
        client_ref: None,
        version_logicielle: version(),
        hors_ligne: false,
    }
}

fn sceller_ticket(
    poste: &Poste,
    etat: &mut tilo_fiscal::chaine::EtatChaine,
    t: &TicketCanonV1,
) -> EnregistrementScelle {
    let signataires: [&dyn Signataire; 2] = [&poste.pq, &poste.cl];
    let enr = etat
        .sceller(
            TypeEnr::TICKET,
            t.canoniser().unwrap(),
            &poste.politique,
            &signataires,
        )
        .unwrap();
    etat.avancer(&enr, &poste.politique).unwrap();
    enr
}

fn verifier_repertoire(
    racine: &std::path::Path,
    dir: &std::path::Path,
) -> tilo_verify::rapport::Rapport {
    let sans_ancre = Fichiers::depuis_repertoire(dir).unwrap().lire().unwrap();
    let ancre = racine.join("ancre.json");
    std::fs::write(&ancre, document_ancre_sources(&sans_ancre.cles())).unwrap();
    let mut fichiers = Fichiers::depuis_repertoire(dir).unwrap();
    fichiers.ancre = Some(ancre);
    verifier_export(
        &fichiers.lire().unwrap(),
        &Options {
            tetes: sans_ancre.tetes_declarees(),
            exiger_tete: true,
        },
    )
    .unwrap()
}

#[tokio::test]
async fn facture_avoir_et_refus_pg() {
    let Some((depot, _)) = base_neuve().await else {
        return;
    };
    let srv = ChaineServeur::nouvelle(
        SourceId::nouveau("SRV-E01").unwrap(),
        "Serveur",
        Siren::nouveau(SIREN_VENDEUR).unwrap(),
        SignataireMlDsa87::generer().unwrap(),
        SignataireEcdsaP384::generer().unwrap(),
        version(),
    )
    .unwrap();
    depot.enroler_serveur(&srv).await.unwrap();

    // Poste : deux ventes et une vente de formation impossible ici (source réelle).
    let poste = Poste::nouveau("P-E01-P01");
    let mut etat = poste.enroler(&depot).await;
    let t1 = ticket(
        "P-E01-P01",
        15,
        NatureTicket::Vente,
        vec![
            ligne(1, "Café crème", 1000, 250, 2, "BIEN"),
            ligne(2, "Réparation", 2000, 4500, 1, "SERVICE"),
        ],
    );
    let mut t2 = ticket(
        "P-E01-P01",
        15,
        NatureTicket::Vente,
        vec![ligne(1, "Livre", 550, 1990, 1, "BIEN")],
    );
    t2.horodatage = Horodatage::depuis_rfc3339("2027-03-15T11:00:00.000Z").unwrap();
    let e1 = sceller_ticket(&poste, &mut etat, &t1);
    let e2 = sceller_ticket(&poste, &mut etat, &t2);
    let resultat = depot
        .ingerer_lot(&poste.source, &[e1.clone(), e2.clone()], b"lot")
        .await
        .unwrap();
    assert!(format!("{resultat:?}").contains("Accepte"), "{resultat:?}");

    let ia = auteur();
    let t_fac = Horodatage::depuis_rfc3339("2027-03-20T09:00:00.000Z").unwrap();

    // Client inconnu sans identité : refus (pas de facture sans raison sociale).
    let mut demande = DemandeFacturePg {
        client_siren: "552100554".to_owned(),
        client: None,
        tickets: vec![RefTicket::Numero("E01-P01-00000001".to_owned())],
        option_debits: false,
        auteur: ia.clone(),
    };
    assert!(matches!(
        depot.emettre_facture(&srv, &demande, t_fac).await,
        Err(ErreurDepot::Facturation(_))
    ));

    // Facture n° 1 (deux tickets, par numéro et par position).
    demande.client = Some(client());
    demande.tickets.push(RefTicket::Position(
        "P-E01-P01".to_owned(),
        e2.en_tete.seq.get(),
    ));
    let f1 = depot.emettre_facture(&srv, &demande, t_fac).await.unwrap();
    assert_eq!(f1.facture.numero, "SRV-E01-00000001");
    assert_eq!(f1.facture.totaux.ttc, t1.totaux.ttc + t2.totaux.ttc);
    assert_eq!(f1.enregistrement.en_tete.type_enr, TypeEnr::FACTURE);
    assert_eq!(f1.facture.tickets[0].hash, e1.hash);

    // Même ticket : refus (déjà facturé).
    let d2 = DemandeFacturePg {
        client: None,
        tickets: vec![RefTicket::Numero("E01-P01-00000002".to_owned())],
        ..demande.clone()
    };
    let refus = depot.emettre_facture(&srv, &d2, t_fac).await.unwrap_err();
    assert!(refus.to_string().contains("déjà facturé"), "{refus}");

    // Ticket inconnu.
    let d3 = DemandeFacturePg {
        tickets: vec![RefTicket::Numero("E01-P01-00000099".to_owned())],
        ..d2.clone()
    };
    assert!(depot.emettre_facture(&srv, &d3, t_fac).await.is_err());

    // La fiche client est conservée : relecture sans ressaisie (F-CLI-02).
    assert_eq!(depot.client_pro("552100554").await.unwrap(), Some(client()));

    // Avoir total, puis miroir CONTRE_PASSATION juste après.
    let t_av = Horodatage::depuis_rfc3339("2027-03-21T09:00:00.000Z").unwrap();
    let a1 = depot
        .emettre_avoir(
            &srv,
            "SRV-E01-00000001",
            "Erreur de destinataire",
            &ia,
            t_av,
        )
        .await
        .unwrap();
    assert_eq!(a1.facture.nature, NatureFacture::Avoir);
    assert_eq!(a1.facture.numero, "SRV-E01-00000002");
    assert_eq!(a1.facture.totaux.ttc, -f1.facture.totaux.ttc);
    let miroir = depot
        .lire_enregistrement("SRV-E01", a1.enregistrement.en_tete.seq.get() + 1)
        .await
        .unwrap()
        .unwrap();
    let ev = EvenementJet::depuis_canon(&miroir.canon).unwrap();
    assert_eq!(ev.code, CodeJet::ContrePassation);
    assert_eq!(ev.operateur.as_ref().unwrap().nom_affiche, "MCP:agent-ia");
    // Pas de second avoir.
    assert!(
        depot
            .emettre_avoir(&srv, "SRV-E01-00000001", "Doublon", &ia, t_av)
            .await
            .is_err()
    );
    assert!(
        depot
            .emettre_avoir(&srv, "SRV-E01-00000002", "Avoir d'avoir", &ia, t_av)
            .await
            .is_err()
    );

    // Le ticket est de nouveau facturable (client connu : identité reprise de la fiche).
    let f3 = depot.emettre_facture(&srv, &d2, t_av).await.unwrap();
    assert_eq!(f3.facture.numero, "SRV-E01-00000003");
    assert_eq!(f3.facture.client, client());

    // Consultation.
    let liste = depot.factures(None, 50, 0).await.unwrap();
    assert_eq!(liste.len(), 3);
    assert_eq!(depot.compter_factures(Some("552100554")).await.unwrap(), 3);
    let lue = depot.facture("SRV-E01-00000001").await.unwrap().unwrap();
    assert_eq!(lue.avoir.as_deref(), Some("SRV-E01-00000002"));
    assert_eq!(lue.facture, f1.facture);
    assert!(depot.facture("SRV-E01-00000099").await.unwrap().is_none());

    // Ajout seul : UPDATE et DELETE refusés par la base (LEG-INALT-01).
    for sql in [
        "UPDATE fiscal.facture SET total_ttc = 0",
        "DELETE FROM fiscal.facture_ticket",
        "UPDATE referentiel.client_pro_version SET nom = 'X'",
    ] {
        assert!(
            sqlx::query(sql).execute(depot.pool()).await.is_err(),
            "{sql}"
        );
    }

    // Export de contrôle vérifié par tilo-verify (factures et miroir inclus).
    let racine = tempfile::tempdir().unwrap();
    let dir = racine.path().join("export");
    depot.exporter_controle(&dir).await.unwrap();
    let rapport = verifier_repertoire(racine.path(), &dir);
    assert_eq!(rapport.code_sortie(), 0, "{}", rapport.en_texte());

    // E-reporting : tickets de la journée sans Z : exclus et signalés (TECH-EINV-04).
    let lot = depot
        .preparer_ereporting(
            SIREN_VENDEUR,
            DateMetier::nouvelle(2027, 3, 1).unwrap(),
            DateMetier::nouvelle(2027, 3, 31).unwrap(),
            t_av,
            &version(),
        )
        .await
        .unwrap();
    assert!(lot.transactions.is_empty());
    assert_eq!(lot.sans_cloture.len(), 1);
}
