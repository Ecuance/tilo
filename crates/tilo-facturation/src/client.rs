// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Parties de la facture (vendeur et client professionnel, F-CLI-02, LEG-EINV-05) : SIREN et SIRET
//! à clé de Luhn, n° de TVA intracommunautaire (clé française calculée depuis le SIREN), adresse
//! avec code pays ISO 3166-1 alpha-2. Aucune donnée personnelle n'est exigée : un client
//! professionnel est identifié par son SIREN.

use tilo_fiscal::canon::{self, ValeurCanonique};

use crate::lecture::{Ecrivain, ErreurLecture, Lecteur};

/// Longueur maximale d'un nom ou d'une ligne d'adresse.
pub const TEXTE_MAX: usize = 200;

/// SIREN de La Poste : clé calculée autrement (somme des chiffres multiple de 5) pour ses SIRET.
const SIREN_LA_POSTE: &str = "356000000";

/// Erreur de contrôle d'une partie.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurClient {
    /// SIREN invalide.
    #[error("SIREN {0:?} invalide (9 chiffres, clé de Luhn)")]
    Siren(String),
    /// SIRET invalide.
    #[error("SIRET {0:?} invalide (14 chiffres commençant par le SIREN, clé de Luhn)")]
    Siret(String),
    /// N° de TVA intracommunautaire invalide.
    #[error("n° de TVA intracommunautaire {0:?} invalide")]
    TvaIntra(String),
    /// Texte invalide.
    #[error("{champ} : {raison}")]
    Texte {
        /// Champ.
        champ: &'static str,
        /// Raison.
        raison: String,
    },
    /// Code pays invalide.
    #[error("pays {0:?} : code ISO 3166-1 alpha-2 attendu (FR)")]
    Pays(String),
}

fn chiffres(t: &str, n: usize) -> bool {
    t.len() == n && t.bytes().all(|b| b.is_ascii_digit())
}

/// Clé de Luhn.
fn luhn(t: &str) -> bool {
    let mut somme = 0u32;
    for (i, c) in t.bytes().rev().enumerate() {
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

/// Vrai si `siren` est un SIREN valide (9 chiffres, clé de Luhn).
#[must_use]
pub fn siren_valide(siren: &str) -> bool {
    chiffres(siren, 9) && luhn(siren)
}

/// Vrai si `siret` est un SIRET valide (14 chiffres, clé de Luhn ; La Poste : somme des chiffres
/// multiple de 5).
#[must_use]
pub fn siret_valide(siret: &str) -> bool {
    if !chiffres(siret, 14) {
        return false;
    }
    if siret.starts_with(SIREN_LA_POSTE) {
        let somme: u32 = siret.bytes().map(|b| u32::from(b - b'0')).sum();
        return somme.is_multiple_of(5);
    }
    luhn(siret)
}

/// N° de TVA intracommunautaire français d'un SIREN : `FR` + clé (`(12 + 3 × (SIREN mod 97))
/// mod 97`, deux chiffres) + SIREN.
#[must_use]
pub fn tva_intra_fr(siren: &str) -> Option<String> {
    if !siren_valide(siren) {
        return None;
    }
    let n: u64 = siren.parse().ok()?;
    let cle = (12 + 3 * (n % 97)) % 97;
    Some(format!("FR{cle:02}{siren}"))
}

/// Contrôle un n° de TVA intracommunautaire : clé vérifiée pour la France (et cohérence avec le
/// SIREN fourni), forme seulement pour les autres États (2 lettres + 2 à 13 caractères).
#[must_use]
pub fn tva_intra_valide(tva: &str, siren: Option<&str>) -> bool {
    let Some(pays) = tva.get(..2) else {
        return false;
    };
    if !pays.bytes().all(|b| b.is_ascii_uppercase()) {
        return false;
    }
    let reste = tva.get(2..).unwrap_or("");
    if pays == "FR" {
        let Some(siren_tva) = reste.get(2..) else {
            return false;
        };
        let attendu = tva_intra_fr(siren_tva);
        return attendu.as_deref() == Some(tva) && siren.is_none_or(|s| s == siren_tva);
    }
    (2..=13).contains(&reste.len()) && reste.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn texte(champ: &'static str, valeur: &str, obligatoire: bool) -> Result<(), ErreurClient> {
    if valeur.is_empty() {
        return if obligatoire {
            Err(ErreurClient::Texte {
                champ,
                raison: "obligatoire".into(),
            })
        } else {
            Ok(())
        };
    }
    if valeur.chars().count() > TEXTE_MAX || valeur.trim() != valeur {
        return Err(ErreurClient::Texte {
            champ,
            raison: format!("1 à {TEXTE_MAX} caractères, sans espace en bordure"),
        });
    }
    if canon::normaliser_texte(valeur) != valeur {
        return Err(ErreurClient::Texte {
            champ,
            raison: "texte non normalisé (NFC)".into(),
        });
    }
    canon::verifier_texte(valeur).map_err(|e| ErreurClient::Texte {
        champ,
        raison: e.to_string(),
    })
}

/// Adresse postale (BG-5 / BG-8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adresse {
    /// Ligne d'adresse (numéro, voie).
    pub ligne: String,
    /// Code postal (facultatif hors de France).
    pub code_postal: Option<String>,
    /// Ville.
    pub ville: Option<String>,
    /// Pays (ISO 3166-1 alpha-2).
    pub pays: String,
}

impl Adresse {
    /// Lit une adresse sur une ligne « 1 place de la Gare, 69000 Lyon » (recopiée d'un ticket) :
    /// le dernier segment après une virgule, s'il commence par 5 chiffres, donne le code postal
    /// et la ville. Pays : `FR`.
    #[must_use]
    pub fn depuis_ligne_fr(ligne: &str) -> Self {
        let ligne = canon::normaliser_texte(ligne.trim());
        if let Some((debut, fin)) = ligne.rsplit_once(',') {
            let fin = fin.trim();
            if let (Some(cp), Some(ville)) = (fin.get(..5), fin.get(5..))
                && chiffres(cp, 5)
                && !ville.trim().is_empty()
                && !debut.trim().is_empty()
            {
                return Adresse {
                    ligne: debut.trim().to_owned(),
                    code_postal: Some(cp.to_owned()),
                    ville: Some(ville.trim().to_owned()),
                    pays: "FR".to_owned(),
                };
            }
        }
        Adresse {
            ligne,
            code_postal: None,
            ville: None,
            pays: "FR".to_owned(),
        }
    }

    /// Contrôles de forme.
    pub fn valider(&self) -> Result<(), ErreurClient> {
        texte("adresse", &self.ligne, true)?;
        texte(
            "code postal",
            self.code_postal.as_deref().unwrap_or(""),
            false,
        )?;
        texte("ville", self.ville.as_deref().unwrap_or(""), false)?;
        if self.pays.len() != 2 || !self.pays.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(ErreurClient::Pays(self.pays.clone()));
        }
        if self.pays == "FR"
            && self
                .code_postal
                .as_deref()
                .is_some_and(|cp| !chiffres(cp, 5))
        {
            return Err(ErreurClient::Texte {
                champ: "code postal",
                raison: "5 chiffres en France".into(),
            });
        }
        Ok(())
    }

    /// Une seule ligne lisible (PDF).
    #[must_use]
    pub fn en_ligne(&self) -> String {
        let mut t = self.ligne.clone();
        let cp_ville = [self.code_postal.as_deref(), self.ville.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !cp_ville.is_empty() {
            t.push_str(", ");
            t.push_str(&cp_ville);
        }
        if self.pays != "FR" {
            t.push_str(", ");
            t.push_str(&self.pays);
        }
        t
    }

    pub(crate) fn valeur(&self) -> ValeurCanonique {
        Ecrivain::new()
            .ch("ligne", &self.ligne)
            .opt_ch("code_postal", self.code_postal.as_deref())
            .opt_ch("ville", self.ville.as_deref())
            .ch("pays", &self.pays)
            .fin()
    }

    pub(crate) fn lire(mut l: Lecteur) -> Result<Self, ErreurLecture> {
        let a = Adresse {
            ligne: l.chaine("ligne")?,
            code_postal: l.chaine_opt("code_postal")?,
            ville: l.chaine_opt("ville")?,
            pays: l.chaine("pays")?,
        };
        l.terminer()?;
        Ok(a)
    }
}

/// Partie à la facture : vendeur (BG-4) ou client professionnel (BG-7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partie {
    /// Raison sociale (ou nom commercial du vendeur).
    pub nom: String,
    /// SIREN (9 chiffres) : identifiant légal (schéma `0002`), clé de routage de la réforme.
    pub siren: String,
    /// SIRET de l'établissement, facultatif.
    pub siret: Option<String>,
    /// N° de TVA intracommunautaire, facultatif.
    pub tva_intra: Option<String>,
    /// Adresse.
    pub adresse: Adresse,
}

impl Partie {
    /// Contrôles : SIREN et SIRET à clé, SIRET dans le SIREN, n° de TVA cohérent avec le SIREN
    /// (France), textes et adresse.
    pub fn valider(&self) -> Result<(), ErreurClient> {
        texte("nom", &self.nom, true)?;
        if !siren_valide(&self.siren) {
            return Err(ErreurClient::Siren(self.siren.clone()));
        }
        if let Some(s) = &self.siret
            && (!siret_valide(s) || !s.starts_with(&self.siren))
        {
            return Err(ErreurClient::Siret(s.clone()));
        }
        if let Some(t) = &self.tva_intra
            && !tva_intra_valide(t, Some(&self.siren))
        {
            return Err(ErreurClient::TvaIntra(t.clone()));
        }
        self.adresse.valider()
    }

    /// Normalise les saisies (espaces retirés des identifiants, NFC, majuscules) avant contrôle.
    #[must_use]
    pub fn normaliser(&self) -> Partie {
        let ident = |t: &str| -> String {
            t.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_ascii_uppercase()
        };
        let facultatif = |t: &Option<String>| t.as_deref().map(ident).filter(|t| !t.is_empty());
        let texte = |t: &str| canon::normaliser_texte(t.trim());
        Partie {
            nom: texte(&self.nom),
            siren: ident(&self.siren),
            siret: facultatif(&self.siret),
            tva_intra: facultatif(&self.tva_intra),
            adresse: Adresse {
                ligne: texte(&self.adresse.ligne),
                code_postal: self
                    .adresse
                    .code_postal
                    .as_deref()
                    .map(texte)
                    .filter(|t| !t.is_empty()),
                ville: self
                    .adresse
                    .ville
                    .as_deref()
                    .map(texte)
                    .filter(|t| !t.is_empty()),
                pays: ident(&self.adresse.pays),
            },
        }
    }

    pub(crate) fn valeur(&self) -> ValeurCanonique {
        Ecrivain::new()
            .ch("nom", &self.nom)
            .ch("siren", &self.siren)
            .opt_ch("siret", self.siret.as_deref())
            .opt_ch("tva_intra", self.tva_intra.as_deref())
            .val("adresse", self.adresse.valeur())
            .fin()
    }

    pub(crate) fn lire(mut l: Lecteur) -> Result<Self, ErreurLecture> {
        let p = Partie {
            nom: l.chaine("nom")?,
            siren: l.chaine("siren")?,
            siret: l.chaine_opt("siret")?,
            tva_intra: l.chaine_opt("tva_intra")?,
            adresse: Adresse::lire(l.objet("adresse")?)?,
        };
        l.terminer()?;
        Ok(p)
    }
}

impl Partie {
    /// Valeur canonique (fiche client versionnée, F-CLI-02).
    #[must_use]
    pub fn en_valeur(&self) -> ValeurCanonique {
        self.valeur()
    }

    /// Relit une valeur canonique (schéma fermé), sans valider.
    pub fn depuis_valeur(v: ValeurCanonique) -> Result<Self, crate::ErreurFacture> {
        Ok(Partie::lire(Lecteur::depuis(v, "partie")?)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn cles_siren_siret_tva() {
        // F-CLI-02 : SIREN et SIRET de démonstration à clé de Luhn valide.
        assert!(siren_valide("732829320"));
        assert!(!siren_valide("732829321"));
        assert!(!siren_valide("73282932"));
        assert!(siret_valide("73282932000074"));
        assert!(!siret_valide("73282932000075"));
        assert_eq!(tva_intra_fr("732829320").as_deref(), Some("FR44732829320"));
        assert!(tva_intra_valide("FR44732829320", Some("732829320")));
        assert!(!tva_intra_valide("FR45732829320", None));
        assert!(!tva_intra_valide("FR44732829320", Some("123456782")));
        assert!(tva_intra_valide("DE123456789", None));
        assert!(!tva_intra_valide("de123456789", None));
        assert!(siret_valide("35600000000001"));
    }

    #[test]
    fn adresse_sur_une_ligne() {
        let a = Adresse::depuis_ligne_fr("1 place de la Gare, 69000 Lyon");
        assert_eq!(a.ligne, "1 place de la Gare");
        assert_eq!(a.code_postal.as_deref(), Some("69000"));
        assert_eq!(a.ville.as_deref(), Some("Lyon"));
        assert_eq!(a.en_ligne(), "1 place de la Gare, 69000 Lyon");
        let b = Adresse::depuis_ligne_fr("Marché couvert");
        assert_eq!((b.ligne.as_str(), b.code_postal), ("Marché couvert", None));
    }

    #[test]
    fn partie_normalisee_puis_validee() {
        let p = Partie {
            nom: "  Société Exemple ".into(),
            siren: "732 829 320".into(),
            siret: Some("732 829 320 00074".into()),
            tva_intra: Some("fr 44 732829320".into()),
            adresse: Adresse::depuis_ligne_fr("3 rue des Lilas, 75011 Paris"),
        }
        .normaliser();
        assert_eq!(p.siren, "732829320");
        assert_eq!(p.tva_intra.as_deref(), Some("FR44732829320"));
        p.valider().unwrap();
        let mut q = p.clone();
        q.siret = Some("12345678200010".into());
        assert!(matches!(q.valider(), Err(ErreurClient::Siret(_))));
    }
}
