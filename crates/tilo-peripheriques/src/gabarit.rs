// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Gabarits d'impression **déclaratifs** et versionnés (MET § 2.17, REF § 12 `gabarit_version`,
//! D-REF-11 a) : une liste ordonnée de blocs typés, aucun script. Les blocs obligatoires
//! (identité, lignes, TVA, totaux, règlements, mentions légales) sont **générés par le code**
//! depuis le canon scellé ; le gabarit ne règle que leur ordre et la mise en page (I-REF-17).
//! Les mentions `FORMATION` et `DUPLICATA` ne dépendent jamais du gabarit.
//!
//! L'identité `{id, version, hash}` d'un gabarit est scellée dans chaque enregistrement
//! `IMPRESSION` (D-MET-14) : `hash` = SHA-512 du contenu canonique (`canon_v = 1`) du gabarit.

use serde::{Deserialize, Serialize};
use tilo_fiscal::canon::{self, ValeurCanonique};
use tilo_fiscal::hachage::sha512;
use tilo_fiscal::impression::GabaritRef;

use crate::ErreurPeripherique;

/// Version du moteur de rendu qui interprète les gabarits (`moteur_rendu_v`, REF § 12).
pub const MOTEUR_RENDU_V: u32 = 1;

/// Longueur maximale d'un texte libre de gabarit.
const TEXTE_LIBRE_MAX: usize = 200;

/// Support d'impression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Support {
    /// Rouleau thermique de 80 mm (48 colonnes en police A).
    #[default]
    #[serde(rename = "ESCPOS_80")]
    Escpos80,
    /// Rouleau thermique de 58 mm (32 colonnes en police A).
    #[serde(rename = "ESCPOS_58")]
    Escpos58,
}

impl Support {
    /// Code canonique.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Support::Escpos80 => "ESCPOS_80",
            Support::Escpos58 => "ESCPOS_58",
        }
    }

    /// Colonnes en police normale.
    #[must_use]
    pub const fn colonnes(self) -> usize {
        match self {
            Support::Escpos80 => 48,
            Support::Escpos58 => 32,
        }
    }
}

/// Bloc d'un gabarit (REF § 12, `blocs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Bloc {
    /// Identité de l'établissement et du poste, numéro, date, opérateur, nature (obligatoire).
    EnTete,
    /// Lignes du ticket (obligatoire).
    Lignes,
    /// Remises de ticket.
    Remises,
    /// Ventilation de la TVA par taux (obligatoire).
    Tva,
    /// Totaux (obligatoire).
    Totaux,
    /// Règlements et rendu (obligatoire).
    Reglements,
    /// Mentions légales : hors ligne, empreinte, version, certification (obligatoire).
    MentionsLegales,
    /// QR code de vérification (source, seq, hash ; jamais en formation).
    QrVerification,
    /// Texte libre commercial.
    TexteLibre {
        /// Texte imprimé centré.
        texte: String,
    },
}

impl Bloc {
    fn code(&self) -> &'static str {
        match self {
            Bloc::EnTete => "EN_TETE",
            Bloc::Lignes => "LIGNES",
            Bloc::Remises => "REMISES",
            Bloc::Tva => "TVA",
            Bloc::Totaux => "TOTAUX",
            Bloc::Reglements => "REGLEMENTS",
            Bloc::MentionsLegales => "MENTIONS_LEGALES",
            Bloc::QrVerification => "QR_VERIFICATION",
            Bloc::TexteLibre { .. } => "TEXTE_LIBRE",
        }
    }

    fn valeur(&self) -> ValeurCanonique {
        let mut paires = vec![("type", ValeurCanonique::chaine(self.code()))];
        if let Bloc::TexteLibre { texte } = self {
            paires.push(("texte", ValeurCanonique::chaine(texte)));
        }
        ValeurCanonique::objet(paires)
    }
}

/// Blocs obligatoires d'un ticket (I-REF-17).
const BLOCS_OBLIGATOIRES: [Bloc; 6] = [
    Bloc::EnTete,
    Bloc::Lignes,
    Bloc::Tva,
    Bloc::Totaux,
    Bloc::Reglements,
    Bloc::MentionsLegales,
];

/// Gabarit d'impression d'un ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gabarit {
    /// Identifiant stable.
    pub id: String,
    /// Version (≥ 1) : toute modification crée une nouvelle version.
    pub version: u32,
    /// Support.
    pub support: Support,
    /// Blocs, dans l'ordre d'impression.
    pub blocs: Vec<Bloc>,
    /// Mention de certification imprimée en fin de ticket (LNE exig. 9), **absente** tant que le
    /// logiciel n'est pas certifié ; jamais imprimée en formation.
    #[serde(default)]
    pub mention_certification: Option<String>,
}

impl Gabarit {
    /// Gabarit de ticket livré pour un support (version 1).
    #[must_use]
    pub fn ticket(support: Support) -> Self {
        let id = match support {
            Support::Escpos80 => "TILO-TICKET-ESCPOS-80",
            Support::Escpos58 => "TILO-TICKET-ESCPOS-58",
        };
        Gabarit {
            id: id.to_owned(),
            version: 1,
            support,
            blocs: vec![
                Bloc::EnTete,
                Bloc::Lignes,
                Bloc::Remises,
                Bloc::Tva,
                Bloc::Totaux,
                Bloc::Reglements,
                Bloc::MentionsLegales,
                Bloc::QrVerification,
                Bloc::TexteLibre {
                    texte: "Merci de votre visite".to_owned(),
                },
            ],
            mention_certification: None,
        }
    }

    /// Contrôles : identité, blocs obligatoires présents une fois (I-REF-17), textes libres.
    pub fn valider(&self) -> Result<(), ErreurPeripherique> {
        let erreur = |m: String| Err(ErreurPeripherique::Gabarit(m));
        if self.id.is_empty() || self.id.chars().count() > 64 || self.version == 0 {
            return erreur("identifiant (1 à 64 caractères) et version ≥ 1 exigés".to_owned());
        }
        for b in &BLOCS_OBLIGATOIRES {
            let n = self.blocs.iter().filter(|x| *x == b).count();
            if n != 1 {
                return erreur(format!("bloc obligatoire {} présent {n} fois", b.code()));
            }
        }
        for b in &self.blocs {
            let n = self.blocs.iter().filter(|x| x.code() == b.code()).count();
            if n > 1 && !matches!(b, Bloc::TexteLibre { .. }) {
                return erreur(format!("bloc {} répété", b.code()));
            }
        }
        let textes = self
            .blocs
            .iter()
            .filter_map(|b| match b {
                Bloc::TexteLibre { texte } => Some(texte),
                _ => None,
            })
            .chain(self.mention_certification.as_ref());
        for t in textes {
            if t.is_empty()
                || t.chars().count() > TEXTE_LIBRE_MAX
                || t.chars().any(char::is_control)
            {
                return erreur(
                    "texte libre vide, trop long ou avec caractère de contrôle".to_owned(),
                );
            }
        }
        Ok(())
    }

    /// Contenu canonique du gabarit (base de son empreinte).
    #[must_use]
    pub fn valeur(&self) -> ValeurCanonique {
        let mut paires = vec![
            ("id", ValeurCanonique::chaine(&self.id)),
            ("version", ValeurCanonique::Entier(i64::from(self.version))),
            ("document", ValeurCanonique::chaine("TICKET")),
            ("support", ValeurCanonique::chaine(self.support.code())),
            (
                "moteur_rendu_v",
                ValeurCanonique::Entier(i64::from(MOTEUR_RENDU_V)),
            ),
            (
                "blocs",
                ValeurCanonique::Tableau(self.blocs.iter().map(Bloc::valeur).collect()),
            ),
        ];
        if let Some(m) = &self.mention_certification {
            paires.push(("mention_certification", ValeurCanonique::chaine(m)));
        }
        ValeurCanonique::objet(paires)
    }

    /// Identité scellée `{id, version, hash}` (D-MET-14), après validation.
    pub fn reference(&self) -> Result<GabaritRef, ErreurPeripherique> {
        self.valider()?;
        let octets = canon::encoder(&self.valeur())
            .map_err(|e| ErreurPeripherique::Gabarit(e.to_string()))?;
        Ok(GabaritRef {
            id: self.id.clone(),
            version: self.version,
            hash: sha512(&octets),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn gabarits_livres_valides_et_distincts() {
        let a = Gabarit::ticket(Support::Escpos80).reference().unwrap();
        let b = Gabarit::ticket(Support::Escpos58).reference().unwrap();
        assert_ne!(a.hash, b.hash);
        assert_eq!(a, Gabarit::ticket(Support::Escpos80).reference().unwrap());
    }

    #[test]
    fn modification_change_l_empreinte() {
        let g = Gabarit::ticket(Support::Escpos80);
        let mut h = g.clone();
        h.blocs.push(Bloc::TexteLibre {
            texte: "À bientôt".to_owned(),
        });
        assert_ne!(g.reference().unwrap().hash, h.reference().unwrap().hash);
    }

    #[test]
    fn bloc_obligatoire_absent_refuse() {
        let mut g = Gabarit::ticket(Support::Escpos80);
        g.blocs.retain(|b| *b != Bloc::Tva);
        assert!(g.reference().is_err());
        let mut g = Gabarit::ticket(Support::Escpos80);
        g.blocs.push(Bloc::Totaux);
        assert!(g.valider().is_err());
    }
}
