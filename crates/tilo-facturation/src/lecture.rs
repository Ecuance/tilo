// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Lecture **stricte** d'un objet canonique (schéma fermé : tout champ inconnu est refusé, MS
//! § 4.1) et écriture ordonnée. Équivalent local des aides internes de `tilo-fiscal`.

use std::collections::BTreeMap;

use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::numerotation::{Seq, SourceId};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Montants;

/// Erreur de lecture d'un canon.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("champ {champ} : {raison}")]
pub struct ErreurLecture {
    /// Champ en cause (chemin).
    pub champ: String,
    /// Raison.
    pub raison: String,
}

pub(crate) fn erreur(champ: &str, raison: impl Into<String>) -> ErreurLecture {
    ErreurLecture {
        champ: champ.to_owned(),
        raison: raison.into(),
    }
}

/// Objet canonique en cours de lecture (les champs lus sont retirés).
pub(crate) struct Lecteur {
    contexte: String,
    champs: BTreeMap<String, ValeurCanonique>,
}

impl Lecteur {
    pub(crate) fn depuis(v: ValeurCanonique, contexte: &str) -> Result<Self, ErreurLecture> {
        match v {
            ValeurCanonique::Objet(champs) => Ok(Lecteur {
                contexte: contexte.to_owned(),
                champs,
            }),
            _ => Err(erreur(contexte, "objet attendu")),
        }
    }

    fn chemin(&self, cle: &str) -> String {
        format!("{}.{cle}", self.contexte)
    }

    pub(crate) fn valeur(&mut self, cle: &str) -> Result<ValeurCanonique, ErreurLecture> {
        self.champs
            .remove(cle)
            .ok_or_else(|| erreur(&self.chemin(cle), "absent"))
    }

    pub(crate) fn chaine(&mut self, cle: &str) -> Result<String, ErreurLecture> {
        match self.valeur(cle)? {
            ValeurCanonique::Chaine(s) => Ok(s),
            _ => Err(erreur(&self.chemin(cle), "chaîne attendue")),
        }
    }

    pub(crate) fn chaine_opt(&mut self, cle: &str) -> Result<Option<String>, ErreurLecture> {
        if self.champs.contains_key(cle) {
            self.chaine(cle).map(Some)
        } else {
            Ok(None)
        }
    }

    pub(crate) fn entier(&mut self, cle: &str) -> Result<i64, ErreurLecture> {
        match self.valeur(cle)? {
            ValeurCanonique::Entier(n) => Ok(n),
            _ => Err(erreur(&self.chemin(cle), "entier attendu")),
        }
    }

    pub(crate) fn naturel<T: TryFrom<i64>>(&mut self, cle: &str) -> Result<T, ErreurLecture> {
        let n = self.entier(cle)?;
        T::try_from(n).map_err(|_| erreur(&self.chemin(cle), "entier hors plage"))
    }

    pub(crate) fn booleen(&mut self, cle: &str) -> Result<bool, ErreurLecture> {
        match self.valeur(cle)? {
            ValeurCanonique::Booleen(b) => Ok(b),
            _ => Err(erreur(&self.chemin(cle), "booléen attendu")),
        }
    }

    pub(crate) fn objet(&mut self, cle: &str) -> Result<Lecteur, ErreurLecture> {
        let chemin = self.chemin(cle);
        Lecteur::depuis(self.valeur(cle)?, &chemin)
    }

    pub(crate) fn objet_opt(&mut self, cle: &str) -> Result<Option<Lecteur>, ErreurLecture> {
        if self.champs.contains_key(cle) {
            self.objet(cle).map(Some)
        } else {
            Ok(None)
        }
    }

    pub(crate) fn tableau(&mut self, cle: &str) -> Result<Vec<ValeurCanonique>, ErreurLecture> {
        match self.valeur(cle)? {
            ValeurCanonique::Tableau(t) => Ok(t),
            _ => Err(erreur(&self.chemin(cle), "tableau attendu")),
        }
    }

    pub(crate) fn source(&mut self, cle: &str) -> Result<SourceId, ErreurLecture> {
        let t = self.chaine(cle)?;
        SourceId::nouveau(&t).map_err(|e| erreur(&self.chemin(cle), e.to_string()))
    }

    pub(crate) fn seq(&mut self, cle: &str) -> Result<Seq, ErreurLecture> {
        let n: u64 = self.naturel(cle)?;
        Seq::depuis_lecture(n).map_err(|e| erreur(&self.chemin(cle), e.to_string()))
    }

    pub(crate) fn empreinte(&mut self, cle: &str) -> Result<Empreinte512, ErreurLecture> {
        let t = self.chaine(cle)?;
        Empreinte512::depuis_hex(&t).map_err(|e| erreur(&self.chemin(cle), e.to_string()))
    }

    pub(crate) fn date(&mut self, cle: &str) -> Result<DateMetier, ErreurLecture> {
        let t = self.chaine(cle)?;
        DateMetier::depuis_texte(&t).map_err(|e| erreur(&self.chemin(cle), e.to_string()))
    }

    pub(crate) fn horodatage(&mut self, cle: &str) -> Result<Horodatage, ErreurLecture> {
        let t = self.chaine(cle)?;
        Horodatage::depuis_rfc3339(&t).map_err(|e| erreur(&self.chemin(cle), e.to_string()))
    }

    pub(crate) fn montants(&mut self) -> Result<Montants, ErreurLecture> {
        Ok(Montants {
            ht: self.entier("ht")?,
            tva: self.entier("tva")?,
            ttc: self.entier("ttc")?,
        })
    }

    /// Refuse tout champ non lu (schéma fermé).
    pub(crate) fn terminer(self) -> Result<(), ErreurLecture> {
        match self.champs.keys().next() {
            None => Ok(()),
            Some(cle) => Err(erreur(&self.chemin(cle), "champ inconnu")),
        }
    }
}

/// Constructeur d'objet canonique.
#[derive(Default)]
pub(crate) struct Ecrivain(BTreeMap<String, ValeurCanonique>);

impl Ecrivain {
    pub(crate) fn new() -> Self {
        Ecrivain::default()
    }

    pub(crate) fn val(mut self, cle: &str, v: ValeurCanonique) -> Self {
        self.0.insert(cle.to_owned(), v);
        self
    }

    pub(crate) fn ch(self, cle: &str, t: &str) -> Self {
        self.val(cle, ValeurCanonique::chaine(t))
    }

    pub(crate) fn opt_ch(self, cle: &str, t: Option<&str>) -> Self {
        match t {
            Some(t) => self.ch(cle, t),
            None => self,
        }
    }

    pub(crate) fn ent(self, cle: &str, n: i64) -> Self {
        self.val(cle, ValeurCanonique::Entier(n))
    }

    pub(crate) fn bool(self, cle: &str, b: bool) -> Self {
        self.val(cle, ValeurCanonique::Booleen(b))
    }

    pub(crate) fn montants(self, m: &Montants) -> Self {
        self.ent("ht", m.ht).ent("tva", m.tva).ent("ttc", m.ttc)
    }

    pub(crate) fn fin(self) -> ValeurCanonique {
        ValeurCanonique::Objet(self.0)
    }
}
