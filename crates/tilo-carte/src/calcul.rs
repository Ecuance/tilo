// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Calcul de la carte, du panier et du ticket, **par le même chemin que le poste** (TECH-RES-03) :
//! sélection des versions en vigueur du jeu publié (`JeuCatalogue::selection`), instantané
//! `tilo-domain` validé, résolution de chaque ligne (`tilo_referentiel::instantane::resoudre` →
//! `tilo_domain::catalogue::resoudre_ligne`, contexte de vente : établissement, territoire, canal
//! et régime de [`ParametresVente`]), puis totaux par `tilo_domain::vente::Panier`. Aucun montant
//! n'est recalculé ici ni dans le navigateur.
//!
//! Montants en centimes, quantités en millièmes, taux en points de base (CLAUDE.md règle 9).

use std::collections::{BTreeMap, BTreeSet};

use tilo_api_types::commandes_table::{
    LIGNES_MAX_COMMANDE, LigneCommandeTableDto, LigneDemandeeDto, MENTION_NON_JUSTIFICATIF,
};
pub use tilo_api_types::web::{
    ArticleCarteDto, CarteDto, CategorieCarteDto, PanierCalculeDto, PrixQuantiteDto,
};
use tilo_domain::catalogue::{Canal, LigneResolue, RoleLigne};
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement, ReglementSaisi};
use tilo_domain::temps::InstantLigne;
use tilo_domain::valeurs::{BasePrix, Code, Libelle, Quantite};
use tilo_domain::vente::{Panier, TicketValide};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_referentiel::modele::Contenu;
use tilo_referentiel::{InstantaneCalcule, JeuCatalogue, ParametresVente};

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

/// Instant d'une vente : heure UTC et décalage local (minutes). La journée commerciale est la
/// date locale (pas de coupure de nuit, D-BOR-05).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstantVente {
    /// Millisecondes Unix.
    pub ms_unix: i64,
    /// Décalage local en minutes (60 en hiver, 120 en été à Paris).
    pub tz_min: i16,
}

impl InstantVente {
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

/// Mention des allergènes : le référentiel MVP ne porte pas encore les 14 allergènes (D-BOR-06).
pub const MENTION_ALLERGENES: &str = "Allergènes (règlement UE 1169/2011) : la liste des \
    allergènes de chaque plat est disponible sur simple demande auprès du personnel.";

/// Code du moyen de paiement des ventes en ligne (modele-donnees-metier § 2.7.1).
pub const MOYEN_EN_LIGNE: &str = "PAIEMENT_EN_LIGNE";

/// Moyens de paiement d'une vente en ligne : le seul [`MOYEN_EN_LIGNE`], sans rendu.
pub fn moyens_en_ligne() -> Result<MoyensPaiement, ErreurCalcul> {
    MoyensPaiement::nouveau(vec![MoyenPaiement {
        code: Code::nouveau(MOYEN_EN_LIGNE).map_err(catalogue)?,
        libelle: Libelle::nouveau("Paiement en ligne").map_err(catalogue)?,
        famille: FamilleMoyen::EnLigne,
        rendu_autorise: false,
        remboursement_autorise: true,
        actif: true,
    }])
    .map_err(catalogue)
}

/// Vrai si l'article est alcoolisé, d'après le code de sa classe fiscale (`ALCOOL`,
/// `BOISSON_ALCOOLIQUE`…) : le référentiel publié ne porte pas encore d'attribut d'alcool. Dans le
/// doute l'article est tenu pour alcoolisé, sauf mention contraire du code (`SANS_ALCOOL`,
/// `NON_ALCOOLISEE`).
fn alcoolise(calc: &InstantaneCalcule, code: &str) -> bool {
    calc.par_code
        .get(code)
        .and_then(|id| calc.instantane.article(*id))
        .and_then(|a| calc.instantane.classe(a.classe_fiscale))
        .is_some_and(|c| {
            let c = c.code.as_str().replace('-', "_").to_ascii_uppercase();
            c.contains("ALCOOL") && !c.contains("SANS_ALCOOL") && !c.contains("NON_ALCOOL")
        })
}

/// Total TTC facturé d'une ligne : panier d'une seule ligne, même calcul que le ticket.
fn total_ligne(ligne: &LigneResolue) -> Result<i64, ErreurCalcul> {
    let mut seule = Panier::nouveau(BasePrix::Ttc);
    seule
        .ajouter(ligne.clone())
        .map_err(|e| saisie(e.to_string()))?;
    let totaux = seule.totaux().map_err(|e| saisie(e.to_string()))?;
    Ok(totaux.ttc.centimes())
}

/// Catalogue de vente : jeu publié vérifié et paramètres de vente (canal, régime, établissement).
#[derive(Clone, Debug)]
pub struct CatalogueVente {
    jeu: JeuCatalogue,
    hash: Empreinte512,
    parametres: ParametresVente,
}

impl CatalogueVente {
    /// Catalogue d'un jeu déjà vérifié (`JeuCatalogue::recu` ou `construire`).
    #[must_use]
    pub fn nouveau(jeu: JeuCatalogue, parametres: ParametresVente) -> Self {
        let hash = jeu.jeu_hash();
        CatalogueVente {
            jeu,
            hash,
            parametres,
        }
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
        instant: InstantVente,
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
        if self.parametres.canal == Canal::Web && alcoolise(calc, code) {
            return Err(saisie(format!(
                "article {code} : pas de vente d'alcool en ligne"
            )));
        }
        // Portée d'établissements de l'article vérifiée par la résolution (D-CAT-31).
        tilo_referentiel::instantane::resoudre(calc, &self.parametres, code, quantite, ligne)
            .map_err(|e| saisie(format!("article {code} : {e}")))
    }

    /// Carte à l'instant : articles vendables **seuls** dans l'établissement (portée, prix en
    /// vigueur, hors prix libre et options) et leurs catégories. Un article dont le calcul échoue
    /// est omis et signalé au journal technique.
    pub fn carte(&self, instant: InstantVente) -> Result<CarteDto, ErreurCalcul> {
        let (calc, ligne, d) = self.preparer(instant)?;
        let mut articles = Vec::with_capacity(calc.par_code.len());
        for code in calc.par_code.keys() {
            // Refus ordinaires (hors portée, sans prix, alcool en ligne…) : pas sur la carte.
            let Ok(l) = self.resoudre(&calc, ligne, code, Quantite::UNE) else {
                continue;
            };
            // Une option ou un composant ne se vend pas seul.
            if l.role != RoleLigne::Article {
                continue;
            }
            match self.article_carte(&calc, ligne, code, &l) {
                Ok(a) => articles.push(a),
                // Un article inutilisable ne prive pas les clients de toute la carte.
                Err(e) => {
                    tracing::warn!(article = %code, erreur = %e, "article omis de la carte");
                }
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

    fn article_carte(
        &self,
        calc: &InstantaneCalcule,
        ligne: InstantLigne,
        code: &str,
        l: &LigneResolue,
    ) -> Result<ArticleCarteDto, ErreurCalcul> {
        let pu_ttc = total_ligne(l)?;
        Ok(ArticleCarteDto {
            code: l.code_article.as_str().to_owned(),
            libelle: l.libelle.as_str().to_owned(),
            categorie: l.categorie.as_str().to_owned(),
            pu_ttc,
            prix_par_quantite: self.prix_par_quantite(calc, ligne, code, pu_ttc)?,
            prix_barre: l.prix_barre.map(|m| m.centimes()),
            taux_bp: l.taux.as_ref().map(|t| t.taux.points_de_base()),
        })
    }

    /// Prix qui baissent à partir d'une quantité (minimum d'une promotion ou palier de prix),
    /// calculés comme une ligne de cette quantité.
    fn prix_par_quantite(
        &self,
        calc: &InstantaneCalcule,
        ligne: InstantLigne,
        code: &str,
        pu_ttc: i64,
    ) -> Result<Vec<PrixQuantiteDto>, ErreurCalcul> {
        let Some(article) = calc.par_code.get(code) else {
            return Ok(Vec::new());
        };
        let i = &calc.instantane;
        let paliers = i
            .listes()
            .filter_map(|l| i.serie_prix(l.id, *article))
            .flat_map(|s| &s.versions)
            .flat_map(|v| &v.contenu.periodes)
            .map(|p| p.palier);
        let seuils: BTreeSet<i64> = i
            .regles_prix()
            .map(|r| r.quantite_min)
            .chain(paliers)
            .map(Quantite::milliemes)
            .filter(|q| *q > Quantite::UNE.milliemes() && *q <= QUANTITE_MAX_MILLI)
            .collect();
        let mut prix = Vec::new();
        // Meilleur prix déjà annoncé : (total, quantité).
        let mut meilleur = (i128::from(pu_ttc), i128::from(Quantite::UNE.milliemes()));
        for q in seuils {
            let quantite = Quantite::depuis_milliemes(q).map_err(catalogue)?;
            // Quantité refusée pour cet article (pièces entières) : seuil d'un autre article.
            let Ok(l) = self.resoudre(calc, ligne, code, quantite) else {
                continue;
            };
            let total_ttc = total_ligne(&l)?;
            let (total, quantite) = (i128::from(total_ttc), i128::from(q));
            if total.saturating_mul(meilleur.1) < meilleur.0.saturating_mul(quantite) {
                meilleur = (total, quantite);
                prix.push(PrixQuantiteDto {
                    quantite_min_milli: q,
                    total_ttc,
                });
            }
        }
        Ok(prix)
    }

    /// Panier de `tilo-domain` et lignes affichées.
    fn panier(
        &self,
        demandes: &[LigneDemandeeDto],
        instant: InstantVente,
    ) -> Result<(Panier, Vec<LigneCommandeTableDto>), ErreurCalcul> {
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
            let total_ttc = total_ligne(&resolue)?;
            lignes.push(LigneCommandeTableDto {
                code_article: resolue.code_article.as_str().to_owned(),
                libelle: resolue.libelle.as_str().to_owned(),
                quantite_milli: resolue.quantite.milliemes(),
                pu_ttc: resolue.prix.pu.centimes(),
                total_ttc,
                taux_bp: resolue.taux.as_ref().map(|t| t.taux.points_de_base()),
            });
            panier.ajouter(resolue).map_err(|e| saisie(e.to_string()))?;
        }
        Ok((panier, lignes))
    }

    /// Calcule un panier : chaque ligne est résolue par `tilo-domain`, les totaux sont ceux de
    /// `tilo_domain::vente::Panier` (base TTC), exactement comme au poste.
    pub fn calculer(
        &self,
        demandes: &[LigneDemandeeDto],
        instant: InstantVente,
    ) -> Result<PanierCalculeDto, ErreurCalcul> {
        let (panier, lignes) = self.panier(demandes, instant)?;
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

    /// Ticket validé des mêmes lignes, réglées par `reglements` (moyens de [`moyens_en_ligne`]).
    /// Avec les mêmes demandes et le même instant que [`Self::calculer`], ses montants sont ceux
    /// du panier ; un règlement qui ne solde pas exactement le total est refusé.
    pub fn ticket(
        &self,
        demandes: &[LigneDemandeeDto],
        reglements: &[ReglementSaisi],
        instant: InstantVente,
    ) -> Result<TicketValide, ErreurCalcul> {
        self.panier(demandes, instant)?
            .0
            .valider(reglements, &moyens_en_ligne()?)
            .map_err(|e| saisie(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use tilo_domain::catalogue::{RegimeConsommation, TerritoireTva};
    use tilo_referentiel::exemple::{CATALOGUE_TEST_JSON, catalogue_test};
    use tilo_referentiel::import::FichierCatalogue;

    pub(crate) fn catalogue_exemple() -> CatalogueVente {
        let jeu = JeuCatalogue::construire(catalogue_test().unwrap().versions_scellees().unwrap())
            .unwrap();
        CatalogueVente::nouveau(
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

    fn reserve(mut article: serde_json::Value, etablissements: &[&str]) -> serde_json::Value {
        article["article"]["etablissements"] = serde_json::json!(etablissements);
        article
    }

    /// Catalogue de test plus une catégorie `EPICERIE` réservée à E02 (D-CAT-31) : `PATES`
    /// tarifé dans la liste `ETAB-E02`, `HUILE` dans la liste `BASE`, tous deux réservés à E02.
    fn catalogue_deux_etablissements(etablissement: &str) -> CatalogueVente {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let versions = v["versions"].as_array_mut().unwrap();
        versions.push(version(
            "013",
            serde_json::json!({"categorie": {"code": "EPICERIE"}}),
        ));
        versions.push(version("405", reserve(article("PATES", "013"), &["E02"])));
        versions.push(version("406", reserve(article("HUILE", "013"), &["E02"])));
        versions.push(version("607", prix("503", "405", 450)));
        versions.push(version("608", prix("501", "406", 990)));
        let fichier = FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap();
        let jeu = JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap();
        CatalogueVente::nouveau(
            jeu,
            ParametresVente {
                etablissement: etablissement.to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::SurPlace,
                canal: Canal::Caisse,
            },
        )
    }

    #[test]
    fn carte_filtree_par_etablissement() {
        // E01 : les articles réservés à l'épicerie (E02) n'apparaissent pas, même au prix BASE,
        // et leur catégorie non plus.
        let e01 = catalogue_deux_etablissements("E01");
        let c = e01.carte(midi()).unwrap();
        assert!(c.categories.iter().all(|k| k.code != "EPICERIE"), "{c:?}");
        assert!(c.articles.iter().all(|a| a.categorie != "EPICERIE"));
        assert_eq!(c.articles.len(), 4);
        assert!(matches!(
            e01.calculer(&[ligne("HUILE", 1000)], midi()),
            Err(ErreurCalcul::Saisie(m)) if m.contains("non vendable dans l'établissement E01")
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
    fn midi() -> InstantVente {
        InstantVente {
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
        let mars = InstantVente {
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
        let soir = InstantVente {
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

    /// Catalogue de test et sa liste de canal `WEB` : café à 1,60 € en ligne (1,80 € au poste).
    fn catalogue_web(canal: Canal) -> CatalogueVente {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let versions = v["versions"].as_array_mut().unwrap();
        versions.push(version(
            "504",
            serde_json::json!({"liste_prix": {"code": "WEB", "type_liste": "CANAL",
                "base_prix": "TTC", "priorite": 20, "actif": true}}),
        ));
        versions.push(version("609", prix("504", "401", 160)));
        let fichier = FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap();
        CatalogueVente::nouveau(
            JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap(),
            ParametresVente {
                etablissement: "E01".to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::AEmporter,
                canal,
            },
        )
    }

    fn pu(c: &CatalogueVente, code: &str) -> Option<i64> {
        let carte = c.carte(midi()).unwrap();
        carte
            .articles
            .iter()
            .find(|a| a.code == code)
            .map(|a| a.pu_ttc)
    }

    /// La liste de canal ne vaut que pour le site ; un article sans prix en ligne garde celui de
    /// son établissement, et le régime à emporter donne son taux (café : 5,5 %).
    #[test]
    fn canal_web_applique_sa_liste_de_prix() {
        let web = catalogue_web(Canal::Web);
        let caisse = catalogue_web(Canal::Caisse);
        assert_eq!(
            (pu(&web, "CAFE"), pu(&caisse, "CAFE")),
            (Some(160), Some(180))
        );
        assert_eq!(
            (pu(&web, "MUG"), pu(&caisse, "MUG")),
            (Some(1000), Some(1000))
        );
        let p = web.calculer(&[ligne("CAFE", 2000)], midi()).unwrap();
        assert_eq!((p.total_ttc, p.lignes[0].taux_bp), (320, Some(550)));
    }

    #[test]
    fn total_du_ticket_egal_total_du_panier() {
        let web = catalogue_web(Canal::Web);
        let demandes = [
            ligne("CAFE", 3000),
            ligne("CROISSANT", 2000),
            ligne("MUG", 1000),
        ];
        let p = web.calculer(&demandes, midi()).unwrap();
        let regle = |centimes: i64| ReglementSaisi {
            moyen: Code::nouveau(MOYEN_EN_LIGNE).unwrap(),
            montant: tilo_domain::valeurs::Montant::depuis_centimes(centimes).unwrap(),
            ref_externe: Some("AUT:123456 TENT:T1".to_owned()),
        };
        let t = web
            .ticket(&demandes, &[regle(p.total_ttc)], midi())
            .unwrap();
        let totaux = t.totaux();
        assert_eq!(
            (
                totaux.ht.centimes(),
                totaux.tva.centimes(),
                totaux.ttc.centimes()
            ),
            (p.total_ht, p.total_tva, p.total_ttc)
        );
        assert_eq!(t.lignes().len(), p.lignes.len());
        for (a, b) in t.lignes().iter().zip(&p.lignes) {
            assert_eq!(a.montants_nets.ttc.centimes(), b.total_ttc);
        }
        // Un règlement d'un autre montant ne donne aucun ticket.
        for ecart in [-1, 1] {
            assert!(
                web.ticket(&demandes, &[regle(p.total_ttc + ecart)], midi())
                    .is_err()
            );
        }
        assert!(web.ticket(&demandes, &[], midi()).is_err());
    }

    /// Catalogue Web de test (0,20 € de promotion par croissant), 2,00 € de remise
    /// par mug dès 3 et palier de prix du café à 1,50 € dès 6.
    fn catalogue_promotions() -> CatalogueVente {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let promotion = |code: &str, montant: i64, article: &str, minimum: i64| {
            serde_json::json!({"regle_prix": {"code": code, "libelle": code,
                "valeur": {"remise_montant": montant}, "debut": "2026-12-01T00:00:00.000Z",
                "cibles": [{"article": format!("00000000-0000-4000-8000-000000000{article}")}],
                "quantite_min_milli": minimum, "cumulable": false, "priorite": 0, "actif": true}})
        };
        let versions = v["versions"].as_array_mut().unwrap();
        for c in versions.iter_mut() {
            let Some(p) = c["contenu"].get_mut("prix") else {
                continue;
            };
            if p["article"] == "00000000-0000-4000-8000-000000000401" {
                p["periodes"]
                    .as_array_mut()
                    .unwrap()
                    .push(serde_json::json!({"palier_milli": 6000,
                        "debut": "2026-12-01T00:00:00.000Z", "montant": 150}));
            }
        }
        versions.push(version("801", promotion("P-MUG", 200, "404", 3000)));
        let fichier = FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap();
        CatalogueVente::nouveau(
            JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap(),
            ParametresVente {
                etablissement: "E01".to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::AEmporter,
                canal: Canal::Web,
            },
        )
    }

    /// Le prix de la carte est celui qu'on paie pour une unité ; un prix qui dépend de la
    /// quantité est annoncé à part, au total réellement facturé.
    #[test]
    fn prix_affiche_egal_au_prix_facture() {
        let cat = catalogue_promotions();
        let carte = cat.carte(midi()).unwrap();
        let total = |code: &str, q: i64| cat.calculer(&[ligne(code, q)], midi()).unwrap().total_ttc;
        for a in &carte.articles {
            assert_eq!(a.pu_ttc, total(&a.code, 1000), "{}", a.code);
            for p in &a.prix_par_quantite {
                assert_eq!(
                    p.total_ttc,
                    total(&a.code, p.quantite_min_milli),
                    "{}",
                    a.code
                );
            }
        }
        let vu = |code: &str| {
            let a = carte.articles.iter().find(|a| a.code == code).unwrap();
            let lots: Vec<_> = a
                .prix_par_quantite
                .iter()
                .map(|p| (p.quantite_min_milli, p.total_ttc))
                .collect();
            (a.pu_ttc, lots)
        };
        assert_eq!(vu("CROISSANT"), (100, vec![]));
        assert_eq!(vu("MUG"), (1000, vec![(3000, 2400)]));
        assert_eq!(vu("CAFE"), (180, vec![(6000, 900)]));
    }

    /// Un article `OPTION` actif et tarifé (import) ne se vend pas seul : absent de la carte, il
    /// n'empêche pas les autres d'être vendus (F-WEB-01, F-RES-12).
    #[test]
    fn article_option_absent_de_la_carte() {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let mut option = article("SUPPLEMENT", "010");
        option["article"]["nature"] = "OPTION".into();
        let versions = v["versions"].as_array_mut().unwrap();
        versions.push(version("405", option));
        versions.push(version("607", prix("501", "405", 50)));
        let fichier = FichierCatalogue::depuis_json(v.to_string().as_bytes()).unwrap();
        let jeu = JeuCatalogue::construire(fichier.versions_scellees().unwrap()).unwrap();
        for canal in [Canal::Caisse, Canal::Web] {
            let parametres = ParametresVente {
                canal,
                ..catalogue_web(canal).parametres().clone()
            };
            let cat = CatalogueVente::nouveau(jeu.clone(), parametres);
            assert_eq!(pu(&cat, "SUPPLEMENT"), None);
            assert_eq!(pu(&cat, "CAFE"), Some(180));
            assert!(matches!(
                cat.calculer(&[ligne("SUPPLEMENT", 1000)], midi()),
                Err(ErreurCalcul::Saisie(_))
            ));
        }
    }

    /// Vente d'alcool en ligne hors périmètre : ni sur la carte, ni au panier, ni au ticket.
    #[test]
    fn article_alcoolise_absent_du_canal_web() {
        let web = catalogue_web(Canal::Web);
        assert_eq!(pu(&web, "BIERE"), None);
        assert_eq!(pu(&catalogue_web(Canal::Caisse), "BIERE"), Some(500));
        for r in [
            web.calculer(&[ligne("BIERE", 1000)], midi()).map(|_| ()),
            web.ticket(&[ligne("CAFE", 1000), ligne("BIERE", 1000)], &[], midi())
                .map(|_| ()),
        ] {
            assert!(matches!(r, Err(ErreurCalcul::Saisie(m)) if m.contains("alcool")));
        }
    }
}
