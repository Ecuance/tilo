// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Ticket d'essai réel, partagé (`#[path]`) par les bancs qui alimentent l'ingestion du serveur :
//! elle décode et valide chaque canon (MS § 7.2 étape 4), un canon factice serait refusé.
#![allow(dead_code, clippy::unwrap_used)]

use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::*;

/// Ticket réel et valide du poste `source` (l'ingestion décode et valide chaque canon, MS § 7.2) :
/// un article à 20 %, `n × 1,20 €`, réglé en CB.
pub fn ticket(source: &SourceId, n: i64) -> Vec<u8> {
    ticket_date(source, n, "2027-01-15T10:42:07.123Z")
}

/// Comme [`ticket`], à l'horodatage donné (journée du 2027-01-15).
pub fn ticket_date(source: &SourceId, n: i64, horodatage: &str) -> Vec<u8> {
    let montants = Montants {
        ht: n * 100,
        tva: n * 20,
        ttc: n * 120,
    };
    TicketCanonV1 {
        mode: source.mode(),
        nature: NatureTicket::Vente,
        correction: None,
        forme: FormeTicket::Ticket,
        lien: None,
        etablissement: Etablissement {
            siren: Siren::nouveau("123456789").unwrap(),
            siret: "12345678900017".to_owned(),
            nom: "Épicerie du Port".to_owned(),
            adresse: "2 quai du Port, 13002 Marseille".to_owned(),
        },
        poste: source.clone(),
        libelle_poste: "Caisse 3".to_owned(),
        operateur: None,
        session: None,
        horodatage: Horodatage::depuis_rfc3339(horodatage).unwrap(),
        tz_min: 60,
        date_metier: DateMetier::nouvelle(2027, 1, 15).unwrap(),
        base_calcul: BaseCalcul::Ttc,
        moteur_v: 1,
        lignes: vec![LigneTicket {
            num: 1,
            parent_num: None,
            ref_num: None,
            role: RoleLigne::Article,
            article_ref: ArticleRef {
                id: "00000000-0000-0000-0000-000000000001".to_owned(),
                version: 1,
            },
            code_article: "ART1".to_owned(),
            libelle: "Article d'essai".to_owned(),
            categorie: "DIVERS".to_owned(),
            unite: "PIECE".to_owned(),
            nature_operation: "BIEN".to_owned(),
            quantite_milli: n * 1000,
            pu: 120,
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
            taux_tva_bp: Some(2000),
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
            brut: montants.ttc,
            remises: vec![],
            remise: 0,
            total: montants,
            parts_remise_ticket: vec![],
            part_remise_ticket: 0,
            net: montants,
            regime: RegimeLigne::Ca,
        }],
        remises_globales: vec![],
        tva: vec![LigneTva {
            taux_tva_bp: 2000,
            montants,
        }],
        totaux: montants,
        reglements: vec![Reglement {
            num: 1,
            moyen: "CB".to_owned(),
            montant: montants.ttc,
            rendu: 0,
            ref_externe: None,
        }],
        client_ref: None,
        version_logicielle: VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64)))
            .unwrap(),
        hors_ligne: false,
    }
    .canoniser()
    .unwrap()
}
