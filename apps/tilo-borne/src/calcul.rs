// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul de la carte et du panier de la borne, **par le même chemin que le poste** (TECH-RES-03) :
//! sélection des versions en vigueur du jeu publié (`JeuCatalogue::selection`), instantané
//! `tilo-domain` validé, résolution de chaque ligne (`tilo_referentiel::instantane::resoudre` →
//! `tilo_domain::catalogue::resoudre_ligne`, contexte de vente du poste : établissement,
//! territoire, canal `CAISSE`, régime par défaut `SUR_PLACE`), puis totaux par
//! `tilo_domain::vente::Panier`. Aucun montant n'est recalculé ici ni dans le navigateur.
//!
//! Le canal retenu est celui du poste (`CAISSE`) : la borne affiche le prix que le poste
//! encaissera (décision D-BOR-04). Montants en centimes, quantités en millièmes, taux en points
//! de base (CLAUDE.md règle 9).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use tilo_api_types::commandes_table::{
    LIGNES_MAX_COMMANDE, LigneCommandeTableDto, LigneDemandeeDto, MENTION_NON_JUSTIFICATIF,
};
use tilo_domain::catalogue::LigneResolue;
use tilo_domain::temps::InstantLigne;
use tilo_domain::valeurs::{BasePrix, Quantite};
use tilo_domain::vente::Panier;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::modele::Contenu;
use tilo_referentiel::{InstantaneCalcule, JeuCatalogue, ParametresVente};
use tilo_store_pg::borne::PrixPorteeArticle;

/// Quantité maximale d'une ligne (99 pièces).
pub const QUANTITE_MAX_MILLI: i64 = 99_000;

/// Erreurs de calcul (saisie refusée ou catalogue inutilisable).
#[derive(Debug, thiserror::Error)]
pub enum ErreurCalcul {
    /// Demande invalide (quantité, nombre de lignes, article inconnu ou non vendable).
    #[error("{0}")]
    Saisie(String),
    /// Jeu de catalogue inutilisable à cet instant.
    #[error("catalogue : {0}")]
    Catalogue(String),
}

fn saisie(detail: impl Into<String>) -> ErreurCalcul {
    ErreurCalcul::Saisie(detail.into())
}

fn catalogue(detail: impl ToString) -> ErreurCalcul {
    ErreurCalcul::Catalogue(detail.to_string())
}

/// Instant de la borne : heure UTC et décalage local (minutes). La journée commerciale est la
/// date locale (pas de coupure de nuit sur la borne, D-BOR-05).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantBorne {
    /// Millisecondes Unix.
    pub ms_unix: i64,
    /// Décalage local en minutes (60 en hiver, 120 en été à Paris).
    pub tz_min: i16,
}

impl InstantBorne {
    /// Journée commerciale (date locale).
    pub fn date_metier(&self) -> Result<DateMetier, ErreurCalcul> {
        let local = self
            .ms_unix
            .checked_add(i64::from(self.tz_min) * 60_000)
            .ok_or_else(|| catalogue("instant hors plage"))?;
        let texte = Horodatage::depuis_ms_unix(local)
            .map_err(catalogue)?
            .en_rfc3339();
        DateMetier::depuis_texte(texte.get(..10).unwrap_or_default()).map_err(catalogue)
    }

    /// Horodatage UTC.
    pub fn horodatage(&self) -> Result<Horodatage, ErreurCalcul> {
        Horodatage::depuis_ms_unix(self.ms_unix).map_err(catalogue)
    }
}

/// Catégorie de la carte.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CategorieCarteDto {
    /// Code figé.
    pub code: String,
    /// Libellé affiché.
    pub libelle: String,
    /// Ordre d'affichage.
    pub ordre: u16,
}

/// Article de la carte (prix TTC du régime sur place, résolu par `tilo-domain`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArticleCarteDto {
    /// Code article.
    pub code: String,
    /// Libellé.
    pub libelle: String,
    /// Code de la catégorie.
    pub categorie: String,
    /// Prix unitaire TTC en centimes (promotion comprise).
    pub pu_ttc: i64,
    /// Prix de référence barré (promotion annoncée), en centimes.
    pub prix_barre: Option<i64>,
    /// Taux de TVA en points de base.
    pub taux_bp: Option<u16>,
}

/// Carte servie à la borne.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CarteDto {
    /// Racine du jeu publié (hex).
    pub jeu_hash: String,
    /// Catégories (ordre, puis libellé).
    pub categories: Vec<CategorieCarteDto>,
    /// Articles vendables à l'instant (catégorie, puis libellé).
    pub articles: Vec<ArticleCarteDto>,
    /// Mention des allergènes (LEG-CAT-17).
    pub mention_allergenes: String,
}

/// Panier calculé (affichage ; la commande envoyée est recalculée par le serveur).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PanierCalculeDto {
    /// Lignes calculées.
    pub lignes: Vec<LigneCommandeTableDto>,
    /// Total HT en centimes.
    pub total_ht: i64,
    /// TVA en centimes.
    pub total_tva: i64,
    /// Total TTC en centimes.
    pub total_ttc: i64,
    /// Racine du jeu publié (hex).
    pub jeu_hash: String,
    /// Mention « NOTE NON VALANT TICKET » (TECH-RES-01).
    pub mention: String,
}

/// Mention des allergènes : le référentiel MVP ne porte pas encore les 14 allergènes (D-BOR-06).
pub const MENTION_ALLERGENES: &str = "Allergènes (règlement UE 1169/2011) : la liste des \
    allergènes de chaque plat est disponible sur simple demande auprès du personnel.";

/// Catégories propres à **d'autres** établissements que `etablissement` : une catégorie est
/// écartée de la carte quand elle contient au moins un article dont **tous** les prix actifs sont
/// dans des listes réservées à d'autres établissements (article invendable ici), et **aucun**
/// article tarifé par une liste qui vise `etablissement` (liste d'établissement, ex.
/// `ETAB-EPIC`). Une catégorie générique (prix de la liste `BASE` seulement) reste à la carte.
///
/// Le jeu publié d'un établissement ne contient que ses propres listes : la portée des autres
/// listes est lue dans le registre ([`PrixPorteeArticle`]). Correctif de la carte de la borne
/// (F-RES-12) en attendant la diffusion par établissement des articles dans le référentiel.
#[must_use]
pub fn categories_d_autres_etablissements(
    etablissement: &str,
    prix: &[PrixPorteeArticle],
) -> BTreeSet<String> {
    // Par article : (vendable ici, tarifé par une liste propre à l'établissement).
    let mut articles: BTreeMap<(&str, &str), (bool, bool)> = BTreeMap::new();
    for p in prix {
        let e = articles
            .entry((p.categorie.as_str(), p.article.as_str()))
            .or_insert((false, false));
        let propre = p.etablissements.iter().any(|x| x == etablissement);
        e.0 |= p.etablissements.is_empty() || propre;
        e.1 |= propre;
    }
    // Par catégorie : (un article réservé ailleurs, un article tarifé en propre).
    let mut categories: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for ((categorie, _), (vendable, propre)) in articles {
        let c = categories.entry(categorie).or_insert((false, false));
        c.0 |= !vendable;
        c.1 |= propre;
    }
    categories
        .into_iter()
        .filter(|(_, (ailleurs, propre))| *ailleurs && !*propre)
        .map(|(c, _)| c.to_owned())
        .collect()
}

/// Catalogue de la borne : jeu publié vérifié et paramètres de vente du poste encaisseur.
#[derive(Clone, Debug)]
pub struct CatalogueBorne {
    jeu: JeuCatalogue,
    hash: Empreinte512,
    parametres: ParametresVente,
    exclues: BTreeSet<String>,
}

impl CatalogueBorne {
    /// Catalogue d'un jeu déjà vérifié (`JeuCatalogue::recu` ou `construire`).
    #[must_use]
    pub fn nouveau(jeu: JeuCatalogue, parametres: ParametresVente) -> Self {
        let hash = jeu.jeu_hash();
        CatalogueBorne {
            jeu,
            hash,
            parametres,
            exclues: BTreeSet::new(),
        }
    }

    /// Écarte de la carte (et du panier) les catégories `exclues` : celles d'autres
    /// établissements ([`categories_d_autres_etablissements`]).
    #[must_use]
    pub fn avec_categories_exclues(mut self, exclues: BTreeSet<String>) -> Self {
        self.exclues = exclues;
        self
    }

    /// Catégories écartées de la carte.
    #[must_use]
    pub const fn categories_exclues(&self) -> &BTreeSet<String> {
        &self.exclues
    }

    /// Racine du jeu.
    #[must_use]
    pub const fn jeu_hash(&self) -> &Empreinte512 {
        &self.hash
    }

    /// Paramètres de vente (contexte de résolution).
    #[must_use]
    pub const fn parametres(&self) -> &ParametresVente {
        &self.parametres
    }

    fn preparer(
        &self,
        instant: InstantBorne,
    ) -> Result<(InstantaneCalcule, InstantLigne, DateMetier), ErreurCalcul> {
        let d = instant.date_metier()?;
        let selection = self.jeu.selection(instant.ms_unix, d);
        let calc = self
            .jeu
            .instantane(&selection, &self.parametres.etablissement)
            .map_err(catalogue)?;
        let ligne = tilo_referentiel::instantane::instant_ligne(instant.ms_unix, instant.tz_min, d)
            .map_err(catalogue)?;
        Ok((calc, ligne, d))
    }

    fn resoudre(
        &self,
        calc: &InstantaneCalcule,
        ligne: InstantLigne,
        code: &str,
        quantite: Quantite,
    ) -> Result<LigneResolue, ErreurCalcul> {
        let l =
            tilo_referentiel::instantane::resoudre(calc, &self.parametres, code, quantite, ligne)
                .map_err(|e| saisie(format!("article {code} : {e}")))?;
        if self.exclues.contains(l.categorie.as_str()) {
            return Err(saisie(format!(
                "article {code} : hors de la carte de l'établissement {}",
                self.parametres.etablissement
            )));
        }
        Ok(l)
    }

    /// Carte à l'instant : articles vendables (prix en vigueur, hors prix libre) et catégories,
    /// sans les catégories propres à d'autres établissements.
    pub fn carte(&self, instant: InstantBorne) -> Result<CarteDto, ErreurCalcul> {
        let (calc, ligne, d) = self.preparer(instant)?;
        let mut articles = Vec::with_capacity(calc.par_code.len());
        for code in calc.par_code.keys() {
            if let Ok(l) = self.resoudre(&calc, ligne, code, Quantite::UNE) {
                articles.push(ArticleCarteDto {
                    code: l.code_article.as_str().to_owned(),
                    libelle: l.libelle.as_str().to_owned(),
                    categorie: l.categorie.as_str().to_owned(),
                    pu_ttc: l.prix.pu.centimes(),
                    prix_barre: l.prix_barre.map(|m| m.centimes()),
                    taux_bp: l.taux.as_ref().map(|t| t.taux.points_de_base()),
                });
            }
        }
        // Libellé et ordre des catégories : dernière version applicable de chaque catégorie.
        let mut libelles: BTreeMap<String, (u32, String, u16)> = BTreeMap::new();
        for v in self.jeu.versions() {
            if let Contenu::Categorie(c) = &v.version.contenu
                && v.applicable(instant.ms_unix, d)
            {
                let e = libelles
                    .entry(c.code.clone())
                    .or_insert((0, c.code.clone(), u16::MAX));
                if v.version.version >= e.0 {
                    *e = (
                        v.version.version,
                        c.libelle.clone().unwrap_or_else(|| c.code.clone()),
                        c.ordre.unwrap_or(u16::MAX),
                    );
                }
            }
        }
        let mut categories: Vec<CategorieCarteDto> = Vec::new();
        for a in &articles {
            if !categories.iter().any(|c| c.code == a.categorie) {
                let (_, libelle, ordre) = libelles.get(&a.categorie).cloned().unwrap_or((
                    0,
                    a.categorie.clone(),
                    u16::MAX,
                ));
                categories.push(CategorieCarteDto {
                    code: a.categorie.clone(),
                    libelle,
                    ordre,
                });
            }
        }
        categories.sort_by(|a, b| (a.ordre, &a.libelle).cmp(&(b.ordre, &b.libelle)));
        articles.sort_by(|a, b| (&a.categorie, &a.libelle).cmp(&(&b.categorie, &b.libelle)));
        Ok(CarteDto {
            jeu_hash: self.hash.en_hex(),
            categories,
            articles,
            mention_allergenes: MENTION_ALLERGENES.to_owned(),
        })
    }

    /// Calcule un panier : chaque ligne est résolue par `tilo-domain`, les totaux sont ceux de
    /// `tilo_domain::vente::Panier` (base TTC), exactement comme au poste.
    pub fn calculer(
        &self,
        demandes: &[LigneDemandeeDto],
        instant: InstantBorne,
    ) -> Result<PanierCalculeDto, ErreurCalcul> {
        if demandes.is_empty() || demandes.len() > LIGNES_MAX_COMMANDE {
            return Err(saisie(format!(
                "une commande compte de 1 à {LIGNES_MAX_COMMANDE} lignes"
            )));
        }
        let (calc, ligne, _) = self.preparer(instant)?;
        let mut panier = Panier::nouveau(BasePrix::Ttc);
        let mut lignes = Vec::with_capacity(demandes.len());
        for d in demandes {
            if !(1..=QUANTITE_MAX_MILLI).contains(&d.quantite_milli) {
                return Err(saisie(format!(
                    "quantité invalide pour {} (1 à 99 pièces)",
                    d.code_article
                )));
            }
            let quantite =
                Quantite::depuis_milliemes(d.quantite_milli).map_err(|e| saisie(e.to_string()))?;
            let resolue = self.resoudre(&calc, ligne, &d.code_article, quantite)?;
            // Total de la ligne : panier d'une seule ligne, même calcul que le ticket.
            let mut seule = Panier::nouveau(BasePrix::Ttc);
            seule
                .ajouter(resolue.clone())
                .map_err(|e| saisie(e.to_string()))?;
            let total_ligne = seule.totaux().map_err(|e| saisie(e.to_string()))?;
            lignes.push(LigneCommandeTableDto {
                code_article: resolue.code_article.as_str().to_owned(),
                libelle: resolue.libelle.as_str().to_owned(),
                quantite_milli: resolue.quantite.milliemes(),
                pu_ttc: resolue.prix.pu.centimes(),
                total_ttc: total_ligne.ttc.centimes(),
                taux_bp: resolue.taux.as_ref().map(|t| t.taux.points_de_base()),
            });
            panier.ajouter(resolue).map_err(|e| saisie(e.to_string()))?;
        }
        let totaux = panier.totaux().map_err(|e| saisie(e.to_string()))?;
        Ok(PanierCalculeDto {
            lignes,
            total_ht: totaux.ht.centimes(),
            total_tva: totaux.tva.centimes(),
            total_ttc: totaux.ttc.centimes(),
            jeu_hash: self.hash.en_hex(),
            mention: MENTION_NON_JUSTIFICATIF.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
    use tilo_referentiel::exemple::{CATALOGUE_TEST_JSON, catalogue_test};
    use tilo_referentiel::import::FichierCatalogue;

    pub(crate) fn catalogue_exemple() -> CatalogueBorne {
        let jeu = JeuCatalogue::construire(catalogue_test().unwrap().versions_scellees().unwrap())
            .unwrap();
        CatalogueBorne::nouveau(
            jeu,
            ParametresVente {
                etablissement: "E01".to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::SurPlace,
                canal: Canal::Caisse,
            },
        )
    }

    fn version(id: &str, contenu: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "id": format!("00000000-0000-4000-8000-000000000{id}"),
            "version": 1,
            "valide_depuis": "2026-12-01T00:00:00.000Z",
            "effet": "2026-12-01",
            "contenu": contenu,
        })
    }

    fn article(code: &str, categorie: &str) -> serde_json::Value {
        serde_json::json!({"article": {
            "code": code, "libelle": code,
            "categorie": format!("00000000-0000-4000-8000-000000000{categorie}"),
            "classe_fiscale": "00000000-0000-4000-8000-000000000103",
            "nature": "STANDARD", "nature_operation": "BIEN", "unite": "PIECE",
            "mode_quantite": "ENTIERE", "prix_libre": false, "actif": true}})
    }

    fn prix(liste: &str, article: &str, montant: i64) -> serde_json::Value {
        serde_json::json!({"prix": {
            "liste": format!("00000000-0000-4000-8000-000000000{liste}"),
            "article": format!("00000000-0000-4000-8000-000000000{article}"),
            "actif": true,
            "periodes": [{"palier_milli": 0, "debut": "2026-12-01T00:00:00.000Z",
                          "montant": montant}]}})
    }

    /// Catalogue de test plus une catégorie `EPICERIE` d'un autre établissement : `PATES`
    /// tarifé dans la seule liste `ETAB-E02`, `HUILE` dans la liste `BASE`.
    fn catalogue_deux_etablissements(etablissement: &str) -> CatalogueBorne {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let versions = v["versions"].as_array_mut().unwrap();
        versions.push(version(
            "013",
            serde_json::json!({"categorie": {"code": "EPICERIE"}}),
        ));
        versions.push(version("405", article("PATES", "013")));
        versions.push(version("406", article("HUILE", "013")));
        versions.push(version("607", prix("503", "405", 450)));
        versions.push(version("608", prix("501", "406", 990)));
        let fichier = FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap();
        let jeu = JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap();
        CatalogueBorne::nouveau(
            jeu,
            ParametresVente {
                etablissement: etablissement.to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::SurPlace,
                canal: Canal::Caisse,
            },
        )
        .avec_categories_exclues(categories_d_autres_etablissements(
            etablissement,
            &portees(),
        ))
    }

    /// Portées des prix du catalogue de deux établissements (telles que lues dans le registre).
    fn portees() -> Vec<PrixPorteeArticle> {
        let p = |categorie: &str, article: &str, etabs: &[&str]| PrixPorteeArticle {
            categorie: categorie.to_owned(),
            article: article.to_owned(),
            etablissements: etabs.iter().map(|e| (*e).to_owned()).collect(),
        };
        vec![
            p("BOISSONS", "CAFE", &[]),
            p("BOISSONS", "BIERE", &[]),
            p("VIENNOISERIES", "CROISSANT", &[]),
            p("BOUTIQUE", "MUG", &[]),
            p("BOUTIQUE", "MUG", &["E01"]),
            p("BOUTIQUE", "MUG", &["E02"]),
            p("EPICERIE", "PATES", &["E02"]),
            p("EPICERIE", "HUILE", &[]),
        ]
    }

    #[test]
    fn categories_d_un_autre_etablissement() {
        let attendu: BTreeSet<String> = BTreeSet::from(["EPICERIE".to_owned()]);
        assert_eq!(
            categories_d_autres_etablissements("E01", &portees()),
            attendu
        );
        assert_eq!(
            categories_d_autres_etablissements("E03", &portees()),
            attendu
        );
        // La catégorie a un article tarifé par la liste de E02 : elle est à sa carte.
        assert!(categories_d_autres_etablissements("E02", &portees()).is_empty());
        assert!(categories_d_autres_etablissements("E01", &[]).is_empty());
    }

    #[test]
    fn carte_filtree_par_etablissement() {
        // E01 : la catégorie de l'épicerie (E02) n'apparaît pas, même son article au prix BASE.
        let e01 = catalogue_deux_etablissements("E01");
        let c = e01.carte(midi()).unwrap();
        assert!(c.categories.iter().all(|k| k.code != "EPICERIE"), "{c:?}");
        assert!(c.articles.iter().all(|a| a.categorie != "EPICERIE"));
        assert_eq!(c.articles.len(), 4);
        assert!(matches!(
            e01.calculer(&[ligne("HUILE", 1000)], midi()),
            Err(ErreurCalcul::Saisie(m)) if m.contains("hors de la carte")
        ));
        // E02 : sa catégorie, ses prix (liste ETAB-E02 prioritaire sur BASE).
        let e02 = catalogue_deux_etablissements("E02");
        let c = e02.carte(midi()).unwrap();
        assert!(c.categories.iter().any(|k| k.code == "EPICERIE"));
        let pu = |code: &str| c.articles.iter().find(|a| a.code == code).unwrap().pu_ttc;
        assert_eq!((pu("PATES"), pu("HUILE"), pu("MUG")), (450, 990, 900));
        assert_eq!(
            e02.calculer(&[ligne("PATES", 2000)], midi())
                .unwrap()
                .total_ttc,
            900
        );
    }

    /// 2027-01-04 12:00 (heure de Paris).
    fn midi() -> InstantBorne {
        InstantBorne {
            ms_unix: Horodatage::depuis_rfc3339("2027-01-04T11:00:00.000Z")
                .unwrap()
                .ms_unix(),
            tz_min: 60,
        }
    }

    fn ligne(code: &str, q: i64) -> LigneDemandeeDto {
        LigneDemandeeDto {
            code_article: code.to_owned(),
            quantite_milli: q,
        }
    }

    #[test]
    fn carte_resolue_par_tilo_domain() {
        let c = catalogue_exemple().carte(midi()).unwrap();
        assert_eq!(c.articles.len(), 4);
        let cafe = c.articles.iter().find(|a| a.code == "CAFE").unwrap();
        assert_eq!((cafe.pu_ttc, cafe.taux_bp), (180, Some(1000)));
        assert!(!c.categories.is_empty());
        assert!(c.mention_allergenes.contains("allergènes"));
    }

    #[test]
    fn panier_calcule_et_saisies_refusees() {
        let cat = catalogue_exemple();
        let p = cat
            .calculer(&[ligne("CAFE", 2000), ligne("BIERE", 1000)], midi())
            .unwrap();
        assert_eq!(p.lignes[0].total_ttc, 360);
        assert_eq!(
            p.total_ttc,
            p.lignes.iter().map(|l| l.total_ttc).sum::<i64>()
        );
        assert_eq!(p.total_ttc, p.total_ht + p.total_tva);
        assert!(p.mention.contains("NOTE NON VALANT TICKET"));
        assert!(cat.calculer(&[], midi()).is_err());
        assert!(cat.calculer(&[ligne("CAFE", 0)], midi()).is_err());
        assert!(cat.calculer(&[ligne("CAFE", 100_000)], midi()).is_err());
        assert!(matches!(
            cat.calculer(&[ligne("INCONNU", 1000)], midi()),
            Err(ErreurCalcul::Saisie(_))
        ));
    }

    #[test]
    fn bascule_de_prix_programmee_appliquee() {
        let mars = InstantBorne {
            ms_unix: Horodatage::depuis_rfc3339("2027-03-01T09:00:00.000Z")
                .unwrap()
                .ms_unix(),
            tz_min: 60,
        };
        let p = catalogue_exemple()
            .calculer(&[ligne("CAFE", 1000)], mars)
            .unwrap();
        assert_eq!(p.total_ttc, 190);
    }

    #[test]
    fn journee_locale() {
        let soir = InstantBorne {
            ms_unix: Horodatage::depuis_rfc3339("2027-01-04T23:30:00.000Z")
                .unwrap()
                .ms_unix(),
            tz_min: 60,
        };
        assert_eq!(
            soir.date_metier().unwrap(),
            DateMetier::nouvelle(2027, 1, 5).unwrap()
        );
    }
}
