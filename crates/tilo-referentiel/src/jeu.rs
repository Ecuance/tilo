// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Jeu de catalogue : ensemble de versions identifié par la racine de Merkle de son manifeste
//! (CAT § 6.3), construction côté serveur (filtre de l'établissement, versions en vigueur et
//! futures) et reconstruction vérifiée côté poste (CAT § 6.4 étape 5).

use std::collections::{BTreeMap, BTreeSet};

use tilo_fiscal::hachage::{Empreinte512, sha512};
use tilo_fiscal::referentiel::{
    self as fref, BASCULES_DETAILLEES_MAX, Bascule, MembreJeu, decoder_manifeste,
    encoder_manifeste, racine_jeu, verifier_jeu,
};
use tilo_fiscal::temps::DateMetier;

use crate::erreurs::{ErreurCatalogue, format};
use crate::modele::{Contenu, Domaine, VersionCatalogue, date, instant_ms};

/// Clé d'une version : (domaine, objet, version).
pub type CleVersion = (Domaine, String, u32);

/// Version accompagnée de son canon et de son empreinte.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VersionScellee {
    /// Version décodée.
    pub version: VersionCatalogue,
    /// Canon (octets hachés).
    pub canon: Vec<u8>,
    /// `hash_contenu` = SHA-512(canon).
    pub hash: Empreinte512,
    pub(crate) publication_ms: i64,
    pub(crate) effet: DateMetier,
}

impl VersionScellee {
    /// Canonise une version (contrôles de forme compris).
    pub fn nouvelle(version: VersionCatalogue) -> Result<Self, ErreurCatalogue> {
        let canon = version.canon()?;
        // Relecture : la version gardée est exactement celle du canon (textes en NFC).
        Self::depuis_canon(&canon)
    }

    /// Relit une version depuis son canon (strict).
    pub fn depuis_canon(canon: &[u8]) -> Result<Self, ErreurCatalogue> {
        let version = VersionCatalogue::depuis_canon(canon)?;
        Ok(VersionScellee {
            publication_ms: instant_ms(&version.valide_depuis)?,
            effet: date(&version.effet)?,
            hash: sha512(canon),
            canon: canon.to_vec(),
            version,
        })
    }

    /// Clé de la version.
    #[must_use]
    pub fn cle(&self) -> CleVersion {
        (
            self.version.domaine(),
            self.version.id.clone(),
            self.version.version,
        )
    }

    /// Membre du manifeste.
    #[must_use]
    pub fn membre(&self) -> MembreJeu {
        MembreJeu {
            domaine: self.version.domaine().code().to_owned(),
            objet_id: self.version.id.clone(),
            version: self.version.version,
            hash_contenu: self.hash,
        }
    }

    /// Instant de publication (ms Unix).
    #[must_use]
    pub const fn publication_ms(&self) -> i64 {
        self.publication_ms
    }

    /// Date d'effet.
    #[must_use]
    pub const fn effet(&self) -> DateMetier {
        self.effet
    }

    /// Vrai si la version est applicable à `(t, d)` (règle de lecture, CAT § 2.3).
    #[must_use]
    pub fn applicable(&self, t_ms: i64, d: DateMetier) -> bool {
        self.publication_ms <= t_ms && self.effet <= d
    }
}

/// Jeu de catalogue : versions triées par clé, uniques.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JeuCatalogue {
    versions: Vec<VersionScellee>,
    membres: Vec<MembreJeu>,
}

impl JeuCatalogue {
    /// Construit un jeu : tri, unicité des clés, versions d'un objet de même domaine et
    /// publications non décroissantes avec le numéro de version (I-CAT-05).
    pub fn construire(mut versions: Vec<VersionScellee>) -> Result<Self, ErreurCatalogue> {
        versions.sort_by(|a, b| {
            (a.version.domaine().code(), &a.version.id, a.version.version).cmp(&(
                b.version.domaine().code(),
                &b.version.id,
                b.version.version,
            ))
        });
        let mut ids: BTreeMap<&str, Domaine> = BTreeMap::new();
        for paire in versions.windows(2) {
            if let [a, b] = paire
                && a.version.id == b.version.id
                && a.version.domaine() == b.version.domaine()
            {
                if a.version.version == b.version.version {
                    return Err(format(format!(
                        "version {} v{} en double",
                        a.version.id, a.version.version
                    )));
                }
                if b.publication_ms < a.publication_ms {
                    return Err(format(format!(
                        "{} : publication décroissante entre v{} et v{} (I-CAT-05)",
                        a.version.id, a.version.version, b.version.version
                    )));
                }
            }
        }
        for v in &versions {
            if let Some(d) = ids.insert(&v.version.id, v.version.domaine())
                && d != v.version.domaine()
            {
                return Err(format(format!(
                    "identifiant {} utilisé par deux domaines",
                    v.version.id
                )));
            }
        }
        let membres = versions.iter().map(VersionScellee::membre).collect();
        Ok(JeuCatalogue { versions, membres })
    }

    /// Versions, triées par clé.
    #[must_use]
    pub fn versions(&self) -> &[VersionScellee] {
        &self.versions
    }

    /// Membres du manifeste, dans l'ordre normatif.
    #[must_use]
    pub fn membres(&self) -> &[MembreJeu] {
        &self.membres
    }

    /// Manifeste canonique.
    pub fn manifeste(&self) -> Result<Vec<u8>, ErreurCatalogue> {
        Ok(encoder_manifeste(&self.membres)?)
    }

    /// Racine du jeu (`jeu_hash`).
    #[must_use]
    pub fn jeu_hash(&self) -> Empreinte512 {
        racine_jeu(&self.membres)
    }

    /// Reconstruit un jeu reçu et **vérifie** son intégrité (CAT § 6.4 étapes 5 c et 5 d) :
    /// manifeste canonique, chaque version présente et d'empreinte exacte, aucune en trop,
    /// racine égale à `jeu_hash`, puis décodage strict de chaque version (clé du manifeste =
    /// clé du contenu). Tout écart refuse le jeu entier (I-CAT-25).
    pub fn recu(
        manifeste: &[u8],
        jeu_hash: &Empreinte512,
        canons: &BTreeMap<(String, String, u32), Vec<u8>>,
    ) -> Result<Self, ErreurCatalogue> {
        let membres = decoder_manifeste(manifeste)?;
        verifier_jeu(&membres, canons, jeu_hash)?;
        let mut versions = Vec::with_capacity(membres.len());
        for m in &membres {
            let canon = canons
                .get(&(m.domaine.clone(), m.objet_id.clone(), m.version))
                .ok_or_else(|| format("version absente"))?;
            let v = VersionScellee::depuis_canon(canon)?;
            if v.membre() != *m {
                return Err(format(format!(
                    "contenu de {}/{} v{} différent de sa clé de manifeste",
                    m.domaine, m.objet_id, m.version
                )));
            }
            versions.push(v);
        }
        let jeu = Self::construire(versions)?;
        if jeu.membres != membres {
            return Err(format("ordre du manifeste incohérent"));
        }
        Ok(jeu)
    }

    /// Jeu publié pour un établissement (CAT § 6.3) : listes de prix et promotions dont la
    /// portée vise l'établissement (ou sans portée), prix de ces listes, articles dont une version
    /// retenue (en vigueur ou future) a une portée qui vise l'établissement (D-CAT-31, règle
    /// [`crate::modele::portee_vise`]) et leurs prix, tous les autres objets ;
    /// pour chaque objet, la version en vigueur à `(t, d)` et **toutes les versions
    /// postérieures** (bascules programmées) ; un objet sans version en vigueur garde toutes ses
    /// versions (objet futur). Les objets retirés restent (pierres tombales).
    pub fn pour_etablissement(
        &self,
        etablissement: &str,
        t_ms: i64,
        d: DateMetier,
    ) -> Result<Self, ErreurCatalogue> {
        let vise = |etabs: &[String]| etabs.is_empty() || etabs.iter().any(|e| e == etablissement);
        let mut listes_exclues: BTreeSet<&str> = BTreeSet::new();
        let mut promotions_exclues: BTreeSet<&str> = BTreeSet::new();
        // Portée : décidée sur la dernière version de l'objet.
        for v in &self.versions {
            match &v.version.contenu {
                Contenu::ListePrix(l) => {
                    if vise(&l.etablissements) {
                        listes_exclues.remove(v.version.id.as_str());
                    } else {
                        listes_exclues.insert(&v.version.id);
                    }
                }
                Contenu::ReglePrix(r) => {
                    if vise(&r.etablissements) {
                        promotions_exclues.remove(v.version.id.as_str());
                    } else {
                        promotions_exclues.insert(&v.version.id);
                    }
                }
                _ => {}
            }
        }
        let pertinente = |v: &VersionScellee| match &v.version.contenu {
            Contenu::ListePrix(_) => !listes_exclues.contains(v.version.id.as_str()),
            Contenu::ReglePrix(_) => !promotions_exclues.contains(v.version.id.as_str()),
            Contenu::Prix(p) => !listes_exclues.contains(p.liste.as_str()),
            _ => true,
        };
        let mut en_vigueur: BTreeMap<(Domaine, &str), u32> = BTreeMap::new();
        for v in self.versions.iter().filter(|v| v.applicable(t_ms, d)) {
            let e = en_vigueur
                .entry((v.version.domaine(), v.version.id.as_str()))
                .or_insert(0);
            *e = (*e).max(v.version.version);
        }
        let mut retenues: Vec<VersionScellee> = self
            .versions
            .iter()
            .filter(|v| pertinente(v))
            .filter(|v| {
                en_vigueur
                    .get(&(v.version.domaine(), v.version.id.as_str()))
                    .is_none_or(|n| v.version.version >= *n)
            })
            .cloned()
            .collect();
        // D-CAT-31 : un article dont aucune version retenue (en vigueur ou future) ne vise
        // l'établissement n'est pas publié pour lui, ni ses séries de prix. Un article réservé
        // à partir d'une date future reste publié jusque-là : la portée de la version
        // applicable est appliquée à chaque instant par le poste et la borne.
        let mut vises: BTreeMap<String, bool> = BTreeMap::new();
        for v in &retenues {
            if let Contenu::Article(a) = &v.version.contenu {
                *vises.entry(v.version.id.clone()).or_insert(false) |= a.dans_portee(etablissement);
            }
        }
        let exclus: BTreeSet<String> = vises
            .into_iter()
            .filter_map(|(id, vise)| (!vise).then_some(id))
            .collect();
        if !exclus.is_empty() {
            retenues.retain(|v| match &v.version.contenu {
                Contenu::Article(_) => !exclus.contains(&v.version.id),
                Contenu::Prix(p) => !exclus.contains(&p.article),
                _ => true,
            });
        }
        Self::construire(retenues)
    }

    /// **Article vendable** dans `etablissement` à `(t, d)` (D-CAT-31, CAT § 7.3 étape 0) :
    /// version de l'article applicable à `(t, d)` (règle de lecture CAT § 2.3), active, dont la
    /// portée d'établissements vise `etablissement` (règle [`crate::modele::portee_vise`]).
    /// Refus typés : article inconnu à cet instant, retiré, ou hors portée.
    pub fn article_vendable(
        &self,
        code_article: &str,
        etablissement: &str,
        t_ms: i64,
        d: DateMetier,
    ) -> Result<(), ErreurCatalogue> {
        let mut applicable: Option<&VersionScellee> = None;
        for v in &self.versions {
            if let Contenu::Article(a) = &v.version.contenu
                && a.code == code_article
                && v.applicable(t_ms, d)
                && applicable.is_none_or(|x| x.version.version < v.version.version)
            {
                applicable = Some(v);
            }
        }
        match applicable.map(|v| &v.version.contenu) {
            Some(Contenu::Article(a)) if !a.actif => {
                Err(ErreurCatalogue::ArticleRetire(code_article.to_owned()))
            }
            Some(Contenu::Article(a)) if !a.dans_portee(etablissement) => {
                Err(ErreurCatalogue::HorsPortee {
                    article: code_article.to_owned(),
                    etablissement: etablissement.to_owned(),
                })
            }
            Some(_) => Ok(()),
            None => Err(ErreurCatalogue::ArticleInconnu(code_article.to_owned())),
        }
    }

    /// Bascules futures à `(t, d)` : versions publiées pour plus tard (`valide_depuis > t` ou
    /// `effet > d`), plus les périodes de prix, taux et matrice qui commencent après `(t, d)`
    /// dans les versions du jeu ; au plus [`BASCULES_DETAILLEES_MAX`] détaillées, et le nombre
    /// total.
    #[must_use]
    pub fn bascules_futures(&self, t_ms: i64, d: DateMetier) -> (Vec<Bascule>, u64) {
        let mut toutes: Vec<Bascule> = Vec::new();
        let jour = d.en_texte();
        for v in &self.versions {
            let bascule = |effet: String| Bascule {
                domaine: v.version.domaine().code().to_owned(),
                objet_id: v.version.id.clone(),
                version: v.version.version,
                effet,
            };
            if !v.applicable(t_ms, d) {
                toutes.push(bascule(v.version.effet.clone()));
                continue;
            }
            let debuts: Vec<String> = match &v.version.contenu {
                Contenu::Prix(p) => p
                    .periodes
                    .iter()
                    .filter(|x| instant_ms(&x.debut).is_ok_and(|ms| ms > t_ms))
                    .map(|x| x.debut.clone())
                    .collect(),
                Contenu::TauxTva(x) => x
                    .periodes
                    .iter()
                    .filter(|p| p.debut > jour)
                    .map(|p| p.debut.clone())
                    .collect(),
                Contenu::RegleTva(x) => x
                    .entrees
                    .iter()
                    .filter(|e| e.debut > jour)
                    .map(|e| e.debut.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            };
            toutes.extend(debuts.into_iter().map(bascule));
        }
        let nb = u64::try_from(toutes.len()).unwrap_or(u64::MAX);
        toutes.truncate(BASCULES_DETAILLEES_MAX);
        (toutes, nb)
    }

    /// Versions de ce jeu absentes d'un autre jeu (`nb_nouvelles` de la publication).
    #[must_use]
    pub fn nb_nouvelles(&self, precedent: Option<&JeuCatalogue>) -> u64 {
        let connues: BTreeSet<&MembreJeu> = precedent
            .map(|p| p.membres.iter().collect())
            .unwrap_or_default();
        let n = self.membres.iter().filter(|m| !connues.contains(m)).count();
        u64::try_from(n).unwrap_or(u64::MAX)
    }

    /// Canons indexés par clé textuelle (transport).
    #[must_use]
    pub fn canons(&self) -> BTreeMap<(String, String, u32), Vec<u8>> {
        self.versions
            .iter()
            .map(|v| {
                (
                    (
                        v.version.domaine().code().to_owned(),
                        v.version.id.clone(),
                        v.version.version,
                    ),
                    v.canon.clone(),
                )
            })
            .collect()
    }
}

/// Erreur fiscale du jeu ré-exposée.
pub type ErreurIntegrite = fref::ErreurReferentiel;
