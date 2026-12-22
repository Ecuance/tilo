// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Services injectés dans le noyau : horloge, authentification des opérateurs, catalogue,
//! signataires, et configuration du poste. Chaque service est un trait (`Send + Sync`) pour que
//! l'application (Tauri) branche ses implémentations réelles (TPM/HSM, référentiel local, NTP…)
//! et que les tests utilisent des implémentations en mémoire.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tilo_domain::catalogue::{LigneResolue, RegimeConsommation};
use tilo_domain::reglement::MoyensPaiement;
use tilo_domain::valeurs::Quantite;
use tilo_fiscal::cloture::{Exercice, ParametresCloture};
use tilo_fiscal::jet::{RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::SourceId;
use tilo_fiscal::signature::{Signataire, SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;

use crate::erreurs::ErreurNoyau;

// ---------------------------------------------------------------- Horloge

/// Instant fourni par l'horloge du poste : UTC, décalage local et journée commerciale (coupure
/// appliquée, MS § 8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantPoste {
    /// Instant UTC (millisecondes).
    pub horodatage: Horodatage,
    /// Décalage du fuseau local, en minutes.
    pub tz_min: i16,
    /// Journée commerciale.
    pub date_metier: DateMetier,
}

/// Horloge du poste (les crates fiscales n'ont pas d'horloge : le temps est injecté).
pub trait Horloge: Send + Sync {
    /// Instant courant.
    fn maintenant(&self) -> Result<InstantPoste, ErreurNoyau>;
}

/// Horloge système à **fuseau fixe** (décalage constant) et heure de coupure de la journée
/// commerciale. Limite connue : pas de changement d'heure (à remplacer par une base de fuseaux).
#[derive(Clone, Copy, Debug)]
pub struct HorlogeSysteme {
    /// Décalage local en minutes (ex. 60 pour UTC+1).
    pub tz_min: i16,
    /// Heure de coupure en minutes après minuit local (ex. 240 pour 04:00).
    pub coupure_min: u16,
}

const MS_JOUR: i64 = 86_400_000;

/// Date civile (proleptique grégorienne) d'un nombre de jours depuis le 1970-01-01, en
/// arithmétique entière (algorithme « days from civil » inversé).
fn date_depuis_jours(jours: i64) -> Result<DateMetier, ErreurNoyau> {
    let z = jours
        .checked_add(719_468)
        .ok_or_else(|| ErreurNoyau::Horloge("date hors plage".to_owned()))?;
    let ere = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let jour = doy - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = yoe + ere * 400 + i64::from(mois <= 2);
    let erreur = || ErreurNoyau::Horloge("date hors plage".to_owned());
    DateMetier::nouvelle(
        u16::try_from(annee).map_err(|_| erreur())?,
        u8::try_from(mois).map_err(|_| erreur())?,
        u8::try_from(jour).map_err(|_| erreur())?,
    )
    .map_err(|e| ErreurNoyau::Horloge(e.to_string()))
}

impl HorlogeSysteme {
    /// Instant correspondant à des millisecondes UNIX données (utile aux tests de la coupure).
    pub fn instant(&self, ms_unix: i64) -> Result<InstantPoste, ErreurNoyau> {
        let local = ms_unix
            .checked_add(i64::from(self.tz_min) * 60_000)
            .and_then(|l| l.checked_sub(i64::from(self.coupure_min) * 60_000))
            .ok_or_else(|| ErreurNoyau::Horloge("instant hors plage".to_owned()))?;
        Ok(InstantPoste {
            horodatage: Horodatage::depuis_ms_unix(ms_unix)
                .map_err(|e| ErreurNoyau::Horloge(e.to_string()))?,
            tz_min: self.tz_min,
            date_metier: date_depuis_jours(local.div_euclid(MS_JOUR))?,
        })
    }
}

impl Horloge for HorlogeSysteme {
    fn maintenant(&self) -> Result<InstantPoste, ErreurNoyau> {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| ErreurNoyau::Horloge(e.to_string()))?
            .as_millis();
        self.instant(i64::try_from(ms).map_err(|e| ErreurNoyau::Horloge(e.to_string()))?)
    }
}

/// Règle de passage à l'heure d'été d'un fuseau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegleHeureEte {
    /// Décalage constant toute l'année.
    Aucune,
    /// Union européenne (directive 2000/84/CE) : +1 h du dernier dimanche de mars, 01:00 UTC,
    /// au dernier dimanche d'octobre, 01:00 UTC.
    UnionEuropeenne,
}

impl RegleHeureEte {
    /// Vrai si l'heure d'été s'applique à l'instant `ms_unix`.
    #[must_use]
    pub fn en_ete(self, ms_unix: i64) -> bool {
        match self {
            RegleHeureEte::Aucune => false,
            RegleHeureEte::UnionEuropeenne => tilo_domain::fuseau::heure_ete_ue(ms_unix),
        }
    }

    /// Règle d'un fuseau IANA connu (`Europe/Paris` et fuseaux de l'Union) ; `Aucune` sinon
    /// (outre-mer : pas d'heure d'été).
    #[must_use]
    pub fn du_fuseau(fuseau: &str) -> Self {
        const UE: &[&str] = &[
            "Europe/Paris",
            "Europe/Monaco",
            "Europe/Brussels",
            "Europe/Luxembourg",
            "Europe/Berlin",
            "Europe/Madrid",
            "Europe/Rome",
            "Europe/Amsterdam",
            "Europe/Andorra",
        ];
        if UE.contains(&fuseau) {
            RegleHeureEte::UnionEuropeenne
        } else {
            RegleHeureEte::Aucune
        }
    }
}

/// Horloge système d'un fuseau à heure d'été (F-ACC-06) : décalage d'hiver, règle de passage à
/// l'heure d'été et heure de coupure de la journée commerciale. Le `tz_min` inscrit dans
/// chaque enregistrement est le décalage effectif à l'instant considéré.
#[derive(Clone, Copy, Debug)]
pub struct HorlogeFuseau {
    /// Décalage d'hiver en minutes (60 pour Europe/Paris).
    pub tz_hiver_min: i16,
    /// Règle d'heure d'été.
    pub heure_ete: RegleHeureEte,
    /// Heure de coupure en minutes après minuit local.
    pub coupure_min: u16,
}

impl HorlogeFuseau {
    /// Instant correspondant à des millisecondes UNIX données.
    pub fn instant(&self, ms_unix: i64) -> Result<InstantPoste, ErreurNoyau> {
        let tz_min = if self.heure_ete.en_ete(ms_unix) {
            self.tz_hiver_min.saturating_add(60)
        } else {
            self.tz_hiver_min
        };
        HorlogeSysteme {
            tz_min,
            coupure_min: self.coupure_min,
        }
        .instant(ms_unix)
    }
}

impl Horloge for HorlogeFuseau {
    fn maintenant(&self) -> Result<InstantPoste, ErreurNoyau> {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| ErreurNoyau::Horloge(e.to_string()))?
            .as_millis();
        self.instant(i64::try_from(ms).map_err(|e| ErreurNoyau::Horloge(e.to_string()))?)
    }
}

/// Horloge réglée à la main (tests, simulateurs, démonstrations).
#[derive(Debug)]
pub struct HorlogeManuelle(Mutex<InstantPoste>);

impl HorlogeManuelle {
    /// Horloge arrêtée sur `instant`.
    #[must_use]
    pub fn nouvelle(instant: InstantPoste) -> Self {
        HorlogeManuelle(Mutex::new(instant))
    }

    /// Règle l'horloge.
    pub fn regler(&self, instant: InstantPoste) -> Result<(), ErreurNoyau> {
        *self.0.lock().map_err(|_| ErreurNoyau::Verrou)? = instant;
        Ok(())
    }
}

impl Horloge for HorlogeManuelle {
    fn maintenant(&self) -> Result<InstantPoste, ErreurNoyau> {
        Ok(*self.0.lock().map_err(|_| ErreurNoyau::Verrou)?)
    }
}

// ---------------------------------------------------------------- Opérateurs

/// Rôle effectif d'un opérateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoleOperateur {
    /// Caissier : ventes, sessions, corrections de ses tickets.
    Caissier,
    /// Responsable : en plus, autorise l'entrée en mode formation.
    Responsable,
}

impl RoleOperateur {
    /// Code du rôle (JET `CONNEXION.role_effectif`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            RoleOperateur::Caissier => "CAISSIER",
            RoleOperateur::Responsable => "RESPONSABLE",
        }
    }
}

/// Opérateur authentifié.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operateur {
    /// Identifiant stable.
    pub id: String,
    /// Nom affiché (tickets, JET).
    pub nom_affiche: String,
    /// Rôle.
    pub role: RoleOperateur,
}

impl Operateur {
    /// Référence recopiée dans les canons.
    #[must_use]
    pub fn reference(&self) -> RefOperateur {
        RefOperateur {
            id: self.id.clone(),
            nom_affiche: self.nom_affiche.clone(),
        }
    }
}

/// Vérification du PIN d'un opérateur (D-STO-09). Le PIN n'est jamais conservé ni journalisé
/// par le noyau.
pub trait Authentificateur: Send + Sync {
    /// Opérateur authentifié, ou `None` si l'identifiant ou le PIN est refusé.
    fn verifier(&self, operateur_id: &str, pin: &str) -> Option<Operateur>;

    /// Vrai si le compte existe : un identifiant inconnu est journalisé `INCONNU`, jamais tel
    /// qu'il a été saisi (il peut s'agir d'un PIN tapé dans le mauvais champ).
    fn connait(&self, operateur_id: &str) -> bool;
}

/// Authentificateur en mémoire, **pour les tests et démonstrations seulement** (PIN en clair en
/// mémoire ; la production branche un référentiel avec PIN dérivé et verrouillage).
#[derive(Debug, Default)]
pub struct AuthentificateurMemoire {
    comptes: BTreeMap<String, (String, Operateur)>,
}

impl AuthentificateurMemoire {
    /// Authentificateur vide.
    #[must_use]
    pub fn nouveau() -> Self {
        Self::default()
    }

    /// Ajoute un compte.
    #[must_use]
    pub fn avec(mut self, operateur: Operateur, pin: &str) -> Self {
        self.comptes
            .insert(operateur.id.clone(), (pin.to_owned(), operateur));
        self
    }
}

/// Comparaison en temps indépendant du contenu (longueurs comprises).
fn egal_temps_constant(a: &[u8], b: &[u8]) -> bool {
    let n = a.len().max(b.len());
    let mut diff = u8::from(a.len() != b.len());
    for i in 0..n {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

impl Authentificateur for AuthentificateurMemoire {
    fn verifier(&self, operateur_id: &str, pin: &str) -> Option<Operateur> {
        self.comptes
            .get(operateur_id)
            .filter(|(attendu, _)| egal_temps_constant(attendu.as_bytes(), pin.as_bytes()))
            .map(|(_, o)| o.clone())
    }

    fn connait(&self, operateur_id: &str) -> bool {
        self.comptes.contains_key(operateur_id)
    }
}

// ---------------------------------------------------------------- Catalogue

/// Résolution d'une ligne par le référentiel (prix, taux, promotions) au moment de son ajout
/// (D-CAT-03 a). Toute la résolution reste en Rust (`tilo-domain`), jamais dans l'IHM.
pub trait Catalogue: Send + Sync {
    /// Ligne résolue pour `code_article` et `quantite` à l'instant donné.
    fn resoudre(
        &self,
        code_article: &str,
        quantite: Quantite,
        instant: &InstantPoste,
    ) -> Result<LigneResolue, ErreurNoyau>;

    /// Ligne résolue dans le régime de consommation choisi pour le ticket (sur place, à
    /// emporter… : `regime_panier` de CAT § 7.1, F-TAR-01) ; `None` : régime par défaut du poste.
    /// Par défaut, le régime est ignoré (catalogue sans matrice de régimes).
    fn resoudre_regime(
        &self,
        code_article: &str,
        quantite: Quantite,
        instant: &InstantPoste,
        regime: Option<RegimeConsommation>,
    ) -> Result<LigneResolue, ErreurNoyau> {
        let _ = regime;
        self.resoudre(code_article, quantite, instant)
    }

    /// Articles vendables à l'instant donné, prix et taux **résolus par `tilo-domain`** pour une
    /// unité dans le régime donné (grille de vente de l'IHM, ADR 0004 point 1). Par défaut : aucun.
    fn articles(
        &self,
        instant: &InstantPoste,
        regime: Option<RegimeConsommation>,
    ) -> Result<Vec<LigneResolue>, ErreurNoyau> {
        let _ = (instant, regime);
        Ok(Vec::new())
    }

    /// Régime par défaut du poste et régimes proposés au choix par ticket (configuration de
    /// l'établissement / du poste) ; `None` si le catalogue ne connaît pas les régimes.
    fn regimes(&self) -> Option<(RegimeConsommation, Vec<RegimeConsommation>)> {
        None
    }
}

/// Catalogue statique : lignes résolues préparées, la quantité seule varie (démonstrations,
/// tests). Le branchement de l'instantané `tilo_domain::catalogue::InstantaneCatalogue` et de
/// `resoudre_ligne` reste à faire avec le référentiel local.
#[derive(Debug, Default)]
pub struct CatalogueFixe {
    lignes: BTreeMap<String, LigneResolue>,
}

impl CatalogueFixe {
    /// Catalogue vide.
    #[must_use]
    pub fn nouveau() -> Self {
        Self::default()
    }

    /// Ajoute (ou remplace) un article, indexé par son code.
    #[must_use]
    pub fn avec(mut self, ligne: LigneResolue) -> Self {
        self.lignes
            .insert(ligne.code_article.as_str().to_owned(), ligne);
        self
    }
}

impl Catalogue for CatalogueFixe {
    fn resoudre(
        &self,
        code_article: &str,
        quantite: Quantite,
        _instant: &InstantPoste,
    ) -> Result<LigneResolue, ErreurNoyau> {
        let mut l = self
            .lignes
            .get(code_article)
            .cloned()
            .ok_or_else(|| ErreurNoyau::Catalogue(format!("article {code_article} inconnu")))?;
        l.quantite = quantite;
        Ok(l)
    }

    fn articles(
        &self,
        _instant: &InstantPoste,
        _regime: Option<RegimeConsommation>,
    ) -> Result<Vec<LigneResolue>, ErreurNoyau> {
        Ok(self.lignes.values().cloned().collect())
    }
}

// ---------------------------------------------------------------- Signataires

/// Jeu de signataires d'une source : ML-DSA-87 **et** ECDSA P-384, clés distinctes (ADR 0001).
/// Implémentations prévues : logiciel (tests), TPM / HSM (production, à venir).
pub trait JeuSignataires: Send + Sync {
    /// Signataire ML-DSA-87.
    fn pq(&self) -> &dyn Signataire;
    /// Signataire ECDSA P-384.
    fn cl(&self) -> &dyn Signataire;
}

/// Signataires logiciels, clés en mémoire (**tests et démonstrations**).
pub struct SignatairesLogiciels {
    pq: SignataireMlDsa87,
    cl: SignataireEcdsaP384,
}

impl core::fmt::Debug for SignatairesLogiciels {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SignatairesLogiciels")
            .finish_non_exhaustive()
    }
}

impl SignatairesLogiciels {
    /// Génère deux clés neuves.
    pub fn generer() -> Result<Self, ErreurNoyau> {
        Ok(SignatairesLogiciels {
            pq: SignataireMlDsa87::generer()
                .map_err(|e| ErreurNoyau::Configuration(e.to_string()))?,
            cl: SignataireEcdsaP384::generer()
                .map_err(|e| ErreurNoyau::Configuration(e.to_string()))?,
        })
    }

    /// Jeu construit à partir de signataires existants.
    #[must_use]
    pub fn depuis(pq: SignataireMlDsa87, cl: SignataireEcdsaP384) -> Self {
        SignatairesLogiciels { pq, cl }
    }
}

impl JeuSignataires for SignatairesLogiciels {
    fn pq(&self) -> &dyn Signataire {
        &self.pq
    }
    fn cl(&self) -> &dyn Signataire {
        &self.cl
    }
}

// ---------------------------------------------------------------- Configuration

/// Configuration fiscale et technique du poste.
#[derive(Clone, Debug)]
pub struct ConfigPoste {
    /// Répertoire des bases (`fiscal-<source>.db`, `ecole-<source>.db`).
    pub repertoire: PathBuf,
    /// Source réelle (`P-<etab>-<poste>`).
    pub source: SourceId,
    /// Source de formation (`F-…`), base séparée (CLAUDE.md règle 4).
    pub source_formation: SourceId,
    /// Libellé du poste.
    pub libelle_poste: String,
    /// Identifiant de l'établissement (enrôlement).
    pub etab_id: String,
    /// Établissement recopié dans les tickets et clôtures (SIREN, SIRET…).
    pub etablissement: Etablissement,
    /// Exercice de la mise en service.
    pub exercice: Exercice,
    /// Exercices suivants, dans l'ordre (ouverts après chaque clôture d'exercice).
    pub exercices_suivants: Vec<Exercice>,
    /// Date de mise en service (genèse) : **stable** d'un démarrage à l'autre.
    pub mise_en_service: DateMetier,
    /// Paramètres recopiés dans les Z.
    pub parametres_cloture: ParametresCloture,
    /// Version logicielle (semver + hash de build, CLAUDE.md règle 10).
    pub version: VersionLogicielle,
    /// Référence de la justification fiscale de la version (JET `VERSION_LOGICIEL`).
    pub justification_version: Option<String>,
    /// Moyens de paiement actifs.
    pub moyens: MoyensPaiement,
    /// Seuil d'écart de caisse exigeant un motif, en centimes (D-INA-06).
    pub seuil_ecart: i64,
}

/// Services injectés.
#[derive(Clone)]
pub struct Services {
    /// Horloge.
    pub horloge: Arc<dyn Horloge>,
    /// Vérification des PIN.
    pub authentificateur: Arc<dyn Authentificateur>,
    /// Résolution des articles.
    pub catalogue: Arc<dyn Catalogue>,
    /// Signataires de la source réelle.
    pub signataires: Arc<dyn JeuSignataires>,
    /// Signataires de la source de formation (clés distinctes recommandées).
    pub signataires_formation: Arc<dyn JeuSignataires>,
}

impl core::fmt::Debug for Services {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn journee_commerciale_avec_coupure() {
        let h = HorlogeSysteme {
            tz_min: 60,
            coupure_min: 240,
        };
        // 2027-01-04T02:30Z = 03:30 locale : encore la journée du 3 janvier (coupure 04:00).
        let i = h.instant(1_799_029_800_000).unwrap();
        assert_eq!(i.date_metier.en_texte(), "2027-01-03");
        // 2027-01-04T03:30Z = 04:30 locale : journée du 4.
        let i = h.instant(1_799_033_400_000).unwrap();
        assert_eq!(i.date_metier.en_texte(), "2027-01-04");
        assert_eq!(date_depuis_jours(0).unwrap().en_texte(), "1970-01-01");
        assert_eq!(date_depuis_jours(19_783).unwrap().en_texte(), "2024-03-01");
        assert_eq!(date_depuis_jours(19_782).unwrap().en_texte(), "2024-02-29");
    }

    /// Jours depuis le 1970-01-01 d'une date civile (algorithme « days from civil »).
    fn jours_depuis_date(annee: i64, mois: i64, jour: i64) -> i64 {
        let a = if mois <= 2 { annee - 1 } else { annee };
        let ere = a.div_euclid(400);
        let yoe = a - ere * 400;
        let mp = (mois + 9) % 12;
        let doy = (153 * mp + 2) / 5 + jour - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        ere * 146_097 + doe - 719_468
    }

    /// Dernier dimanche du mois (31 jours) `mois` de `annee`, 01:00 UTC, en ms UNIX.
    fn dernier_dimanche_01h_utc(annee: i64, mois: i64) -> i64 {
        let j31 = jours_depuis_date(annee, mois, 31);
        // 1970-01-01 était un jeudi : (jours + 4) mod 7 = 0 le dimanche.
        let dimanche = j31 - (j31 + 4).rem_euclid(7);
        dimanche * MS_JOUR + 3_600_000
    }

    /// Règle du poste avant son unification dans `tilo-domain` : référence du test d'identité.
    fn ancienne_regle(ms_unix: i64) -> bool {
        let Ok(date) = date_depuis_jours(ms_unix.div_euclid(MS_JOUR)) else {
            return false;
        };
        let annee = i64::from(date.annee());
        (dernier_dimanche_01h_utc(annee, 3)..dernier_dimanche_01h_utc(annee, 10)).contains(&ms_unix)
    }

    proptest::proptest! {
        /// La règle commune donne le même résultat que l'ancienne à tout instant (elle date les
        /// journées fiscales).
        #[test]
        fn heure_ete_identique_a_l_ancienne_regle(
            ms in proptest::prop_oneof![
                proptest::prelude::any::<i64>(),
                -100_000_000_000_i64..260_000_000_000_000,
                1_700_000_000_000_i64..2_200_000_000_000,
            ],
            annee in 1960_i64..10_010,
            ecart in -3_i64..3,
        ) {
            let ue = RegleHeureEte::UnionEuropeenne;
            proptest::prop_assert_eq!(ue.en_ete(ms), ancienne_regle(ms));
            for mois in [3, 10] {
                let bascule = dernier_dimanche_01h_utc(annee, mois) + ecart;
                proptest::prop_assert_eq!(ue.en_ete(bascule), ancienne_regle(bascule));
            }
        }
    }

    /// F-ACC-06 : heure d'été de l'Union européenne (2027 : 28 mars et 31 octobre, 01:00 UTC).
    #[test]
    fn heure_ete_union_europeenne() {
        let ue = RegleHeureEte::UnionEuropeenne;
        assert!(!ue.en_ete(1806195600000 - 1));
        assert!(ue.en_ete(1806195600000));
        assert!(ue.en_ete(1824944400000 - 1));
        assert!(!ue.en_ete(1824944400000));
        assert!(!RegleHeureEte::Aucune.en_ete(1806195600000));
        assert_eq!(RegleHeureEte::du_fuseau("Europe/Paris"), ue);
        assert_eq!(
            RegleHeureEte::du_fuseau("America/Martinique"),
            RegleHeureEte::Aucune
        );
        assert_eq!(jours_depuis_date(1970, 1, 1), 0);
        assert_eq!(jours_depuis_date(2024, 3, 1), 19_783);
        let h = HorlogeFuseau {
            tz_hiver_min: 60,
            heure_ete: ue,
            coupure_min: 240,
        };
        // Été : 2027-07-01T02:30Z = 04:30 à Paris (UTC+2) : journée du 1er juillet.
        let i = h.instant(1814409000000).unwrap();
        assert_eq!(i.tz_min, 120);
        assert_eq!(i.date_metier.en_texte(), "2027-07-01");
        // Avec un décalage fixe, la même heure serait 03:30 : journée du 30 juin (erreur).
        let fixe = HorlogeSysteme {
            tz_min: 60,
            coupure_min: 240,
        };
        assert_eq!(
            fixe.instant(1814409000000).unwrap().date_metier.en_texte(),
            "2027-06-30"
        );
        // Hiver : décalage d'hiver.
        assert_eq!(h.instant(1_799_029_800_000).unwrap().tz_min, 60);
    }

    #[test]
    fn pin_compare_en_temps_constant() {
        assert!(egal_temps_constant(b"1234", b"1234"));
        assert!(!egal_temps_constant(b"1234", b"1235"));
        assert!(!egal_temps_constant(b"1234", b"12345"));
        assert!(!egal_temps_constant(b"", b"0"));
    }
}
