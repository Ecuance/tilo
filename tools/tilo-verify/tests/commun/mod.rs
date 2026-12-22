// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Générateur de jeu d'essai : chaînes scellées par `tilo-fiscal` (clés générées en mémoire),
//! écrites au format d'export de `tilo-verify` (README, « Format d'entrée »). L'écriture est
//! volontairement indépendante du code de lecture de l'outil : elle suit la spécification.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::{EnregistrementScelle, EtatChaine, ParametresGenese, genese};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet, RefOperateur, VersionLogicielle, sceller_evenement};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::paiement::{PaiementTentativeCanonV1, PhaseTentative, SensPaiement, TerminalRef};
use tilo_fiscal::politique::PolitiqueVerification;
use tilo_fiscal::signature::{
    KeyId, RoleSignature, Signataire, SignataireEcdsaP384, SignataireMlDsa87,
};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;

/// Instant de référence : 2027-01-15T10:42:07.123Z.
pub const T0: i64 = 1_800_009_727_123;

pub fn hex_key(k: &KeyId) -> String {
    Empreinte512::depuis_octets(*k.octets()).en_hex()
}

pub fn version(semver: &str) -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("{semver}+{}", "ab".repeat(64))).unwrap()
}

/// Type des enregistrements d'essai : tentatives de paiement `INITIEE`, sans issue ni clôture, donc
/// sans aucun constat métier (les autres contrôles par type sont testés sur un scénario réel de
/// poste, dans `tilo-poste-noyau`).
pub const TYPE_ESSAI: &str = "PAIEMENT_TENTATIVE";

/// Canon de tentative de paiement de `source`, montant `n × 125` centimes, transaction `TX<n>`.
pub fn tentative(source: &SourceId, n: i64, horodatage_ms: i64) -> PaiementTentativeCanonV1 {
    PaiementTentativeCanonV1 {
        mode: source.mode(),
        etablissement: Etablissement {
            siren: Siren::nouveau("123456789").unwrap(),
            siret: "12345678900012".to_owned(),
            nom: "Café crème".to_owned(),
            adresse: "1 rue du Port, 13002 Marseille".to_owned(),
        },
        poste: source.clone(),
        libelle_poste: "Caisse 3".to_owned(),
        operateur: RefOperateur {
            id: "OP-1".to_owned(),
            nom_affiche: "Alice".to_owned(),
        },
        horodatage: Horodatage::depuis_ms_unix(horodatage_ms).unwrap(),
        tz_min: 60,
        date_metier: DateMetier::nouvelle(2027, 1, 15).unwrap(),
        phase: PhaseTentative::Initiee,
        sens: SensPaiement::Debit,
        moyen: "CB".to_owned(),
        montant: n * 125,
        terminal: TerminalRef {
            code: "TPE1".to_owned(),
            protocole: "SIMULE".to_owned(),
            mode_test: false,
        },
        transaction_id: format!("TX{n}"),
        commande: None,
        initiale: None,
        autorisation: None,
        code_reponse: None,
        carte: None,
        motif: None,
        version_logicielle: version("0.1.0"),
    }
}

/// Une source et sa chaîne scellée.
pub struct SourceEssai {
    pub source: SourceId,
    pub pq: SignataireMlDsa87,
    pub cl: SignataireEcdsaP384,
    pub genese: Empreinte512,
    pub chaine: Vec<EnregistrementScelle>,
}

impl SourceEssai {
    /// DEMARRAGE, CONNEXION (JET) puis `nb_tickets` enregistrements d'essai.
    pub fn nouvelle(source: &str, nb_tickets: i64) -> Self {
        Self::construire(source, &vec![None; usize::try_from(nb_tickets).unwrap()])
    }

    /// DEMARRAGE, CONNEXION (JET) puis un enregistrement d'essai **horodaté** par instant donné
    /// (millisecondes Unix), pour les contrôles de chronologie (INV-INALT-09).
    pub fn horodatee(source: &str, instants_ms: &[i64]) -> Self {
        let instants: Vec<Option<i64>> = instants_ms.iter().copied().map(Some).collect();
        Self::construire(source, &instants)
    }

    /// Chaîne fabriquée pour `source` par le détenteur des clés d'un **autre** poste (usurpation).
    pub fn usurpee(source: &str, autre: SourceEssai) -> Self {
        Self::avec_cles(source, &[None], autre.pq, autre.cl)
    }

    fn construire(source: &str, horodatages: &[Option<i64>]) -> Self {
        Self::avec_cles(
            source,
            horodatages,
            SignataireMlDsa87::generer().unwrap(),
            SignataireEcdsaP384::generer().unwrap(),
        )
    }

    fn avec_cles(
        source: &str,
        horodatages: &[Option<i64>],
        pq: SignataireMlDsa87,
        cl: SignataireEcdsaP384,
    ) -> Self {
        let source = SourceId::nouveau(source).unwrap();
        let genese = genese(&ParametresGenese {
            siren: Siren::nouveau("123456789").unwrap(),
            source_id: source.clone(),
            key_id_pq: pq.key_id(),
            key_id_cl: cl.key_id(),
            tete_source_precedente: None,
        })
        .unwrap();
        let politique = PolitiqueVerification::pol_fr_2027_1();
        let signataires: [&dyn Signataire; 2] = [&pq, &cl];
        let mut etat = EtatChaine::depuis_genese(source.clone(), genese);
        let mut chaine = Vec::new();
        let date = DateMetier::nouvelle(2027, 1, 15).unwrap();
        let demarrage = EvenementJet::nouveau(
            CodeJet::Demarrage,
            Horodatage::depuis_ms_unix(T0).unwrap(),
            date,
            source.clone(),
            "Caisse 3",
            version("0.1.0"),
        )
        .avec_detail("arret_anormal", ValeurCanonique::Booleen(false))
        .avec_detail("version", ValeurCanonique::chaine("0.1.0"))
        .avec_detail("build_hash", ValeurCanonique::chaine(&"ab".repeat(64)))
        .avec_detail("schema_empreinte_ok", ValeurCanonique::Booleen(true))
        .avec_detail(
            "verif",
            ValeurCanonique::objet([("resultat", ValeurCanonique::chaine("OK"))]),
        )
        .avec_detail(
            "ntp",
            ValeurCanonique::objet([("ecart_ms", ValeurCanonique::Entier(12))]),
        )
        .avec_detail(
            "tete_signataire",
            ValeurCanonique::objet([("seq", ValeurCanonique::Entier(0))]),
        );
        let connexion = EvenementJet::nouveau(
            CodeJet::Connexion,
            Horodatage::depuis_ms_unix(T0 + 1000).unwrap(),
            date,
            source.clone(),
            "Caisse 3",
            version("0.1.0"),
        )
        .avec_detail("methode", ValeurCanonique::chaine("PIN"))
        .avec_detail("role_effectif", ValeurCanonique::chaine("CAISSIER"))
        .avec_detail("terminal", ValeurCanonique::chaine("P03"));
        for evenement in [demarrage, connexion] {
            let enr = sceller_evenement(&etat, &evenement, &politique, &signataires).unwrap();
            etat.avancer(&enr, &politique).unwrap();
            chaine.push(enr);
        }
        for (n, horodatage) in (1..).zip(horodatages) {
            let instant = horodatage.unwrap_or(T0 + 1000 + n);
            let enr = tentative(&source, n, instant)
                .sceller(&etat, &politique, &signataires)
                .unwrap();
            etat.avancer(&enr, &politique).unwrap();
            chaine.push(enr);
        }
        SourceEssai {
            source,
            pq,
            cl,
            genese,
            chaine,
        }
    }

    /// Scelle à la suite de la chaîne un enregistrement de type et de canon quelconques.
    pub fn ajouter(&mut self, type_enr: &str, canon: Vec<u8>) -> EnregistrementScelle {
        let politique = PolitiqueVerification::pol_fr_2027_1();
        let mut etat = EtatChaine::depuis_genese(self.source.clone(), self.genese);
        for e in &self.chaine {
            etat.avancer(e, &politique).unwrap();
        }
        let signataires: [&dyn Signataire; 2] = [&self.pq, &self.cl];
        let enr = etat
            .sceller(
                TypeEnr::nouveau(type_enr).unwrap(),
                canon,
                &politique,
                &signataires,
            )
            .unwrap();
        self.chaine.push(enr.clone());
        enr
    }

    /// `SOURCE=SEQ:HASH` de la tête de la chaîne complète.
    pub fn tete_cli(&self) -> String {
        let d = self.chaine.last().unwrap();
        format!(
            "{}={}:{}",
            self.source,
            d.en_tete.seq.get(),
            d.hash.en_hex()
        )
    }
}

/// Ligne `enregistrements.jsonl` (JCS : clés triées, canon imbriqué tel quel).
pub fn ligne_enregistrement(e: &EnregistrementScelle) -> String {
    let h = &e.en_tete;
    let canon = std::str::from_utf8(&e.canon).unwrap();
    let prev_type = h
        .prev_type_hash
        .map(|p| format!(",\"prev_type_hash\":\"{}\"", p.en_hex()))
        .unwrap_or_default();
    format!(
        "{{\"canon\":{canon},\"canon_v\":{},\"hash\":\"{}\",\"hash_alg\":{},\"num_doc\":{},\"politique_id\":\"{}\",\"prev_hash\":\"{}\"{prev_type},\"seq\":{},\"source_id\":\"{}\",\"type_enr\":\"{}\"}}",
        h.canon_v,
        e.hash.en_hex(),
        h.hash_alg.code(),
        h.num_doc.get(),
        h.politique_id,
        h.prev_hash.en_hex(),
        h.seq.get(),
        h.source_id,
        h.type_enr,
    )
}

/// Lignes `signatures.jsonl` d'un enregistrement.
pub fn lignes_signatures(e: &EnregistrementScelle) -> Vec<String> {
    e.signatures
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let role = match s.role {
                RoleSignature::Emetteur => "EMETTEUR",
                RoleSignature::Sursignature => "SURSIGNATURE",
                RoleSignature::Temoin => "TEMOIN",
            };
            format!(
                "{{\"alg_id\":{},\"idx\":{idx},\"key_id\":\"{}\",\"role\":\"{role}\",\"seq\":{},\"source_id\":\"{}\",\"valeur\":\"{}\"}}",
                s.alg_id.code(),
                hex_key(&s.key_id),
                e.en_tete.seq.get(),
                e.en_tete.source_id,
                STANDARD.encode(&s.valeur),
            )
        })
        .collect()
}

/// Jeu d'essai modifiable avant écriture.
pub struct JeuEssai {
    pub sources: Vec<SourceEssai>,
    /// Lignes d'enregistrements (modifiables par les tests).
    pub enregistrements: Vec<String>,
    /// Lignes de signatures (modifiables par les tests).
    pub signatures: Vec<String>,
}

impl JeuEssai {
    /// Une source `P-E01-P03` : 2 JET + `nb_tickets` tickets.
    pub fn simple(nb_tickets: i64) -> Self {
        Self::depuis(vec![SourceEssai::nouvelle("P-E01-P03", nb_tickets)], false)
    }

    /// Plusieurs sources ; `entrelacer` alterne leurs lignes dans le fichier.
    pub fn depuis(sources: Vec<SourceEssai>, entrelacer: bool) -> Self {
        let mut ordre: Vec<&EnregistrementScelle> = Vec::new();
        if entrelacer {
            let max = sources.iter().map(|s| s.chaine.len()).max().unwrap_or(0);
            for i in 0..max {
                for s in &sources {
                    if let Some(e) = s.chaine.get(i) {
                        ordre.push(e);
                    }
                }
            }
        } else {
            ordre = sources.iter().flat_map(|s| s.chaine.iter()).collect();
        }
        let enregistrements = ordre.iter().map(|e| ligne_enregistrement(e)).collect();
        let signatures = ordre.iter().flat_map(|e| lignes_signatures(e)).collect();
        JeuEssai {
            sources,
            enregistrements,
            signatures,
        }
    }

    pub fn sources_json(&self, avec_tete: bool) -> String {
        let items: Vec<String> = self
            .sources
            .iter()
            .map(|s| {
                let tete = if avec_tete {
                    let d = s.chaine.last().unwrap();
                    format!(",\"tete_attendue\":{{\"hash\":\"{}\",\"seq\":{}}}", d.hash.en_hex(), d.en_tete.seq.get())
                } else {
                    String::new()
                };
                format!(
                    "{{\"genese\":\"{}\",\"genese_parametres\":{{\"key_id_cl\":\"{}\",\"key_id_pq\":\"{}\",\"siren\":\"123456789\"}},\"source_id\":\"{}\"{tete}}}",
                    s.genese.en_hex(),
                    hex_key(&s.cl.key_id()),
                    hex_key(&s.pq.key_id()),
                    s.source,
                )
            })
            .collect();
        format!(
            "{{\"format\":\"TILO-VERIFY-SOURCES/1\",\"sources\":[{}]}}\n",
            items.join(",")
        )
    }

    pub fn trousseau_json(&self) -> String {
        let mut cles = Vec::new();
        for s in &self.sources {
            for sig in [&s.pq as &dyn Signataire, &s.cl as &dyn Signataire] {
                cles.push(format!(
                    "{{\"alg_id\":{},\"key_id\":\"{}\",\"source_id\":\"{}\",\"spki_der\":\"{}\"}}",
                    sig.alg_id().code(),
                    hex_key(&sig.key_id()),
                    s.source,
                    STANDARD.encode(sig.spki_der()),
                ));
            }
        }
        format!(
            "{{\"cles\":[{}],\"format\":\"TILO-VERIFY-TROUSSEAU/1\"}}\n",
            cles.join(",")
        )
    }

    /// Écrit le répertoire d'export (sans tête attendue dans sources.json).
    pub fn ecrire(&self) -> tempfile::TempDir {
        self.ecrire_avec(false)
    }

    pub fn ecrire_avec(&self, tete_dans_sources: bool) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let racine = dir.path();
        std::fs::create_dir_all(racine.join("donnees")).unwrap();
        let jsonl = |lignes: &[String]| {
            let mut t = lignes.join("\n");
            t.push('\n');
            t
        };
        std::fs::write(
            racine.join("donnees/enregistrements.jsonl"),
            jsonl(&self.enregistrements),
        )
        .unwrap();
        std::fs::write(
            racine.join("donnees/signatures.jsonl"),
            jsonl(&self.signatures),
        )
        .unwrap();
        std::fs::write(
            racine.join("sources.json"),
            self.sources_json(tete_dans_sources),
        )
        .unwrap();
        std::fs::write(racine.join("trousseau.json"), self.trousseau_json()).unwrap();
        // Ancre de confiance « externe » : non lue automatiquement, passée par --ancre.
        std::fs::write(racine.join(ANCRE), self.ancre_json()).unwrap();
        dir
    }

    /// Ancre de confiance (TILO-VERIFY-ANCRE/2) : clés connues hors export, avec leur source.
    pub fn ancre_json(&self) -> String {
        let cles: Vec<String> = self
            .sources
            .iter()
            .flat_map(|s| {
                [&s.pq.key_id(), &s.cl.key_id()].map(|k| {
                    format!(
                        "{{\"key_id\":\"{}\",\"source_id\":\"{}\"}}",
                        hex_key(k),
                        s.source
                    )
                })
            })
            .collect();
        format!(
            "{{\"cles\":[{}],\"format\":\"TILO-VERIFY-ANCRE/2\"}}\n",
            cles.join(",")
        )
    }

    /// Ancre de l'ancien format (TILO-VERIFY-ANCRE/1) : empreintes seules, sans source.
    pub fn ancre_v1_json(&self) -> String {
        let mut ids: Vec<String> = self
            .sources
            .iter()
            .flat_map(|s| [hex_key(&s.pq.key_id()), hex_key(&s.cl.key_id())])
            .map(|k| format!("\"{k}\""))
            .collect();
        ids.sort();
        format!(
            "{{\"format\":\"TILO-VERIFY-ANCRE/1\",\"key_ids\":[{}]}}\n",
            ids.join(",")
        )
    }
}

/// Nom du fichier d'ancre écrit à côté de l'export (jamais lu sans `--ancre`).
pub const ANCRE: &str = "ancre-externe.json";

/// Arguments `--ancre <fichier>` pour un répertoire écrit par [`JeuEssai::ecrire`].
pub fn ancre(dir: &Path) -> [String; 2] {
    ["--ancre".to_owned(), chemin(&dir.join(ANCRE))]
}

/// Résultat d'une exécution du binaire.
pub struct Sortie {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Exécute `tilo-verify` (binaire compilé par Cargo pour les tests d'intégration).
pub fn tilo_verify<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Sortie {
    let sortie = Command::new(env!("CARGO_BIN_EXE_tilo-verify"))
        .args(args)
        .output()
        .unwrap();
    Sortie {
        code: sortie.status.code().unwrap(),
        stdout: String::from_utf8(sortie.stdout).unwrap(),
        stderr: String::from_utf8(sortie.stderr).unwrap(),
    }
}

pub fn chemin(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn fichier(dir: &Path, relatif: &str) -> PathBuf {
    dir.join(relatif)
}

/// Rapport JSON d'une exécution `--json`.
pub fn rapport_json(dir: &Path, extra: &[&str]) -> (i32, serde_json::Value) {
    let mut args = vec!["export".to_owned(), chemin(dir), "--json".to_owned()];
    args.extend(extra.iter().map(|a| (*a).to_owned()));
    let s = tilo_verify(&args);
    let valeur = serde_json::from_str(&s.stdout)
        .unwrap_or_else(|e| panic!("JSON invalide ({e}) : {}\n{}", s.stdout, s.stderr));
    (s.code, valeur)
}

/// Codes d'anomalie du rapport JSON (toutes sources et anomalies générales).
pub fn codes(rapport: &serde_json::Value) -> Vec<String> {
    let mut codes = Vec::new();
    for s in rapport["sources"].as_array().unwrap() {
        for a in s["anomalies"].as_array().unwrap() {
            codes.push(a["code"].as_str().unwrap().to_owned());
        }
    }
    for a in rapport["pieces"]["anomalies"].as_array().unwrap() {
        codes.push(a["code"].as_str().unwrap().to_owned());
    }
    for a in rapport["anomalies_generales"].as_array().unwrap() {
        codes.push(a["code"].as_str().unwrap().to_owned());
    }
    codes
}

/// Écrit `manifeste.json` (TILO-VERIFY-MANIFESTE/1) couvrant les fichiers de l'export, comme le
/// font les exports du poste et du serveur.
pub fn ecrire_manifeste(dir: &Path) {
    let fichiers: Vec<_> = [
        "donnees/enregistrements.jsonl",
        "donnees/signatures.jsonl",
        "sources.json",
        "trousseau.json",
    ]
    .into_iter()
    .map(|c| {
        let contenu = std::fs::read(dir.join(c)).unwrap();
        tilo_fiscal::export::FichierManifeste {
            chemin: c.to_owned(),
            sha512: tilo_fiscal::hachage::sha512(&contenu),
            taille: u64::try_from(contenu.len()).unwrap(),
        }
    })
    .collect();
    std::fs::write(
        dir.join("manifeste.json"),
        tilo_fiscal::export::document_manifeste(&fichiers).unwrap(),
    )
    .unwrap();
}
