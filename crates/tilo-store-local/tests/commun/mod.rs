// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc d'essai commun : clés en mémoire, fichiers temporaires, canons de test.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::time::Duration;

use tempfile::TempDir;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::VersionLogicielle;
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::trousseau::CleVerification;
use tilo_store_local::{
    Enrolement, ErreurStoreLocal, Metadonnees, OptionsOuverture, StoreLocal, nom_fichier,
};

/// Instant de référence : 2027-01-15T10:42:07.123Z.
pub const T0: i64 = 1_800_009_727_123;

pub fn meta() -> Metadonnees {
    Metadonnees {
        date_metier: DateMetier::nouvelle(2027, 1, 15).unwrap(),
        horodatage: Horodatage::depuis_ms_unix(T0).unwrap(),
        tz_min: 60,
        version_logicielle: VersionLogicielle::nouvelle(&format!("0.1.0+{}", "ab".repeat(64)))
            .unwrap(),
    }
}

/// Canon de test de type TICKET (le scellement générique ne valide que t et v).
pub fn canon(n: i64) -> Vec<u8> {
    canon::encoder(&ValeurCanonique::objet([
        ("t", ValeurCanonique::chaine("TICKET")),
        ("v", ValeurCanonique::Entier(1)),
        ("numero", ValeurCanonique::Entier(n)),
        ("montant_ttc", ValeurCanonique::Entier(n * 125)),
        ("libelle", ValeurCanonique::chaine("Café crème")),
    ]))
    .unwrap()
}

pub struct Banc {
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
    pub source: SourceId,
    pub politique: PolitiqueVerification,
    pub dossier: TempDir,
    pub chemin: PathBuf,
}

impl Banc {
    pub fn nouveau(source: &str) -> Self {
        let source = SourceId::nouveau(source).unwrap();
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join(nom_fichier(&source));
        let politique = if source.mode() == Mode::Formation {
            PolitiqueVerification::pol_fr_ecole_2027_1()
        } else {
            PolitiqueVerification::pol_fr_2027_1()
        };
        Banc {
            pq: SignataireMlDsa87::generer().unwrap(),
            cl: SignataireEcdsaP384::generer().unwrap(),
            source,
            politique,
            dossier,
            chemin,
        }
    }

    pub fn mode(&self) -> Mode {
        self.source.mode()
    }

    pub fn signataires(&self) -> [&dyn Signataire; 2] {
        [&self.pq, &self.cl]
    }

    pub fn ouvrir(&self) -> Result<StoreLocal, ErreurStoreLocal> {
        StoreLocal::ouvrir(&self.chemin, self.mode(), OptionsOuverture::default())
    }

    /// Ouverture partagée (plusieurs connexions du même processus).
    pub fn ouvrir_partage(&self) -> StoreLocal {
        StoreLocal::ouvrir(
            &self.chemin,
            self.mode(),
            OptionsOuverture {
                verrou_exclusif: false,
                attente_verrou: Duration::from_secs(120),
                ..OptionsOuverture::default()
            },
        )
        .unwrap()
    }

    pub fn enrolement(&self) -> Enrolement {
        Enrolement {
            source_id: self.source.clone(),
            siren: Siren::nouveau("123456789").unwrap(),
            etab_id: "E01".to_owned(),
            libelle: "Poste de test".to_owned(),
            cle_pq: CleVerification::depuis_signataire(&self.pq, Some(self.source.clone())),
            cle_cl: CleVerification::depuis_signataire(&self.cl, Some(self.source.clone())),
            precedente: None,
            enrole_le: Horodatage::depuis_ms_unix(T0).unwrap(),
        }
    }

    pub fn ouvrir_enrole(&self) -> StoreLocal {
        let mut store = self.ouvrir().unwrap();
        store.enroler_source(&self.enrolement()).unwrap();
        store
    }

    pub fn ajouter(&self, store: &mut StoreLocal, n: i64) -> EnregistrementScelle {
        store
            .ajouter_canon(
                &self.source,
                TypeEnr::TICKET,
                canon(n),
                &meta(),
                &self.politique,
                &self.signataires(),
            )
            .unwrap()
    }

    /// Connexion SQLite brute, sans les protections de `StoreLocal` (attaquant, crash).
    pub fn brute(&self) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(&self.chemin).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn
    }
}
