// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Organisation du serveur (schema-referentiel § 4.1, § 5.5 ; REF § 13.2-13.3) : établissements
//! et postes, en **ajout seul** (LEG-INALT-01).
//!
//! - [`DepotPg::creer_etablissement`] : version 1 d'un établissement (code figé, enseigne,
//!   adresse, SIRET facultatif, territoire de TVA, régime de consommation par défaut, fuseau),
//!   avec, dans la même transaction, le JET `PARAM_FISCAL_MODIFIE` (domaine `ETABLISSEMENT`)
//!   de la chaîne serveur, que la ligne cite (CAT § 8.1 règle 1).
//! - [`DepotPg::enroler_poste`] : enrôlement d'une source de poste `P-<etab>-<poste>` (genèse,
//!   clés publiques ML-DSA-87 + ECDSA P-384, tête) et fiche du poste dans **une** transaction,
//!   avec les JET `CLE_ENROLEMENT` puis `PARAM_FISCAL_MODIFIE` (domaine `POSTE`).
//! - [`DepotPg::remplacer_poste`] : le même enrôlement pour la source **successeur** d'un poste
//!   (`P01` → `P01B`, ADR 0002, D-INA-10), avec en plus `SOURCE_REMPLACEE` et, si une perte est
//!   constatée, `PERTE_DONNEES` (MS § 5.5, § 7.5). L'ancienne source n'accepte alors plus rien.
//!
//! Validation : double validation (deux validateurs distincts, REF § 1.5) ou mandat d'un agent
//! (D-MCP-02, politique `AGENT_MANDATE`) : le JET porte alors le champ `validation` (mode
//! `MANDAT`, politique, mention, empreinte de la demande = SHA-512 du canon de la version).
//!
//! Écart E-ORG-01 : code d'établissement `[A-Z0-9]{1,16}` (segment de source, MS § 3.2) au lieu de
//! `E[0-9]{2,4}`. Les JET d'organisation (création d'établissement, enrôlement) sont inscrits dans
//! la chaîne serveur principale ; chaque établissement publie son référentiel dans sa propre
//! chaîne `SRV-<etab>` (CAT § 8.1 règle 2).

use sqlx::Row as _;
use tilo_fiscal::auteur::AuteurAction;
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::chaine::EtatChaine;
use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::numerotation::{NatureSource, SourceId};
use tilo_fiscal::temps::Horodatage;

use crate::catalogue::MENTION_MANDAT;
use crate::{
    ChaineServeur, DepotPg, Enrolement, ErreurDepot, donnee, entier_canon, lire_tete,
    source_remplacee, vers_i64,
};

/// Territoires de TVA admis (CAT, REF § 4.1).
pub const TERRITOIRES: [&str; 4] = ["METROPOLE", "CORSE", "DOM_GMR", "DOM_GM"];

/// Régimes de consommation par défaut admis (CAT § 5.1).
pub const REGIMES: [&str; 4] = ["SUR_PLACE", "A_EMPORTER", "LIVRAISON", "SANS_OBJET"];

/// Rôle d'un poste dans l'établissement (profil de restauration : salle, comptoir ou vente à
/// emporter, bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfilPoste {
    /// Service en salle (sur place).
    Salle,
    /// Comptoir et vente à emporter.
    Comptoir,
    /// Bar.
    Bar,
}

impl ProfilPoste {
    /// Code stocké (`SALLE`, `COMPTOIR`, `BAR`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            ProfilPoste::Salle => "SALLE",
            ProfilPoste::Comptoir => "COMPTOIR",
            ProfilPoste::Bar => "BAR",
        }
    }

    /// Lit un code (insensible à la casse).
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_uppercase().as_str() {
            "SALLE" => Some(ProfilPoste::Salle),
            "COMPTOIR" => Some(ProfilPoste::Comptoir),
            "BAR" => Some(ProfilPoste::Bar),
            _ => None,
        }
    }

    /// Régime de consommation par défaut du poste (`A_EMPORTER` au comptoir).
    #[must_use]
    pub const fn regime_defaut(self) -> &'static str {
        match self {
            ProfilPoste::Comptoir => "A_EMPORTER",
            ProfilPoste::Salle | ProfilPoste::Bar => "SUR_PLACE",
        }
    }
}

/// Fiche d'un établissement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FicheEtablissement {
    /// Code figé (`[A-Z0-9]{1,16}`), segment des sources `P-<code>-<poste>`.
    pub code: String,
    /// Enseigne imprimée.
    pub enseigne: String,
    /// Adresse postale (une ligne).
    pub adresse: String,
    /// SIRET (14 chiffres, clé de Luhn), facultatif.
    pub siret: Option<String>,
    /// Territoire de TVA (`METROPOLE`, `CORSE`, `DOM_GMR`, `DOM_GM`).
    pub territoire_tva: String,
    /// Régime de consommation par défaut (`SUR_PLACE`, `A_EMPORTER`, …).
    pub regime_conso_defaut: String,
    /// Fuseau IANA (`Europe/Paris`).
    pub fuseau: String,
}

/// Établissement enregistré (dernière version).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EtablissementEnregistre {
    /// Fiche.
    pub fiche: FicheEtablissement,
    /// Version.
    pub version: u32,
    /// Publication (RFC 3339).
    pub valide_depuis: String,
    /// Date d'effet.
    pub effet_au: String,
    /// JET `PARAM_FISCAL_MODIFIE` cité (source, seq).
    pub jet: (String, u64),
}

/// Fiche d'un poste à enrôler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FichePoste {
    /// Établissement (code).
    pub etablissement: String,
    /// Code du poste dans l'établissement (`P01`).
    pub code: String,
    /// Libellé (« Caisse salle »).
    pub libelle: String,
    /// Rôle.
    pub profil: ProfilPoste,
}

impl FichePoste {
    /// Source réelle `P-<etab>-<poste>`.
    pub fn source(&self) -> Result<SourceId, ErreurDepot> {
        SourceId::nouveau(&format!("P-{}-{}", self.etablissement, self.code))
            .map_err(|e| refus(e.to_string()))
    }

    /// Source de formation `F-<etab>-<poste>` (base séparée, jamais synchronisée).
    pub fn source_formation(&self) -> Result<SourceId, ErreurDepot> {
        SourceId::nouveau(&format!("F-{}-{}", self.etablissement, self.code))
            .map_err(|e| refus(e.to_string()))
    }
}

/// Poste enregistré (dernière version).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosteEnregistre {
    /// Établissement.
    pub etablissement: String,
    /// Code.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Profil (`SALLE`, `COMPTOIR`, `BAR`).
    pub profil: String,
    /// Source réelle.
    pub source: String,
    /// Source de formation.
    pub source_formation: String,
    /// Version de la fiche.
    pub version: u32,
    /// Publication (RFC 3339).
    pub valide_depuis: String,
    /// JET `PARAM_FISCAL_MODIFIE` cité (source, seq).
    pub jet: (String, u64),
    /// JET `CLE_ENROLEMENT` (seq dans la même chaîne).
    pub jet_enrolement_seq: u64,
    /// Source successeur qui l'a remplacé (ADR 0002).
    pub remplace_par: Option<String>,
}

/// Perte d'enregistrements constatée par un responsable (MS § 7.5). Rien n'est reconstitué.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerteConstatee {
    /// Dernier `seq` que l'ancienne source a émis, s'il est connu.
    pub jusqu_a_seq: Option<u64>,
    /// Estimations (Z imprimés, relevés du TPE).
    pub estimations: String,
}

/// Remplacement d'une source par son successeur (ADR 0002, MS § 5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remplacement {
    /// Motif (vol, base perdue, sauvegarde ancienne restaurée…).
    pub motif: String,
    /// Responsable qui déclare le remplacement et, le cas échéant, la perte.
    pub responsable: String,
    /// Perte constatée ; `None` si le responsable déclare que rien ne manque.
    pub perte: Option<PerteConstatee>,
}

/// Validation d'une version d'organisation (REF § 1.5, D-MCP-02).
#[derive(Clone, Copy, Debug)]
pub enum ValidationOrganisation<'a> {
    /// Double validation : deux identifiants distincts.
    Validateurs(&'a [String]),
    /// Mandat d'un agent (politique `AGENT_MANDATE`).
    Mandat {
        /// Auteur inscrit comme unique validateur (`MCP:<compte>`).
        mandataire: &'a str,
        /// Version de la politique de validation.
        politique_v: u32,
    },
}

fn refus(m: impl Into<String>) -> ErreurDepot {
    ErreurDepot::Referentiel(m.into())
}

/// Clé de Luhn (SIRET).
fn luhn_ok(chiffres: &str) -> bool {
    let mut somme = 0u32;
    for (i, c) in chiffres.bytes().rev().enumerate() {
        let mut d = u32::from(c.saturating_sub(b'0'));
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        somme += d;
    }
    somme.is_multiple_of(10)
}

fn texte(valeur: &str, champ: &str, max: usize) -> Result<String, ErreurDepot> {
    let t = canon::normaliser_texte(valeur.trim());
    if t.is_empty() || t.chars().count() > max {
        return Err(refus(format!("{champ} : 1 à {max} caractères")));
    }
    canon::verifier_texte(&t).map_err(|e| refus(format!("{champ} : {e}")))?;
    Ok(t)
}

impl FicheEtablissement {
    /// Contrôle et normalise la fiche (code figé, SIRET de Luhn, territoire, régime, fuseau).
    pub fn valider(&self) -> Result<FicheEtablissement, ErreurDepot> {
        let code = self.code.trim().to_owned();
        if !(1..=16).contains(&code.len())
            || !code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err(refus("code d'établissement : 1 à 16 caractères [A-Z0-9]"));
        }
        let siret = match self
            .siret
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => None,
            Some(s) => {
                if s.len() != 14 || !s.bytes().all(|b| b.is_ascii_digit()) || !luhn_ok(s) {
                    return Err(refus("SIRET : 14 chiffres avec clé de Luhn valide"));
                }
                Some(s.to_owned())
            }
        };
        let territoire = self.territoire_tva.trim().to_ascii_uppercase();
        if !TERRITOIRES.contains(&territoire.as_str()) {
            return Err(refus(format!(
                "territoire de TVA {territoire} inconnu ({})",
                TERRITOIRES.join(", ")
            )));
        }
        let regime = self.regime_conso_defaut.trim().to_ascii_uppercase();
        if !REGIMES.contains(&regime.as_str()) {
            return Err(refus(format!(
                "régime de consommation {regime} inconnu ({})",
                REGIMES.join(", ")
            )));
        }
        let fuseau = self.fuseau.trim().to_owned();
        if fuseau.is_empty()
            || fuseau.len() > 64
            || !fuseau
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-+".contains(&b))
        {
            return Err(refus("fuseau : identifiant IANA attendu (Europe/Paris)"));
        }
        Ok(FicheEtablissement {
            code,
            enseigne: texte(&self.enseigne, "enseigne", 120)?,
            adresse: texte(&self.adresse, "adresse", 240)?,
            siret,
            territoire_tva: territoire,
            regime_conso_defaut: regime,
            fuseau,
        })
    }

    fn canon(
        &self,
        version: u32,
        valide_depuis: &str,
        effet: &str,
    ) -> Result<Vec<u8>, ErreurDepot> {
        let mut champs = vec![
            ("objet", ValeurCanonique::chaine("ETABLISSEMENT")),
            ("code", ValeurCanonique::chaine(&self.code)),
            ("version", ValeurCanonique::Entier(i64::from(version))),
            ("valide_depuis", ValeurCanonique::chaine(valide_depuis)),
            ("effet", ValeurCanonique::chaine(effet)),
            ("enseigne", ValeurCanonique::chaine(&self.enseigne)),
            ("adresse", ValeurCanonique::chaine(&self.adresse)),
            (
                "territoire_tva",
                ValeurCanonique::chaine(&self.territoire_tva),
            ),
            (
                "regime_conso_defaut",
                ValeurCanonique::chaine(&self.regime_conso_defaut),
            ),
            ("fuseau", ValeurCanonique::chaine(&self.fuseau)),
        ];
        if let Some(s) = &self.siret {
            champs.push(("siret", ValeurCanonique::chaine(s)));
        }
        canon::encoder(&ValeurCanonique::objet(champs)).map_err(donnee)
    }
}

impl FichePoste {
    /// Contrôle et normalise la fiche (code `P01`…, libellé).
    pub fn valider(&self) -> Result<FichePoste, ErreurDepot> {
        let code = self.code.trim().to_ascii_uppercase();
        let chiffres = code.strip_prefix('P').unwrap_or("");
        if !(2..=3).contains(&chiffres.len()) || !chiffres.bytes().all(|b| b.is_ascii_digit()) {
            return Err(refus("code de poste : P suivi de 2 ou 3 chiffres (P01)"));
        }
        Ok(FichePoste {
            etablissement: self.etablissement.trim().to_owned(),
            code,
            libelle: texte(&self.libelle, "libellé du poste", 80)?,
            profil: self.profil,
        })
    }

    /// Comme [`Self::valider`], pour le successeur de `ancienne` : même établissement et même
    /// poste physique, suffixe de génération postérieur (`P01` → `P01B` → `P01C`, D-INA-10).
    pub fn valider_successeur(&self, ancienne: &SourceId) -> Result<FichePoste, ErreurDepot> {
        let code = self.code.trim().to_ascii_uppercase();
        let (base, generation) = generation(&code);
        let mut fiche = FichePoste {
            code: base.to_owned(),
            ..self.clone()
        }
        .valider()?;
        let prefixe = format!("P-{}-", fiche.etablissement);
        let remplace = ancienne
            .as_str()
            .strip_prefix(&prefixe)
            .map(self::generation);
        if !remplace.is_some_and(|(b, g)| b == base && g < generation) {
            return Err(refus(format!(
                "{code} n'est pas un successeur de {ancienne} (suffixe de génération : P01 → P01B)"
            )));
        }
        fiche.code = code;
        Ok(fiche)
    }

    fn canon(
        &self,
        version: u32,
        valide_depuis: &str,
        effet: &str,
        source: &SourceId,
        formation: &SourceId,
        key_ids: &[String],
    ) -> Result<Vec<u8>, ErreurDepot> {
        canon::encoder(&ValeurCanonique::objet([
            ("objet", ValeurCanonique::chaine("POSTE")),
            (
                "etablissement",
                ValeurCanonique::chaine(&self.etablissement),
            ),
            ("code", ValeurCanonique::chaine(&self.code)),
            ("version", ValeurCanonique::Entier(i64::from(version))),
            ("valide_depuis", ValeurCanonique::chaine(valide_depuis)),
            ("effet", ValeurCanonique::chaine(effet)),
            ("libelle", ValeurCanonique::chaine(&self.libelle)),
            ("profil", ValeurCanonique::chaine(self.profil.code())),
            ("source_active", ValeurCanonique::chaine(source.as_str())),
            (
                "source_formation",
                ValeurCanonique::chaine(formation.as_str()),
            ),
            (
                "key_ids",
                ValeurCanonique::Tableau(
                    key_ids.iter().map(|k| ValeurCanonique::chaine(k)).collect(),
                ),
            ),
        ]))
        .map_err(donnee)
    }
}

/// Code de poste et suffixe de génération (`P01B` → `P01`, `B`) ; `A` pour la première source.
fn generation(code: &str) -> (&str, char) {
    match code.char_indices().next_back() {
        Some((i, l @ 'B'..='Z')) if i > 0 => (code.get(..i).unwrap_or(code), l),
        _ => (code, 'A'),
    }
}

/// Détails communs du JET `PARAM_FISCAL_MODIFIE` d'une version d'organisation.
fn details_param_fiscal(
    domaine: &str,
    table: &str,
    id: &str,
    hash: &Empreinte512,
    effet: &str,
    auteur: &AuteurAction,
    validation: ValidationOrganisation<'_>,
) -> Result<Vec<(&'static str, ValeurCanonique)>, ErreurDepot> {
    let mut details = vec![
        ("domaine", ValeurCanonique::chaine(domaine)),
        ("table", ValeurCanonique::chaine(table)),
        ("id", ValeurCanonique::chaine(id)),
        ("version", ValeurCanonique::Entier(1)),
        ("hash_contenu", ValeurCanonique::chaine(&hash.en_hex())),
        (
            "resume_diff",
            ValeurCanonique::Tableau(vec![ValeurCanonique::objet([(
                "operation",
                ValeurCanonique::chaine("CREATION"),
            )])]),
        ),
        ("auteur", auteur.en_valeur()),
        ("effet_au", ValeurCanonique::chaine(effet)),
    ];
    match validation {
        ValidationOrganisation::Validateurs(v) => {
            if v.len() != 2 || v.first() == v.get(1) {
                return Err(refus(
                    "donnée fiscale : deux validateurs distincts exigés (REF § 1.5)",
                ));
            }
            details.push((
                "validateurs",
                ValeurCanonique::Tableau(v.iter().map(|x| ValeurCanonique::chaine(x)).collect()),
            ));
        }
        ValidationOrganisation::Mandat {
            mandataire,
            politique_v,
        } => {
            if mandataire.trim().is_empty() {
                return Err(refus("validation par mandat : mandataire exigé (D-MCP-02)"));
            }
            details.push((
                "validateurs",
                ValeurCanonique::Tableau(vec![ValeurCanonique::chaine(mandataire)]),
            ));
            details.push((
                "validation",
                ValeurCanonique::objet([
                    ("mode", ValeurCanonique::chaine("MANDAT")),
                    ("politique", ValeurCanonique::chaine("AGENT_MANDATE")),
                    (
                        "politique_v",
                        ValeurCanonique::Entier(i64::from(politique_v)),
                    ),
                    ("mention", ValeurCanonique::chaine(MENTION_MANDAT)),
                    (
                        "empreinte_proposition",
                        ValeurCanonique::chaine(&hash.en_hex()),
                    ),
                ]),
            ));
        }
    }
    Ok(details)
}

/// Date d'effet (jour UTC de la publication) et publication RFC 3339.
fn dates(maintenant: Horodatage) -> Result<(String, String), ErreurDepot> {
    let rfc = maintenant.en_rfc3339();
    let jour = rfc
        .get(..10)
        .ok_or_else(|| donnee("horodatage illisible"))?
        .to_owned();
    Ok((rfc, jour))
}

fn vers_u32(v: i32) -> Result<u32, ErreurDepot> {
    u32::try_from(v).map_err(|_| donnee("version négative"))
}

fn vers_u64(v: i64) -> Result<u64, ErreurDepot> {
    u64::try_from(v).map_err(|_| donnee("seq négatif"))
}

impl DepotPg {
    /// Crée un établissement (version 1) avec son JET `PARAM_FISCAL_MODIFIE` (domaine
    /// `ETABLISSEMENT`) dans la même transaction. Un code ou un SIRET déjà présent est refusé
    /// (code figé, jamais réattribué, I-REF-03).
    pub async fn creer_etablissement(
        &self,
        serveur: &ChaineServeur,
        fiche: &FicheEtablissement,
        auteur: &AuteurAction,
        validation: ValidationOrganisation<'_>,
        maintenant: Horodatage,
    ) -> Result<EtablissementEnregistre, ErreurDepot> {
        auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        let fiche = fiche.valider()?;
        if self.etablissement(&fiche.code).await?.is_some() {
            return Err(refus(format!(
                "établissement {} déjà créé (code figé : une modification est une nouvelle \
                 version)",
                fiche.code
            )));
        }
        let (valide_depuis, effet) = dates(maintenant)?;
        let canon = fiche.canon(1, &valide_depuis, &effet)?;
        let hash = sha512(&canon);
        let details = details_param_fiscal(
            "ETABLISSEMENT",
            "etablissement_version",
            &fiche.code,
            &hash,
            &effet,
            auteur,
            validation,
        )?;
        let mut tx = self.pool.begin().await?;
        let mut etat = self.etat_serveur(&mut tx, serveur).await?;
        let ev = serveur.evenement(CodeJet::ParamFiscalModifie, maintenant, details)?;
        let jet = self.jet_serveur(&mut tx, serveur, &mut etat, &ev).await?;
        sqlx::query(
            "INSERT INTO referentiel.etablissement_version (id, version, valide_depuis, effet_au, \
             enseigne, adresse, siret, territoire_tva, regime_conso_defaut, fuseau, hash_contenu, \
             canon, jet_source_id, jet_seq) VALUES ($1, 1, $2::timestamptz, $3::date, $4, $5, $6, \
             $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(&fiche.code)
        .bind(&valide_depuis)
        .bind(&effet)
        .bind(&fiche.enseigne)
        .bind(&fiche.adresse)
        .bind(fiche.siret.as_deref())
        .bind(&fiche.territoire_tva)
        .bind(&fiche.regime_conso_defaut)
        .bind(&fiche.fuseau)
        .bind(hash.octets().as_slice())
        .bind(canon.as_slice())
        .bind(serveur.source_id().as_str())
        .bind(vers_i64(jet.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(etablissement = %fiche.code, "établissement créé");
        Ok(EtablissementEnregistre {
            fiche,
            version: 1,
            valide_depuis,
            effet_au: effet,
            jet: (
                serveur.source_id().as_str().to_owned(),
                jet.en_tete.seq.get(),
            ),
        })
    }

    /// Établissements (dernière version de chacun), par code.
    pub async fn etablissements(&self) -> Result<Vec<EtablissementEnregistre>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT DISTINCT ON (id) id, version, valide_depuis::text AS valide_depuis, \
             effet_au::text AS effet_au, enseigne, adresse, siret, territoire_tva, \
             regime_conso_defaut, fuseau, jet_source_id, jet_seq \
             FROM referentiel.etablissement_version ORDER BY id, version DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                Ok(EtablissementEnregistre {
                    fiche: FicheEtablissement {
                        code: l.try_get("id")?,
                        enseigne: l.try_get("enseigne")?,
                        adresse: l.try_get("adresse")?,
                        siret: l.try_get("siret")?,
                        territoire_tva: l.try_get("territoire_tva")?,
                        regime_conso_defaut: l.try_get("regime_conso_defaut")?,
                        fuseau: l.try_get("fuseau")?,
                    },
                    version: vers_u32(l.try_get("version")?)?,
                    valide_depuis: l.try_get("valide_depuis")?,
                    effet_au: l.try_get("effet_au")?,
                    jet: (
                        l.try_get("jet_source_id")?,
                        vers_u64(l.try_get("jet_seq")?)?,
                    ),
                })
            })
            .collect()
    }

    /// Dernière version d'un établissement.
    pub async fn etablissement(
        &self,
        code: &str,
    ) -> Result<Option<EtablissementEnregistre>, ErreurDepot> {
        Ok(self
            .etablissements()
            .await?
            .into_iter()
            .find(|e| e.fiche.code == code))
    }

    /// Enrôle un poste : source `P-<etab>-<poste>` (genèse, clés publiques, tête), fiche du poste
    /// (version 1) et JET `CLE_ENROLEMENT` puis `PARAM_FISCAL_MODIFIE` (domaine `POSTE`), le
    /// tout dans **une** transaction (jamais de source sans fiche ni de fiche sans JET).
    /// `demande.source_id` doit être la source de la fiche ; l'établissement doit exister.
    pub async fn enroler_poste(
        &self,
        serveur: &ChaineServeur,
        fiche: &FichePoste,
        demande: &Enrolement,
        auteur: &AuteurAction,
        validation: ValidationOrganisation<'_>,
        maintenant: Horodatage,
    ) -> Result<PosteEnregistre, ErreurDepot> {
        auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        if demande.source_precedente.is_some() {
            return Err(refus(
                "remplacement d'un poste : motif et constat de perte exigés (MS § 7.5)",
            ));
        }
        let fiche = fiche.valider()?;
        self.inscrire_poste(
            serveur, fiche, demande, None, auteur, validation, maintenant,
        )
        .await
    }

    /// Enrôle la source successeur d'un poste (ADR 0002, D-INA-10, TECH-NUM-01) : même
    /// transaction que [`Self::enroler_poste`], plus les JET `SOURCE_REMPLACEE` et, si une perte
    /// est constatée, `PERTE_DONNEES`. `demande.source_precedente` porte l'ancienne source et sa
    /// tête, contrôlée sous verrou : la genèse engage exactement ce que le serveur a reçu, et
    /// l'ancienne source n'accepte ensuite plus aucun enregistrement nouveau. Refusé si elle est
    /// déjà remplacée. Aucune écriture existante n'est touchée.
    #[allow(clippy::too_many_arguments)]
    pub async fn remplacer_poste(
        &self,
        serveur: &ChaineServeur,
        fiche: &FichePoste,
        demande: &Enrolement,
        remplacement: &Remplacement,
        auteur: &AuteurAction,
        validation: ValidationOrganisation<'_>,
        maintenant: Horodatage,
    ) -> Result<PosteEnregistre, ErreurDepot> {
        auteur
            .valider()
            .map_err(|e| refus(format!("auteur : {e}")))?;
        let Some((ancienne, _)) = &demande.source_precedente else {
            return Err(refus("remplacement : source remplacée et sa tête exigées"));
        };
        let fiche = fiche.valider_successeur(ancienne)?;
        let remplacement = Remplacement {
            motif: texte(&remplacement.motif, "motif du remplacement", 200)?,
            responsable: texte(&remplacement.responsable, "responsable", 80)?,
            perte: match &remplacement.perte {
                Some(p) => Some(PerteConstatee {
                    jusqu_a_seq: p.jusqu_a_seq,
                    estimations: texte(&p.estimations, "estimations de la perte", 500)?,
                }),
                None => None,
            },
        };
        let r = Some(&remplacement);
        self.inscrire_poste(serveur, fiche, demande, r, auteur, validation, maintenant)
            .await
    }

    /// Premier code de successeur libre du poste `code` (`P01` → `P01B`).
    pub async fn code_successeur(
        &self,
        etablissement: &str,
        code: &str,
    ) -> Result<String, ErreurDepot> {
        let (base, courante) = generation(code);
        for lettre in ('B'..='Z').filter(|l| *l > courante) {
            let candidat = format!("{base}{lettre}");
            let source = SourceId::nouveau(&format!("P-{etablissement}-{candidat}"))
                .map_err(|e| refus(e.to_string()))?;
            if self.tete(&source).await?.is_none() {
                return Ok(candidat);
            }
        }
        Err(refus(format!(
            "aucun code de successeur libre après {code}"
        )))
    }

    /// JET de la chaîne serveur qui constatent un remplacement (INA § 6.4.8).
    fn jets_remplacement(
        serveur: &ChaineServeur,
        r: &Remplacement,
        nouvelle: &SourceId,
        (ancienne, seq, hash): (&SourceId, u64, Empreinte512),
        auteur: &AuteurAction,
        maintenant: Horodatage,
    ) -> Result<Vec<EvenementJet>, ErreurDepot> {
        let mut evs = vec![serveur.evenement(
            CodeJet::SourceRemplacee,
            maintenant,
            vec![
                ("ancienne", ValeurCanonique::chaine(ancienne.as_str())),
                ("nouvelle", ValeurCanonique::chaine(nouvelle.as_str())),
                (
                    "tete_ancienne",
                    ValeurCanonique::objet([
                        ("seq", entier_canon(seq)?),
                        ("hash", ValeurCanonique::chaine(&hash.en_hex())),
                    ]),
                ),
                ("motif", ValeurCanonique::chaine(&r.motif)),
            ],
        )?];
        if let Some(p) = &r.perte {
            let de = seq.saturating_add(1);
            if p.jusqu_a_seq.is_some_and(|a| a < de) {
                return Err(refus(format!(
                    "perte : le serveur a déjà reçu {ancienne} jusqu'au n° {seq}"
                )));
            }
            let a = match p.jusqu_a_seq {
                Some(a) => entier_canon(a)?,
                None => ValeurCanonique::chaine("INCONNU"),
            };
            evs.push(serveur.evenement(
                CodeJet::PerteDonnees,
                maintenant,
                vec![
                    ("source", ValeurCanonique::chaine(ancienne.as_str())),
                    ("dernier_seq_connu", entier_canon(seq)?),
                    (
                        "intervalle_perdu",
                        ValeurCanonique::objet([("de", entier_canon(de)?), ("a", a)]),
                    ),
                    ("estimations", ValeurCanonique::chaine(&p.estimations)),
                    ("responsable", ValeurCanonique::chaine(&r.responsable)),
                ],
            )?);
        }
        for ev in &mut evs {
            ev.operateur = Some(crate::operateur(auteur));
        }
        Ok(evs)
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    async fn inscrire_poste(
        &self,
        serveur: &ChaineServeur,
        fiche: FichePoste,
        demande: &Enrolement,
        remplacement: Option<&Remplacement>,
        auteur: &AuteurAction,
        validation: ValidationOrganisation<'_>,
        maintenant: Horodatage,
    ) -> Result<PosteEnregistre, ErreurDepot> {
        let source = fiche.source()?;
        let formation = fiche.source_formation()?;
        if demande.source_id != source || source.nature() != NatureSource::Poste {
            return Err(refus(format!(
                "la demande d'enrôlement vise {} au lieu de {source}",
                demande.source_id
            )));
        }
        if self.etablissement(&fiche.etablissement).await?.is_none() {
            return Err(refus(format!(
                "établissement {} inconnu : le créer d'abord",
                fiche.etablissement
            )));
        }
        if self.tete(&source).await?.is_some() {
            return Err(refus(format!(
                "source {source} déjà enrôlée (un identifiant n'est jamais réattribué, MS § 3.2)"
            )));
        }
        let (pq, cl, genese) = Self::cles_et_genese(demande)?;
        let key_ids = vec![
            Empreinte512::depuis_octets(*pq.key_id().octets()).en_hex(),
            Empreinte512::depuis_octets(*cl.key_id().octets()).en_hex(),
        ];
        let (valide_depuis, effet) = dates(maintenant)?;
        let canon = fiche.canon(1, &valide_depuis, &effet, &source, &formation, &key_ids)?;
        let hash = sha512(&canon);
        let details = details_param_fiscal(
            "POSTE",
            "poste_version",
            source.as_str(),
            &hash,
            &effet,
            auteur,
            validation,
        )?;
        let mut tx = self.pool.begin().await?;
        // Ordre des verrous : poste → SRV (MS § 7.2). Aucun lot de l'ancienne source ne peut
        // s'intercaler entre la tête engagée dans la genèse et l'enrôlement.
        let mut suite = Vec::new();
        if let (Some(r), Some((ancienne, tete))) = (remplacement, &demande.source_precedente) {
            let connue = lire_tete(&mut tx, ancienne.as_str(), true).await?;
            if source_remplacee(&mut tx, ancienne).await? {
                return Err(refus(format!("{ancienne} a déjà une source successeur")));
            }
            let seq = connue.map_or(0, |(seq, _, _)| seq);
            let ancienne = (ancienne, seq, *tete);
            suite = Self::jets_remplacement(serveur, r, &source, ancienne, auteur, maintenant)?;
        }
        let mut etat: EtatChaine = self.etat_serveur(&mut tx, serveur).await?;
        Self::enroler_dans(&mut tx, demande, &pq, &cl, genese).await?;
        let mut enrolement = serveur.evenement(
            CodeJet::CleEnrolement,
            maintenant,
            vec![
                ("source", ValeurCanonique::chaine(source.as_str())),
                (
                    "key_ids",
                    ValeurCanonique::Tableau(
                        key_ids.iter().map(|k| ValeurCanonique::chaine(k)).collect(),
                    ),
                ),
                (
                    "empreinte_attestation",
                    ValeurCanonique::chaine("AUCUNE_ATTESTATION_MATERIELLE"),
                ),
            ],
        )?;
        enrolement.operateur = Some(crate::operateur(auteur));
        let jet_enrolement = self
            .jet_serveur(&mut tx, serveur, &mut etat, &enrolement)
            .await?;
        let ev = serveur.evenement(CodeJet::ParamFiscalModifie, maintenant, details)?;
        let jet = self.jet_serveur(&mut tx, serveur, &mut etat, &ev).await?;
        for ev in &suite {
            self.jet_serveur(&mut tx, serveur, &mut etat, ev).await?;
        }
        sqlx::query(
            "INSERT INTO referentiel.poste_version (id, version, valide_depuis, effet_au, \
             etablissement, code, libelle, profil, source_formation, hash_contenu, canon, \
             jet_source_id, jet_seq, jet_enrolement_seq) VALUES ($1, 1, $2::timestamptz, $3::date, \
             $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(source.as_str())
        .bind(&valide_depuis)
        .bind(&effet)
        .bind(&fiche.etablissement)
        .bind(&fiche.code)
        .bind(&fiche.libelle)
        .bind(fiche.profil.code())
        .bind(formation.as_str())
        .bind(hash.octets().as_slice())
        .bind(canon.as_slice())
        .bind(serveur.source_id().as_str())
        .bind(vers_i64(jet.en_tete.seq.get())?)
        .bind(vers_i64(jet_enrolement.en_tete.seq.get())?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(source = %source, "poste enrôlé");
        Ok(PosteEnregistre {
            etablissement: fiche.etablissement.clone(),
            code: fiche.code.clone(),
            libelle: fiche.libelle.clone(),
            profil: fiche.profil.code().to_owned(),
            source: source.as_str().to_owned(),
            source_formation: formation.as_str().to_owned(),
            version: 1,
            valide_depuis,
            jet: (
                serveur.source_id().as_str().to_owned(),
                jet.en_tete.seq.get(),
            ),
            jet_enrolement_seq: jet_enrolement.en_tete.seq.get(),
            remplace_par: None,
        })
    }

    /// Postes (dernière version de chacun), éventuellement d'un seul établissement.
    pub async fn postes(
        &self,
        etablissement: Option<&str>,
    ) -> Result<Vec<PosteEnregistre>, ErreurDepot> {
        let lignes = sqlx::query(
            "SELECT DISTINCT ON (id) id, version, valide_depuis::text AS valide_depuis, \
             etablissement, code, libelle, profil, source_formation, jet_source_id, jet_seq, \
             jet_enrolement_seq, (SELECT s.source_id FROM fiscal.source s \
               WHERE s.source_precedente = poste_version.id LIMIT 1) AS remplace_par \
             FROM referentiel.poste_version \
             WHERE $1::text IS NULL OR etablissement = $1 ORDER BY id, version DESC",
        )
        .bind(etablissement)
        .fetch_all(&self.pool)
        .await?;
        lignes
            .iter()
            .map(|l| {
                Ok(PosteEnregistre {
                    source: l.try_get("id")?,
                    etablissement: l.try_get("etablissement")?,
                    code: l.try_get("code")?,
                    libelle: l.try_get("libelle")?,
                    profil: l.try_get("profil")?,
                    source_formation: l.try_get("source_formation")?,
                    version: vers_u32(l.try_get("version")?)?,
                    valide_depuis: l.try_get("valide_depuis")?,
                    jet: (
                        l.try_get("jet_source_id")?,
                        vers_u64(l.try_get("jet_seq")?)?,
                    ),
                    jet_enrolement_seq: vers_u64(l.try_get("jet_enrolement_seq")?)?,
                    remplace_par: l.try_get("remplace_par")?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    fn fiche() -> FicheEtablissement {
        FicheEtablissement {
            code: "PIZZ".to_owned(),
            enseigne: "Pizzeria (démo)".to_owned(),
            adresse: "1 rue de la Démo, 75000 Paris".to_owned(),
            siret: None,
            territoire_tva: "metropole".to_owned(),
            regime_conso_defaut: "SUR_PLACE".to_owned(),
            fuseau: "Europe/Paris".to_owned(),
        }
    }

    #[test]
    fn fiche_etablissement_controlee() {
        let f = fiche().valider().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(f.territoire_tva, "METROPOLE");
        let mut mauvais = fiche();
        mauvais.code = "pizz-1".to_owned();
        assert!(mauvais.valider().is_err());
        let mut siret = fiche();
        siret.siret = Some("12345678900016".to_owned());
        assert!(siret.valider().is_err(), "clé de Luhn fausse");
        siret.siret = Some("12345678900015".to_owned());
        assert!(siret.valider().is_ok());
        let mut territoire = fiche();
        territoire.territoire_tva = "LUNE".to_owned();
        assert!(territoire.valider().is_err());
    }

    #[test]
    fn fiche_poste_controlee() {
        let p = FichePoste {
            etablissement: "PIZZ".to_owned(),
            code: "p01".to_owned(),
            libelle: "Salle".to_owned(),
            profil: ProfilPoste::Salle,
        };
        let v = p.valider().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(v.code, "P01");
        assert_eq!(
            v.source().map(|s| s.as_str().to_owned()).ok().as_deref(),
            Some("P-PIZZ-P01")
        );
        let mut mauvais = p.clone();
        mauvais.code = "X1".to_owned();
        assert!(mauvais.valider().is_err());
        // Successeur (D-INA-10) : même poste, génération suivante ; jamais par l'enrôlement simple.
        let ancienne = |s: &str| SourceId::nouveau(s).unwrap_or_else(|e| panic!("{e}"));
        let mut b = p.clone();
        b.code = "p01b".to_owned();
        assert!(b.valider().is_err());
        assert!(b.valider_successeur(&ancienne("P-PIZZ-P01")).is_ok());
        assert!(p.valider_successeur(&ancienne("P-PIZZ-P01")).is_err());
        for autre in ["P-PIZZ-P02", "P-AUTRE-P01", "P-PIZZ-P01B", "P-PIZZ-P01C"] {
            assert!(b.valider_successeur(&ancienne(autre)).is_err(), "{autre}");
        }
        assert_eq!(ProfilPoste::depuis_code("bar"), Some(ProfilPoste::Bar));
        assert_eq!(ProfilPoste::Comptoir.regime_defaut(), "A_EMPORTER");
    }
}
